use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    process::Stdio,
};

use anyhow::{Context, Result, anyhow};
use reqwest::Client;
use serde_json::Value;
use tokio::{
    io::{AsyncBufReadExt, AsyncRead, BufReader},
    process::Command,
    sync::oneshot,
};

use crate::{
    account,
    config::Config,
    events::{Event, Reporter},
    fabric,
    instance::Instance,
    java,
    mojang::{self, Rule, VersionJson},
    util::{self, Download},
};

struct Prepared {
    java: PathBuf,
    args: Vec<String>,
    game_dir: PathBuf,
}

/// Разворачивает список аргументов Mojang с учётом `rules`.
fn flatten(values: &[Value], out: &mut Vec<String>) {
    for value in values {
        if let Some(s) = value.as_str() {
            out.push(s.to_string());
            continue;
        }
        let rules: Vec<Rule> = value
            .get("rules")
            .and_then(|r| serde_json::from_value(r.clone()).ok())
            .unwrap_or_default();
        if !mojang::rules_allow(&rules) {
            continue;
        }
        match value.get("value") {
            Some(Value::String(s)) => out.push(s.clone()),
            Some(Value::Array(a)) => {
                out.extend(a.iter().filter_map(|v| v.as_str().map(String::from)))
            }
            _ => {}
        }
    }
}

fn substitute(arg: &str, vars: &HashMap<&str, String>) -> String {
    let mut out = arg.to_string();
    for (key, value) in vars {
        out = out.replace(&format!("${{{key}}}"), value);
    }
    out
}

async fn prepare(
    client: &Client,
    config: &Config,
    instance: &Instance,
    rep: &Reporter,
) -> Result<Prepared> {
    // Java не принимает относительные пути после смены рабочей папки.
    let root = std::path::absolute(&config.game_dir)?;
    let game_dir = instance.dir(&root);
    tokio::fs::create_dir_all(game_dir.join("mods")).await?;

    rep.progress("Метаданные версии", 0, 1);
    let mut version: VersionJson =
        mojang::version_json(client, &root, &instance.game_version).await?;
    let client_jar = root
        .join("versions")
        .join(util::safe_relative(&instance.game_version)?)
        .join(format!("{}.jar", instance.game_version));
    if let Some(loader) = &instance.fabric_loader {
        let profile = fabric::profile(client, &root, &instance.game_version, loader).await?;
        version = fabric::merge(version, profile);
    }

    let jar = version
        .downloads
        .get("client")
        .ok_or_else(|| anyhow!("в версии нет client.jar"))?;
    let jar_item = Download {
        url: jar.url.clone(),
        path: client_jar.clone(),
        sha1: jar.sha1.clone(),
    };
    util::download_all(client, vec![jar_item], "Клиент", rep).await?;

    let libs = mojang::resolve_libraries(&version.libraries, &root)?;
    util::download_all(client, libs.downloads, "Библиотеки", rep).await?;

    rep.progress("Распаковка natives", 0, 1);
    let natives_dir = root.join("natives").join(&version.id);
    let (jars, dest) = (libs.natives, natives_dir.clone());
    tokio::task::spawn_blocking(move || mojang::extract_natives(&jars, &dest)).await??;

    let index = version
        .asset_index
        .as_ref()
        .ok_or_else(|| anyhow!("в версии нет assetIndex"))?;
    let assets = mojang::install_assets(client, &root, &game_dir, index, rep).await?;

    // Конфиг log4j от Mojang закрывает Log4Shell в старых версиях.
    let mut log_arg = None;
    if let Some(log) = version.logging.as_ref().and_then(|l| l.client.as_ref()) {
        let path = root
            .join("assets")
            .join("log_configs")
            .join(util::safe_relative(&log.file.id)?);
        let item = Download {
            url: log.file.url.clone(),
            path: path.clone(),
            sha1: Some(log.file.sha1.clone()),
        };
        util::download(client.clone(), item).await?;
        log_arg = Some(log.argument.replace("${path}", &path.to_string_lossy()));
    }

    rep.progress("Поиск Java", 0, 1);
    // Старые профили без javaVersion рассчитаны на Java 8.
    let major = version.java_version.as_ref().map_or(8, |j| j.major);
    let java = java::ensure(client, &root, &config.java_path, major, rep).await?;

    let mut classpath = libs.classpath;
    classpath.push(client_jar);
    let classpath = classpath
        .iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join(";");

    let path_str = |p: &Path| p.to_string_lossy().into_owned();
    let vars: HashMap<&str, String> = HashMap::from([
        ("auth_player_name", config.username.clone()),
        ("auth_uuid", account::offline_uuid(&config.username).simple().to_string()),
        ("auth_access_token", "0".into()),
        ("auth_session", "-".into()),
        ("auth_xuid", "0".into()),
        ("clientid", "0".into()),
        ("user_type", "legacy".into()),
        ("user_properties", "{}".into()),
        ("version_name", version.id.clone()),
        ("version_type", version.kind.clone().unwrap_or_else(|| "release".into())),
        ("game_directory", path_str(&game_dir)),
        ("assets_root", path_str(&root.join("assets"))),
        ("game_assets", path_str(&assets.game_assets)),
        ("assets_index_name", assets.index_id),
        ("natives_directory", path_str(&natives_dir)),
        ("library_directory", path_str(&root.join("libraries"))),
        ("classpath_separator", ";".into()),
        ("classpath", classpath),
        ("launcher_name", "mc-launcher-rs".into()),
        ("launcher_version", env!("CARGO_PKG_VERSION").into()),
    ]);

    let mut jvm = vec![
        format!("-Xmx{}M", config.ram_mb),
        format!("-Xms{}M", config.ram_mb.min(512)),
        "-Dfile.encoding=UTF-8".to_string(),
        "-Dstdout.encoding=UTF-8".to_string(),
        "-Dstderr.encoding=UTF-8".to_string(),
        "-Dlog4j2.formatMsgNoLookups=true".to_string(),
    ];
    jvm.extend(log_arg);
    if config.performance {
        // G1 с короткими паузами; экспериментальные опции открываются первыми.
        jvm.extend(
            [
                "-XX:+UnlockExperimentalVMOptions",
                "-XX:+UseG1GC",
                "-XX:G1NewSizePercent=20",
                "-XX:G1ReservePercent=20",
                "-XX:MaxGCPauseMillis=50",
                "-XX:G1HeapRegionSize=32M",
                "-XX:+ParallelRefProcEnabled",
            ]
            .map(String::from),
        );
    }
    let mut game = Vec::new();
    if let Some(args) = &version.arguments {
        flatten(&args.jvm, &mut jvm);
        flatten(&args.game, &mut game);
    }
    if let Some(legacy) = &version.minecraft_arguments {
        game.splice(0..0, legacy.split_whitespace().map(String::from));
    }
    if !jvm.iter().any(|a| a.starts_with("-Djava.library.path")) {
        jvm.push("-Djava.library.path=${natives_directory}".into());
    }
    if !jvm.iter().any(|a| a == "-cp" || a == "-classpath") {
        jvm.push("-cp".into());
        jvm.push("${classpath}".into());
    }

    let mut args: Vec<String> = jvm.iter().map(|a| substitute(a, &vars)).collect();
    args.push(version.main_class.clone());
    args.extend(game.iter().map(|a| substitute(a, &vars)));
    Ok(Prepared {
        java,
        args,
        game_dir,
    })
}

/// Превращает XML-события log4j в обычные строки.
#[derive(Default)]
struct LogFilter {
    in_cdata: bool,
}

impl LogFilter {
    fn line(&mut self, line: &str) -> Option<String> {
        let mut text = line;
        if !self.in_cdata {
            let trimmed = line.trim_start();
            if let Some(start) = trimmed.find("<![CDATA[") {
                text = &trimmed[start + 9..];
                self.in_cdata = true;
            } else if trimmed.starts_with("<log4j:") || trimmed.starts_with("</log4j:") {
                return None;
            } else {
                return Some(line.to_string());
            }
        }
        if let Some(end) = text.find("]]>") {
            self.in_cdata = false;
            text = &text[..end];
        }
        Some(text.to_string())
    }
}

async fn pipe(stream: impl AsyncRead + Unpin, rep: Reporter) {
    let mut reader = BufReader::new(stream);
    let mut filter = LogFilter::default();
    let mut buf = Vec::new();
    loop {
        buf.clear();
        match reader.read_until(b'\n', &mut buf).await {
            Ok(0) | Err(_) => break,
            Ok(_) => {
                let line = String::from_utf8_lossy(&buf);
                if let Some(out) = filter.line(line.trim_end_matches(['\r', '\n'])) {
                    rep.log(out);
                }
            }
        }
    }
}

pub async fn launch(
    client: Client,
    config: Config,
    instance: Instance,
    kill: oneshot::Receiver<()>,
    rep: Reporter,
) -> Result<()> {
    let prepared = prepare(&client, &config, &instance, &rep).await?;
    rep.log(format!("Java: {}", prepared.java.display()));
    let mut std_command = std::process::Command::new(&prepared.java);
    std_command
        .args(&prepared.args)
        .current_dir(&prepared.game_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    java::hide_console(&mut std_command);
    let mut child = Command::from(std_command)
        .spawn()
        .context("не удалось запустить Java")?;
    let stdout = child.stdout.take().map(|s| tokio::spawn(pipe(s, rep.clone())));
    let stderr = child.stderr.take().map(|s| tokio::spawn(pipe(s, rep.clone())));
    rep.send(Event::GameStarted);
    rep.status(format!("Игра «{}» запущена", instance.name));

    tokio::spawn(async move {
        let killed = tokio::select! {
            _ = child.wait() => false,
            request = kill => request.is_ok(),
        };
        if killed {
            let _ = child.start_kill();
        }
        let status = child.wait().await;
        for task in [stdout, stderr].into_iter().flatten() {
            let _ = task.await;
        }
        let message = match status {
            _ if killed => "Игра остановлена".to_string(),
            Ok(s) if s.success() => "Игра закрыта".to_string(),
            Ok(s) => format!("Игра завершилась с ошибкой ({s}). См. вкладку «Логи»."),
            Err(e) => format!("Ошибка ожидания процесса: {e}"),
        };
        rep.send(Event::GameExited(message));
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn substitutes_placeholders() {
        let vars = HashMap::from([("a", "1".to_string())]);
        assert_eq!(substitute("x=${a}", &vars), "x=1");
    }

    #[test]
    fn strips_log4j_xml() {
        let mut f = LogFilter::default();
        assert_eq!(f.line("<log4j:Event level=\"INFO\">"), None);
        assert_eq!(
            f.line("  <log4j:Message><![CDATA[Hello]]></log4j:Message>"),
            Some("Hello".into())
        );
        assert_eq!(f.line("plain"), Some("plain".into()));
    }
}
