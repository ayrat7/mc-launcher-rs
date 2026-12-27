use std::path::PathBuf;

use eframe::egui::{self, RichText};

use super::widgets::{card, heading, switch};
use crate::{app::App, events::Event, installer, java};

impl App {
    pub(super) fn settings_tab(&mut self, ui: &mut egui::Ui) {
        let p = self.palette();
        heading(ui, p, "Настройки");

        card(ui, p, |ui| {
            ui.label(RichText::new("Папка игры").strong());
            ui.add(
                egui::TextEdit::singleline(&mut self.game_dir_input).desired_width(f32::INFINITY),
            );
            if ui
                .add_enabled(!self.busy(), egui::Button::new("Применить"))
                .clicked()
            {
                let dir = PathBuf::from(self.game_dir_input.trim().trim_matches('"'));
                // `;` и `!` ломают classpath Java.
                let text = dir.to_string_lossy();
                if !dir.is_absolute() || text.contains([';', '!']) {
                    self.error = Some("Нужен полный путь без символов ; и !".into());
                } else if let Err(e) = std::fs::create_dir_all(&dir) {
                    self.error = Some(format!("Не удалось создать папку: {e}"));
                } else {
                    self.config.game_dir = dir;
                    self.reload_instances();
                    self.save();
                    self.status = "Папка игры изменена".into();
                }
            }
        });

        card(ui, p, |ui| {
            ui.label(RichText::new("Оперативная память").strong());
            let slider = egui::Slider::new(&mut self.config.ram_mb, 1024..=16384)
                .step_by(512.0)
                .suffix(" МБ");
            if ui.add(slider).changed() {
                self.save();
            }
        });

        card(ui, p, |ui| {
            ui.label(RichText::new("Java").strong());
            let edit = egui::TextEdit::singleline(&mut self.config.java_path)
                .hint_text("Автоматически (подбор версии и скачивание JRE)")
                .desired_width(f32::INFINITY);
            if ui.add(edit).changed() {
                self.save();
            }
            ui.horizontal(|ui| {
                if ui.button("Найти Java").clicked() {
                    let (root, rep) = (self.config.game_dir.clone(), self.rep.clone());
                    self.rt.spawn_blocking(move || {
                        rep.send(Event::JavaFound(java::find_all(&root)));
                    });
                }
                if ui.button("Авто").clicked() {
                    self.config.java_path.clear();
                    self.save();
                }
            });
            let mut chosen = None;
            for path in &self.java_found {
                let text = path.display().to_string();
                if ui.selectable_label(self.config.java_path == text, &text).clicked() {
                    chosen = Some(text);
                }
            }
            if let Some(path) = chosen {
                self.config.java_path = path;
                self.save();
            }
        });

        card(ui, p, |ui| {
            ui.label(RichText::new("Оформление").strong());
            ui.horizontal(|ui| {
                let dark = ui.radio_value(&mut self.config.dark, true, "Тёмная").changed();
                let light = ui.radio_value(&mut self.config.dark, false, "Светлая").changed();
                if dark || light {
                    self.apply_theme();
                    self.save();
                }
            });
            if switch(ui, p, &mut self.config.dynamic_color, "Цвета из обоев") {
                self.refresh_wallpaper(true);
                self.apply_theme();
                self.save();
            }
            if self.config.dynamic_color {
                ui.horizontal(|ui| {
                    if ui.button("Выбрать картинку").clicked() {
                        let picked = rfd::FileDialog::new()
                            .add_filter("Картинки", &["png", "jpg", "jpeg", "bmp"])
                            .pick_file();
                        if let Some(path) = picked {
                            self.config.wallpaper = path.display().to_string();
                            self.refresh_wallpaper(true);
                            self.save();
                        }
                    }
                    if ui.button("Обои рабочего стола").clicked() {
                        self.config.wallpaper.clear();
                        self.refresh_wallpaper(true);
                        self.save();
                    }
                });
            }
        });

        card(ui, p, |ui| {
            ui.label(RichText::new("Производительность").strong());
            if switch(ui, p, &mut self.config.performance, "Performance Mode") {
                self.apply_theme();
                self.save();
            }
            ui.label(
                RichText::new(
                    "Выключает анимации лаунчера, сворачивает его на время игры \
                     и добавляет Java флаги G1GC.",
                )
                .color(p.on_surface_variant),
            );
        });

        card(ui, p, |ui| {
            ui.label(RichText::new("Установка").strong());
            ui.label(
                RichText::new(format!("Версия {}", env!("CARGO_PKG_VERSION")))
                    .color(p.on_surface_variant),
            );
            if installer::is_installed() {
                let button = egui::Button::new("Удалить лаунчер");
                if ui.add_enabled(!self.busy(), button).clicked() && installer::confirm_uninstall() {
                    match installer::uninstall() {
                        Ok(()) => ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close),
                        Err(e) => self.error = Some(format!("{e:#}")),
                    }
                }
            } else if ui.button("Установить на компьютер").clicked() {
                self.show_installer = true;
            }
        });
    }
}
