use eframe::egui::{self, RichText};

use super::widgets::{card, filled_button, heading, loading, switch};
use crate::{
    app::App,
    modfile::{self, Compat},
    modrinth,
};

enum Action {
    Toggle(String, bool),
    Ask(String),
    Cancel,
    Remove(std::path::PathBuf, String),
    Reinstall(String, bool),
}

impl App {
    pub(super) fn mods_tab(&mut self, ui: &mut egui::Ui) {
        let p = self.palette();
        heading(ui, p, "Моды");
        self.pending_imports(ui);
        if filled_button(ui, p, "Импорт .jar", !self.busy()) {
            let picked = rfd::FileDialog::new()
                .add_filter("Моды Fabric", &["jar"])
                .pick_files();
            if let Some(files) = picked {
                self.import_mods(files);
            }
        }
        ui.label(
            RichText::new("Или перетащите файлы в окно: сборка подберётся по версии игры.")
                .color(p.on_surface_variant),
        );

        let Some(item) = self.selected() else {
            ui.label("Сначала создайте сборку с Fabric.");
            return;
        };
        let mut chosen = None;
        egui::ComboBox::from_id_salt("mods_instance")
            .width(300.0)
            .selected_text(format!("{} — {}", item.name, item.description()))
            .show_ui(ui, |ui| {
                for i in &self.instances {
                    let text = format!("{} — {}", i.name, i.description());
                    if ui.selectable_label(i.name == item.name, text).clicked() {
                        chosen = Some(i.name.clone());
                    }
                }
            });
        if let Some(name) = chosen {
            self.select_instance(name);
            return;
        }
        if item.fabric_loader.is_none() {
            ui.label("Выбрана Vanilla-сборка. Моды работают только в сборке с Fabric.");
            return;
        }

        self.mod_explorer(ui, &item.game_version);

        card(ui, p, |ui| {
            ui.label(RichText::new("Поиск на Modrinth").strong());
            ui.horizontal(|ui| {
                let response = ui.add(
                    egui::TextEdit::singleline(&mut self.query)
                        .hint_text("Название мода")
                        .desired_width(360.0),
                );
                let enter =
                    response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
                if filled_button(ui, p, "Найти", !self.searching) || enter {
                    self.search_mods();
                }
                if self.searching {
                    loading(ui, p);
                }
            });
            let button = egui::Button::new("Моды для FPS: Sodium, Lithium, FerriteCore");
            if ui.add_enabled(!self.busy(), button).clicked() {
                self.install_fps_mods();
            }
        });

        let mut install = None;
        let busy = self.busy();
        self.animate_from(self.hits_since);
        for hit in &self.hits {
            card(ui, p, |ui| {
                ui.label(RichText::new(&hit.title).size(17.0).strong());
                ui.label(&hit.description);
                ui.label(
                    RichText::new(format!("{} • загрузок: {}", hit.author, hit.downloads))
                        .color(p.on_surface_variant),
                );
                if ui
                    .add_enabled(!busy, egui::Button::new("Установить"))
                    .clicked()
                {
                    install = Some(hit.project_id.clone());
                }
            });
        }
        if let Some(project) = install {
            self.install_mod(project);
        }
    }

    /// Файлы, для которых сборку должен выбрать пользователь.
    fn pending_imports(&mut self, ui: &mut egui::Ui) {
        let p = self.palette();
        let mut picked = None;
        let mut cancel = None;
        let busy = self.busy();
        for (index, file) in self.pending.iter().enumerate() {
            card(ui, p, |ui| {
                let info = modfile::read(file).unwrap_or_default();
                let name = file.file_name().unwrap_or_default().to_string_lossy();
                ui.label(RichText::new(name.as_ref()).strong());
                let wanted = if info.minecraft.is_empty() {
                    "версия игры не указана".to_string()
                } else {
                    format!("требует Minecraft {}", info.minecraft.join(" или "))
                };
                ui.label(RichText::new(format!("Куда установить? Мод {wanted}.")));
                ui.horizontal_wrapped(|ui| {
                    for i in self.instances.iter().filter(|i| i.fabric_loader.is_some()) {
                        let mark = match modfile::compat(&info, &i.game_version) {
                            Compat::Yes => "подходит",
                            Compat::No => "не та версия",
                            Compat::Unknown => "не проверено",
                        };
                        let text = format!("{} ({}, {mark})", i.name, i.game_version);
                        if ui.add_enabled(!busy, egui::Button::new(text)).clicked() {
                            picked = Some((index, i.name.clone()));
                        }
                    }
                    if ui.button("Отмена").clicked() {
                        cancel = Some(index);
                    }
                });
            });
        }
        if let Some((index, name)) = picked {
            let file = self.pending.remove(index);
            match self.import_into(&file, &name) {
                Ok(note) => self.status = note,
                Err(e) => self.error = Some(format!("{e:#}")),
            }
            self.reload_mods();
        } else if let Some(index) = cancel {
            self.pending.remove(index);
        }
    }

    fn mod_explorer(&mut self, ui: &mut egui::Ui, game: &str) {
        let p = self.palette();
        let busy = self.busy();
        let mut action = None;
        card(ui, p, |ui| {
            ui.label(RichText::new(format!("Установленные моды: {}", self.mods.len())).strong());
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.mod_filter)
                        .hint_text("Фильтр")
                        .desired_width(240.0),
                );
                if ui.button("Обновить").clicked() {
                    self.reload_mods();
                }
                if ui.button("Открыть папку").clicked() {
                    if let Some(dir) = self.mods_dir() {
                        let _ = std::process::Command::new("explorer").arg(dir).spawn();
                    }
                }
            });
        });

        let filter = self.mod_filter.to_lowercase();
        for m in &self.mods {
            let title = if m.info.name.is_empty() {
                &m.file
            } else {
                &m.info.name
            };
            if !title.to_lowercase().contains(&filter) && !m.file.to_lowercase().contains(&filter) {
                continue;
            }
            card(ui, p, |ui| {
                ui.label(RichText::new(title).size(16.0).strong());
                let source = if self.managed.contains(&m.file) {
                    "Modrinth"
                } else {
                    "импорт"
                };
                let details = format!(
                    "{} • {} • {:.1} МБ • {source}",
                    m.file,
                    m.info.version,
                    m.size as f64 / 1_048_576.0,
                );
                ui.label(RichText::new(details).color(p.on_surface_variant));
                if modfile::compat(&m.info, game) == Compat::No {
                    ui.label(
                        RichText::new(format!("Не подходит для Minecraft {game}")).color(p.error),
                    );
                }
                ui.add_enabled_ui(!busy, |ui| {
                    let mut enabled = m.enabled;
                    if switch(ui, p, &mut enabled, "Включён") {
                        action = Some(Action::Toggle(m.file.clone(), enabled));
                    }
                    ui.horizontal(|ui| {
                        if self.confirm_mod.as_deref() == Some(m.file.as_str()) {
                            ui.label(RichText::new("Удалить файл?").color(p.error));
                            if ui.button("Да").clicked() {
                                action = Some(Action::Remove(m.path.clone(), m.file.clone()));
                            }
                            if ui.button("Нет").clicked() {
                                action = Some(Action::Cancel);
                            }
                        } else {
                            if ui.button("Переустановить").clicked() {
                                action = Some(Action::Reinstall(m.file.clone(), m.enabled));
                            }
                            if ui.button("Удалить").clicked() {
                                action = Some(Action::Ask(m.file.clone()));
                            }
                        }
                    });
                });
            });
        }

        let Some(dir) = self.mods_dir() else { return };
        let result = match action {
            None => return,
            Some(Action::Ask(file)) => {
                self.confirm_mod = Some(file);
                return;
            }
            Some(Action::Cancel) => {
                self.confirm_mod = None;
                return;
            }
            Some(Action::Reinstall(file, enabled)) => {
                self.reinstall_mod(file, enabled);
                return;
            }
            Some(Action::Toggle(file, on)) => modfile::set_enabled(&dir, &file, on).and_then(|()| {
                if on {
                    modfile::disable_duplicates(&dir, &file)?;
                }
                Ok(())
            }),
            Some(Action::Remove(path, file)) => modrinth::remove(&dir, &path, &file),
        };
        if let Err(e) = result {
            self.error = Some(format!("{e:#}"));
        }
        self.reload_mods();
    }
}
