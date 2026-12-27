use eframe::egui::{self, RichText};

use super::widgets::{card, filled_button, heading, switch};
use crate::{account, app::App};

impl App {
    pub(super) fn home_tab(&mut self, ui: &mut egui::Ui) {
        let p = self.palette();
        heading(ui, p, "Играть");

        card(ui, p, |ui| {
            ui.label(RichText::new("Офлайн-аккаунт").strong());
            let edit = egui::TextEdit::singleline(&mut self.config.username)
                .hint_text("Ник")
                .char_limit(16)
                .desired_width(260.0);
            if ui.add(edit).changed() {
                self.save();
            }
            if account::valid_username(&self.config.username) {
                let uuid = account::offline_uuid(&self.config.username);
                ui.label(RichText::new(format!("UUID: {uuid}")).color(p.on_surface_variant));
            } else {
                ui.label(
                    RichText::new("Ник: 3–16 символов, латиница, цифры и _").color(p.error),
                );
            }
        });

        card(ui, p, |ui| {
            ui.label(RichText::new("Сборка").strong());
            let mut chosen = None;
            egui::ComboBox::from_id_salt("home_instance")
                .width(260.0)
                .selected_text(self.config.selected_instance.as_str())
                .show_ui(ui, |ui| {
                    for i in &self.instances {
                        let active = i.name == self.config.selected_instance;
                        if ui.selectable_label(active, &i.name).clicked() {
                            chosen = Some(i.name.clone());
                        }
                    }
                });
            if let Some(name) = chosen {
                self.select_instance(name);
            }
            match self.selected() {
                Some(i) => {
                    ui.label(RichText::new(i.description()).color(p.on_surface_variant));
                }
                None => {
                    ui.label("Сборок пока нет — создайте её на вкладке «Инстансы».");
                }
            }
            if switch(ui, p, &mut self.config.performance, "Performance Mode") {
                self.apply_theme();
                self.save();
            }
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                let ready = !self.busy()
                    && self.selected().is_some()
                    && account::valid_username(&self.config.username);
                if filled_button(ui, p, "ИГРАТЬ", ready) {
                    self.play();
                }
                if self.game_running && ui.button("Остановить игру").clicked() {
                    if let Some(kill) = self.kill.take() {
                        let _ = kill.send(());
                    }
                }
            });
        });
    }
}
