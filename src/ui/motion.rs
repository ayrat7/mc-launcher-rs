//! Анимации появления и ripple. В Performance Mode всё отключается.

use eframe::egui::{Color32, Context, Id, Rect, Response, Ui};

#[derive(Clone, Copy)]
struct Motion {
    elapsed: f32,
    index: u32,
    on: bool,
}

fn key() -> Id {
    Id::new("motion")
}

/// Начинает каскад: следующие карточки появляются по очереди.
pub fn begin(ctx: &Context, elapsed: f32, on: bool) {
    let motion = Motion {
        elapsed,
        index: 0,
        on,
    };
    ctx.data_mut(|d| d.insert_temp(key(), motion));
}

pub fn enabled(ctx: &Context) -> bool {
    ctx.data_mut(|d| d.get_temp::<Motion>(key()))
        .is_some_and(|m| m.on)
}

pub fn duration(ctx: &Context, seconds: f32) -> f32 {
    if enabled(ctx) { seconds } else { 0.0 }
}

pub fn ease_out(t: f32) -> f32 {
    1.0 - (1.0 - t).powi(3)
}

pub fn enter(ui: &mut Ui, content: impl FnOnce(&mut Ui)) {
    let motion = ui.ctx().data_mut(|d| d.get_temp::<Motion>(key()));
    let Some(mut motion) = motion.filter(|m| m.on) else {
        content(ui);
        return;
    };
    let delay = motion.index.min(8) as f32 * 0.045;
    motion.index += 1;
    ui.ctx().data_mut(|d| d.insert_temp(key(), motion));
    let t = ((motion.elapsed - delay) / 0.32).clamp(0.0, 1.0);
    ui.scope(|ui| {
        if t < 1.0 {
            ui.ctx().request_repaint();
            ui.set_opacity(ease_out(t));
            ui.add_space((1.0 - ease_out(t)) * 18.0);
        }
        content(ui);
    });
}

/// Расходящийся круг от точки нажатия.
pub fn ripple(ui: &Ui, response: &Response, area: Rect, color: Color32) {
    const TIME: f64 = 0.45;
    if !enabled(ui.ctx()) {
        return;
    }
    let id = response.id.with("ripple");
    let now = ui.input(|i| i.time);
    if response.clicked() {
        let origin = response.interact_pointer_pos().unwrap_or(area.center());
        ui.ctx().data_mut(|d| d.insert_temp(id, (origin, now)));
    }
    let Some((origin, start)) = ui
        .ctx()
        .data_mut(|d| d.get_temp::<(eframe::egui::Pos2, f64)>(id))
    else {
        return;
    };
    let t = ((now - start) / TIME) as f32;
    if t < 1.0 {
        let radius = ease_out(t.max(0.0)) * area.size().length();
        ui.painter()
            .with_clip_rect(area.intersect(ui.clip_rect()))
            .circle_filled(origin, radius, color.gamma_multiply(0.25 * (1.0 - t)));
        ui.ctx().request_repaint();
    }
}
