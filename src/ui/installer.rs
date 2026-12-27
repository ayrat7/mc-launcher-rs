use eframe::egui::{self, Frame, Margin, RichText};

use super::widgets::{card, filled_button, heading, linear_progress, switch};
use crate::app::App;

impl App {
    pub(super) fn installer_screen(&mut self, ctx: &egui::Context) {
        let p = self.palette();
        egui::CentralPanel::default()
            .frame(Frame::new().fill(p.surface).inner_margin(Margin::same(48)))
            .show(ctx, |ui| {
                self.animate_from(0.0);
                heading(ui, p, "Установка MC Launcher");
                if let Some(error) = &self.error {
                    ui.label(RichText::new(error).color(p.error));
                }
                card(ui, p, |ui| {
                    ui.label(RichText::new("Папка установки").strong());
                    ui.add(
                        egui::TextEdit::singleline(&mut self.install_dir)
                            .desired_width(f32::INFINITY),
                    );
                    ui.horizontal(|ui| {
                        if ui.button("Выбрать…").clicked() {
                            if let Some(dir) = rfd::FileDialog::new().pick_folder() {
                                self.install_dir =
                                    dir.join("MC Launcher").display().to_string();
                            }
                        }
                        if ui.button("По умолчанию").clicked() {
                            self.install_dir =
                                crate::installer::default_dir().display().to_string();
                        }
                    });
                    switch(ui, p, &mut self.install_start_menu, "Ярлык в меню «Пуск»");
                    switch(ui, p, &mut self.install_desktop, "Ярлык на рабочем столе");
                });
                if self.installing {
                    linear_progress(ui, p, None);
                }
                ui.horizontal(|ui| {
                    if filled_button(ui, p, "Установить", !self.installing) {
                        self.run_installer();
                    }
                    let skip = egui::Button::new("Без установки");
                    if ui.add_enabled(!self.installing, skip).clicked() {
                        self.show_installer = false;
                        self.error = None;
                        self.config.install_skipped = true;
                        self.save();
                    }
                });
            });
    }
}
