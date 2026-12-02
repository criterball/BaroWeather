//! The seven palettes from the Android app (res/values/styles.xml).

use eframe::egui::{self, Color32, Stroke};

#[derive(Clone, Copy)]
pub struct Palette {
    pub background: Color32,
    pub surface: Color32,
    pub surface_raised: Color32,
    pub divider: Color32,
    pub text: Color32,
    pub text2: Color32,
    pub accent: Color32,
    pub warm: Color32,
    pub alert: Color32,
    pub alert_deep: Color32,
    pub ok: Color32,
    pub dark: bool,
}

pub const NAMES: [&str; 7] = ["Dark", "Light", "High contrast dark", "High contrast light", "Blue high contrast", "Navy high contrast", "Matrix green high contrast"];

const fn hex(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

#[allow(clippy::too_many_arguments)]
const fn p(bg: u32, s: u32, sr: u32, d: u32, t: u32, t2: u32, a: u32, w: u32, al: u32, ad: u32, ok: u32, dark: bool) -> Palette {
    Palette { background: hex(bg), surface: hex(s), surface_raised: hex(sr), divider: hex(d), text: hex(t), text2: hex(t2), accent: hex(a), warm: hex(w), alert: hex(al), alert_deep: hex(ad), ok: hex(ok), dark }
}

pub fn palette(i: usize) -> Palette {
    match i {
        1 => p(0xF3F7FB, 0xFFFFFF, 0xEAF2F8, 0xD6E2EC, 0x0B2033, 0x546B80, 0x0277BD, 0xFFB454, 0xC5221F, 0x7F1410, 0x2E7D5B, false),
        2 => p(0x000000, 0x0A0A0A, 0x1C1C1C, 0xFFFFFF, 0xFFFFFF, 0xE0E0E0, 0xFFE082, 0xFFD180, 0xC62828, 0x7F0000, 0x69F0AE, true),
        3 => p(0xFFFFFF, 0xFFFFFF, 0xEFEFEF, 0x000000, 0x000000, 0x212121, 0x0000EE, 0x7A3E00, 0xB00020, 0x7F0000, 0x005B2B, false),
        4 => p(0x001A33, 0x003366, 0x004080, 0x66B2FF, 0xFFFFFF, 0xD6E8FF, 0x66F0FF, 0xFFD180, 0xFF5252, 0x8E0000, 0x69F0AE, true),
        5 => p(0x000A1F, 0x061A3A, 0x0C2750, 0x4D90FE, 0xFFFFFF, 0xCFE0FF, 0x8AB4FF, 0xFFC45E, 0xFF5252, 0x7A0000, 0x64FFDA, true),
        6 => p(0x000000, 0x00120A, 0x002A12, 0x00FF66, 0x00FF66, 0xB6FFB6, 0xCCFF33, 0xFFC400, 0xFF3B30, 0x7A0000, 0x00FF66, true),
        _ => p(0x071426, 0x0E2138, 0x132C48, 0x24415F, 0xF5F8FF, 0xA8BDD4, 0x45D6E6, 0xFFB454, 0xD93025, 0x7F1410, 0x2E7D5B, true),
    }
}

pub fn apply(ctx: &egui::Context, c: &Palette) {
    let mut v = if c.dark { egui::Visuals::dark() } else { egui::Visuals::light() };
    v.panel_fill = c.background;
    v.window_fill = c.surface;
    v.extreme_bg_color = c.surface_raised;
    v.faint_bg_color = c.surface;
    v.override_text_color = Some(c.text);
    v.hyperlink_color = c.accent;
    v.selection.bg_fill = c.accent.gamma_multiply(0.35);
    v.selection.stroke = Stroke::new(1.0_f32, c.text);
    v.window_stroke = Stroke::new(1.0_f32, c.divider);
    for w in [&mut v.widgets.noninteractive, &mut v.widgets.inactive, &mut v.widgets.hovered, &mut v.widgets.active, &mut v.widgets.open] {
        w.bg_fill = c.surface_raised;
        w.weak_bg_fill = c.surface_raised;
        w.fg_stroke = Stroke::new(1.0_f32, c.text);
        w.bg_stroke = Stroke::new(1.0_f32, c.divider);
        w.corner_radius = egui::CornerRadius::same(8);
    }
    v.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, c.accent);
    v.widgets.active.bg_stroke = Stroke::new(1.5_f32, c.accent);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, c.text);
    ctx.set_visuals(v);
}
