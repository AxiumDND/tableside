use eframe::egui::{
    self, Color32, FontData, FontDefinitions, FontFamily, FontId, Stroke, TextStyle,
};
use std::path::PathBuf;
use std::sync::Arc;

use std::sync::atomic::{AtomicUsize, Ordering};

const fn rgb(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}

static ACTIVE: AtomicUsize = AtomicUsize::new(0);

const PALETTES: [(&str, [Color32; 9]); 6] = [
    (
        "classic",
        [
            rgb(0xE6D38A),
            rgb(0xE6EBF2),
            rgb(0x0B0D11),
            rgb(0x141820),
            rgb(0x1C222C),
            rgb(0x343C4A),
            rgb(0x8B95A6),
            rgb(0xE05B55),
            rgb(0x6ECB86),
        ],
    ),
    (
        "light",
        [
            rgb(0x8a6d28),
            rgb(0x2a2418),
            rgb(0xf4efe4),
            rgb(0xebe4d4),
            rgb(0xe0d7c4),
            rgb(0xc4b8a0),
            rgb(0x6b6356),
            rgb(0xb33b36),
            rgb(0x2f7a48),
        ],
    ),
    (
        "scifi",
        [
            rgb(0x7ed4f0),
            rgb(0xd4eef8),
            rgb(0x020c18),
            rgb(0x0a2238),
            rgb(0x12304c),
            rgb(0x2d6f94),
            rgb(0x6a9ab0),
            rgb(0xff3b30),
            rgb(0x3ecf9a),
        ],
    ),
    (
        "vampire",
        [
            rgb(0xc45a5a),
            rgb(0xead8d4),
            rgb(0x0a0608),
            rgb(0x160c10),
            rgb(0x1e1016),
            rgb(0x3d2430),
            rgb(0x9a7f84),
            rgb(0xe05b55),
            rgb(0x6ecb86),
        ],
    ),
    (
        "cyberpunk",
        [
            rgb(0xff2bd6),
            rgb(0xe8e6f2),
            rgb(0x0a0b10),
            rgb(0x12141c),
            rgb(0x1a1d28),
            rgb(0x3a3550),
            rgb(0x5ec8d4),
            rgb(0xff4d6a),
            rgb(0x39ff88),
        ],
    ),
    (
        "matrix",
        [
            rgb(0x00ff41),
            rgb(0xb8ffc8),
            rgb(0x010301),
            rgb(0x031408),
            rgb(0x062411),
            rgb(0x0d4a24),
            rgb(0x3d8f55),
            rgb(0xff3344),
            rgb(0x6aff8a),
        ],
    ),
];

pub fn gold() -> Color32 {
    PALETTES[ACTIVE.load(Ordering::Relaxed)].1[0]
}
pub fn ink() -> Color32 {
    PALETTES[ACTIVE.load(Ordering::Relaxed)].1[1]
}
pub fn bg() -> Color32 {
    PALETTES[ACTIVE.load(Ordering::Relaxed)].1[2]
}
pub fn panel_fill() -> Color32 {
    PALETTES[ACTIVE.load(Ordering::Relaxed)].1[3]
}
pub fn raised() -> Color32 {
    PALETTES[ACTIVE.load(Ordering::Relaxed)].1[4]
}
pub fn line() -> Color32 {
    PALETTES[ACTIVE.load(Ordering::Relaxed)].1[5]
}
pub fn muted() -> Color32 {
    PALETTES[ACTIVE.load(Ordering::Relaxed)].1[6]
}
pub fn blood() -> Color32 {
    PALETTES[ACTIVE.load(Ordering::Relaxed)].1[7]
}
pub fn moss() -> Color32 {
    PALETTES[ACTIVE.load(Ordering::Relaxed)].1[8]
}
pub const TV_GOLD: Color32 = rgb(0xE6D38A);

pub fn active() -> &'static str {
    PALETTES[ACTIVE.load(Ordering::Relaxed)].0
}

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
        .fill(panel_fill())
        .stroke(Stroke::new(1.0, accent))
        .corner_radius(6)
        .inner_margin(egui::Margin::same(14))
}

pub fn heading(ui: &mut egui::Ui, text: impl Into<String>, size: f32) -> egui::Response {
    ui.label(
        egui::RichText::new(text.into())
            .family(display())
            .size(size)
            .color(gold()),
    )
}

pub fn apply(ctx: &egui::Context) {
    install_fonts(ctx);
    apply_palette(ctx, "classic");
}

pub fn apply_palette(ctx: &egui::Context, id: &str) {
    let index = PALETTES
        .iter()
        .position(|(name, _)| *name == id)
        .unwrap_or(0);
    ACTIVE.store(index, Ordering::Relaxed);
    let mut style = (*ctx.global_style()).clone();
    let light = active() == "light";
    style.visuals = if light {
        egui::Visuals::light()
    } else {
        egui::Visuals::dark()
    };
    style.visuals.dark_mode = !light;
    let blend = |a: Color32, b: Color32, t: f32| a.lerp_to_gamma(b, t);
    let classic = active() == "classic";
    let selection = if classic {
        Color32::from_rgb(0x45, 0x40, 0x2B)
    } else {
        blend(panel_fill(), gold(), 0.22)
    };
    let hovered = if classic {
        Color32::from_rgb(0x28, 0x30, 0x3D)
    } else {
        blend(raised(), gold(), 0.12)
    };
    style.visuals.override_text_color = Some(ink());
    style.visuals.panel_fill = panel_fill();
    style.visuals.window_fill = panel_fill();
    style.visuals.extreme_bg_color = bg();
    style.visuals.faint_bg_color = raised();
    style.visuals.window_stroke = Stroke::new(1.0, line());
    style.visuals.hyperlink_color = gold();
    style.visuals.selection.bg_fill = selection;
    style.visuals.selection.stroke = Stroke::new(1.0, gold());

    let widgets = &mut style.visuals.widgets;
    for widget in [
        &mut widgets.noninteractive,
        &mut widgets.inactive,
        &mut widgets.hovered,
        &mut widgets.active,
        &mut widgets.open,
    ] {
        widget.corner_radius = egui::CornerRadius::same(4);
        widget.fg_stroke = Stroke::new(1.0, ink());
    }
    widgets.noninteractive.bg_stroke = Stroke::new(1.0, line());
    widgets.inactive.bg_fill = raised();
    widgets.inactive.weak_bg_fill = raised();
    widgets.inactive.bg_stroke = Stroke::new(1.0, line());
    widgets.hovered.bg_fill = hovered;
    widgets.hovered.weak_bg_fill = hovered;
    widgets.hovered.bg_stroke = Stroke::new(
        1.0,
        if classic {
            Color32::from_rgb(0x9A, 0x8D, 0x58)
        } else {
            gold()
        },
    );
    widgets.active.bg_fill = selection;
    widgets.active.weak_bg_fill = selection;
    widgets.active.bg_stroke = Stroke::new(1.0, gold());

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

static HIDE_BUNDLED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static HOLO: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

pub fn set_artwork(hide_bundled: bool, holo: bool) {
    HIDE_BUNDLED.store(hide_bundled, Ordering::Relaxed);
    tableside_core::artwork::set_hide_bundled(hide_bundled);
    HOLO.store(holo, Ordering::Relaxed);
}

pub fn hide_bundled() -> bool {
    HIDE_BUNDLED.load(Ordering::Relaxed)
}

pub fn holo() -> bool {
    HOLO.load(Ordering::Relaxed)
}

pub fn bold_text() -> Color32 {
    if active() == "classic" {
        Color32::WHITE
    } else {
        ink()
    }
}
