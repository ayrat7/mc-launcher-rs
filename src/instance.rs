use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Instance {
    pub name: String,
    pub game_version: String,
    pub fabric_loader: Option<String>,
}

impl Instance {
    pub fn dir(&self, root: &Path) -> PathBuf {
        root.join("instances").join(&self.name)
    }

    pub fn description(&self) -> String {
        match &self.fabric_loader {
            Some(v) => format!("Minecraft {} • Fabric {v}", self.game_version),
            None => format!("Minecraft {} • Vanilla", self.game_version),
        }
    }
}

pub fn validate_name(name: &str) -> Result<()> {
    const RESERVED: [&str; 22] = [
        "CON", "PRN", "AUX", "NUL", "COM1", "COM2", "COM3", "COM4", "COM5", "COM6", "COM7",
        "COM8", "COM9", "LPT1", "LPT2", "LPT3", "LPT4", "LPT5", "LPT6", "LPT7", "LPT8", "LPT9",
    ];
    let stem = name.split('.').next().unwrap_or_default().to_ascii_uppercase();
    // `;` ломает classpath, `!` ломает пути внутри jar.
    let bad_char = |c: char| c.is_control() || "<>:\"/\\|?*;!".contains(c);
    if name.trim().is_empty()
        || name.chars().count() > 48
        || name != name.trim()
        || name.starts_with('.')
        || name.ends_with('.')
        || name.chars().any(bad_char)
        || RESERVED.contains(&stem.as_str())
    {
        bail!("Недопустимое имя сборки: «{name}»");
    }
    Ok(())
}

pub fn list(root: &Path) -> Vec<Instance> {
    let Ok(entries) = std::fs::read_dir(root.join("instances")) else {
        return Vec::new();
    };
    let mut out: Vec<Instance> = entries
        .flatten()
        .filter_map(|e| {
            let bytes = std::fs::read(e.path().join("instance.json")).ok()?;
            let mut inst: Instance = serde_json::from_slice(&bytes).ok()?;
            // Имя папки главнее содержимого файла.
            inst.name = e.file_name().to_string_lossy().into_owned();
            Some(inst)
        })
        .collect();
    out.sort_by_key(|i| i.name.to_lowercase());
    out
}

pub fn create(root: &Path, instance: &Instance) -> Result<()> {
    validate_name(&instance.name)?;
    let dir = instance.dir(root);
    if dir.exists() {
        bail!("Сборка «{}» уже существует", instance.name);
    }
    for sub in ["mods", "saves", "config"] {
        std::fs::create_dir_all(dir.join(sub))
            .with_context(|| format!("создание {}", dir.display()))?;
    }
    std::fs::write(
        dir.join("instance.json"),
        serde_json::to_vec_pretty(instance)?,
    )?;
    Ok(())
}

pub fn delete(root: &Path, instance: &Instance) -> Result<()> {
    validate_name(&instance.name)?;
    let dir = instance.dir(root);
    std::fs::remove_dir_all(&dir).with_context(|| format!("удаление {}", dir.display()))
}
