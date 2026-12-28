use eframe::egui::{
    self, Color32, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle,
};
use std::path::PathBuf;
use std::sync::Arc;

pub const GOLD: Color32 = Color32::from_rgb(0xE6, 0xD3, 0x8A);
pub const INK: Color32 = Color32::from_rgb(0xE6, 0xEB, 0xF2);
pub const BG: Color32 = Color32::from_rgb(0x0B, 0x0D, 0x11);
pub const PANEL: Color32 = Color32::from_rgb(0x14, 0x18, 0x20);
pub const RAISED: Color32 = Color32::from_rgb(0x1C, 0x22, 0x2C);
pub const LINE: Color32 = Color32::from_rgb(0x34, 0x3C, 0x4A);
pub const MUTED: Color32 = Color32::from_rgb(0x8B, 0x95, 0xA6);
pub const BLOOD: Color32 = Color32::from_rgb(0xE0, 0x5B, 0x55);
pub const MOSS: Color32 = Color32::from_rgb(0x6E, 0xCB, 0x86);

pub fn display() -> FontFamily {
    FontFamily::Name("display".into())
}

pub fn bold() -> FontFamily {
    FontFamily::Name("bold".into())
}

fn load_font(fonts: &mut FontDefinitions, name: &str, candidates: &[PathBuf]) -> bool {
    for path in candidates {
        if let Ok(bytes) = std::fs::read(path) {
            fonts
                .font_data
                .insert(name.to_string(), Arc::new(FontData::from_owned(bytes)));
            return true;
        }
    }
    false
}

fn install_fonts(ctx: &egui::Context) {
    let windows = PathBuf::from(std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into()))
        .join("Fonts");
    let paths = |win: &[&str], linux: &[&str]| -> Vec<PathBuf> {
        let mut result: Vec<PathBuf> = win.iter().map(|name| windows.join(name)).collect();
        result.extend(linux.iter().map(PathBuf::from));
        result
    };
    let mut fonts = FontDefinitions::default();
    let fallback = fonts
        .families
        .get(&FontFamily::Proportional)
        .cloned()
        .unwrap_or_default();

    let ui = paths(
        &["segoeui.ttf"],
        &[
            "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        ],
    );
    let bold_fonts = paths(
        &["segoeuib.ttf"],
        &[
            "/usr/share/fonts/truetype/liberation/LiberationSans-Bold.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSans-Bold.ttf",
        ],
    );
    let serif = paths(
        &["pala.ttf", "georgia.ttf", "times.ttf"],
        &[
            "/usr/share/fonts/truetype/liberation/LiberationSerif-Regular.ttf",
            "/usr/share/fonts/truetype/dejavu/DejaVuSerif.ttf",
        ],
    );

    if load_font(&mut fonts, "ui", &ui) {
        fonts
            .families
            .entry(FontFamily::Proportional)
            .or_default()
            .insert(0, "ui".into());
    }
    for (name, family, candidates) in [("bold", bold(), bold_fonts), ("display", display(), serif)]
    {
        let mut list = Vec::new();
        if load_font(&mut fonts, name, &candidates) {
            list.push(name.to_string());
        }
        list.extend(fallback.iter().cloned());
        fonts.families.insert(family, list);
    }
    ctx.set_fonts(fonts);
}

pub fn panel(fill: Color32, margin: i8) -> egui::Frame {
    egui::Frame::new()
        .fill(fill)
        .inner_margin(egui::Margin::same(margin))
}

pub fn card(accent: Color32) -> egui::Frame {
    egui::Frame::new()
        .fill(PANEL)
        .stroke(Stroke::new(1.0, accent))
        .corner_radius(6)
        .inner_margin(egui::Margin::same(14))
}

pub fn heading(ui: &mut egui::Ui, text: impl Into<String>, size: f32) -> egui::Response {
    ui.label(
        egui::RichText::new(text.into())
            .family(display())
            .size(size)
            .color(GOLD),
    )
}

pub fn apply(ctx: &egui::Context) {
    install_fonts(ctx);
    let mut style = (*ctx.global_style()).clone();
    style.visuals = egui::Visuals::dark();
    style.visuals.dark_mode = true;
    style.visuals.override_text_color = Some(INK);
    style.visuals.panel_fill = PANEL;
    style.visuals.window_fill = PANEL;
    style.visuals.extreme_bg_color = BG;
    style.visuals.faint_bg_color = RAISED;
    style.visuals.window_stroke = Stroke::new(1.0, LINE);
    style.visuals.hyperlink_color = GOLD;
    style.visuals.selection.bg_fill = Color32::from_rgb(0x45, 0x40, 0x2B);
    style.visuals.selection.stroke = Stroke::new(1.0, GOLD);

    let widgets = &mut style.visuals.widgets;
    for widget in [
        &mut widgets.noninteractive,
        &mut widgets.inactive,
        &mut widgets.hovered,
        &mut widgets.active,
        &mut widgets.open,
    ] {
        widget.corner_radius = egui::CornerRadius::same(4);
        widget.fg_stroke = Stroke::new(1.0, INK);
    }
    widgets.noninteractive.bg_stroke = Stroke::new(1.0, LINE);
    widgets.inactive.bg_fill = RAISED;
    widgets.inactive.weak_bg_fill = RAISED;
    widgets.inactive.bg_stroke = Stroke::new(1.0, LINE);
    widgets.hovered.bg_fill = Color32::from_rgb(0x28, 0x30, 0x3D);
    widgets.hovered.weak_bg_fill = Color32::from_rgb(0x28, 0x30, 0x3D);
    widgets.hovered.bg_stroke = Stroke::new(1.0, Color32::from_rgb(0x9A, 0x8D, 0x58));
    widgets.active.bg_fill = Color32::from_rgb(0x45, 0x40, 0x2B);
    widgets.active.weak_bg_fill = Color32::from_rgb(0x45, 0x40, 0x2B);
    widgets.active.bg_stroke = Stroke::new(1.0, GOLD);

    style.spacing.item_spacing = egui::vec2(8.0, 7.0);
    style.spacing.button_padding = egui::vec2(10.0, 5.0);
    style.spacing.interact_size.y = 26.0;
    style.spacing.indent = 14.0;
    style
        .text_styles
        .insert(TextStyle::Heading, FontId::new(20.0, display()));
    style
        .text_styles
        .insert(TextStyle::Body, FontId::proportional(14.5));
    style
        .text_styles
        .insert(TextStyle::Button, FontId::proportional(13.5));
    style
        .text_styles
        .insert(TextStyle::Small, FontId::proportional(12.0));
    ctx.set_global_style(style);
}
