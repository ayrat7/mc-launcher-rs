use std::{
    path::{Path, PathBuf},
    process::Command,
};

use anyhow::{Result, anyhow};
use reqwest::Client;

use crate::{
    events::Reporter,
    util::{self, Download},
};

const EXE: &str = if cfg!(windows) { "java.exe" } else { "java" };

pub fn hide_console(command: &mut Command) {
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    }
    #[cfg(not(windows))]
    let _ = command;
}

fn parse_major(version: &str) -> Option<u32> {
    let mut parts = version.split(['.', '_', '-', '+']);
    let first: u32 = parts.next()?.parse().ok()?;
    if first == 1 {
        parts.next()?.parse().ok()
    } else {
        Some(first)
    }
}

fn quoted_version(text: &str, marker: &str) -> Option<u32> {
    let rest = &text[text.find(marker)? + marker.len()..];
    parse_major(rest.split('"').next()?)
}

/// Версия из файла `release`, иначе из `java -version`.
pub fn major_version(java: &Path) -> Option<u32> {
    if let Some(home) = java.parent().and_then(Path::parent) {
        if let Ok(text) = std::fs::read_to_string(home.join("release")) {
            if let Some(v) = quoted_version(&text, "JAVA_VERSION=\"") {
                return Some(v);
            }
        }
    }
    let mut command = Command::new(java);
    command.arg("-version");
    hide_console(&mut command);
    let output = command.output().ok()?;
    quoted_version(&String::from_utf8_lossy(&output.stderr), "version \"")
}

fn scan(dir: &Path, depth: u32, out: &mut Vec<PathBuf>) {
    let candidate = dir.join("bin").join(EXE);
    if candidate.is_file() {
        out.push(candidate);
        return;
    }
    if depth == 0 {
        return;
    }
    if let Ok(entries) = std::fs::read_dir(dir) {
        for entry in entries.flatten().filter(|e| e.path().is_dir()) {
            scan(&entry.path(), depth - 1, out);
        }
    }
}

pub fn find_all(root: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    scan(&root.join("runtime"), 2, &mut out);
    if let Some(home) = std::env::var_os("JAVA_HOME") {
        scan(Path::new(&home), 0, &mut out);
    }
    if let Some(path) = std::env::var_os("PATH") {
        out.extend(
            std::env::split_paths(&path)
                .map(|p| p.join(EXE))
                .filter(|p| p.is_file()),
        );
    }
    for var in ["ProgramFiles", "ProgramW6432"] {
        if let Some(pf) = std::env::var_os(var) {
            for vendor in ["Eclipse Adoptium", "Java", "Oracle", "Microsoft", "Zulu"] {
                scan(&Path::new(&pf).join(vendor), 2, &mut out);
            }
        }
    }
    out.sort();
    out.dedup();
    out
}

fn pick(root: &Path, major: u32) -> Option<PathBuf> {
    let found: Vec<(u32, PathBuf)> = find_all(root)
        .into_iter()
        .filter_map(|p| major_version(&p).map(|v| (v, p)))
        .collect();
    found
        .iter()
        .find(|(v, _)| *v == major)
        // Для современных версий игры подходит и более новая Java.
        .or_else(|| found.iter().find(|(v, _)| major >= 21 && *v > major))
        .map(|(_, p)| p.clone())
}

/// Ручной путь из настроек; `javaw.exe` заменяется на `java.exe` ради вывода логов.
fn manual(path: &str) -> Result<PathBuf> {
    let mut p = PathBuf::from(path.trim().trim_matches('"'));
    if p.file_name()
        .is_some_and(|n| n.eq_ignore_ascii_case("javaw.exe"))
    {
        p.set_file_name("java.exe");
    }
    if !p.is_file() {
        return Err(anyhow!("Java не найдена по пути {}", p.display()));
    }
    Ok(p)
}

pub async fn ensure(
    client: &Client,
    root: &Path,
    manual_path: &str,
    major: u32,
    rep: &Reporter,
) -> Result<PathBuf> {
    // Adoptium не выпускает Java 16 в GA-сборках JRE.
    let major = if major == 16 { 17 } else { major };
    if !manual_path.trim().is_empty() {
        let java = manual(manual_path)?;
        let probe = java.clone();
        let version = tokio::task::spawn_blocking(move || major_version(&probe)).await?;
        if version.is_some_and(|v| v < major) {
            return Err(anyhow!(
                "Для этой версии нужна Java {major}+. Очистите путь к Java в настройках."
            ));
        }
        return Ok(java);
    }
    let search_root = root.to_path_buf();
    if let Some(java) = tokio::task::spawn_blocking(move || pick(&search_root, major)).await? {
        return Ok(java);
    }
    download_jre(client, root, major, rep).await
}

pub async fn download_jre(
    client: &Client,
    root: &Path,
    major: u32,
    rep: &Reporter,
) -> Result<PathBuf> {
    let runtime = root.join("runtime");
    let archive = runtime.join(format!("jre-{major}.zip"));
    let temp = runtime.join(format!("jre-{major}.tmp"));
    let target = runtime.join(format!("jre-{major}"));
    // Остатки прерванной установки могли оказаться неполными.
    let _ = tokio::fs::remove_file(&archive).await;
    let _ = tokio::fs::remove_dir_all(&temp).await;
    let _ = tokio::fs::remove_dir_all(&target).await;
    rep.progress(&format!("Скачивание Java {major} (Adoptium)"), 0, 1);
    let url = format!(
        "https://api.adoptium.net/v3/binary/latest/{major}/ga/windows/x64/jre/hotspot/normal/eclipse"
    );
    let item = Download {
        url,
        path: archive.clone(),
        sha1: None,
    };
    util::download(client.clone(), item).await?;
    rep.progress(&format!("Распаковка Java {major}"), 0, 1);
    let (a, t) = (archive.clone(), temp.clone());
    tokio::task::spawn_blocking(move || util::extract_zip(&a, &t)).await??;
    tokio::fs::rename(&temp, &target).await?;
    let _ = tokio::fs::remove_file(&archive).await;
    let mut found = Vec::new();
    scan(&target, 2, &mut found);
    found
        .into_iter()
        .next()
        .ok_or_else(|| anyhow!("в архиве Java нет {EXE}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_java_versions() {
        assert_eq!(parse_major("1.8.0_402"), Some(8));
        assert_eq!(parse_major("21.0.2"), Some(21));
        assert_eq!(parse_major("25"), Some(25));
    }
}
