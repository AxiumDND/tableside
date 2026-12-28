use eframe::egui::{self, Color32, Pos2, Rect, Vec2};
use tableside_core::fog::decode_fog;
use tableside_core::paths::parse_tabledm_file;
use tableside_core::player::PlayerState;

use crate::app::TextureCache;
use crate::theme::TV_GOLD as GOLD;
use crate::video::VideoPlayer;

pub fn draw_tv(
    ui: &mut egui::Ui,
    player: &PlayerState,
    campaign_folder: Option<&std::path::Path>,
    textures: &mut TextureCache,
    video_player: &mut VideoPlayer,
) {
    let rect = ui.max_rect().intersect(ui.clip_rect());
    ui.painter().rect_filled(rect, 0.0, Color32::BLACK);
    if let Some(legend) = &player.legend {
        draw_legend(ui, legend);
    } else if let Some(crawl) = &player.crawl {
        crate::crawl::draw_crawl(
            ui,
            &crawl.title,
            &crawl.body,
            crawl.preface.as_deref(),
            crawl.started_at,
        );
    } else if let Some(gallery) = &player.gallery {
        draw_gallery(ui, gallery, campaign_folder, textures);
    } else if let Some(video) = &player.video {
        draw_video(ui, video, campaign_folder, video_player);
    } else if let Some(phone) = &player.phone {
        draw_phone(ui, phone, campaign_folder, textures);
    } else if let Some(jump) = &player.hyperspace {
        draw_hyperspace(ui, jump);
    } else if let Some(doom) = &player.box_of_doom {
        draw_box(ui, doom);
    } else if let Some(src) = &player.image_src {
        if let (Some(folder), Some(rel)) = (campaign_folder, parse_tabledm_file(src)) {
            if let Some(tex) = textures.get(ui.ctx(), &folder.join(rel)) {
                if let Some(map) = &player.map_view {
                    draw_map(ui, &tex, map, folder, textures);
                } else {
                    let bounds = match player.image_pad_pct {
                        Some(pct) => rect.shrink2(rect.size() * (pct / 100.0)),
                        None => rect.shrink(24.0),
                    };
                    let fitted = fit(bounds, tex.size_vec2());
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
    if let Some(dice) = &player.dice {
        draw_dice(ui, dice);
    }
    let scene_open = player.legend.is_some()
        || player.crawl.is_some()
        || player.gallery.is_some()
        || player.video.is_some()
        || player.phone.is_some()
        || player.hyperspace.is_some()
        || player.box_of_doom.is_some();
    if player.show_initiative && !player.initiative.is_empty() && player.hourglass.is_none() && !scene_open {
        draw_initiative(ui, player);
    }
    if let Some(glass) = &player.hourglass {
        draw_hourglass(ui, glass);
    }
}

fn draw_map(
    ui: &mut egui::Ui,
    tex: &egui::TextureHandle,
    map: &tableside_core::player::PlayerMapView,
    folder: &std::path::Path,
    textures: &mut TextureCache,
) {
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
    for pin in &map.pins {
        let center = Pos2::new(
            fitted.min.x + pin.x * fitted.width(),
            fitted.min.y + pin.y * fitted.height(),
        );
        ui.painter().circle_filled(center, 7.0, GOLD);
        ui.painter().text(
            center + Vec2::new(10.0, 0.0),
            egui::Align2::LEFT_CENTER,
            &pin.label,
            egui::FontId::proportional(14.0),
            GOLD,
        );
    }
    for token in &map.tokens {
        let center = Pos2::new(
            fitted.min.x + token.x * fitted.width(),
            fitted.min.y + token.y * fitted.height(),
        );
        let radius = (token.size * fitted.width() * 0.5).max(14.0);
        let portrait = token
            .image_src
            .as_deref()
            .and_then(parse_tabledm_file)
            .and_then(|rel| textures.get(ui.ctx(), &folder.join(rel)));
        if let Some(portrait) = portrait {
            let token_rect = Rect::from_center_size(center, Vec2::splat(radius * 2.0));
            ui.painter().image(
                portrait.id(),
                token_rect,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
        } else {
            let color = match token.kind.as_str() {
                "pc" => Color32::from_rgb(0x4C, 0x8B, 0xF5),
                "monster" => Color32::from_rgb(0xC4, 0x4B, 0x3A),
                _ => Color32::from_rgb(0xC9, 0xA2, 0x27),
            };
            ui.painter().circle_filled(center, radius, color);
        }
        ui.painter()
            .circle_stroke(center, radius, egui::Stroke::new(2.0, Color32::WHITE));
        ui.painter().text(
            center,
            egui::Align2::CENTER_CENTER,
            token.label.chars().next().unwrap_or('?').to_string(),
            egui::FontId::proportional((radius * 0.9).max(12.0)),
            Color32::WHITE,
        );
        ui.painter().text(
            Pos2::new(center.x, center.y + radius + 2.0),
            egui::Align2::CENTER_TOP,
            &token.label,
            egui::FontId::proportional(13.0),
            Color32::WHITE,
        );
    }
}

fn draw_video(
    ui: &mut egui::Ui,
    video: &tableside_core::player::PlayerVideo,
    campaign_folder: Option<&std::path::Path>,
    video_player: &mut VideoPlayer,
) {
    let rect = ui.max_rect();
    let path = campaign_folder.map(|folder| {
        let direct = folder.join(&video.src);
        if direct.is_file() {
            direct
        } else {
            folder.join(video.src.replace('\\', "/"))
        }
    });
    if let Some(path) = path.filter(|path| path.is_file()) {
        if let Some(tex) = video_player.frame(ui.ctx(), &path) {
            let fitted = fit(rect, tex.size_vec2());
            ui.painter().image(
                tex.id(),
                fitted,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
        } else if let Some(error) = &video_player.error {
            draw_card(ui, &video.title, error);
        } else {
            draw_card(ui, &video.title, "Starting video");
        }
    } else {
        draw_card(ui, &video.title, "Video file is missing");
    }
    ui.painter().text(
        Pos2::new(rect.center().x, rect.max.y - 28.0),
        egui::Align2::CENTER_CENTER,
        &video.title,
        egui::FontId::proportional(22.0),
        GOLD,
    );
}

fn draw_legend(ui: &mut egui::Ui, legend: &tableside_core::player::PlayerLegend) {
    let rect = ui.max_rect();
    let (night, panel, title, body) = legend_colors(&legend.look);
    ui.painter().rect_filled(rect, 0.0, night);
    let card = rect.shrink(36.0);
    ui.painter().rect_filled(card, 8.0, panel);
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(card.shrink(28.0))
            .layout(egui::Layout::top_down(egui::Align::Center)),
    );
    child.label(egui::RichText::new(&legend.title).size(34.0).color(title));
    child.add_space(16.0);
    child.label(egui::RichText::new(&legend.body).size(20.0).color(body));
}

fn legend_colors(look: &str) -> (Color32, Color32, Color32, Color32) {
    match look.trim().to_ascii_lowercase().as_str() {
        "embers" => (
            Color32::from_rgb(0x12, 0x0A, 0x06),
            Color32::from_rgb(0x2A, 0x14, 0x08),
            Color32::from_rgb(0xF0, 0xD9, 0xA0),
            Color32::from_rgb(0xFF, 0xEC, 0xD2),
        ),
        "crimson" => (
            Color32::from_rgb(0x14, 0x06, 0x08),
            Color32::from_rgb(0x2C, 0x0C, 0x12),
            Color32::from_rgb(0xE8, 0xB4, 0xB4),
            Color32::from_rgb(0xF6, 0xD6, 0xD0),
        ),
        "neon" => (
            Color32::from_rgb(0x06, 0x0A, 0x14),
            Color32::from_rgb(0x0C, 0x16, 0x28),
            Color32::from_rgb(0x7E, 0xE0, 0xFF),
            Color32::from_rgb(0xD6, 0xF4, 0xFF),
        ),
        _ => (
            Color32::from_rgb(0x0C, 0x10, 0x14),
            Color32::from_rgb(0x2A, 0x1C, 0x12),
            GOLD,
            Color32::from_rgb(0xF4, 0xE4, 0xB3),
        ),
    }
}

fn draw_hyperspace(ui: &mut egui::Ui, jump: &tableside_core::player::PlayerHyperspace) {
    let rect = ui.max_rect();
    ui.painter().rect_filled(rect, 0.0, Color32::BLACK);
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis() as f32)
        .unwrap_or(0.0);
    let center = rect.center();
    let reach = rect.width().max(rect.height());
    for i in 0..140 {
        let angle = (i as f32 / 140.0) * std::f32::consts::TAU + (i % 5) as f32 * 0.11;
        let speed = 0.22 + (i % 9) as f32 * 0.03;
        let phase = ((now * speed) + i as f32 * 37.0) % reach;
        let dist = 8.0 + phase;
        let dir = Vec2::new(angle.cos(), angle.sin());
        let start = center + dir * dist;
        let end = center + dir * (dist + 22.0 + (i % 6) as f32 * 8.0);
        if rect.expand(40.0).contains(start) || rect.expand(40.0).contains(end) {
            ui.painter().line_segment(
                [start, end],
                egui::Stroke::new(1.6, Color32::from_rgb(0xC8, 0xDC, 0xFF)),
            );
        }
    }
    ui.painter().text(
        Pos2::new(center.x, rect.max.y - 48.0),
        egui::Align2::CENTER_CENTER,
        if jump.title.is_empty() {
            "Hyperspace"
        } else {
            &jump.title
        },
        egui::FontId::proportional(28.0),
        GOLD,
    );
    ui.ctx().request_repaint();
}

fn draw_gallery(
    ui: &mut egui::Ui,
    gallery: &tableside_core::player::PlayerGallery,
    campaign_folder: Option<&std::path::Path>,
    textures: &mut TextureCache,
) {
    let rect = ui.max_rect();
    let Some(slide) = gallery.slides.get(gallery.index) else {
        return;
    };
    if let (Some(folder), Some(rel)) = (campaign_folder, parse_tabledm_file(&slide.src)) {
        if let Some(tex) = textures.get(ui.ctx(), &folder.join(rel)) {
            let fitted = fit(rect.shrink(24.0), tex.size_vec2());
            ui.painter().image(
                tex.id(),
                fitted,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
        }
    }
    ui.painter().text(
        Pos2::new(rect.center().x, rect.max.y - 28.0),
        egui::Align2::CENTER_CENTER,
        if slide.label.is_empty() {
            gallery.title.clone()
        } else {
            slide.label.clone()
        },
        egui::FontId::proportional(22.0),
        GOLD,
    );
}

fn draw_phone(
    ui: &mut egui::Ui,
    phone: &tableside_core::player::PlayerPhone,
    campaign_folder: Option<&std::path::Path>,
    textures: &mut TextureCache,
) {
    let rect = ui.max_rect();
    ui.painter()
        .rect_filled(rect, 0.0, Color32::from_rgb(0x08, 0x08, 0x0C));
    let phone_size = Vec2::new(
        (rect.width() * 0.28).clamp(240.0, 360.0),
        (rect.height() * 0.78).clamp(420.0, 640.0),
    );
    let body = Rect::from_center_size(rect.center(), phone_size);
    ui.painter()
        .rect_filled(body, 36.0, Color32::from_rgb(0x16, 0x16, 0x1C));
    ui.painter().rect_stroke(
        body,
        36.0,
        egui::Stroke::new(3.0, Color32::from_rgb(0x3A, 0x3A, 0x48)),
        egui::StrokeKind::Outside,
    );
    let screen = body.shrink2(Vec2::new(16.0, 22.0));
    ui.painter()
        .rect_filled(screen, 26.0, Color32::from_rgb(0x0C, 0x10, 0x18));
    ui.painter().rect_filled(
        Rect::from_center_size(
            Pos2::new(screen.center().x, screen.min.y + 16.0),
            Vec2::new(72.0, 10.0),
        ),
        5.0,
        Color32::from_rgb(0x22, 0x22, 0x2C),
    );
    ui.painter().text(
        Pos2::new(screen.center().x, screen.min.y + 48.0),
        egui::Align2::CENTER_CENTER,
        "Incoming Call",
        egui::FontId::proportional(16.0),
        Color32::from_rgb(0xB8, 0xC4, 0xD8),
    );
    let avatar = Pos2::new(screen.center().x, screen.center().y - 24.0);
    let photo = phone
        .photo_src
        .as_deref()
        .and_then(parse_tabledm_file)
        .and_then(|rel| campaign_folder.and_then(|folder| textures.get(ui.ctx(), &folder.join(rel))));
    if let Some(tex) = photo {
        let photo_rect = Rect::from_center_size(avatar, Vec2::splat(128.0));
        ui.painter().image(
            tex.id(),
            photo_rect,
            Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
            Color32::WHITE,
        );
        ui.painter()
            .circle_stroke(avatar, 66.0, egui::Stroke::new(3.0, GOLD));
    } else {
        ui.painter()
            .circle_filled(avatar, 64.0, Color32::from_rgb(0x2A, 0x34, 0x48));
        ui.painter().text(
            avatar,
            egui::Align2::CENTER_CENTER,
            phone
                .title
                .chars()
                .next()
                .unwrap_or('?')
                .to_uppercase()
                .to_string(),
            egui::FontId::proportional(42.0),
            GOLD,
        );
    }
    ui.painter().text(
        Pos2::new(screen.center().x, avatar.y + 92.0),
        egui::Align2::CENTER_CENTER,
        if phone.title.is_empty() {
            "Unknown"
        } else {
            &phone.title
        },
        egui::FontId::proportional(26.0),
        Color32::WHITE,
    );
    ui.painter().text(
        Pos2::new(screen.center().x, avatar.y + 122.0),
        egui::Align2::CENTER_CENTER,
        "mobile · ringing",
        egui::FontId::proportional(14.0),
        Color32::from_rgb(0xB8, 0xC4, 0xD8),
    );
    let decline = Pos2::new(screen.center().x - 48.0, screen.max.y - 52.0);
    let accept = Pos2::new(screen.center().x + 48.0, screen.max.y - 52.0);
    ui.painter()
        .circle_filled(decline, 22.0, Color32::from_rgb(0xC4, 0x3B, 0x3B));
    ui.painter()
        .circle_filled(accept, 22.0, Color32::from_rgb(0x3B, 0xA8, 0x5A));
    ui.ctx().request_repaint();
}

fn draw_box(ui: &mut egui::Ui, doom: &tableside_core::player::PlayerBoxOfDoom) {
    let rect = ui.max_rect();
    ui.painter()
        .rect_filled(rect, 0.0, Color32::from_rgb(0x0C, 0x08, 0x08));
    ui.painter().text(
        Pos2::new(rect.center().x, rect.min.y + 56.0),
        egui::Align2::CENTER_CENTER,
        if doom.label.is_empty() {
            "Box of Doom"
        } else {
            &doom.label
        },
        egui::FontId::proportional(28.0),
        GOLD,
    );
    let face = doom
        .d20
        .map(|value| value.to_string())
        .unwrap_or_else(|| "?".into());
    let die = Rect::from_center_size(rect.center() - Vec2::new(0.0, 12.0), Vec2::splat(168.0));
    let tone = match doom.success {
        Some(true) => Color32::from_rgb(0x2E, 0x6A, 0x3A),
        Some(false) => Color32::from_rgb(0x7A, 0x2A, 0x2A),
        None => Color32::from_rgb(0x3A, 0x2C, 0x20),
    };
    ui.painter().rect_filled(die, 18.0, tone);
    ui.painter().rect_stroke(
        die,
        18.0,
        egui::Stroke::new(4.0, GOLD),
        egui::StrokeKind::Outside,
    );
    ui.painter().text(
        die.center(),
        egui::Align2::CENTER_CENTER,
        face,
        egui::FontId::proportional(72.0),
        Color32::WHITE,
    );
    let signed = if doom.modifier >= 0 {
        format!("+ {}", doom.modifier)
    } else {
        format!("− {}", doom.modifier.abs())
    };
    let detail = match (doom.d20, doom.total, doom.success) {
        (Some(d20), Some(total), Some(success)) => format!(
            "{d20} {signed} = {total}  ·  DC {}  ·  {}",
            doom.dc,
            if success { "Success" } else { "Failure" }
        ),
        _ => format!("DC {} · waiting to roll", doom.dc),
    };
    ui.painter().text(
        Pos2::new(rect.center().x, die.max.y + 48.0),
        egui::Align2::CENTER_CENTER,
        detail,
        egui::FontId::proportional(26.0),
        Color32::WHITE,
    );
}

fn draw_hourglass(ui: &mut egui::Ui, glass: &tableside_core::player::PlayerHourglass) {
    let rect = ui.max_rect();
    let duration = glass.duration_ms.max(1) as f32;
    let remaining = glass.remaining_ms.max(0) as f32;
    let progress = (remaining / duration).clamp(0.0, 1.0);
    let secs = (glass.remaining_ms.max(0) / 1000) as u32;
    let urgent = glass.remaining_ms > 0 && glass.remaining_ms <= 30_000;
    let expired = glass.remaining_ms <= 0;
    let sand = if expired {
        Color32::from_rgb(0x8A, 0x6A, 0x38)
    } else if urgent {
        Color32::from_rgb(0xE0, 0x6A, 0x3A)
    } else {
        Color32::from_rgb(0xE0, 0xC3, 0x6A)
    };
    ui.painter()
        .rect_filled(rect, 0.0, Color32::from_rgb(0x0A, 0x08, 0x06));
    ui.painter().text(
        Pos2::new(rect.center().x, rect.min.y + 48.0),
        egui::Align2::CENTER_CENTER,
        "Time",
        egui::FontId::proportional(20.0),
        GOLD,
    );
    let glass_h = (rect.height() * 0.52).clamp(220.0, 420.0);
    let glass_w = glass_h * 0.55;
    let origin = Pos2::new(rect.center().x - glass_w / 2.0, rect.center().y - glass_h / 2.0 - 8.0);
    let wood = Color32::from_rgb(0x3A, 0x26, 0x12);
    let brass = Color32::from_rgb(0xC4, 0xA0, 0x5A);
    ui.painter().rect_filled(
        Rect::from_min_size(origin + Vec2::new(-8.0, 0.0), Vec2::new(glass_w + 16.0, 16.0)),
        4.0,
        wood,
    );
    ui.painter().rect_filled(
        Rect::from_min_size(
            origin + Vec2::new(-8.0, glass_h - 16.0),
            Vec2::new(glass_w + 16.0, 16.0),
        ),
        4.0,
        wood,
    );
    let left = origin.x + 10.0;
    let right = origin.x + glass_w - 10.0;
    let top = origin.y + 20.0;
    let neck_y = origin.y + glass_h * 0.48;
    let bottom = origin.y + glass_h - 20.0;
    let neck_l = rect.center().x - 8.0;
    let neck_r = rect.center().x + 8.0;
    let upper = [
        Pos2::new(left, top),
        Pos2::new(right, top),
        Pos2::new(neck_r, neck_y),
        Pos2::new(neck_l, neck_y),
    ];
    let lower = [
        Pos2::new(neck_l, neck_y + 18.0),
        Pos2::new(neck_r, neck_y + 18.0),
        Pos2::new(right, bottom),
        Pos2::new(left, bottom),
    ];
    ui.painter().add(egui::Shape::convex_polygon(
        upper.to_vec(),
        Color32::from_rgb(0x1A, 0x22, 0x2A),
        egui::Stroke::new(2.5, brass),
    ));
    ui.painter().add(egui::Shape::convex_polygon(
        lower.to_vec(),
        Color32::from_rgb(0x1A, 0x22, 0x2A),
        egui::Stroke::new(2.5, brass),
    ));
    let upper_fill = neck_y - (neck_y - top) * progress;
    ui.painter().add(egui::Shape::convex_polygon(
        vec![
            Pos2::new(left + (neck_l - left) * ((upper_fill - top) / (neck_y - top)).clamp(0.0, 1.0), upper_fill),
            Pos2::new(right - (right - neck_r) * ((upper_fill - top) / (neck_y - top)).clamp(0.0, 1.0), upper_fill),
            Pos2::new(neck_r, neck_y),
            Pos2::new(neck_l, neck_y),
        ],
        sand,
        egui::Stroke::NONE,
    ));
    let lower_fill = bottom - (bottom - (neck_y + 18.0)) * (1.0 - progress);
    ui.painter().add(egui::Shape::convex_polygon(
        vec![
            Pos2::new(neck_l, lower_fill.max(neck_y + 18.0)),
            Pos2::new(neck_r, lower_fill.max(neck_y + 18.0)),
            Pos2::new(right, bottom),
            Pos2::new(left, bottom),
        ],
        sand,
        egui::Stroke::NONE,
    ));
    if glass.running && progress > 0.02 && progress < 0.98 {
        ui.painter().rect_filled(
            Rect::from_center_size(
                Pos2::new(rect.center().x, neck_y + 9.0),
                Vec2::new(4.0, 22.0),
            ),
            2.0,
            sand,
        );
    }
    ui.painter().text(
        Pos2::new(rect.center().x, origin.y + glass_h + 36.0),
        egui::Align2::CENTER_CENTER,
        if expired {
            "Time".into()
        } else {
            format!("{:02}:{:02}", secs / 60, secs % 60)
        },
        egui::FontId::proportional(42.0),
        if urgent || expired { sand } else { GOLD },
    );
    ui.ctx().request_repaint();
}

fn draw_card(ui: &mut egui::Ui, title: &str, subtitle: &str) {
    let rect = ui.max_rect();
    ui.painter().text(
        rect.center() - Vec2::new(0.0, 16.0),
        egui::Align2::CENTER_CENTER,
        title,
        egui::FontId::proportional(36.0),
        GOLD,
    );
    ui.painter().text(
        rect.center() + Vec2::new(0.0, 28.0),
        egui::Align2::CENTER_CENTER,
        subtitle,
        egui::FontId::proportional(18.0),
        Color32::from_rgb(0xF4, 0xE4, 0xB3),
    );
}

fn draw_dice(ui: &mut egui::Ui, dice: &tableside_core::player::DiceThrow) {
    let rect = ui.max_rect();
    let die_size = (rect.height() * 0.22).clamp(120.0, 180.0);
    let gap = die_size + 18.0;
    let mut x = rect.center().x - (dice.faces.len() as f32 * gap) / 2.0;
    let y = rect.center().y;
    for (sides, face) in &dice.faces {
        let die = Rect::from_center_size(Pos2::new(x + die_size / 2.0, y), Vec2::splat(die_size));
        ui.painter()
            .rect_filled(die, 8.0, Color32::from_rgb(0xF4, 0xEC, 0xD8));
        ui.painter().rect_stroke(
            die,
            8.0,
            egui::Stroke::new(2.0, Color32::from_rgb(0x6A, 0x4E, 0x1E)),
            egui::StrokeKind::Outside,
        );
        ui.painter().text(
            die.center(),
            egui::Align2::CENTER_CENTER,
            format!("{face}"),
            egui::FontId::proportional((die_size * 0.42).max(36.0)),
            Color32::BLACK,
        );
        ui.painter().text(
            Pos2::new(die.center().x, die.max.y + 14.0),
            egui::Align2::CENTER_TOP,
            format!("d{sides}"),
            egui::FontId::proportional(18.0),
            GOLD,
        );
        x += gap;
    }
    ui.painter().text(
        Pos2::new(rect.center().x, y + die_size / 2.0 + 42.0),
        egui::Align2::CENTER_TOP,
        format!("{} = {}", dice.expr, dice.total),
        egui::FontId::proportional(36.0),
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
