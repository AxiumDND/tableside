use eframe::egui::{self, Color32, FontId, TextStyle};

pub const GOLD: Color32 = Color32::from_rgb(0xE0, 0xC3, 0x6A);
pub const INK: Color32 = Color32::from_rgb(0xF3, 0xE6, 0xC8);
pub const BG: Color32 = Color32::from_rgb(0x14, 0x0F, 0x0C);
pub const PANEL: Color32 = Color32::from_rgb(0x1E, 0x16, 0x12);
pub const RAISED: Color32 = Color32::from_rgb(0x2A, 0x20, 0x18);

pub fn apply(ctx: &egui::Context) {
    let mut style = (*ctx.global_style()).clone();
    style.visuals.dark_mode = true;
    style.visuals.override_text_color = Some(INK);
    style.visuals.panel_fill = PANEL;
    style.visuals.window_fill = BG;
    style.visuals.extreme_bg_color = BG;
    style.visuals.widgets.inactive.bg_fill = RAISED;
    style.visuals.widgets.hovered.bg_fill = Color32::from_rgb(0x3A, 0x2C, 0x20);
    style.visuals.selection.bg_fill = Color32::from_rgb(0x6A, 0x4E, 0x1E);
    style.text_styles.insert(TextStyle::Heading, FontId::proportional(22.0));
    style.text_styles.insert(TextStyle::Body, FontId::proportional(15.0));
    ctx.set_global_style(style);
}
