use std::sync::mpsc::Sender;

use eframe::egui;

use crate::{color::Seed, modrinth::Hit, mojang::VersionEntry};

pub enum Event {
    Progress {
        stage: String,
        done: usize,
        total: usize,
    },
    Status(String),
    Error(String),
    Log(String),
    Versions(Vec<VersionEntry>),
    FabricLoaders {
        game: String,
        loaders: Vec<String>,
    },
    SearchResults {
        seq: u64,
        hits: Vec<Hit>,
    },
    ModsChanged,
    Seed(Option<Seed>),
    Installed(Result<std::path::PathBuf, String>),
    JavaFound(Vec<std::path::PathBuf>),
    GameStarted,
    GameExited(String),
}

#[derive(Clone)]
pub struct Reporter {
    pub tx: Sender<Event>,
    pub ctx: egui::Context,
}

impl Reporter {
    pub fn send(&self, event: Event) {
        // Ошибка означает, что окно уже закрыто.
        if self.tx.send(event).is_ok() {
            self.ctx.request_repaint();
        }
    }

    pub fn progress(&self, stage: &str, done: usize, total: usize) {
        self.send(Event::Progress {
            stage: stage.to_string(),
            done,
            total,
        });
    }

    pub fn status(&self, text: impl Into<String>) {
        let text = text.into();
        tracing::info!("{text}");
        self.send(Event::Status(text));
    }

    pub fn error(&self, text: impl Into<String>) {
        let text = text.into();
        tracing::error!("{text}");
        self.send(Event::Error(text));
    }

    pub fn log(&self, text: impl Into<String>) {
        self.send(Event::Log(text.into()));
    }
}
