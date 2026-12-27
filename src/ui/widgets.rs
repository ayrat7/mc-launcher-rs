use eframe::egui::{
    Align2, Button, Color32, CornerRadius, FontId, Frame, Margin, Pos2, Rect, RichText,
    Sense, Shape, Stroke, Ui, vec2,
};

use crate::{app::Tab, theme::Palette};

pub fn card(ui: &mut Ui, p: Palette, content: impl FnOnce(&mut Ui)) {
    Frame::new()
        .fill(p.surface_container)
        .corner_radius(CornerRadius::same(16))
        .inner_margin(Margin::same(16))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            content(ui);
        });
}

pub fn heading(ui: &mut Ui, p: Palette, text: &str) {
    ui.label(RichText::new(text).size(24.0).color(p.on_surface));
}

pub fn filled_button(ui: &mut Ui, p: Palette, text: &str, enabled: bool) -> bool {
    let button = Button::new(RichText::new(text).size(16.0).color(p.on_primary))
        .fill(p.primary)
        .corner_radius(CornerRadius::same(20))
        .min_size(vec2(140.0, 40.0));
    ui.add_enabled(enabled, button).clicked()
}

pub fn linear_progress(ui: &mut Ui, p: Palette, fraction: Option<f32>) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 6.0), Sense::hover());
    let radius = CornerRadius::same(3);
    ui.painter()
        .rect_filled(rect, radius, p.secondary_container);
    let (start, end) = match fraction {
        Some(f) => (0.0, f.clamp(0.0, 1.0)),
        None => {
            ui.ctx().request_repaint();
            let t = (ui.input(|i| i.time) * 0.7).fract() as f32;
            let head = t * 1.35;
            ((head - 0.35).max(0.0), head.min(1.0))
        }
    };
    let bar = Rect::from_min_max(
        Pos2::new(rect.left() + rect.width() * start, rect.top()),
        Pos2::new(rect.left() + rect.width() * end, rect.bottom()),
    );
    ui.painter().rect_filled(bar, radius, p.primary);
}

/// Значки рисуются фигурами, чтобы не зависеть от шрифтов с эмодзи.
fn icon(ui: &Ui, tab: Tab, c: Pos2, color: Color32) {
    let painter = ui.painter();
    let stroke = Stroke::new(2.0, color);
    let at = |x: f32, y: f32| c + vec2(x, y);
    match tab {
        Tab::Home => {
            painter.add(Shape::convex_polygon(
                vec![at(-6.0, -8.0), at(8.0, 0.0), at(-6.0, 8.0)],
                color,
                Stroke::NONE,
            ));
        }
        Tab::Instances => {
            for (x, y) in [(-4.5, -4.5), (4.5, -4.5), (-4.5, 4.5), (4.5, 4.5)] {
                let r = Rect::from_center_size(at(x, y), vec2(7.0, 7.0));
                painter.rect_filled(r, CornerRadius::same(2), color);
            }
        }
        Tab::Mods => {
            let r = Rect::from_center_size(at(-1.0, 2.0), vec2(13.0, 13.0));
            painter.rect_filled(r, CornerRadius::same(2), color);
            painter.circle_filled(at(-1.0, -5.0), 3.5, color);
            painter.circle_filled(at(6.0, 2.0), 3.5, color);
        }
        Tab::Settings => {
            painter.circle_stroke(c, 5.0, stroke);
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::TAU / 8.0;
                let d = vec2(a.cos(), a.sin());
                painter.line_segment([c + d * 6.0, c + d * 9.0], stroke);
            }
        }
        Tab::Logs => {
            for y in [-6.0, 0.0, 6.0] {
                painter.line_segment([at(-8.0, y), at(8.0, y)], stroke);
            }
        }
    }
}

pub fn rail_item(ui: &mut Ui, p: Palette, tab: Tab, label: &str, selected: bool) -> bool {
    let (rect, response) = ui.allocate_exact_size(vec2(80.0, 56.0), Sense::click());
    let pill = Rect::from_center_size(rect.center_top() + vec2(0.0, 18.0), vec2(56.0, 32.0));
    if selected || response.hovered() {
        let fill = if selected {
            p.secondary_container
        } else {
            p.secondary_container.gamma_multiply(0.5)
        };
        ui.painter().rect_filled(pill, CornerRadius::same(16), fill);
    }
    let color = if selected {
        p.on_secondary_container
    } else {
        p.on_surface_variant
    };
    icon(ui, tab, pill.center(), color);
    ui.painter().text(
        rect.center_bottom() - vec2(0.0, 10.0),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(12.0),
        color,
    );
    response.clicked()
}
