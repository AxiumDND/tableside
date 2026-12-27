use eframe::egui::{self, Color32, Pos2, Rect, Sense, Vec2};
use tableside_core::fog::decode_fog;
use tableside_core::paths::parse_tabledm_file;
use tableside_core::player::PlayerState;

use crate::app::TextureCache;
use crate::theme::GOLD;

pub fn draw_tv(ui: &mut egui::Ui, player: &PlayerState, campaign_folder: Option<&std::path::Path>, textures: &mut TextureCache) {
    let rect = ui.max_rect();
    ui.painter().rect_filled(rect, 0.0, Color32::BLACK);
    if let Some(crawl) = &player.crawl {
        draw_crawl(ui, crawl);
        return;
    }
    if let Some(dice) = &player.dice {
        draw_dice(ui, dice);
    }
    if let Some(src) = &player.image_src {
        if let (Some(folder), Some(rel)) = (campaign_folder, parse_tabledm_file(src)) {
            if let Some(tex) = textures.get(ui.ctx(), &folder.join(rel)) {
                if let Some(map) = &player.map_view {
                    draw_map(ui, &tex, map);
                } else {
                    let fitted = fit(rect.shrink(24.0), tex.size_vec2());
                    ui.painter().image(
                        tex.id(),
                        fitted,
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                        Color32::WHITE,
                    );
                }
            }
        }
    } else if player.dice.is_none() {
        ui.painter().text(
            rect.center(),
            egui::Align2::CENTER_CENTER,
            &player.campaign_title,
            egui::FontId::proportional(28.0),
            GOLD,
        );
    }
    if player.show_initiative && !player.initiative.is_empty() {
        draw_initiative(ui, player);
    }
}

fn draw_map(ui: &mut egui::Ui, tex: &egui::TextureHandle, map: &tableside_core::player::PlayerMapView) {
    let rect = ui.max_rect();
    let fitted = fit(rect, tex.size_vec2());
    ui.painter().image(
        tex.id(),
        fitted,
        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
        Color32::WHITE,
    );
    let cells = decode_fog(&map.fog, map.fog_size);
    let size = map.fog_size.max(1) as f32;
    let cw = fitted.width() / size;
    let ch = fitted.height() / size;
    for y in 0..map.fog_size {
        for x in 0..map.fog_size {
            let idx = (y * map.fog_size + x) as usize;
            if cells.get(idx).copied().unwrap_or(0) != 0 {
                let cell = Rect::from_min_size(
                    Pos2::new(fitted.min.x + x as f32 * cw, fitted.min.y + y as f32 * ch),
                    Vec2::new(cw + 0.5, ch + 0.5),
                );
                ui.painter()
                    .rect_filled(cell, 0.0, Color32::from_black_alpha(210));
            }
        }
    }
    for token in &map.tokens {
        let center = Pos2::new(
            fitted.min.x + token.x * fitted.width(),
            fitted.min.y + token.y * fitted.height(),
        );
        let radius = (token.size * fitted.width() * 0.5).max(10.0);
        ui.painter()
            .circle_filled(center, radius, Color32::from_rgb(0xC9, 0xA2, 0x27));
        ui.painter().circle_stroke(center, radius, egui::Stroke::new(2.0, Color32::BLACK));
        ui.painter().text(
            center,
            egui::Align2::CENTER_CENTER,
            token.label.chars().next().unwrap_or('?').to_string(),
            egui::FontId::proportional(radius),
            Color32::BLACK,
        );
    }
}

fn draw_crawl(ui: &mut egui::Ui, crawl: &tableside_core::player::PlayerCrawl) {
    let rect = ui.max_rect();
    ui.painter().text(
        Pos2::new(rect.center().x, rect.min.y + 80.0),
        egui::Align2::CENTER_CENTER,
        crawl.preface.clone().unwrap_or_default(),
        egui::FontId::proportional(22.0),
        Color32::from_rgb(0x8A, 0xC4, 0xFF),
    );
    ui.painter().text(
        Pos2::new(rect.center().x, rect.center().y - 40.0),
        egui::Align2::CENTER_CENTER,
        &crawl.title,
        egui::FontId::proportional(36.0),
        GOLD,
    );
    ui.painter().text(
        rect.center() + Vec2::new(0.0, 40.0),
        egui::Align2::CENTER_TOP,
        &crawl.body,
        egui::FontId::proportional(20.0),
        Color32::from_rgb(0xF4, 0xE4, 0xB3),
    );
}

fn draw_dice(ui: &mut egui::Ui, dice: &tableside_core::player::DiceThrow) {
    let rect = ui.max_rect();
    let mut x = rect.center().x - (dice.faces.len() as f32 * 70.0) / 2.0;
    let y = rect.center().y;
    for (sides, face) in &dice.faces {
        let die = Rect::from_center_size(Pos2::new(x + 32.0, y), Vec2::splat(64.0));
        ui.painter()
            .rect_filled(die, 8.0, Color32::from_rgb(0xF4, 0xEC, 0xD8));
        ui.painter()
            .rect_stroke(die, 8.0, egui::Stroke::new(2.0, Color32::from_rgb(0x6A, 0x4E, 0x1E)), egui::StrokeKind::Outside);
        ui.painter().text(
            die.center(),
            egui::Align2::CENTER_CENTER,
            format!("{face}"),
            egui::FontId::proportional(28.0),
            Color32::BLACK,
        );
        ui.painter().text(
            Pos2::new(die.center().x, die.max.y + 12.0),
            egui::Align2::CENTER_TOP,
            format!("d{sides}"),
            egui::FontId::proportional(12.0),
            GOLD,
        );
        x += 70.0;
    }
    ui.painter().text(
        Pos2::new(rect.center().x, y + 80.0),
        egui::Align2::CENTER_TOP,
        format!("{} = {}", dice.expr, dice.total),
        egui::FontId::proportional(32.0),
        GOLD,
    );
}

fn draw_initiative(ui: &mut egui::Ui, player: &PlayerState) {
    let rect = ui.max_rect();
    let mut y = rect.min.y + 24.0;
    ui.painter().text(
        Pos2::new(rect.min.x + 24.0, y),
        egui::Align2::LEFT_TOP,
        format!("Round {}", player.initiative_round.max(1)),
        egui::FontId::proportional(20.0),
        GOLD,
    );
    y += 28.0;
    for entry in &player.initiative {
        let color = if entry.active { GOLD } else { Color32::WHITE };
        let extra = entry
            .condition
            .as_ref()
            .map(|c| format!(" · {c}"))
            .unwrap_or_default();
        ui.painter().text(
            Pos2::new(rect.min.x + 24.0, y),
            egui::Align2::LEFT_TOP,
            format!("{}{extra}", entry.name),
            egui::FontId::proportional(18.0),
            color,
        );
        y += 24.0;
    }
}

fn fit(bounds: Rect, size: Vec2) -> Rect {
    if size.x <= 0.0 || size.y <= 0.0 {
        return bounds;
    }
    let scale = (bounds.width() / size.x).min(bounds.height() / size.y);
    Rect::from_center_size(bounds.center(), size * scale)
}

#[allow(dead_code)]
fn _sense() {
    let _ = Sense::click();
}
