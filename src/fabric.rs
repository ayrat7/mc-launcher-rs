use std::path::Path;

use anyhow::Result;
use reqwest::Client;
use serde::Deserialize;

use crate::{
    mojang::{self, Arguments, VersionJson},
    util::{self, Download},
};

const META: &str = "https://meta.fabricmc.net/v2/versions/loader";

#[derive(Deserialize)]
struct Loader {
    version: String,
}

#[derive(Deserialize)]
struct LoaderEntry {
    loader: Loader,
}

pub async fn loader_versions(client: &Client, game: &str) -> Result<Vec<String>> {
    let url = util::url_with(META, &[game])?;
    let list: Vec<LoaderEntry> = util::get_json(client, &url).await?;
    Ok(list.into_iter().map(|e| e.loader.version).collect())
}

pub async fn profile(client: &Client, root: &Path, game: &str, loader: &str) -> Result<VersionJson> {
    let id = format!("fabric-loader-{loader}-{game}");
    let path = root
        .join("versions")
        .join(util::safe_relative(&id)?)
        .join(format!("{id}.json"));
    if let Ok(json) = mojang::read_json(&path).await {
        return Ok(json);
    }
    let item = Download {
        url: util::url_with(META, &[game, loader, "profile", "json"])?,
        path: path.clone(),
        sha1: None,
    };
    util::download(client.clone(), item).await?;
    mojang::read_json(&path).await
}

/// Накладывает профиль Fabric поверх ванильной версии.
pub fn merge(mut base: VersionJson, child: VersionJson) -> VersionJson {
    let mut libraries = child.libraries;
    libraries.append(&mut base.libraries);
    base.libraries = libraries;
    base.main_class = child.main_class;
    base.id = child.id;
    if let Some(extra) = child.arguments {
        let args = base.arguments.get_or_insert_with(Arguments::default);
        args.game.extend(extra.game);
        args.jvm.extend(extra.jvm);
    }
    base
}
