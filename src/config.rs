use std::path::PathBuf;

use anyhow::{Context, Result};
use directories::ProjectDirs;
use serde::{Deserialize, Serialize};

pub fn app_dir() -> PathBuf {
    ProjectDirs::from("", "", "mc-launcher-rs")
        .map(|d| d.data_dir().to_path_buf())
        .unwrap_or_else(|| PathBuf::from("mc-launcher-data"))
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub game_dir: PathBuf,
    pub ram_mb: u32,
    pub java_path: String,
    pub dark: bool,
    pub username: String,
    pub selected_instance: String,
    pub performance: bool,
    pub dynamic_color: bool,
    /// Своя картинка для палитры; пусто — обои рабочего стола.
    pub wallpaper: String,
    pub install_skipped: bool,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            game_dir: app_dir().join("game"),
            ram_mb: 4096,
            java_path: String::new(),
            dark: true,
            username: "Player".into(),
            selected_instance: String::new(),
            performance: false,
            dynamic_color: true,
            wallpaper: String::new(),
            install_skipped: false,
        }
    }
}

impl Config {
    fn file() -> PathBuf {
        app_dir().join("config.json")
    }

    pub fn load() -> Self {
        std::fs::read(Self::file())
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }

    pub fn save(&self) -> Result<()> {
        let path = Self::file();
        std::fs::create_dir_all(app_dir()).context("создание папки настроек")?;
        std::fs::write(&path, serde_json::to_vec_pretty(self)?)
            .with_context(|| format!("запись {}", path.display()))
    }
}
