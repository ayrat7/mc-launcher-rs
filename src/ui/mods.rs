use eframe::egui::{self, RichText};

use super::widgets::{card, filled_button, heading};
use crate::{app::App, modrinth};

impl App {
    pub(super) fn mods_tab(&mut self, ui: &mut egui::Ui) {
        let p = self.palette();
        heading(ui, p, "Моды (Modrinth)");
        let Some(item) = self.selected() else {
            ui.label("Сначала создайте сборку с Fabric.");
            return;
        };
        if item.fabric_loader.is_none() {
            ui.label("Выбрана Vanilla-сборка. Моды работают только в сборке с Fabric.");
            return;
        }
        ui.label(
            RichText::new(format!("{} — {}", item.name, item.description()))
                .color(p.on_surface_variant),
        );
        ui.horizontal(|ui| {
            let response = ui.add(
                egui::TextEdit::singleline(&mut self.query)
                    .hint_text("Поиск модов")
                    .desired_width(360.0),
            );
            let enter = response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
            if filled_button(ui, p, "Найти", !self.searching) || enter {
                self.search_mods();
            }
            if self.searching {
                ui.spinner();
            }
        });

        let mut remove = None;
        egui::CollapsingHeader::new(format!("Установленные моды: {}", self.mods.len()))
            .id_salt("installed")
            .show(ui, |ui| {
                for path in &self.mods {
                    ui.horizontal(|ui| {
                        if ui
                            .add_enabled(!self.busy(), egui::Button::new("Удалить"))
                            .clicked()
                        {
                            remove = Some(path.clone());
                        }
                        let name = path.file_name().unwrap_or_default().to_string_lossy();
                        ui.label(name.as_ref());
                    });
                }
            });
        if let Some(path) = remove {
            let dir = item.dir(&self.config.game_dir).join("mods");
            if let Err(e) = modrinth::remove(&dir, &path) {
                self.error = Some(format!("{e:#}"));
            }
            self.reload_mods();
        }

        let mut install = None;
        for hit in &self.hits {
            card(ui, p, |ui| {
                ui.label(RichText::new(&hit.title).size(17.0).strong());
                ui.label(&hit.description);
                ui.label(
                    RichText::new(format!("{} • загрузок: {}", hit.author, hit.downloads))
                        .color(p.on_surface_variant),
                );
                if ui
                    .add_enabled(!self.busy(), egui::Button::new("Установить"))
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
}
