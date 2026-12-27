use eframe::egui::{self, RichText, TextStyle, TextWrapMode};

use super::widgets::heading;
use crate::app::App;

impl App {
    pub(super) fn logs_tab(&mut self, ui: &mut egui::Ui) {
        let p = self.palette();
        heading(ui, p, "Логи");
        ui.horizontal(|ui| {
            if ui.button("Копировать всё").clicked() {
                let text = self.logs.iter().cloned().collect::<Vec<_>>().join("\n");
                ui.ctx().copy_text(text);
            }
            if ui.button("Очистить").clicked() {
                self.logs.clear();
            }
        });
        let height = ui.text_style_height(&TextStyle::Monospace);
        egui::ScrollArea::both()
            .auto_shrink([false, false])
            .stick_to_bottom(true)
            .show_rows(ui, height, self.logs.len(), |ui, range| {
                for line in self.logs.range(range) {
                    ui.add(
                        egui::Label::new(RichText::new(line).monospace())
                            .wrap_mode(TextWrapMode::Extend),
                    );
                }
            });
    }
}
