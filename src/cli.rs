//! Команды командной строки.

use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};

use crate::{
    config::Config,
    installer,
    instance::{self, Instance},
    modfile::{self, Compat},
};

pub const HELP: &str = "\
mc-launcher-rs [КОМАНДА]

  (без команды)                 открыть лаунчер
  --play <сборка>               открыть и сразу запустить сборку
  --list                        список сборок
  --mods <сборка>               список модов сборки
  --import <сборка> <jar>...    импортировать моды
  --enable <сборка> <файл.jar>  включить мод
  --disable <сборка> <файл.jar> выключить мод
  --remove <сборка> <файл.jar>  удалить мод
  --performance <on|off>        Performance Mode
  --install [папка]             установить с ярлыками
  --uninstall                   удалить лаунчер
  --version                     версия
  --help                        эта справка";

pub enum Next {
    Exit,
    Window { play: Option<String> },
}

/// Релизная сборка без консоли, поэтому подключаемся к консоли родителя.
fn attach_console() {
    #[cfg(windows)]
    {
        #[link(name = "kernel32")]
        unsafe extern "system" {
            fn AttachConsole(process_id: u32) -> i32;
        }
        // SAFETY: вызов без указателей; u32::MAX означает родительский процесс.
        unsafe {
            AttachConsole(u32::MAX);
        }
    }
}

fn find(config: &Config, name: &str) -> Result<Instance> {
    instance::list(&config.game_dir)
        .into_iter()
        .find(|i| i.name == name)
        .with_context(|| format!("сборка «{name}» не найдена"))
}

fn mods_dir(config: &Config, name: &str) -> Result<PathBuf> {
    Ok(find(config, name)?.dir(&config.game_dir).join("mods"))
}

/// Мод из списка сборки: заодно не даёт выйти за пределы папки mods.
fn find_mod(dir: &Path, file: &str) -> Result<modfile::Entry> {
    modfile::scan(dir)
        .into_iter()
        .find(|m| m.file == file)
        .with_context(|| format!("мод {file} не найден"))
}

pub fn run(args: Vec<String>) -> Result<Next> {
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    match args.as_slice() {
        [] => return Ok(Next::Window { play: None }),
        ["--play", name] => {
            return Ok(Next::Window {
                play: Some(name.to_string()),
            });
        }
        _ => {}
    }
    attach_console();
    let result = command(&args);
    if let Err(e) = &result {
        eprintln!("Ошибка: {e:#}");
    }
    result.map(|()| Next::Exit)
}

fn command(args: &[&str]) -> Result<()> {
    let mut config = Config::load();
    match args {
        ["--help" | "-h"] => println!("{HELP}"),
        ["--version" | "-V"] => println!("{}", env!("CARGO_PKG_VERSION")),
        ["--list"] => {
            for i in instance::list(&config.game_dir) {
                println!("{} — {}", i.name, i.description());
            }
        }
        ["--mods", name] => {
            for m in modfile::scan(&mods_dir(&config, name)?) {
                let state = if m.enabled { "вкл " } else { "выкл" };
                println!("[{state}] {}", m.file);
            }
        }
        ["--import", name, files @ ..] if !files.is_empty() => {
            let item = find(&config, name)?;
            if item.fabric_loader.is_none() {
                bail!("моды работают только в сборке с Fabric");
            }
            let dir = item.dir(&config.game_dir).join("mods");
            for file in files {
                let path = Path::new(file);
                if modfile::compat(&modfile::read(path)?, &item.game_version) == Compat::No {
                    bail!("{file} не подходит для Minecraft {}", item.game_version);
                }
                for old in modfile::import(path, &dir)? {
                    println!("отключён дубликат: {old}");
                }
                println!("импортирован: {file}");
            }
        }
        ["--enable" | "--disable", name, file] => {
            let dir = mods_dir(&config, name)?;
            find_mod(&dir, file)?;
            let on = args[0] == "--enable";
            modfile::set_enabled(&dir, file, on)?;
            if on {
                modfile::disable_duplicates(&dir, file)?;
            }
        }
        ["--remove", name, file] => {
            let dir = mods_dir(&config, name)?;
            let entry = find_mod(&dir, file)?;
            crate::modrinth::remove(&dir, &entry.path, file)?;
        }
        ["--performance", value @ ("on" | "off")] => {
            config.performance = *value == "on";
            config.save()?;
        }
        ["--install", rest @ ..] if rest.len() <= 1 => {
            let dir = rest
                .first()
                .map_or_else(installer::default_dir, |d| PathBuf::from(d));
            let exe = installer::install(&dir, true, true)?;
            println!("Установлено: {}", exe.display());
        }
        ["--uninstall"] => {
            if installer::confirm_uninstall() {
                installer::uninstall()?;
            }
        }
        _ => bail!("неизвестная команда\n\n{HELP}"),
    }
    Ok(())
}
