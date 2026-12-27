use std::{
    collections::HashSet,
    io::Read,
    path::{Component, Path, PathBuf},
    time::Duration,
};

use anyhow::{Context, Result, anyhow, bail};
use reqwest::{Client, Url};
use serde::de::DeserializeOwned;
use sha1::{Digest, Sha1};
use tokio::{io::AsyncWriteExt, task::JoinSet};

use crate::events::Reporter;

const PARALLEL: usize = 16;

#[derive(Debug, Clone)]
pub struct Download {
    pub url: String,
    pub path: PathBuf,
    pub sha1: Option<String>,
}

pub fn http_client() -> Result<Client> {
    Ok(Client::builder()
        .user_agent(concat!("mc-launcher-rs/", env!("CARGO_PKG_VERSION")))
        .connect_timeout(Duration::from_secs(20))
        .read_timeout(Duration::from_secs(60))
        .build()?)
}

pub async fn get_json<T: DeserializeOwned>(client: &Client, url: &str) -> Result<T> {
    client
        .get(url)
        .send()
        .await
        .and_then(|r| r.error_for_status())
        .with_context(|| format!("запрос {url}"))?
        .json()
        .await
        .with_context(|| format!("разбор ответа {url}"))
}

/// Строит URL, корректно кодируя каждый сегмент пути.
pub fn url_with(base: &str, segments: &[&str]) -> Result<String> {
    let mut url = Url::parse(base)?;
    url.path_segments_mut()
        .map_err(|_| anyhow!("некорректный базовый URL {base}"))?
        .extend(segments);
    Ok(url.to_string())
}

pub fn sha1_file(path: &Path) -> std::io::Result<String> {
    let mut file = std::fs::File::open(path)?;
    let mut hasher = Sha1::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
    }
    Ok(format!("{:x}", hasher.finalize()))
}

/// Есть ли на диске уже корректный файл.
async fn is_valid(path: PathBuf, sha1: Option<String>) -> bool {
    tokio::task::spawn_blocking(move || match sha1 {
        Some(expected) => sha1_file(&path).is_ok_and(|h| h.eq_ignore_ascii_case(&expected)),
        None => std::fs::metadata(&path).is_ok_and(|m| m.len() > 0),
    })
    .await
    .unwrap_or(false)
}

fn part_path(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".part");
    PathBuf::from(name)
}

async fn fetch_once(client: &Client, item: &Download, part: &Path) -> Result<()> {
    let mut response = client.get(&item.url).send().await?.error_for_status()?;
    let mut file = tokio::fs::File::create(part).await?;
    let mut hasher = Sha1::new();
    while let Some(chunk) = response.chunk().await? {
        hasher.update(&chunk);
        file.write_all(&chunk).await?;
    }
    file.flush().await?;
    drop(file);
    if let Some(expected) = &item.sha1 {
        let actual = format!("{:x}", hasher.finalize());
        if !actual.eq_ignore_ascii_case(expected) {
            bail!("SHA-1 не совпадает: ожидался {expected}, получен {actual}");
        }
    }
    tokio::fs::rename(part, &item.path).await?;
    Ok(())
}

pub async fn download(client: Client, item: Download) -> Result<()> {
    if is_valid(item.path.clone(), item.sha1.clone()).await {
        return Ok(());
    }
    if let Some(parent) = item.path.parent() {
        tokio::fs::create_dir_all(parent).await?;
    }
    let part = part_path(&item.path);
    let mut attempt = 0;
    loop {
        attempt += 1;
        match fetch_once(&client, &item, &part).await {
            Ok(()) => return Ok(()),
            Err(e) if attempt >= 3 => {
                let _ = tokio::fs::remove_file(&part).await;
                return Err(e.context(format!("не удалось скачать {}", item.url)));
            }
            Err(e) => {
                tracing::warn!("повтор {}: {e:#}", item.url);
                tokio::time::sleep(Duration::from_secs(attempt)).await;
            }
        }
    }
}

pub async fn download_all(
    client: &Client,
    mut items: Vec<Download>,
    stage: &str,
    rep: &Reporter,
) -> Result<()> {
    // Один и тот же путь нельзя качать параллельно.
    let mut seen = HashSet::new();
    items.retain(|i| seen.insert(i.path.clone()));
    let total = items.len();
    let mut done = 0;
    rep.progress(stage, done, total);
    let mut queue = items.into_iter();
    let mut set = JoinSet::new();
    loop {
        while set.len() < PARALLEL {
            let Some(item) = queue.next() else { break };
            set.spawn(download(client.clone(), item));
        }
        let Some(result) = set.join_next().await else {
            break;
        };
        result??;
        done += 1;
        rep.progress(stage, done, total);
    }
    Ok(())
}

/// Относительный путь без `..`, корня и диска.
pub fn safe_relative(path: &str) -> Result<PathBuf> {
    let p = Path::new(path);
    if path.is_empty() || !p.components().all(|c| matches!(c, Component::Normal(_))) {
        bail!("небезопасный путь: {path}");
    }
    Ok(p.to_path_buf())
}

pub fn extract_zip(archive: &Path, dest: &Path) -> Result<()> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(archive)?)?;
    for i in 0..zip.len() {
        let mut entry = zip.by_index(i)?;
        let Some(relative) = entry.enclosed_name() else {
            continue;
        };
        let target = dest.join(relative);
        if entry.is_dir() {
            std::fs::create_dir_all(&target)?;
            continue;
        }
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::io::copy(&mut entry, &mut std::fs::File::create(&target)?)?;
    }
    Ok(())
}
