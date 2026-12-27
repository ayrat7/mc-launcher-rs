use eframe::egui::{self, RichText};

use super::widgets::{card, filled_button, heading};
use crate::app::App;

impl App {
    pub(super) fn instances_tab(&mut self, ui: &mut egui::Ui) {
        let p = self.palette();
        heading(ui, p, "Инстансы");

        card(ui, p, |ui| {
            ui.label(RichText::new("Новая сборка").strong());
            ui.add(
                egui::TextEdit::singleline(&mut self.new_name)
                    .hint_text("Название")
                    .desired_width(300.0),
            );
            ui.horizontal(|ui| {
                ui.checkbox(&mut self.show_snapshots, "Снапшоты");
                ui.checkbox(&mut self.show_old, "Старые версии");
                if self.versions.is_empty() && ui.button("Обновить список").clicked() {
                    self.load_versions();
                }
            });
            egui::ComboBox::from_id_salt("new_version")
                .width(300.0)
                .height(300.0)
                .selected_text(self.new_version.as_str())
                .show_ui(ui, |ui| {
                    let (snapshots, old) = (self.show_snapshots, self.show_old);
                    for v in self.versions.iter().filter(|v| match v.kind.as_str() {
                        "release" => true,
                        "snapshot" => snapshots,
                        _ => old,
                    }) {
                        ui.selectable_value(&mut self.new_version, v.id.clone(), &v.id);
                    }
                });
            ui.horizontal(|ui| {
                ui.radio_value(&mut self.new_fabric, false, "Vanilla");
                ui.radio_value(&mut self.new_fabric, true, "Fabric");
            });
            if self.new_fabric && !self.new_version.is_empty() {
                if self.loaders_for != self.new_version {
                    self.load_loaders();
                }
                ui.horizontal(|ui| {
                    ui.label("Загрузчик:");
                    egui::ComboBox::from_id_salt("loader")
                        .width(180.0)
                        .selected_text(self.new_loader.as_str())
                        .show_ui(ui, |ui| {
                            for v in &self.loaders {
                                ui.selectable_value(&mut self.new_loader, v.clone(), v);
                            }
                        });
                    if self.loaders.is_empty() && ui.button("Повторить").clicked() {
                        self.load_loaders();
                    }
                });
            }
            let ready = !self.new_name.trim().is_empty()
                && !self.new_version.is_empty()
                && (!self.new_fabric || !self.new_loader.is_empty());
            if filled_button(ui, p, "Создать", ready) {
                self.create_instance();
            }
        });

        let (mut select, mut delete) = (None, None);
        // До цикла: внутри замыкания `self.busy()` заимствовал бы весь `self`.
        let busy = self.busy();
        for i in &self.instances {
            card(ui, p, |ui| {
                ui.label(RichText::new(&i.name).size(18.0).strong());
                ui.label(RichText::new(i.description()).color(p.on_surface_variant));
                ui.horizontal(|ui| {
                    let active = i.name == self.config.selected_instance;
                    if ui.selectable_label(active, "Выбрать").clicked() {
                        select = Some(i.name.clone());
                    }
                    if ui.button("Открыть папку").clicked() {
                        let dir = i.dir(&self.config.game_dir);
                        let _ = std::process::Command::new("explorer").arg(dir).spawn();
                    }
                    if self.confirm_delete.as_deref() == Some(i.name.as_str()) {
                        ui.label(RichText::new("Удалить вместе с мирами?").color(p.error));
                        if ui.button("Да, удалить").clicked() {
                            delete = Some(i.name.clone());
                        }
                        if ui.button("Нет").clicked() {
                            self.confirm_delete = None;
                        }
                    } else if ui
                        .add_enabled(!busy, egui::Button::new("Удалить"))
                        .clicked()
                    {
                        self.confirm_delete = Some(i.name.clone());
                    }
                });
            });
        }
        if let Some(name) = select {
            self.select_instance(name);
        }
        if let Some(name) = delete {
            self.confirm_delete = None;
            if !self.busy() {
                self.delete_instance(&name);
            }
        }
    }
}
