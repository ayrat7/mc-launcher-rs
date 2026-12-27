use std::{
    collections::VecDeque,
    future::Future,
    path::PathBuf,
    sync::mpsc::{Receiver, channel},
    time::Duration,
};

use anyhow::Result;
use eframe::egui;
use reqwest::Client;
use tokio::{runtime::Handle, sync::oneshot, task::JoinHandle};

use crate::{
    config::Config,
    events::{Event, Reporter},
    fabric,
    instance::{self, Instance},
    launch, modrinth,
    mojang::{self, VersionEntry},
    theme::{self, Palette},
    util,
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
    pub mods: Vec<PathBuf>,
    pub java_found: Vec<PathBuf>,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, rt: Handle) -> Result<Self> {
        let config = Config::load();
        theme::apply(&cc.egui_ctx, config.dark);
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
            java_found: Vec::new(),
        };
        app.reload_instances();
        app.load_versions();
        Ok(app)
    }

    pub fn palette(&self) -> Palette {
        Palette::new(self.config.dark)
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
        self.mods = match self.selected() {
            Some(i) => modrinth::installed(&i.dir(&self.config.game_dir).join("mods")),
            None => Vec::new(),
        };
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
                        self.searching = false;
                    }
                }
                Event::ModsChanged => self.reload_mods(),
                Event::JavaFound(list) => {
                    if list.is_empty() {
                        self.status = "Java не найдена: скачается при запуске".into();
                    }
                    self.java_found = list;
                }
                Event::GameStarted => self.game_running = true,
                Event::GameExited(message) => {
                    self.game_running = false;
                    self.kill = None;
                    self.status = message;
                }
            }
        }
        while self.logs.len() > MAX_LOG_LINES {
            self.logs.pop_front();
        }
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
        self.draw(ctx);
    }
}
