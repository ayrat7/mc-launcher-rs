#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod account;
mod app;
mod cli;
mod color;
mod config;
mod events;
mod fabric;
mod installer;
mod instance;
mod java;
mod launch;
mod modfile;
mod modrinth;
mod mojang;
mod theme;
mod ui;
mod util;
mod wallpaper;

use std::sync::Mutex;

fn init_logging() {
    let dir = config::app_dir();
    if std::fs::create_dir_all(&dir).is_err() {
        return;
    }
    if let Ok(file) = std::fs::File::create(dir.join("launcher.log")) {
        tracing_subscriber::fmt()
            .with_ansi(false)
            .with_writer(Mutex::new(file))
            .init();
    }
}

fn main() -> anyhow::Result<()> {
    // Команды без окна выполняются до открытия лога, чтобы не затирать его.
    let autoplay = match cli::run(std::env::args().skip(1).collect())? {
        cli::Next::Exit => return Ok(()),
        cli::Next::Window { play } => play,
    };
    init_logging();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    let handle = runtime.handle().clone();
    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([1040.0, 700.0])
            .with_min_inner_size([820.0, 560.0]),
        ..Default::default()
    };
    eframe::run_native(
        "MC Launcher",
        options,
        Box::new(move |cc| Ok(Box::new(app::App::new(cc, handle, autoplay)?))),
    )
    .map_err(|e| anyhow::anyhow!("Не удалось запустить интерфейс: {e}"))
}
