use eframe::egui::{self, Color32, CornerRadius, Stroke, Theme, Visuals};

use crate::color::{self, Seed};

/// Цветовые роли Material Design 3.
#[derive(Clone, Copy)]
pub struct Palette {
    pub primary: Color32,
    pub on_primary: Color32,
    pub surface: Color32,
    pub surface_container: Color32,
    pub secondary_container: Color32,
    pub on_secondary_container: Color32,
    pub on_surface: Color32,
    pub on_surface_variant: Color32,
    pub outline: Color32,
    pub error: Color32,
}

const fn rgb(hex: u32) -> Color32 {
    Color32::from_rgb((hex >> 16) as u8, (hex >> 8) as u8, hex as u8)
}

impl Palette {
    /// Без `seed` — базовая фиолетовая тема M3.
    pub fn new(dark: bool, seed: Option<Seed>) -> Self {
        let base = Self::baseline(dark);
        let Some(seed) = seed else { return base };
        let scale = (seed.chroma / 30.0).clamp(0.0, 1.0);
        let make = |chroma: f32, tone: f32| {
            let [r, g, b] = color::tone(seed.hue, chroma * scale, tone);
            Color32::from_rgb(r, g, b)
        };
        let pick = |d: f32, l: f32| if dark { d } else { l };
        Self {
            primary: make(48.0, pick(80.0, 40.0)),
            on_primary: make(48.0, pick(20.0, 100.0)),
            surface: make(5.0, pick(6.0, 98.0)),
            surface_container: make(7.0, pick(12.0, 94.0)),
            secondary_container: make(18.0, pick(30.0, 90.0)),
            on_secondary_container: make(18.0, pick(90.0, 10.0)),
            on_surface: make(5.0, pick(90.0, 10.0)),
            on_surface_variant: make(9.0, pick(80.0, 30.0)),
            outline: make(9.0, pick(60.0, 50.0)),
            error: base.error,
        }
    }

    const fn baseline(dark: bool) -> Self {
        if dark {
            Self {
                primary: rgb(0xD0BCFF),
                on_primary: rgb(0x381E72),
                surface: rgb(0x141218),
                surface_container: rgb(0x211F26),
                secondary_container: rgb(0x4A4458),
                on_secondary_container: rgb(0xE8DEF8),
                on_surface: rgb(0xE6E0E9),
                on_surface_variant: rgb(0xCAC4D0),
                outline: rgb(0x938F99),
                error: rgb(0xF2B8B5),
            }
        } else {
            Self {
                primary: rgb(0x6750A4),
                on_primary: rgb(0xFFFFFF),
                surface: rgb(0xFEF7FF),
                surface_container: rgb(0xF3EDF7),
                secondary_container: rgb(0xE8DEF8),
                on_secondary_container: rgb(0x1D192B),
                on_surface: rgb(0x1D1B20),
                on_surface_variant: rgb(0x49454F),
                outline: rgb(0x79747E),
                error: rgb(0xB3261E),
            }
        }
    }
}

pub fn apply(ctx: &egui::Context, p: Palette, dark: bool, performance: bool) {
    let (theme, mut v) = if dark {
        (Theme::Dark, Visuals::dark())
    } else {
        (Theme::Light, Visuals::light())
    };
    v.panel_fill = p.surface;
    v.window_fill = p.surface_container;
    v.extreme_bg_color = p.surface;
    v.hyperlink_color = p.primary;
    v.error_fg_color = p.error;
    v.selection.bg_fill = p.secondary_container;
    v.selection.stroke = Stroke::new(1.0, p.on_secondary_container);
    let w = &mut v.widgets;
    for state in [
        &mut w.noninteractive,
        &mut w.inactive,
        &mut w.hovered,
        &mut w.active,
        &mut w.open,
    ] {
        state.corner_radius = CornerRadius::same(12);
        state.fg_stroke.color = p.on_surface;
        state.bg_fill = p.secondary_container;
        state.weak_bg_fill = p.secondary_container;
    }
    w.noninteractive.bg_stroke = Stroke::new(1.0, p.outline.gamma_multiply(0.4));
    w.inactive.bg_stroke = Stroke::new(1.0, p.outline.gamma_multiply(0.6));
    w.hovered.bg_stroke = Stroke::new(1.0, p.primary);
    w.active.bg_stroke = Stroke::new(2.0, p.primary);
    ctx.set_theme(theme);
    ctx.set_visuals_of(theme, v);
    ctx.all_styles_mut(|style| {
        style.animation_time = if performance { 0.0 } else { 0.18 };
        style.spacing.item_spacing = egui::vec2(10.0, 10.0);
        style.spacing.button_padding = egui::vec2(14.0, 7.0);
        style.spacing.interact_size.y = 30.0;
        style.spacing.slider_width = 280.0;
    });
}
