use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, anyhow};
use reqwest::Client;
use serde::Deserialize;
use serde_json::Value;

use crate::{
    events::Reporter,
    util::{self, Download},
};

const MANIFEST_URL: &str = "https://piston-meta.mojang.com/mc/game/version_manifest_v2.json";
const RESOURCES_URL: &str = "https://resources.download.minecraft.net";
const LIBRARIES_URL: &str = "https://libraries.minecraft.net/";

#[derive(Debug, Clone, Deserialize)]
pub struct VersionEntry {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub url: String,
    pub sha1: String,
}

#[derive(Deserialize)]
struct Manifest {
    versions: Vec<VersionEntry>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Artifact {
    pub path: Option<String>,
    pub url: String,
    pub sha1: Option<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct LibraryDownloads {
    pub artifact: Option<Artifact>,
    #[serde(default)]
    pub classifiers: HashMap<String, Artifact>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct OsRule {
    pub name: Option<String>,
    pub arch: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Rule {
    pub action: String,
    pub os: Option<OsRule>,
    #[serde(default)]
    pub features: HashMap<String, bool>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Library {
    pub name: String,
    pub downloads: Option<LibraryDownloads>,
    pub url: Option<String>,
    pub sha1: Option<String>,
    #[serde(default)]
    pub natives: HashMap<String, String>,
    #[serde(default)]
    pub rules: Vec<Rule>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Arguments {
    #[serde(default)]
    pub game: Vec<Value>,
    #[serde(default)]
    pub jvm: Vec<Value>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct AssetIndexRef {
    pub id: String,
    pub url: String,
    pub sha1: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct JavaVersion {
    #[serde(rename = "majorVersion")]
    pub major: u32,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LogFile {
    pub id: String,
    pub url: String,
    pub sha1: String,
}

#[derive(Debug, Clone, Deserialize)]
pub struct LogClient {
    pub argument: String,
    pub file: LogFile,
}

#[derive(Debug, Clone, Deserialize)]
pub struct Logging {
    pub client: Option<LogClient>,
}

/// Общий формат версии Mojang и профиля Fabric.
#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct VersionJson {
    pub id: String,
    #[serde(rename = "type")]
    pub kind: Option<String>,
    pub main_class: String,
    pub asset_index: Option<AssetIndexRef>,
    #[serde(default)]
    pub downloads: HashMap<String, Artifact>,
    #[serde(default)]
    pub libraries: Vec<Library>,
    pub arguments: Option<Arguments>,
    pub minecraft_arguments: Option<String>,
    pub java_version: Option<JavaVersion>,
    pub logging: Option<Logging>,
}

#[derive(Deserialize)]
struct AssetObject {
    hash: String,
}

#[derive(Deserialize)]
struct AssetIndex {
    objects: HashMap<String, AssetObject>,
    #[serde(default, rename = "virtual")]
    is_virtual: bool,
    #[serde(default)]
    map_to_resources: bool,
}

pub async fn fetch_versions(client: &Client) -> Result<Vec<VersionEntry>> {
    Ok(util::get_json::<Manifest>(client, MANIFEST_URL).await?.versions)
}

pub async fn read_json<T: serde::de::DeserializeOwned>(path: &Path) -> Result<T> {
    let bytes = tokio::fs::read(path)
        .await
        .with_context(|| format!("чтение {}", path.display()))?;
    serde_json::from_slice(&bytes).with_context(|| format!("разбор {}", path.display()))
}

/// Берёт JSON версии из кэша (работает без сети) или скачивает.
pub async fn version_json(client: &Client, root: &Path, id: &str) -> Result<VersionJson> {
    let path = root
        .join("versions")
        .join(util::safe_relative(id)?)
        .join(format!("{id}.json"));
    if let Ok(json) = read_json(&path).await {
        return Ok(json);
    }
    let entry = fetch_versions(client)
        .await?
        .into_iter()
        .find(|v| v.id == id)
        .ok_or_else(|| anyhow!("версия {id} не найдена в манифесте"))?;
    let item = Download {
        url: entry.url,
        path: path.clone(),
        sha1: Some(entry.sha1),
    };
    util::download(client.clone(), item).await?;
    read_json(&path).await
}

pub fn rules_allow(rules: &[Rule]) -> bool {
    if rules.is_empty() {
        return true;
    }
    let mut allowed = false;
    for rule in rules {
        let os_ok = rule.os.as_ref().is_none_or(|os| {
            os.name.as_deref().is_none_or(|n| n == "windows")
                && os.arch.as_deref().is_none_or(|a| a == "x86_64")
        });
        // Демо-режим, своё разрешение, quick play и т. п. выключены.
        if os_ok && rule.features.values().all(|wanted| !wanted) {
            allowed = rule.action == "allow";
        }
    }
    allowed
}

/// `group:artifact:version[:classifier][@ext]` -> путь в Maven-репозитории.
pub fn maven_path(name: &str) -> Result<String> {
    let (coords, ext) = name.split_once('@').unwrap_or((name, "jar"));
    let parts: Vec<&str> = coords.split(':').collect();
    if parts.len() < 3 {
        return Err(anyhow!("неверное имя библиотеки: {name}"));
    }
    let (group, artifact, version) = (parts[0].replace('.', "/"), parts[1], parts[2]);
    let classifier = parts.get(3).map(|c| format!("-{c}")).unwrap_or_default();
    Ok(format!(
        "{group}/{artifact}/{version}/{artifact}-{version}{classifier}.{ext}"
    ))
}

/// Ключ без номера версии, чтобы библиотеки загрузчика заменяли ванильные.
fn library_key(name: &str) -> String {
    let parts: Vec<&str> = name.split(':').collect();
    match parts.as_slice() {
        [g, a, _, rest @ ..] => format!("{g}:{a}:{}", rest.join(":")),
        _ => name.to_string(),
    }
}

#[derive(Default)]
pub struct Libraries {
    pub downloads: Vec<Download>,
    pub classpath: Vec<PathBuf>,
    pub natives: Vec<PathBuf>,
}

pub fn resolve_libraries(libs: &[Library], root: &Path) -> Result<Libraries> {
    let dir = root.join("libraries");
    let mut out = Libraries::default();
    let mut seen = HashSet::new();
    for lib in libs.iter().filter(|l| rules_allow(&l.rules)) {
        let classifier = lib.natives.get("windows").map(|c| c.replace("${arch}", "64"));
        match &lib.downloads {
            Some(downloads) => {
                if let Some(a) = &downloads.artifact {
                    let relative = match &a.path {
                        Some(p) => p.clone(),
                        None => maven_path(&lib.name)?,
                    };
                    let path = dir.join(util::safe_relative(&relative)?);
                    if seen.insert(library_key(&lib.name)) {
                        if !a.url.is_empty() {
                            out.downloads.push(Download {
                                url: a.url.clone(),
                                path: path.clone(),
                                sha1: a.sha1.clone(),
                            });
                        }
                        // Формат 1.19+: natives объявлены отдельной библиотекой.
                        let n = &lib.name;
                        if n.ends_with(":natives-windows") {
                            out.natives.push(path.clone());
                        }
                        out.classpath.push(path);
                    }
                }
                // Старый формат: natives лежат в classifiers.
                if let Some(a) = classifier.as_ref().and_then(|c| downloads.classifiers.get(c)) {
                    let relative = match &a.path {
                        Some(p) => p.clone(),
                        None => maven_path(&format!(
                            "{}:{}",
                            lib.name,
                            classifier.clone().unwrap_or_default()
                        ))?,
                    };
                    let path = dir.join(util::safe_relative(&relative)?);
                    out.downloads.push(Download {
                        url: a.url.clone(),
                        path: path.clone(),
                        sha1: a.sha1.clone(),
                    });
                    out.natives.push(path);
                }
            }
            None => {
                if !seen.insert(library_key(&lib.name)) {
                    continue;
                }
                let relative = maven_path(&lib.name)?;
                let base = lib.url.as_deref().unwrap_or(LIBRARIES_URL);
                let path = dir.join(util::safe_relative(&relative)?);
                out.downloads.push(Download {
                    url: format!("{}/{relative}", base.trim_end_matches('/')),
                    path: path.clone(),
                    sha1: lib.sha1.clone(),
                });
                out.classpath.push(path);
            }
        }
    }
    Ok(out)
}

pub fn extract_natives(jars: &[PathBuf], dest: &Path) -> Result<()> {
    std::fs::create_dir_all(dest)?;
    for jar in jars {
        let mut zip = zip::ZipArchive::new(std::fs::File::open(jar)?)
            .with_context(|| format!("открытие {}", jar.display()))?;
        for i in 0..zip.len() {
            let mut entry = zip.by_index(i)?;
            let name = entry.name().to_string();
            let lower = name.to_ascii_lowercase();
            if !lower.ends_with(".dll") || lower.contains("/x86/") || lower.contains("/arm64/") {
                continue;
            }
            let Some(file_name) = Path::new(&name).file_name() else {
                continue;
            };
            let target = dest.join(file_name);
            // DLL может быть занята уже запущенной игрой: совпадающий размер пропускаем.
            if std::fs::metadata(&target).is_ok_and(|m| m.len() == entry.size()) {
                continue;
            }
            std::io::copy(&mut entry, &mut std::fs::File::create(&target)?)?;
        }
    }
    Ok(())
}

pub struct Assets {
    pub index_id: String,
    /// Каталог для `${game_assets}` старых версий.
    pub game_assets: PathBuf,
}

pub async fn install_assets(
    client: &Client,
    root: &Path,
    game_dir: &Path,
    index_ref: &AssetIndexRef,
    rep: &Reporter,
) -> Result<Assets> {
    let assets = root.join("assets");
    let index_path = assets
        .join("indexes")
        .join(util::safe_relative(&format!("{}.json", index_ref.id))?);
    let item = Download {
        url: index_ref.url.clone(),
        path: index_path.clone(),
        sha1: Some(index_ref.sha1.clone()),
    };
    util::download(client.clone(), item).await?;
    let index: AssetIndex = read_json(&index_path).await?;

    let objects = assets.join("objects");
    let mut items = Vec::with_capacity(index.objects.len());
    for object in index.objects.values() {
        let prefix = object
            .hash
            .get(..2)
            .ok_or_else(|| anyhow!("повреждённый индекс ассетов"))?;
        items.push(Download {
            url: format!("{RESOURCES_URL}/{prefix}/{}", object.hash),
            path: objects.join(prefix).join(&object.hash),
            sha1: Some(object.hash.clone()),
        });
    }
    util::download_all(client, items, "Ассеты", rep).await?;

    let mut game_assets = assets.clone();
    if index.is_virtual || index.map_to_resources {
        game_assets = if index.map_to_resources {
            game_dir.join("resources")
        } else {
            assets.join("virtual").join(&index_ref.id)
        };
        rep.progress("Подготовка старых ассетов", 0, index.objects.len());
        for (done, (name, object)) in index.objects.iter().enumerate() {
            let target = game_assets.join(util::safe_relative(name)?);
            if let Some(parent) = target.parent() {
                tokio::fs::create_dir_all(parent).await?;
            }
            let prefix = object.hash.get(..2).unwrap_or_default();
            tokio::fs::copy(objects.join(prefix).join(&object.hash), target).await?;
            rep.progress("Подготовка старых ассетов", done + 1, index.objects.len());
        }
    }
    Ok(Assets {
        index_id: index_ref.id.clone(),
        game_assets,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn maven_paths() {
        assert_eq!(
            maven_path("net.fabricmc:fabric-loader:0.16.0").unwrap(),
            "net/fabricmc/fabric-loader/0.16.0/fabric-loader-0.16.0.jar"
        );
    }

    #[test]
    fn osx_only_rule_is_rejected() {
        let rules: Vec<Rule> =
            serde_json::from_str(r#"[{"action":"allow","os":{"name":"osx"}}]"#).unwrap();
        assert!(!rules_allow(&rules));
    }
}
