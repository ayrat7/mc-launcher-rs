use std::{
    collections::{BTreeMap, HashMap, HashSet, VecDeque},
    path::{Path, PathBuf},
};

use anyhow::{Result, anyhow, bail};
use reqwest::Client;
use serde::Deserialize;

use crate::{
    events::Reporter,
    util::{self, Download},
};

const API: &str = "https://api.modrinth.com/v2";
/// project_id -> имя установленного файла.
const INDEX: &str = ".modrinth.json";

#[derive(Debug, Clone, Deserialize)]
pub struct Hit {
    pub project_id: String,
    pub title: String,
    pub description: String,
    pub author: String,
    pub downloads: u64,
}

#[derive(Deserialize)]
struct SearchResponse {
    hits: Vec<Hit>,
}

#[derive(Deserialize)]
struct Dependency {
    version_id: Option<String>,
    project_id: Option<String>,
    dependency_type: String,
}

#[derive(Deserialize)]
struct Hashes {
    sha1: Option<String>,
}

#[derive(Deserialize)]
struct ModFile {
    url: String,
    filename: String,
    primary: bool,
    hashes: Hashes,
}

#[derive(Deserialize)]
struct Version {
    project_id: String,
    version_type: String,
    game_versions: Vec<String>,
    loaders: Vec<String>,
    files: Vec<ModFile>,
    #[serde(default)]
    dependencies: Vec<Dependency>,
}

impl Version {
    fn fits(&self, game: &str) -> bool {
        self.game_versions.iter().any(|v| v == game) && self.loaders.iter().any(|l| l == "fabric")
    }
}

pub async fn search(client: &Client, query: &str, game: &str) -> Result<Vec<Hit>> {
    let facets = serde_json::to_string(&[
        ["project_type:mod".to_string()],
        [format!("versions:{game}")],
        ["categories:fabric".to_string()],
    ])?;
    let response: SearchResponse = client
        .get(format!("{API}/search"))
        .query(&[("query", query), ("facets", facets.as_str()), ("limit", "30")])
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    Ok(response.hits)
}

async fn best_version(client: &Client, project: &str, game: &str) -> Result<Version> {
    let url = util::url_with(API, &["project", project, "version"])?;
    let games = serde_json::to_string(&[game])?;
    let mut versions: Vec<Version> = client
        .get(url)
        .query(&[("loaders", r#"["fabric"]"#), ("game_versions", games.as_str())])
        .send()
        .await?
        .error_for_status()?
        .json()
        .await?;
    if versions.is_empty() {
        bail!("у зависимости или мода {project} нет версии для Fabric {game}");
    }
    let index = versions
        .iter()
        .position(|v| v.version_type == "release")
        .unwrap_or(0);
    Ok(versions.swap_remove(index))
}

fn read_index(mods: &Path) -> BTreeMap<String, String> {
    std::fs::read(mods.join(INDEX))
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}

/// Ставит мод и все обязательные зависимости.
pub async fn install(
    client: &Client,
    mods: &Path,
    project: &str,
    game: &str,
    rep: &Reporter,
) -> Result<usize> {
    tokio::fs::create_dir_all(mods).await?;
    let mut queue = VecDeque::from([(Some(project.to_string()), None::<String>)]);
    let mut visited = HashSet::new();
    let mut files: HashMap<String, (String, Download)> = HashMap::new();
    while let Some((project_id, version_id)) = queue.pop_front() {
        rep.progress("Разрешение зависимостей", files.len(), files.len() + queue.len() + 1);
        if project_id.as_ref().is_some_and(|p| visited.contains(p)) {
            continue;
        }
        let pinned = match &version_id {
            Some(id) => {
                let url = util::url_with(API, &["version", id])?;
                Some(util::get_json::<Version>(client, &url).await?)
            }
            None => None,
        };
        let version = match (pinned, &project_id) {
            (Some(v), _) if v.fits(game) => v,
            (Some(v), _) => best_version(client, &v.project_id, game).await?,
            (None, Some(p)) => best_version(client, p, game).await?,
            (None, None) => continue,
        };
        if !visited.insert(version.project_id.clone()) {
            continue;
        }
        let file = version
            .files
            .iter()
            .find(|f| f.primary)
            .or_else(|| version.files.first())
            .ok_or_else(|| anyhow!("у версии мода нет файлов"))?;
        let name = util::safe_relative(&file.filename)?;
        if !file.filename.ends_with(".jar") || name.components().count() != 1 {
            bail!("неожиданное имя файла мода: {}", file.filename);
        }
        let item = Download {
            url: file.url.clone(),
            path: mods.join(name),
            sha1: file.hashes.sha1.clone(),
        };
        files.insert(version.project_id.clone(), (file.filename.clone(), item));
        for dep in version.dependencies {
            if dep.dependency_type == "required" {
                queue.push_back((dep.project_id, dep.version_id));
            }
        }
    }

    let items = files.values().map(|(_, d)| d.clone()).collect();
    util::download_all(client, items, "Моды", rep).await?;

    let mut index = read_index(mods);
    let count = files.len();
    for (id, (name, _)) in files {
        if let Some(old) = index.insert(id, name.clone()) {
            if old != name {
                if let Ok(old) = util::safe_relative(&old) {
                    let _ = tokio::fs::remove_file(mods.join(old)).await;
                }
            }
        }
    }
    tokio::fs::write(mods.join(INDEX), serde_json::to_vec_pretty(&index)?).await?;
    Ok(count)
}

pub fn installed(mods: &Path) -> Vec<PathBuf> {
    let Ok(entries) = std::fs::read_dir(mods) else {
        return Vec::new();
    };
    let mut out: Vec<PathBuf> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "jar"))
        .collect();
    out.sort();
    out
}

pub fn remove(mods: &Path, file: &Path) -> Result<()> {
    std::fs::remove_file(file)?;
    let mut index = read_index(mods);
    index.retain(|_, name| file.file_name().is_none_or(|f| f != name.as_str()));
    std::fs::write(mods.join(INDEX), serde_json::to_vec_pretty(&index)?)?;
    Ok(())
}
