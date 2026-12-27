mod home;
mod instances;
mod logs;
mod mods;
mod settings;
pub mod widgets;

use eframe::egui::{self, Frame, Margin, RichText};

use crate::app::{App, Tab};

impl App {
    pub fn draw(&mut self, ctx: &egui::Context) {
        let p = self.palette();
        egui::SidePanel::left("rail")
            .exact_width(96.0)
            .resizable(false)
            .frame(Frame::new().fill(p.surface_container).inner_margin(Margin::same(8)))
            .show(ctx, |ui| {
                ui.add_space(8.0);
                for (tab, label) in [
                    (Tab::Home, "Главная"),
                    (Tab::Instances, "Инстансы"),
                    (Tab::Mods, "Моды"),
                    (Tab::Settings, "Настройки"),
                    (Tab::Logs, "Логи"),
                ] {
                    if widgets::rail_item(ui, p, tab, label, self.tab == tab) {
                        self.tab = tab;
                    }
                }
            });

        egui::TopBottomPanel::bottom("status")
            .frame(Frame::new().fill(p.surface_container).inner_margin(Margin::same(12)))
            .show(ctx, |ui| self.status_bar(ui));

        egui::CentralPanel::default()
            .frame(Frame::new().fill(p.surface).inner_margin(Margin::same(20)))
            .show(ctx, |ui| {
                if let Some(error) = self.error.clone() {
                    widgets::card(ui, p, |ui| {
                        ui.label(RichText::new(error).color(p.error));
                        if ui.button("Закрыть").clicked() {
                            self.error = None;
                        }
                    });
                }
                if self.tab == Tab::Logs {
                    self.logs_tab(ui);
                    return;
                }
                egui::ScrollArea::vertical()
                    .auto_shrink([false, false])
                    .show(ui, |ui| match self.tab {
                        Tab::Home => self.home_tab(ui),
                        Tab::Instances => self.instances_tab(ui),
                        Tab::Mods => self.mods_tab(ui),
                        Tab::Settings => self.settings_tab(ui),
                        Tab::Logs => {}
                    });
            });
    }

    fn status_bar(&mut self, ui: &mut egui::Ui) {
        let p = self.palette();
        if self.job.is_none() {
            ui.label(RichText::new(&self.status).color(p.on_surface_variant));
            return;
        }
        let (stage, done, total) = self
            .progress
            .clone()
            .unwrap_or_else(|| ("Подготовка".into(), 0, 0));
        ui.horizontal(|ui| {
            if total > 1 {
                ui.label(format!("{stage}: {done} / {total}"));
            } else {
                ui.label(stage);
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Отмена").clicked() {
                    self.cancel_job();
                }
            });
        });
        // Для одиночных операций показывается неопределённый индикатор.
        let fraction = (total > 1).then(|| done as f32 / total as f32);
        widgets::linear_progress(ui, p, fraction);
    }
}
