//! Локальные jar-файлы модов: метаданные, совместимость, импорт, включение.

use std::{
    cmp::Ordering,
    io::Read,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result, bail};
use serde_json::Value;

const OFF: &str = ".disabled";

#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Loader {
    Fabric,
    Forge,
    #[default]
    Unknown,
}

#[derive(Debug, Clone, Default)]
pub struct ModInfo {
    pub loader: Loader,
    pub id: Option<String>,
    pub name: String,
    pub version: String,
    /// Допустимые версии игры (любая из). Пусто — не указано.
    pub minecraft: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Compat {
    Yes,
    No,
    Unknown,
}

#[derive(Debug, Clone)]
pub struct Entry {
    pub path: PathBuf,
    /// Имя без `.disabled`.
    pub file: String,
    pub enabled: bool,
    pub size: u64,
    pub info: ModInfo,
}

pub fn read(path: &Path) -> Result<ModInfo> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path)?)
        .with_context(|| format!("{} — не jar-файл", path.display()))?;
    let mut text = String::new();
    let fabric = match zip.by_name("fabric.mod.json") {
        Ok(entry) => entry.take(1 << 20).read_to_string(&mut text).is_ok(),
        Err(_) => false,
    };
    if fabric {
        let json: Value = serde_json::from_str(&text).unwrap_or_default();
        let get = |key: &str| json.get(key).and_then(Value::as_str).map(String::from);
        let minecraft = match json.get("depends").and_then(|d| d.get("minecraft")) {
            Some(Value::String(s)) => vec![s.clone()],
            Some(Value::Array(a)) => a
                .iter()
                .filter_map(|v| v.as_str().map(String::from))
                .collect(),
            _ => Vec::new(),
        };
        return Ok(ModInfo {
            loader: Loader::Fabric,
            id: get("id"),
            name: get("name").unwrap_or_default(),
            version: get("version").unwrap_or_default(),
            minecraft,
        });
    }
    let forge = zip
        .file_names()
        .any(|n| n == "META-INF/mods.toml" || n == "META-INF/neoforge.mods.toml");
    Ok(ModInfo {
        loader: if forge { Loader::Forge } else { Loader::Unknown },
        ..Default::default()
    })
}

/// Числа версии и признак пре-релиза.
fn parse(version: &str) -> Option<(Vec<u32>, bool)> {
    let version = version.split('+').next()?;
    let (core, pre) = match version.split_once('-') {
        Some((core, _)) => (core, true),
        None => (version, false),
    };
    let numbers = core
        .split('.')
        .map(|n| n.parse().ok())
        .collect::<Option<Vec<u32>>>()?;
    Some((numbers, pre))
}

fn compare(a: &[u32], b: &[u32]) -> Ordering {
    (0..a.len().max(b.len()))
        .map(|i| a.get(i).unwrap_or(&0).cmp(b.get(i).unwrap_or(&0)))
        .find(|o| o.is_ne())
        .unwrap_or(Ordering::Equal)
}

/// Одно условие вида `>=1.21`, `~1.20.1`, `1.21.x`. None — не удалось разобрать.
fn term(term: &str, game: &str) -> Option<bool> {
    if term == "*" || term == game {
        return Some(true);
    }
    let op = [">=", "<=", ">", "<", "=", "~", "^"]
        .into_iter()
        .find(|op| term.starts_with(op))
        .unwrap_or("");
    let bound = &term[op.len()..];
    let (game, pre) = parse(game)?;
    if pre {
        return None;
    }
    if bound.split('.').any(|part| matches!(part, "x" | "X" | "*")) {
        let fixed = bound
            .split('.')
            .take_while(|part| !matches!(*part, "x" | "X" | "*"));
        for (i, part) in fixed.enumerate() {
            if game.get(i).copied().unwrap_or(0) != part.parse::<u32>().ok()? {
                return Some(false);
            }
        }
        return Some(true);
    }
    let (bound, bound_pre) = parse(bound)?;
    // Релиз новее своего пре-релиза.
    let order = compare(&game, &bound).then(if bound_pre {
        Ordering::Greater
    } else {
        Ordering::Equal
    });
    let same = |n: usize| (0..n).all(|i| game.get(i).unwrap_or(&0) == bound.get(i).unwrap_or(&0));
    Some(match op {
        ">=" => order.is_ge(),
        "<=" => order.is_le(),
        ">" => order.is_gt(),
        "<" => order.is_lt(),
        "~" => order.is_ge() && same(2),
        "^" => order.is_ge() && same(1),
        _ => order.is_eq(),
    })
}

pub fn compat(info: &ModInfo, game: &str) -> Compat {
    match info.loader {
        Loader::Forge => return Compat::No,
        Loader::Unknown => return Compat::Unknown,
        Loader::Fabric => {}
    }
    if info.minecraft.is_empty() {
        return Compat::Unknown;
    }
    let mut unknown = false;
    for alternative in &info.minecraft {
        let results: Vec<_> = alternative
            .split_whitespace()
            .map(|t| term(t, game))
            .collect();
        if results.contains(&Some(false)) {
            continue;
        }
        if !results.is_empty() && results.iter().all(|r| *r == Some(true)) {
            return Compat::Yes;
        }
        unknown = true;
    }
    if unknown { Compat::Unknown } else { Compat::No }
}

/// (имя без `.disabled`, включён ли). None — это не мод.
fn split_name(name: &str) -> Option<(&str, bool)> {
    let (base, enabled) = match name.strip_suffix(OFF) {
        Some(base) => (base, false),
        None => (name, true),
    };
    base.ends_with(".jar").then_some((base, enabled))
}

pub fn scan(mods: &Path) -> Vec<Entry> {
    let Ok(entries) = std::fs::read_dir(mods) else {
        return Vec::new();
    };
    let mut out: Vec<Entry> = entries
        .flatten()
        .filter_map(|e| {
            let name = e.file_name().into_string().ok()?;
            let (file, enabled) = split_name(&name)?;
            let path = e.path();
            Some(Entry {
                file: file.to_string(),
                enabled,
                size: e.metadata().map_or(0, |m| m.len()),
                info: read(&path).unwrap_or_default(),
                path,
            })
        })
        .collect();
    out.sort_by_key(|e| e.file.to_lowercase());
    out
}

pub fn set_enabled(mods: &Path, file: &str, enabled: bool) -> Result<()> {
    let on = mods.join(file);
    let off = mods.join(format!("{file}{OFF}"));
    let (from, to) = if enabled { (off, on) } else { (on, off) };
    if from.exists() {
        std::fs::rename(&from, &to).with_context(|| format!("переименование {file}"))?;
    }
    Ok(())
}

/// Отключает другие копии того же мода, чтобы Fabric не получил дубликат.
/// Возвращает имена отключённых файлов.
pub fn disable_duplicates(mods: &Path, keep: &str) -> Result<Vec<String>> {
    let Some(id) = read(&mods.join(keep)).ok().and_then(|i| i.id) else {
        return Ok(Vec::new());
    };
    let mut disabled = Vec::new();
    for other in scan(mods) {
        if other.enabled && other.file != keep && other.info.id.as_deref() == Some(id.as_str()) {
            set_enabled(mods, &other.file, false)?;
            disabled.push(other.file);
        }
    }
    Ok(disabled)
}

/// Копирует мод в папку сборки. Возвращает отключённые старые копии.
pub fn import(source: &Path, mods: &Path) -> Result<Vec<String>> {
    if read(source)?.loader == Loader::Forge {
        bail!("это мод для Forge/NeoForge, а лаунчер поддерживает только Fabric");
    }
    let name = source
        .file_name()
        .and_then(|n| n.to_str())
        .context("некорректное имя файла")?;
    let lower = name.to_ascii_lowercase();
    let stem_len = if lower.ends_with(".jar") {
        name.len() - 4
    } else if lower.ends_with(".jar.disabled") {
        name.len() - ".jar.disabled".len()
    } else {
        bail!("нужен файл .jar");
    };
    let file = format!("{}.jar", &name[..stem_len]);
    std::fs::create_dir_all(mods)?;
    let target = mods.join(&file);
    let same = match (source.canonicalize(), target.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    };
    if !same {
        let part = mods.join(format!("{file}.part"));
        std::fs::copy(source, &part).with_context(|| format!("копирование {name}"))?;
        std::fs::rename(&part, &target)?;
        let off = mods.join(format!("{file}{OFF}"));
        if off.exists() && off != source {
            std::fs::remove_file(off)?;
        }
    }
    disable_duplicates(mods, &file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn version_predicates() {
        let check = |wanted: &[&str], game: &str| {
            let info = ModInfo {
                loader: Loader::Fabric,
                minecraft: wanted.iter().map(|s| s.to_string()).collect(),
                ..Default::default()
            };
            compat(&info, game)
        };
        assert_eq!(check(&[">=1.21 <1.21.2"], "1.21.1"), Compat::Yes);
        assert_eq!(check(&["~1.20.1"], "1.20.4"), Compat::Yes);
        assert_eq!(check(&["~1.20.1"], "1.21"), Compat::No);
        assert_eq!(check(&["1.21.x"], "1.21"), Compat::Yes);
        assert_eq!(check(&["1.20.1", "1.21"], "1.21"), Compat::Yes);
        assert_eq!(check(&["<1.21-"], "1.21"), Compat::No);
        assert_eq!(check(&[">=1.21-"], "1.21"), Compat::Yes);
        assert_eq!(check(&[">=1.21"], "24w14a"), Compat::Unknown);
    }
}
