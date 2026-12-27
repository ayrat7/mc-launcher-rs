use eframe::egui::{
    Align2, Color32, CornerRadius, FontId, Frame, Margin, Pos2, Rect, RichText, Sense, Shape,
    Stroke, StrokeKind, Ui, WidgetInfo, WidgetType, vec2,
};

use super::motion;
use crate::{app::Tab, theme::Palette};

pub fn mix(a: Color32, b: Color32, t: f32) -> Color32 {
    let t = t.clamp(0.0, 1.0);
    let c = |x: u8, y: u8| (x as f32 + (y as f32 - x as f32) * t).round() as u8;
    Color32::from_rgb(c(a.r(), b.r()), c(a.g(), b.g()), c(a.b(), b.b()))
}

pub fn card(ui: &mut Ui, p: Palette, content: impl FnOnce(&mut Ui)) {
    motion::enter(ui, |ui| {
        Frame::new()
            .fill(p.surface_container)
            .corner_radius(CornerRadius::same(20))
            .inner_margin(Margin::same(16))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                content(ui);
            });
    });
}

pub fn heading(ui: &mut Ui, p: Palette, text: &str) {
    motion::enter(ui, |ui| {
        ui.label(RichText::new(text).size(28.0).color(p.on_surface));
    });
}

/// Кнопка M3: при нажатии меняет форму и пускает ripple.
pub fn filled_button(ui: &mut Ui, p: Palette, text: &str, enabled: bool) -> bool {
    let color = if enabled {
        p.on_primary
    } else {
        p.on_surface_variant
    };
    let galley = ui
        .painter()
        .layout_no_wrap(text.to_string(), FontId::proportional(16.0), color);
    let size = vec2((galley.size().x + 40.0).max(140.0), 40.0);
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(size, sense);
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, text));
    let time = motion::duration(ui.ctx(), 0.15);
    let hover = ui.ctx().animate_bool_with_time(
        response.id.with("hover"),
        enabled && (response.hovered() || response.has_focus()),
        time,
    );
    let press = ui.ctx().animate_bool_with_time(
        response.id.with("press"),
        enabled && response.is_pointer_button_down_on(),
        time,
    );
    let fill = if enabled {
        mix(p.primary, p.on_primary, 0.12 * hover)
    } else {
        p.secondary_container
    };
    let radius = CornerRadius::same((20.0 - 10.0 * press) as u8);
    ui.painter().rect_filled(rect, radius, fill);
    motion::ripple(ui, &response, rect, p.on_primary);
    ui.painter()
        .galley(rect.center() - galley.size() * 0.5, galley, color);
    enabled && response.clicked()
}

/// Переключатель M3. Возвращает true, если значение изменилось.
pub fn switch(ui: &mut Ui, p: Palette, value: &mut bool, label: &str) -> bool {
    let mut changed = false;
    ui.horizontal(|ui| {
        let (rect, response) = ui.allocate_exact_size(vec2(52.0, 32.0), Sense::click());
        if response.clicked() {
            *value = !*value;
            changed = true;
        }
        response.widget_info(|| WidgetInfo::selected(WidgetType::Checkbox, true, *value, label));
        let time = motion::duration(ui.ctx(), 0.2);
        let t = ui.ctx().animate_bool_with_time(response.id, *value, time);
        let t = motion::ease_out(t);
        let radius = CornerRadius::same(16);
        ui.painter()
            .rect_filled(rect, radius, mix(p.surface, p.primary, t));
        let border = mix(p.outline, p.primary, t);
        ui.painter()
            .rect_stroke(rect, radius, Stroke::new(2.0, border), StrokeKind::Inside);
        let x = rect.left() + 16.0 + 20.0 * t;
        ui.painter().circle_filled(
            Pos2::new(x, rect.center().y),
            8.0 + 4.0 * t,
            mix(p.outline, p.on_primary, t),
        );
        ui.label(label);
    });
    changed
}

/// Волнистый индикатор M3; в Performance Mode — обычная полоса.
pub fn linear_progress(ui: &mut Ui, p: Palette, fraction: Option<f32>) {
    let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), 12.0), Sense::hover());
    let animated = motion::enabled(ui.ctx());
    let y = rect.center().y;
    let (start, end) = match fraction {
        Some(f) => {
            let time = motion::duration(ui.ctx(), 0.3);
            let id = ui.id().with("progress");
            let f = ui
                .ctx()
                .animate_value_with_time(id, f.clamp(0.0, 1.0), time);
            (0.0, f)
        }
        None if animated => {
            let head = (ui.input(|i| i.time) * 0.7).fract() as f32 * 1.35;
            ((head - 0.35).max(0.0), head.min(1.0))
        }
        None => (0.0, 0.3),
    };
    let x = |f: f32| rect.left() + rect.width() * f;
    ui.painter().line_segment(
        [Pos2::new(rect.left(), y), Pos2::new(rect.right(), y)],
        Stroke::new(4.0, p.secondary_container),
    );
    let stroke = Stroke::new(4.0, p.primary);
    if !animated {
        ui.painter()
            .line_segment([Pos2::new(x(start), y), Pos2::new(x(end), y)], stroke);
        return;
    }
    ui.ctx().request_repaint();
    let phase = (ui.input(|i| i.time) * 8.0 % std::f64::consts::TAU) as f32;
    let mut points = Vec::new();
    let mut at = x(start);
    while at < x(end) {
        points.push(Pos2::new(at, y + 3.0 * (at * 0.22 - phase).sin()));
        at += 3.0;
    }
    ui.painter().add(Shape::line(points, stroke));
}

/// Вращающаяся «морфящаяся» фигура вместо спиннера.
pub fn loading(ui: &mut Ui, p: Palette) {
    if !motion::enabled(ui.ctx()) {
        ui.label("Поиск…");
        return;
    }
    let (rect, _) = ui.allocate_exact_size(vec2(28.0, 28.0), Sense::hover());
    let time = ui.input(|i| i.time) % 1000.0;
    let morph = (time * 2.5).sin() as f32 * 2.5;
    let points = (0..48)
        .map(|i| {
            let a = i as f32 / 48.0 * std::f32::consts::TAU;
            let r = 10.0 + morph * (5.0 * a).cos();
            let turned = a + (time * 3.0) as f32;
            rect.center() + vec2(turned.cos(), turned.sin()) * r
        })
        .collect();
    ui.painter()
        .add(Shape::closed_line(points, Stroke::new(3.0, p.primary)));
    ui.ctx().request_repaint();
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
    let time = motion::duration(ui.ctx(), 0.25);
    let on = ui
        .ctx()
        .animate_bool_with_time(response.id.with("on"), selected, time);
    let hover = ui
        .ctx()
        .animate_bool_with_time(response.id.with("hover"), response.hovered(), time);
    let center = rect.center_top() + vec2(0.0, 18.0);
    let pill = Rect::from_center_size(center, vec2(56.0, 32.0));
    let radius = CornerRadius::same(16);
    if hover > 0.0 && !selected {
        let fill = p.secondary_container.gamma_multiply(0.5 * hover);
        ui.painter().rect_filled(pill, radius, fill);
    }
    if on > 0.0 {
        let width = 24.0 + 32.0 * motion::ease_out(on);
        let grown = Rect::from_center_size(center, vec2(width, 32.0));
        let fill = p.secondary_container.gamma_multiply(on);
        ui.painter().rect_filled(grown, radius, fill);
    }
    motion::ripple(ui, &response, pill, p.on_secondary_container);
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
