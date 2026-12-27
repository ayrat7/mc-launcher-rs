use std::{
    collections::{HashSet, VecDeque},
    future::Future,
    path::{Path, PathBuf},
    sync::mpsc::{Receiver, channel},
    time::Duration,
};

use anyhow::{Context, Result};
use eframe::egui;
use reqwest::Client;
use tokio::{runtime::Handle, sync::oneshot, task::JoinHandle};

use crate::{
    config::Config,
    events::{Event, Reporter},
    fabric,
    instance::{self, Instance},
    color::Seed,
    installer, launch,
    modfile::{self, Compat, Loader},
    modrinth,
    mojang::{self, VersionEntry},
    theme::{self, Palette},
    ui::motion,
    util, wallpaper,
};

const MAX_LOG_LINES: usize = 5000;

#[derive(Clone, Copy, PartialEq)]
pub enum Tab {
    Home,
    Instances,
    Mods,
    Settings,
    Logs,
}

pub struct App {
    pub rt: Handle,
    pub client: Client,
    pub config: Config,
    pub game_dir_input: String,
    pub rep: Reporter,
    rx: Receiver<Event>,
    pub tab: Tab,

    pub job: Option<JoinHandle<()>>,
    pub progress: Option<(String, usize, usize)>,
    pub status: String,
    pub error: Option<String>,
    pub logs: VecDeque<String>,
    pub kill: Option<oneshot::Sender<()>>,
    pub game_running: bool,

    pub instances: Vec<Instance>,
    pub versions: Vec<VersionEntry>,
    pub show_snapshots: bool,
    pub show_old: bool,
    pub new_name: String,
    pub new_version: String,
    pub new_fabric: bool,
    pub new_loader: String,
    pub loaders: Vec<String>,
    pub loaders_for: String,
    pub confirm_delete: Option<String>,

    pub query: String,
    pub hits: Vec<modrinth::Hit>,
    pub search_seq: u64,
    pub searching: bool,
    pub mods: Vec<modfile::Entry>,
    pub managed: HashSet<String>,
    pub mod_filter: String,
    /// Файл мода, для которого ждём подтверждения удаления.
    pub confirm_mod: Option<String>,
    /// Моды, которым не нашлась однозначная сборка.
    pub pending: Vec<PathBuf>,
    pub seed: Option<Seed>,
    wallpaper_stamp: Option<wallpaper::Stamp>,
    focused: bool,
    pub tab_since: f64,
    pub hits_since: f64,
    pub show_installer: bool,
    pub installing: bool,
    pub install_dir: String,
    pub install_start_menu: bool,
    pub install_desktop: bool,
    pub java_found: Vec<PathBuf>,
}

impl App {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        rt: Handle,
        autoplay: Option<String>,
    ) -> Result<Self> {
        let config = Config::load();
        let show_installer = cfg!(all(windows, not(debug_assertions)))
            && !config.install_skipped
            && !installer::is_installed();
        let (tx, rx) = channel();
        let mut app = Self {
            rt,
            client: util::http_client()?,
            game_dir_input: config.game_dir.display().to_string(),
            config,
            rep: Reporter {
                tx,
                ctx: cc.egui_ctx.clone(),
            },
            rx,
            tab: Tab::Home,
            job: None,
            progress: None,
            status: "Готов к запуску".into(),
            error: None,
            logs: VecDeque::new(),
            kill: None,
            game_running: false,
            instances: Vec::new(),
            versions: Vec::new(),
            show_snapshots: false,
            show_old: false,
            new_name: String::new(),
            new_version: String::new(),
            new_fabric: false,
            new_loader: String::new(),
            loaders: Vec::new(),
            loaders_for: String::new(),
            confirm_delete: None,
            query: String::new(),
            hits: Vec::new(),
            search_seq: 0,
            searching: false,
            mods: Vec::new(),
            managed: HashSet::new(),
            mod_filter: String::new(),
            confirm_mod: None,
            pending: Vec::new(),
            seed: None,
            wallpaper_stamp: None,
            focused: true,
            tab_since: 0.0,
            hits_since: 0.0,
            show_installer,
            installing: false,
            install_dir: installer::default_dir().display().to_string(),
            install_start_menu: true,
            install_desktop: true,
            java_found: Vec::new(),
        };
        app.reload_instances();
        app.load_versions();
        app.apply_theme();
        app.refresh_wallpaper(true);
        if let Some(name) = autoplay {
            if app.instances.iter().any(|i| i.name == name) {
                app.select_instance(name);
                app.play();
            } else {
                app.error = Some(format!("Сборка «{name}» не найдена"));
            }
        }
        Ok(app)
    }

    pub fn palette(&self) -> Palette {
        let seed = self.seed.filter(|_| self.config.dynamic_color);
        Palette::new(self.config.dark, seed)
    }

    pub fn apply_theme(&self) {
        theme::apply(
            &self.rep.ctx,
            self.palette(),
            self.config.dark,
            self.config.performance,
        );
    }

    /// Перечитывает обои в фоне, если файл сменился.
    pub fn refresh_wallpaper(&mut self, force: bool) {
        if !self.config.dynamic_color {
            return;
        }
        let custom = self.config.wallpaper.clone();
        let path = if custom.is_empty() {
            wallpaper::locate()
        } else {
            Some(PathBuf::from(custom))
        };
        let Some(path) = path else {
            self.seed = None;
            self.wallpaper_stamp = None;
            self.apply_theme();
            return;
        };
        let stamp = wallpaper::stamp(path);
        if !force && self.wallpaper_stamp.as_ref() == Some(&stamp) {
            return;
        }
        let path = stamp.0.clone();
        self.wallpaper_stamp = Some(stamp);
        let rep = self.rep.clone();
        self.rt.spawn_blocking(move || match wallpaper::load(&path) {
            Ok(seed) => rep.send(Event::Seed(Some(seed))),
            Err(e) => {
                tracing::warn!("обои {}: {e:#}", path.display());
                rep.send(Event::Seed(None));
            }
        });
    }

    pub fn busy(&self) -> bool {
        self.job.is_some() || self.game_running
    }

    pub fn save(&mut self) {
        if let Err(e) = self.config.save() {
            self.error = Some(format!("{e:#}"));
        }
    }

    pub fn selected(&self) -> Option<Instance> {
        self.instances
            .iter()
            .find(|i| i.name == self.config.selected_instance)
            .cloned()
    }

    pub fn reload_instances(&mut self) {
        self.instances = instance::list(&self.config.game_dir);
        if self.selected().is_none() {
            self.config.selected_instance = self
                .instances
                .first()
                .map(|i| i.name.clone())
                .unwrap_or_default();
        }
        self.reload_mods();
    }

    /// Вызывается при смене выбранной сборки и после изменений на диске.
    pub fn reload_mods(&mut self) {
        self.confirm_mod = None;
        match self.mods_dir() {
            Some(dir) => {
                self.mods = modfile::scan(&dir);
                self.managed = modrinth::managed(&dir);
            }
            None => {
                self.mods.clear();
                self.managed.clear();
            }
        }
    }

    pub fn mods_dir(&self) -> Option<PathBuf> {
        self.selected()
            .map(|i| i.dir(&self.config.game_dir).join("mods"))
    }

    pub fn select_instance(&mut self, name: String) {
        self.config.selected_instance = name;
        self.hits.clear();
        self.searching = false;
        self.search_seq += 1;
        self.reload_mods();
        self.save();
    }

    /// Короткая фоновая задача, не блокирующая кнопки.
    fn background<F>(&self, future: F)
    where
        F: Future<Output = Result<()>> + Send + 'static,
    {
        let rep = self.rep.clone();
        self.rt.spawn(async move {
            if let Err(e) = future.await {
                rep.error(format!("{e:#}"));
            }
        });
    }

    /// Долгая задача с прогрессом: одновременно только одна.
    fn start_job<F>(&mut self, future: F)
    where
        F: Future<Output = Result<()>> + Send + 'static,
    {
        self.error = None;
        let rep = self.rep.clone();
        self.job = Some(self.rt.spawn(async move {
            if let Err(e) = future.await {
                rep.error(format!("{e:#}"));
            }
        }));
    }

    pub fn cancel_job(&mut self) {
        if let Some(job) = self.job.take() {
            job.abort();
            self.progress = None;
            self.status = "Отменено".into();
        }
    }

    pub fn load_versions(&self) {
        let (client, rep) = (self.client.clone(), self.rep.clone());
        self.background(async move {
            rep.send(Event::Versions(mojang::fetch_versions(&client).await?));
            anyhow::Ok(())
        });
    }

    pub fn load_loaders(&mut self) {
        self.loaders.clear();
        self.new_loader.clear();
        self.loaders_for = self.new_version.clone();
        let (client, rep) = (self.client.clone(), self.rep.clone());
        let game = self.new_version.clone();
        self.background(async move {
            let loaders = fabric::loader_versions(&client, &game).await?;
            rep.send(Event::FabricLoaders { game, loaders });
            anyhow::Ok(())
        });
    }

    pub fn create_instance(&mut self) {
        let item = Instance {
            name: self.new_name.trim().to_string(),
            game_version: self.new_version.clone(),
            fabric_loader: self.new_fabric.then(|| self.new_loader.clone()),
        };
        match instance::create(&self.config.game_dir, &item) {
            Ok(()) => {
                self.error = None;
                self.status = format!("Сборка «{}» создана", item.name);
                self.new_name.clear();
                self.reload_instances();
                self.select_instance(item.name);
            }
            Err(e) => self.error = Some(format!("{e:#}")),
        }
    }

    pub fn delete_instance(&mut self, name: &str) {
        if let Some(item) = self.instances.iter().find(|i| i.name == name) {
            if let Err(e) = instance::delete(&self.config.game_dir, item) {
                self.error = Some(format!("{e:#}"));
            }
        }
        self.reload_instances();
        self.save();
    }

    pub fn play(&mut self) {
        let Some(item) = self.selected() else {
            self.error = Some("Сначала создайте сборку на вкладке «Инстансы»".into());
            return;
        };
        self.save();
        self.logs.clear();
        let (tx, rx) = oneshot::channel();
        self.kill = Some(tx);
        let job = launch::launch(
            self.client.clone(),
            self.config.clone(),
            item,
            rx,
            self.rep.clone(),
        );
        self.start_job(job);
    }

    pub fn search_mods(&mut self) {
        let Some(item) = self.selected() else { return };
        self.search_seq += 1;
        self.searching = true;
        let seq = self.search_seq;
        let (client, rep) = (self.client.clone(), self.rep.clone());
        let query = self.query.clone();
        self.background(async move {
            match modrinth::search(&client, &query, &item.game_version).await {
                Ok(hits) => rep.send(Event::SearchResults { seq, hits }),
                Err(e) => {
                    rep.send(Event::SearchResults {
                        seq,
                        hits: Vec::new(),
                    });
                    return Err(e);
                }
            }
            anyhow::Ok(())
        });
    }

    pub fn install_mod(&mut self, project: String) {
        let Some(item) = self.selected() else { return };
        let dir = item.dir(&self.config.game_dir).join("mods");
        let (client, rep) = (self.client.clone(), self.rep.clone());
        self.start_job(async move {
            let count =
                modrinth::install(&client, &dir, &project, &item.game_version, &rep).await?;
            rep.status(format!("Установлено модов (с зависимостями): {count}"));
            rep.send(Event::ModsChanged);
            anyhow::Ok(())
        });
    }

    /// Раскладывает jar-файлы по сборкам с подходящей версией игры.
    pub fn import_mods(&mut self, files: Vec<PathBuf>) {
        if self.busy() {
            self.error = Some("Импорт недоступен, пока идёт задача или запущена игра".into());
            return;
        }
        self.error = None;
        let mut notes = Vec::new();
        let mut failed = Vec::new();
        for file in files {
            let info = match modfile::read(&file) {
                Ok(info) => info,
                Err(e) => {
                    failed.push(format!("{e:#}"));
                    continue;
                }
            };
            if info.loader == Loader::Forge {
                failed.push(format!(
                    "{}: мод для Forge/NeoForge, нужен Fabric",
                    file.display()
                ));
                continue;
            }
            let fits: Vec<&Instance> = self
                .instances
                .iter()
                .filter(|i| i.fabric_loader.is_some())
                .filter(|i| modfile::compat(&info, &i.game_version) == Compat::Yes)
                .collect();
            // Выбранная сборка в приоритете, иначе только единственный вариант.
            let target = fits
                .iter()
                .find(|i| i.name == self.config.selected_instance)
                .or_else(|| fits.first().filter(|_| fits.len() == 1))
                .map(|i| i.name.clone());
            match target {
                Some(name) => match self.import_into(&file, &name) {
                    Ok(note) => notes.push(note),
                    Err(e) => failed.push(format!("{e:#}")),
                },
                None => {
                    if !self.pending.contains(&file) {
                        self.pending.push(file);
                    }
                }
            }
        }
        if !notes.is_empty() {
            self.status = notes.join("; ");
        }
        if !failed.is_empty() {
            self.error = Some(failed.join("\n"));
        }
        self.reload_mods();
    }

    pub fn import_into(&mut self, file: &Path, name: &str) -> Result<String> {
        let instance = self
            .instances
            .iter()
            .find(|i| i.name == name)
            .context("сборка не найдена")?;
        let disabled = modfile::import(file, &instance.dir(&self.config.game_dir).join("mods"))?;
        let short = file.file_name().unwrap_or_default().to_string_lossy();
        let mut note = format!("{short} → «{name}»");
        if !disabled.is_empty() {
            note.push_str(&format!(" (отключено старое: {})", disabled.join(", ")));
        }
        Ok(note)
    }

    pub fn reinstall_mod(&mut self, file: String, enabled: bool) {
        let Some(item) = self.selected() else { return };
        let dir = item.dir(&self.config.game_dir).join("mods");
        let (client, rep) = (self.client.clone(), self.rep.clone());
        self.start_job(async move {
            modrinth::reinstall(&client, &dir, &file, enabled, &item.game_version, &rep).await?;
            rep.status(format!("Переустановлено: {file}"));
            rep.send(Event::ModsChanged);
            anyhow::Ok(())
        });
    }

    /// Набор модов для производительности.
    pub fn install_fps_mods(&mut self) {
        let Some(item) = self.selected() else { return };
        let dir = item.dir(&self.config.game_dir).join("mods");
        let (client, rep) = (self.client.clone(), self.rep.clone());
        self.start_job(async move {
            let mut failed = Vec::new();
            for slug in ["sodium", "lithium", "ferrite-core"] {
                let result =
                    modrinth::install(&client, &dir, slug, &item.game_version, &rep).await;
                if let Err(e) = result {
                    failed.push(format!("{slug}: {e:#}"));
                }
            }
            rep.send(Event::ModsChanged);
            if !failed.is_empty() {
                anyhow::bail!("Не всё установлено. {}", failed.join("; "));
            }
            rep.status("Моды для FPS установлены");
            Ok(())
        });
    }

    pub fn run_installer(&mut self) {
        let dir = PathBuf::from(self.install_dir.trim().trim_matches('"'));
        let (start, desktop) = (self.install_start_menu, self.install_desktop);
        let rep = self.rep.clone();
        self.installing = true;
        self.error = None;
        self.rt.spawn_blocking(move || {
            let result = installer::install(&dir, start, desktop).map_err(|e| format!("{e:#}"));
            rep.send(Event::Installed(result));
        });
    }

    fn drain_events(&mut self) {
        while let Ok(event) = self.rx.try_recv() {
            match event {
                Event::Progress { stage, done, total } => {
                    self.progress = Some((stage, done, total));
                }
                Event::Status(s) => self.status = s,
                Event::Error(e) => {
                    self.logs.push_back(format!("[launcher] {e}"));
                    self.status = "Ошибка".into();
                    self.error = Some(e);
                }
                Event::Log(line) => self.logs.push_back(line),
                Event::Versions(v) => {
                    if self.new_version.is_empty() {
                        self.new_version = v
                            .iter()
                            .find(|e| e.kind == "release")
                            .map(|e| e.id.clone())
                            .unwrap_or_default();
                    }
                    self.versions = v;
                }
                Event::FabricLoaders { game, loaders } => {
                    if game == self.loaders_for {
                        self.new_loader = loaders.first().cloned().unwrap_or_default();
                        if loaders.is_empty() {
                            self.error = Some(format!("Fabric не поддерживает {game}"));
                        }
                        self.loaders = loaders;
                    }
                }
                Event::SearchResults { seq, hits } => {
                    if seq == self.search_seq {
                        self.hits = hits;
                        self.hits_since = self.rep.ctx.input(|i| i.time);
                        self.searching = false;
                    }
                }
                Event::ModsChanged => self.reload_mods(),
                Event::Seed(seed) => {
                    self.seed = seed;
                    self.apply_theme();
                }
                Event::Installed(Ok(exe)) => {
                    self.installing = false;
                    // Перезапуск из папки установки; настройки общие.
                    match std::process::Command::new(&exe).spawn() {
                        Ok(_) => self.rep.ctx.send_viewport_cmd(egui::ViewportCommand::Close),
                        Err(e) => {
                            self.show_installer = false;
                            self.error = Some(format!("Установлено, но не запустилось: {e}"));
                        }
                    }
                }
                Event::Installed(Err(e)) => {
                    self.installing = false;
                    self.error = Some(e);
                }
                Event::JavaFound(list) => {
                    if list.is_empty() {
                        self.status = "Java не найдена: скачается при запуске".into();
                    }
                    self.java_found = list;
                }
                Event::GameStarted => {
                    self.game_running = true;
                    if self.config.performance {
                        self.minimize(true);
                    }
                }
                Event::GameExited(message) => {
                    self.game_running = false;
                    self.kill = None;
                    self.status = message;
                    if self.config.performance {
                        self.minimize(false);
                    }
                    self.reload_mods();
                }
            }
        }
        while self.logs.len() > MAX_LOG_LINES {
            self.logs.pop_front();
        }
    }
}

impl App {
    fn minimize(&self, on: bool) {
        self.rep
            .ctx
            .send_viewport_cmd(egui::ViewportCommand::Minimized(on));
    }

    pub fn motion_on(&self) -> bool {
        !self.config.performance
    }

    /// Начинает каскад появления с указанного момента.
    pub fn animate_from(&self, since: f64) {
        let now = self.rep.ctx.input(|i| i.time);
        motion::begin(&self.rep.ctx, (now - since) as f32, self.motion_on());
    }
}

impl eframe::App for App {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Проверка до чтения канала: все сообщения завершённой задачи уже в нём.
        let finished = self.job.as_ref().is_some_and(JoinHandle::is_finished);
        self.drain_events();
        if finished {
            self.job = None;
            self.progress = None;
        }
        if self.job.is_some() {
            ctx.request_repaint_after(Duration::from_millis(200));
        }
        // Вернулись в окно: могли смениться обои или файлы модов.
        let focused = ctx.input(|i| i.focused);
        if focused && !self.focused {
            self.refresh_wallpaper(false);
            self.reload_mods();
        }
        self.focused = focused;
        let dropped: Vec<PathBuf> = ctx.input(|i| {
            i.raw
                .dropped_files
                .iter()
                .filter_map(|f| f.path.clone())
                .collect()
        });
        if !dropped.is_empty() && !self.show_installer {
            if self.tab != Tab::Mods {
                self.tab = Tab::Mods;
                self.tab_since = ctx.input(|i| i.time);
            }
            self.import_mods(dropped);
        }
        self.draw(ctx);
    }
}
