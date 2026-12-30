use eframe::egui::{
    self, Color32, FontData, FontDefinitions, FontFamily, FontId, Pos2, Rect, Stroke, TextStyle,
    Vec2,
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
            rgb(0x070B14),
            rgb(0x101826),
            rgb(0x182230),
            rgb(0x3A4456),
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
            rgb(0x2EF0FF),
            rgb(0xF2F4F8),
            rgb(0x05060A),
            rgb(0x0B0D14),
            rgb(0x12151F),
            rgb(0x1A4E5C),
            rgb(0x8AA0B4),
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

/// Classic fantasy, Sci-fi, and Cyberpunk carry extra chrome. Other looks stay plain.
pub fn ornate() -> bool {
    matches!(active(), "classic" | "scifi" | "cyberpunk")
}

/// Selected tab, current combatant, and chosen look. Sci-fi uses warm gold; Cyberpunk uses magenta.
pub fn selected_accent() -> Color32 {
    match active() {
        "scifi" => rgb(0xE6C36A),
        "cyberpunk" => rgb(0xFF3AD4),
        _ => gold(),
    }
}

/// Campaign name and GM-facing identity marks. Cyberpunk keeps magenta here.
pub fn identity() -> Color32 {
    match active() {
        "cyberpunk" => rgb(0xFF3AD4),
        _ => gold(),
    }
}

pub fn frame_color() -> Color32 {
    if ornate() {
        gold()
    } else {
        line()
    }
}

pub fn inner_frame() -> Color32 {
    match active() {
        "classic" => rgb(0x8A7A48),
        "scifi" => rgb(0x2D6F94),
        "cyberpunk" => rgb(0x1A6A78),
        _ => line(),
    }
}

pub fn header_band() -> Color32 {
    match active() {
        "classic" => rgb(0x141C2A),
        "scifi" => rgb(0x12304C),
        "cyberpunk" => rgb(0x10141E),
        _ => panel_fill(),
    }
}

pub fn inspector_frame() -> Color32 {
    match active() {
        "cyberpunk" => selected_accent(),
        _ => frame_color(),
    }
}

pub fn callout_label_color(kind: &str, fallback: Color32) -> Color32 {
    if active() != "cyberpunk" {
        return fallback;
    }
    match kind {
        "gmonly" | "secret" | "combat" | "warning" | "danger" => selected_accent(),
        "crawl" | "opening" | "legend" | "chronicle" | "gallery" | "readaloud" => gold(),
        _ if fallback == line() => gold(),
        _ => fallback,
    }
}

pub fn display() -> FontFamily {
    if matches!(active(), "scifi" | "cyberpunk") {
        FontFamily::Proportional
    } else {
        FontFamily::Name("display".into())
    }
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
    for (name, family, candidates) in [
        ("bold", bold(), bold_fonts),
        ("display", FontFamily::Name("display".into()), serif),
    ] {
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

pub struct Card {
    frame: egui::Frame,
    accent: Color32,
}

impl Card {
    pub fn show<R>(
        self,
        ui: &mut egui::Ui,
        add: impl FnOnce(&mut egui::Ui) -> R,
    ) -> egui::InnerResponse<R> {
        let inner = self.frame.show(ui, add);
        if ornate() {
            paint_card_ornament(ui.painter(), inner.response.rect, self.accent);
        }
        inner
    }
}

pub fn card(accent: Color32) -> Card {
    let stroke = if ornate() {
        if accent == line() {
            frame_color()
        } else {
            accent
        }
    } else {
        accent
    };
    let radius = if active() == "cyberpunk" { 0 } else { 6 };
    Card {
        frame: egui::Frame::new()
            .fill(panel_fill())
            .stroke(Stroke::new(1.0, stroke))
            .corner_radius(radius)
            .inner_margin(egui::Margin::same(14)),
        accent: stroke,
    }
}

pub fn heading(ui: &mut egui::Ui, text: impl Into<String>, size: f32) -> egui::Response {
    ui.label(
        egui::RichText::new(text.into())
            .family(display())
            .size(size)
            .color(gold()),
    )
}

pub fn separator(ui: &mut egui::Ui) {
    if !ornate() {
        ui.separator();
        return;
    }
    if ui.layout().main_dir().is_horizontal() {
        let height = ui.available_height().clamp(16.0, 28.0);
        let (rect, _) = ui.allocate_exact_size(Vec2::new(8.0, height), egui::Sense::hover());
        ui.painter().vline(
            rect.center().x,
            rect.y_range(),
            Stroke::new(1.0, inner_frame()),
        );
    } else {
        let width = ui.available_width();
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 8.0), egui::Sense::hover());
        ui.painter().hline(
            rect.x_range(),
            rect.center().y,
            Stroke::new(1.0, inner_frame()),
        );
    }
}

pub fn note_rule(ui: &mut egui::Ui) {
    if !ornate() {
        ui.separator();
        return;
    }
    let width = ui.available_width();
    let (rect, _) = ui.allocate_exact_size(Vec2::new(width, 12.0), egui::Sense::hover());
    let y = rect.center().y;
    let painter = ui.painter();
    painter.hline(rect.x_range(), y, Stroke::new(1.0, frame_color()));
    if active() == "classic" {
        paint_diamond(painter, rect.center(), 3.4, frame_color());
    }
}

pub fn tab(ui: &mut egui::Ui, selected: bool, label: &str) -> egui::Response {
    if !ornate() {
        return ui.selectable_label(selected, label);
    }
    let color = if selected { selected_accent() } else { gold() };
    let fill = if selected {
        raised()
    } else {
        Color32::TRANSPARENT
    };
    let response = ui.add(
        egui::Button::new(egui::RichText::new(label).color(color).size(13.5))
            .fill(fill)
            .stroke(if selected {
                Stroke::new(1.0, selected_accent())
            } else {
                Stroke::NONE
            })
            .min_size(Vec2::new(0.0, 24.0)),
    );
    if selected {
        let rect = response.rect;
        ui.painter().hline(
            (rect.left() + 2.0)..=(rect.right() - 2.0),
            rect.bottom() - 1.0,
            Stroke::new(2.0, selected_accent()),
        );
    }
    response
}

pub fn primary_button(ui: &mut egui::Ui, label: &str) -> egui::Response {
    if !ornate() {
        return ui.button(label);
    }
    let accent = if active() == "cyberpunk" {
        selected_accent()
    } else {
        selected_accent()
    };
    ui.add(
        egui::Button::new(egui::RichText::new(label).color(ink()))
            .fill(raised())
            .stroke(Stroke::new(2.0, accent))
            .min_size(Vec2::new(0.0, 23.0)),
    )
}

pub fn paint_pane_frame(painter: &egui::Painter, rect: Rect, color: Color32) {
    if rect.width() < 8.0 || rect.height() < 8.0 {
        return;
    }
    match active() {
        "classic" => {
            painter.rect_stroke(
                rect.shrink(1.0),
                1.0,
                Stroke::new(1.0, color),
                egui::StrokeKind::Inside,
            );
        }
        "scifi" => {
            painter.rect_stroke(
                rect.shrink(1.0),
                4.0,
                Stroke::new(1.2, color),
                egui::StrokeKind::Inside,
            );
        }
        "cyberpunk" => paint_chamfer(painter, rect.shrink(1.0), color, 8.0),
        _ => {}
    }
}

/// Single gold rule under a title or session bar, closer to the light theme's simple bars.
pub fn paint_bar_rule(painter: &egui::Painter, rect: Rect, color: Color32) {
    if rect.width() < 8.0 || rect.height() < 4.0 {
        return;
    }
    painter.hline(
        (rect.left() + 1.0)..=(rect.right() - 1.0),
        rect.bottom() - 1.0,
        Stroke::new(1.0, color),
    );
}

pub fn paint_selected_rail(painter: &egui::Painter, rect: Rect, color: Color32) {
    if !ornate() {
        return;
    }
    let rail = Rect::from_min_max(
        Pos2::new(rect.left(), rect.top() + 2.0),
        Pos2::new(rect.left() + 3.0, rect.bottom() - 2.0),
    );
    painter.rect_filled(rail, 1.0, color);
}

fn paint_card_ornament(painter: &egui::Painter, rect: Rect, accent: Color32) {
    match active() {
        "classic" => {
            painter.rect_stroke(
                rect.shrink(3.0),
                2.0,
                Stroke::new(1.0, inner_frame()),
                egui::StrokeKind::Inside,
            );
            paint_corner_ticks(painter, rect.shrink(1.0), accent, 6.0);
        }
        "cyberpunk" => paint_chamfer(painter, rect, accent, 6.0),
        _ => {}
    }
}

fn paint_corner_ticks(painter: &egui::Painter, rect: Rect, color: Color32, tick: f32) {
    let stroke = Stroke::new(1.2, color);
    let t = tick.min(rect.width() * 0.2).min(rect.height() * 0.2);
    painter.hline(rect.left()..=rect.left() + t, rect.top(), stroke);
    painter.vline(rect.left(), rect.top()..=rect.top() + t, stroke);
    painter.hline(rect.right() - t..=rect.right(), rect.top(), stroke);
    painter.vline(rect.right(), rect.top()..=rect.top() + t, stroke);
    painter.hline(rect.left()..=rect.left() + t, rect.bottom(), stroke);
    painter.vline(rect.left(), rect.bottom() - t..=rect.bottom(), stroke);
    painter.hline(rect.right() - t..=rect.right(), rect.bottom(), stroke);
    painter.vline(rect.right(), rect.bottom() - t..=rect.bottom(), stroke);
}

fn paint_chamfer(painter: &egui::Painter, rect: Rect, color: Color32, cut: f32) {
    let c = cut.min(rect.width() * 0.2).min(rect.height() * 0.2);
    let points = vec![
        Pos2::new(rect.left() + c, rect.top()),
        Pos2::new(rect.right() - c, rect.top()),
        Pos2::new(rect.right(), rect.top() + c),
        Pos2::new(rect.right(), rect.bottom() - c),
        Pos2::new(rect.right() - c, rect.bottom()),
        Pos2::new(rect.left() + c, rect.bottom()),
        Pos2::new(rect.left(), rect.bottom() - c),
        Pos2::new(rect.left(), rect.top() + c),
    ];
    painter.add(egui::Shape::closed_line(points, Stroke::new(1.3, color)));
}

fn paint_diamond(painter: &egui::Painter, center: Pos2, size: f32, color: Color32) {
    painter.add(egui::Shape::convex_polygon(
        vec![
            Pos2::new(center.x, center.y - size),
            Pos2::new(center.x + size, center.y),
            Pos2::new(center.x, center.y + size),
            Pos2::new(center.x - size, center.y),
        ],
        color,
        Stroke::NONE,
    ));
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
    let scifi = active() == "scifi";
    let cyber = active() == "cyberpunk";
    let selection = if classic {
        Color32::from_rgb(0x45, 0x40, 0x2B)
    } else if scifi {
        blend(raised(), selected_accent(), 0.28)
    } else if cyber {
        blend(raised(), selected_accent(), 0.32)
    } else {
        blend(panel_fill(), gold(), 0.22)
    };
    let hovered = if classic {
        Color32::from_rgb(0x1C, 0x28, 0x38)
    } else {
        blend(raised(), gold(), 0.12)
    };
    style.visuals.override_text_color = Some(ink());
    style.visuals.panel_fill = panel_fill();
    style.visuals.window_fill = panel_fill();
    style.visuals.extreme_bg_color = bg();
    style.visuals.faint_bg_color = raised();
    style.visuals.window_stroke = Stroke::new(1.0, if ornate() { frame_color() } else { line() });
    style.visuals.hyperlink_color = gold();
    style.visuals.selection.bg_fill = selection;
    style.visuals.selection.stroke = Stroke::new(1.0, selected_accent());

    let widgets = &mut style.visuals.widgets;
    let radius = if cyber { 0 } else { 4 };
    for widget in [
        &mut widgets.noninteractive,
        &mut widgets.inactive,
        &mut widgets.hovered,
        &mut widgets.active,
        &mut widgets.open,
    ] {
        widget.corner_radius = egui::CornerRadius::same(radius);
        widget.fg_stroke = Stroke::new(1.0, ink());
    }
    widgets.noninteractive.bg_stroke =
        Stroke::new(1.0, if ornate() { inner_frame() } else { line() });
    widgets.inactive.bg_fill = if classic {
        Color32::from_rgb(0x0C, 0x12, 0x1C)
    } else {
        raised()
    };
    widgets.inactive.weak_bg_fill = widgets.inactive.bg_fill;
    widgets.inactive.bg_stroke = Stroke::new(
        1.0,
        if classic {
            rgb(0x9A8D58)
        } else if ornate() {
            frame_color()
        } else {
            line()
        },
    );
    widgets.hovered.bg_fill = hovered;
    widgets.hovered.weak_bg_fill = hovered;
    widgets.hovered.bg_stroke = Stroke::new(
        1.0,
        if classic {
            Color32::from_rgb(0xC4, 0xB0, 0x68)
        } else if scifi || cyber {
            selected_accent()
        } else {
            gold()
        },
    );
    widgets.active.bg_fill = selection;
    widgets.active.weak_bg_fill = selection;
    widgets.active.bg_stroke = Stroke::new(1.0, selected_accent());
    widgets.open.bg_fill = selection;
    widgets.open.weak_bg_fill = selection;
    widgets.open.bg_stroke = Stroke::new(1.0, selected_accent());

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

#[cfg(test)]
mod tests {
    use super::*;

    fn with_theme(id: &str, check: impl FnOnce()) {
        static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        let _guard = LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let ctx = egui::Context::default();
        apply_palette(&ctx, id);
        check();
    }

    #[test]
    fn classic_keeps_gold_and_parchment() {
        with_theme("classic", || {
            assert_eq!(gold(), rgb(0xE6D38A));
            assert_eq!(ink(), rgb(0xE6EBF2));
            assert!(ornate());
            assert_eq!(selected_accent(), gold());
        });
    }

    #[test]
    fn scifi_uses_cyan_frames_and_gold_selection() {
        with_theme("scifi", || {
            assert_eq!(gold(), rgb(0x7ED4F0));
            assert_eq!(selected_accent(), rgb(0xE6C36A));
            assert!(ornate());
        });
    }

    #[test]
    fn cyberpunk_splits_cyan_structure_and_magenta_identity() {
        with_theme("cyberpunk", || {
            assert_eq!(gold(), rgb(0x2EF0FF));
            assert_eq!(ink(), rgb(0xF2F4F8));
            assert_eq!(muted(), rgb(0x8AA0B4));
            assert_eq!(selected_accent(), rgb(0xFF3AD4));
            assert_eq!(identity(), rgb(0xFF3AD4));
            assert_eq!(bg(), rgb(0x05060A));
        });
    }

    #[test]
    fn other_looks_stay_plain() {
        for id in ["light", "vampire", "matrix"] {
            with_theme(id, || {
                assert!(!ornate(), "{id} should stay unornamented");
            });
        }
        with_theme("light", || assert_eq!(gold(), rgb(0x8A6D28)));
        with_theme("vampire", || assert_eq!(gold(), rgb(0xC45A5A)));
        with_theme("matrix", || assert_eq!(gold(), rgb(0x00FF41)));
    }
}
