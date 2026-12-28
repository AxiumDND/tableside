use eframe::egui::{self, Color32, Pos2, Rect, Vec2};
use tableside_core::paths::parse_tabledm_file;
use tableside_core::player::PlayerState;

use crate::app::TextureCache;
use crate::theme::TV_GOLD as GOLD;
use crate::video::VideoPlayer;

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

fn child(ui: &mut egui::Ui, rect: Rect) -> egui::Ui {
    let mut child = ui.new_child(
        egui::UiBuilder::new()
            .max_rect(rect)
            .layout(egui::Layout::top_down(egui::Align::Min)),
    );
    child.set_clip_rect(rect.intersect(ui.clip_rect()));
    child
}

fn local_texture(
    ui: &egui::Ui,
    folder: Option<&std::path::Path>,
    src: Option<&str>,
    textures: &mut TextureCache,
) -> Option<egui::TextureHandle> {
    let folder = folder?;
    let src = src?;
    if let Some(key) = tableside_core::remote_images::register(src) {
        return textures.get(ui.ctx(), &folder.join(key));
    }
    let rel = parse_tabledm_file(src)?;
    textures.get(ui.ctx(), &folder.join(rel))
}

fn paint_circle_image(
    painter: &egui::Painter,
    tex: &egui::TextureHandle,
    center: Pos2,
    radius: f32,
) {
    let size = tex.resolution_vec2();
    let side = size.x.min(size.y).max(1.0);
    let half = Vec2::new(side / size.x.max(1.0), side / size.y.max(1.0)) * 0.5;
    let mut mesh = egui::Mesh::with_texture(tex.id());
    mesh.vertices.push(egui::epaint::Vertex {
        pos: center,
        uv: Pos2::new(0.5, 0.5),
        color: Color32::WHITE,
    });
    const N: u32 = 40;
    for i in 0..N {
        let a = i as f32 / N as f32 * std::f32::consts::TAU;
        let d = Vec2::new(a.cos(), a.sin());
        mesh.vertices.push(egui::epaint::Vertex {
            pos: center + d * radius,
            uv: Pos2::new(0.5 + d.x * half.x, 0.5 + d.y * half.y),
            color: Color32::WHITE,
        });
        mesh.add_triangle(0, i + 1, (i + 1) % N + 1);
    }
    painter.add(egui::Shape::mesh(mesh));
}

fn paint_image(ui: &egui::Ui, tex: &egui::TextureHandle, bounds: Rect, alpha: f32) {
    ui.painter().image(
        tex.id(),
        fit(bounds, tex.resolution_vec2()),
        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
        Color32::WHITE.gamma_multiply(alpha.clamp(0.0, 1.0)),
    );
}

fn padded(rect: Rect, player: &PlayerState) -> Rect {
    let pad = player.image_pad_pct.unwrap_or(4.0).clamp(0.0, 20.0) / 100.0;
    rect.shrink2(Vec2::new(rect.width() * pad, rect.height() * pad))
}

#[derive(Clone, Default)]
struct Transition {
    current: Option<String>,
    previous: Option<(String, Option<tableside_core::player::PlayerMapView>)>,
    map: Option<tableside_core::player::PlayerMapView>,
    started: i64,
}

fn draw_picture(
    ui: &mut egui::Ui,
    player: &PlayerState,
    folder: Option<&std::path::Path>,
    textures: &mut TextureCache,
    src: &str,
    map: Option<&tableside_core::player::PlayerMapView>,
    alpha: f32,
) {
    let rect = ui.max_rect();
    if let Some(tex) = local_texture(ui, folder, Some(src), textures) {
        if let (Some(map), Some(folder)) = (map, folder) {
            draw_map(ui, &tex, map, folder, textures);
            if alpha < 1.0 {
                ui.painter()
                    .rect_filled(rect, 0.0, Color32::BLACK.gamma_multiply(1.0 - alpha));
            }
        } else {
            paint_image(ui, &tex, padded(rect, player), alpha);
        }
    }
}

fn preview_id() -> egui::Id {
    egui::Id::unique("tableside-dm-preview-layer")
}

fn preview_layer(ctx: &egui::Context) -> Option<egui::LayerId> {
    ctx.data(|d| d.get_temp::<Option<egui::LayerId>>(preview_id()))
        .flatten()
}

pub(crate) fn is_preview(ctx: &egui::Context) -> bool {
    preview_layer(ctx).is_some()
}

fn scene_id(ui: &egui::Ui, name: &str) -> egui::Id {
    if preview_layer(ui.ctx()).is_some() {
        egui::Id::unique(("tableside-dm-preview", name))
    } else {
        egui::Id::unique((ui.ctx().viewport_id().0, name))
    }
}

/// Render the same scene as the local TV on a virtual stage, then scale it into the DM console.
pub fn draw_preview(
    ui: &mut egui::Ui,
    preview: Rect,
    player: &PlayerState,
    campaign_folder: Option<&std::path::Path>,
    textures: &mut TextureCache,
    video_player: &mut VideoPlayer,
    style: Option<std::sync::Arc<egui::Style>>,
) {
    if !preview.is_positive() || !preview.intersects(ui.clip_rect()) {
        return;
    }
    let stage = Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 720.0));
    let scale = (preview.width() / stage.width()).min(preview.height() / stage.height());
    let target = Rect::from_center_size(preview.center(), stage.size() * scale);
    let transform = egui::emath::TSTransform {
        scaling: scale,
        translation: target.min.to_vec2(),
    };
    let ctx = ui.ctx().clone();
    let layer = ui.layer_id();
    let start = ctx.graphics(|g| g.get(layer).map(|l| l.next_idx()));
    let start = start.unwrap_or_else(|| ctx.graphics_mut(|g| g.entry(layer).next_idx()));
    let mut builder = egui::UiBuilder::new()
        .id_salt("tableside-dm-preview")
        .max_rect(stage)
        .layout(egui::Layout::top_down(egui::Align::Min));
    if let Some(style) = style {
        builder = builder.style(style);
    }
    let mut virtual_ui = ui.new_child(builder);
    virtual_ui.set_clip_rect(stage);
    ctx.data_mut(|d| d.insert_temp(preview_id(), Some(layer)));
    draw_tv(
        &mut virtual_ui,
        player,
        campaign_folder,
        textures,
        video_player,
    );
    ctx.data_mut(|d| d.remove::<Option<egui::LayerId>>(preview_id()));
    let clip = target.intersect(ui.clip_rect());
    ctx.graphics_mut(|g| {
        let list = g.entry(layer);
        let end = list.next_idx();
        list.transform_range(start, end, transform);
        let shapes: Vec<_> = list
            .all_entries()
            .skip(start.0)
            .take(end.0 - start.0)
            .cloned()
            .collect();
        for (offset, mut shape) in shapes.into_iter().enumerate() {
            shape.clip_rect = shape.clip_rect.intersect(clip);
            list.set(
                egui::layers::ShapeIdx(start.0 + offset),
                shape.clip_rect,
                shape.shape,
            );
        }
    });
}

pub fn draw_tv(
    ui: &mut egui::Ui,
    player: &PlayerState,
    campaign_folder: Option<&std::path::Path>,
    textures: &mut TextureCache,
    video_player: &mut VideoPlayer,
) {
    let rect = ui.max_rect().intersect(ui.clip_rect());
    let mut root = child(ui, rect);
    let ui = &mut root;
    let now = now_ms();
    if let Some(fade) = player.scene_fade {
        let mut base = player.clone();
        base.crawl = None;
        base.clear_scenes();
        base.dice = None;
        base.hourglass = None;
        base.calendar_mark = None;
        base.show_initiative = false;
        draw_tv(ui, &base, campaign_folder, textures, video_player);

        let mut layer = child(ui, rect);
        layer.multiply_opacity(fade.opacity(now));
        let full_screen = player.legend.is_some()
            || player.crawl.is_some()
            || player.gallery.is_some()
            || player.video.is_some()
            || player.phone.is_some()
            || player.hyperspace.is_some();
        if full_screen {
            let mut scene = player.clone();
            scene.scene_fade = None;
            scene.dice = None;
            scene.hourglass = None;
            scene.calendar_mark = None;
            scene.show_initiative = false;
            draw_tv(&mut layer, &scene, campaign_folder, textures, video_player);
        } else {
            if let Some(handout) = &player.handout {
                draw_handout(&mut layer, handout, player.image_src.is_none());
            }
            if let Some(doom) = &player.box_of_doom {
                draw_box(&mut layer, doom);
            }
        }
        if let Some(dice) = &player.dice {
            draw_fading_dice(ui, rect, dice, now);
        }
        if let Some(glass) = &player.hourglass {
            draw_hourglass(ui, glass);
        }
        if let Some(mark) = player.calendar_mark {
            if preview_layer(ui.ctx()).is_some() {
                crate::calendar_light::draw_on_layer(ui.ctx(), rect, mark, ui.layer_id());
            } else {
                crate::calendar_light::draw(ui.ctx(), rect, mark);
            }
        }
        ui.ctx().request_repaint();
        return;
    }
    ui.painter().rect_filled(rect, 0.0, Color32::BLACK);

    let scene_open = player.legend.is_some()
        || player.crawl.is_some()
        || player.gallery.is_some()
        || player.video.is_some()
        || player.phone.is_some()
        || player.hyperspace.is_some();

    if scene_open {
        // Returning from a full-screen scene starts with the current picture.
        let id = scene_id(ui, "tableside-tv-transition");
        ui.ctx().data_mut(|d| {
            d.insert_temp(
                id,
                Transition {
                    current: player.image_src.clone(),
                    previous: None,
                    map: player.map_view.clone(),
                    started: now - 5000,
                },
            )
        });
    }
    if let Some(legend) = &player.legend {
        draw_legend(ui, legend);
    } else if let Some(crawl) = &player.crawl {
        let logo = local_texture(ui, campaign_folder, crawl.logo_src.as_deref(), textures);
        crate::crawl::draw_crawl(
            ui,
            &crawl.title,
            &crawl.body,
            crawl.preface.as_deref(),
            crawl.started_at,
            logo,
        );
        let end = crawl.started_at + tableside_core::crawl::crawl_end_at(crawl.preface.as_deref());
        if now > end {
            let alpha = ((now - end) as f32 / 5000.0).clamp(0.0, 1.0);
            ui.painter()
                .rect_filled(rect, 0.0, Color32::BLACK.gamma_multiply(alpha));
        }
    } else if let Some(gallery) = &player.gallery {
        draw_gallery(ui, gallery, campaign_folder, textures);
    } else if let Some(video) = &player.video {
        draw_video(ui, video, campaign_folder, video_player);
    } else if let Some(phone) = &player.phone {
        draw_phone(ui, phone, campaign_folder, textures);
    } else if let Some(jump) = &player.hyperspace {
        draw_hyperspace(ui, jump, campaign_folder, textures);
    } else {
        let id = scene_id(ui, "tableside-tv-transition");
        let mut transition = ui
            .ctx()
            .data(|d| d.get_temp::<Transition>(id))
            .unwrap_or_default();
        if transition.current != player.image_src {
            transition.previous = transition
                .current
                .take()
                .map(|src| (src, transition.map.clone()));
            transition.current = player.image_src.clone();
            transition.started = now;
        }
        transition.map = player.map_view.clone();
        let progress = ((now - transition.started) as f32 / 5000.0).clamp(0.0, 1.0);
        if progress >= 1.0 {
            transition.previous = None;
        }
        let picture_rect = if player.handout.is_some() {
            Rect::from_min_max(
                rect.min,
                Pos2::new(rect.max.x - rect.width() * 0.42, rect.max.y),
            )
        } else {
            rect
        };
        let mut picture = child(ui, picture_rect);
        if let Some((previous, map)) = &transition.previous {
            let alpha = if player.image_src.is_some() {
                1.0
            } else {
                1.0 - progress
            };
            draw_picture(
                &mut picture,
                player,
                campaign_folder,
                textures,
                previous,
                map.as_ref(),
                alpha,
            );
        }
        if let Some(src) = &player.image_src {
            draw_picture(
                &mut picture,
                player,
                campaign_folder,
                textures,
                src,
                player.map_view.as_ref(),
                progress,
            );
        } else if player.dice.is_none() && player.handout.is_none() && transition.previous.is_none()
        {
            ui.painter().text(
                rect.center(),
                egui::Align2::CENTER_CENTER,
                &player.campaign_title,
                egui::FontId::proportional(28.0),
                GOLD,
            );
        }
        if progress < 1.0 {
            ui.ctx().request_repaint();
        }
        ui.ctx().data_mut(|d| d.insert_temp(id, transition));
        if let Some(handout) = &player.handout {
            draw_handout(ui, handout, player.image_src.is_none());
        }
    }
    if let Some(doom) = &player.box_of_doom {
        draw_box(ui, doom);
    }
    if let Some(dice) = &player.dice {
        let elapsed = now - dice.started_at;
        let alpha = if elapsed > 15_000 {
            (1.0 - (elapsed - 15_000) as f32 / 1200.0).clamp(0.0, 1.0)
        } else {
            1.0
        };
        let mut layer = child(ui, rect);
        layer.multiply_opacity(alpha);
        draw_dice(&mut layer, dice);
        if elapsed < 1950 || elapsed > 15_000 {
            ui.ctx().request_repaint();
        } else {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(
                    (15_000 - elapsed).max(1) as u64
                ));
        }
    } else {
        crate::dice3d::clear(ui.ctx());
    }
    if player.show_initiative
        && !player.initiative.is_empty()
        && player.hourglass.is_none()
        && player.box_of_doom.is_none()
        && !scene_open
    {
        draw_initiative(ui, player);
    }
    if let Some(glass) = &player.hourglass {
        draw_hourglass(ui, glass);
    }
    if let Some(mark) = player.calendar_mark {
        if preview_layer(ui.ctx()).is_some() {
            crate::calendar_light::draw_on_layer(ui.ctx(), rect, mark, ui.layer_id());
        } else {
            crate::calendar_light::draw(ui.ctx(), rect, mark);
        }
    }
}

fn draw_fading_dice(
    ui: &mut egui::Ui,
    rect: Rect,
    dice: &tableside_core::player::DiceThrow,
    now: i64,
) {
    let elapsed = now - dice.started_at;
    let alpha = if elapsed > 15_000 {
        (1.0 - (elapsed - 15_000) as f32 / 1200.0).clamp(0.0, 1.0)
    } else {
        1.0
    };
    let mut layer = child(ui, rect);
    layer.multiply_opacity(alpha);
    draw_dice(&mut layer, dice);
    if elapsed < 1950 || elapsed > 15_000 {
        ui.ctx().request_repaint();
    } else {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_millis(
                (15_000 - elapsed).max(1) as u64
            ));
    }
}

fn draw_handout(ui: &mut egui::Ui, handout: &tableside_core::handout::PlayerHandout, only: bool) {
    let rect = ui.max_rect();
    let panel = if only {
        Rect::from_center_size(
            rect.center(),
            Vec2::new((rect.width() * 0.88).min(820.0), rect.height()),
        )
    } else {
        Rect::from_min_max(
            Pos2::new(rect.max.x - rect.width() * 0.42, rect.min.y),
            rect.max,
        )
    };
    ui.painter()
        .rect_filled(panel, 0.0, Color32::from_rgba_unmultiplied(8, 6, 4, 240));
    ui.painter().line_segment(
        [panel.left_top(), panel.left_bottom()],
        egui::Stroke::new(1.0, Color32::from_rgb(0x3A, 0x32, 0x20)),
    );
    let scale = (rect.height() / 720.0).clamp(0.45, 1.6);
    let mut content = child(ui, panel.shrink(22.0 * scale));
    let parchment = Color32::from_rgb(0xF4, 0xE4, 0xB3);
    let muted = Color32::from_rgb(0xA8, 0xA0, 0x90);
    content.label(
        egui::RichText::new(&handout.title)
            .family(crate::theme::display())
            .size(32.0 * scale)
            .color(GOLD),
    );
    if !handout.subtitle.is_empty() {
        content.label(
            egui::RichText::new(&handout.subtitle)
                .italics()
                .size(18.0 * scale)
                .color(muted),
        );
    }
    content.add_space(10.0 * scale);
    for (label, value) in &handout.facts {
        content.horizontal_wrapped(|ui| {
            ui.label(
                egui::RichText::new(format!("{label}:"))
                    .size(16.0 * scale)
                    .color(muted),
            );
            ui.label(
                egui::RichText::new(value)
                    .size(17.0 * scale)
                    .color(parchment),
            );
        });
    }
    content.add_space(10.0 * scale);
    for paragraph in handout.body.split("\n\n").filter(|p| !p.trim().is_empty()) {
        content.label(
            egui::RichText::new(paragraph.trim())
                .size(18.0 * scale)
                .color(parchment),
        );
        content.add_space(6.0 * scale);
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
    let zoom = if map.zoom.is_finite() && map.zoom > 0.0 {
        map.zoom
    } else {
        1.0
    };
    let mut fitted = fit(rect, tex.resolution_vec2() * zoom);
    if (zoom - 1.0).abs() > 0.001
        || (map.center_x - 0.5).abs() > 0.001
        || (map.center_y - 0.5).abs() > 0.001
    {
        fitted = Rect::from_min_size(
            Pos2::new(
                rect.center().x - map.center_x * fitted.width(),
                rect.center().y - map.center_y * fitted.height(),
            ),
            fitted.size(),
        );
    }
    ui.painter().image(
        tex.id(),
        fitted,
        Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
        Color32::WHITE,
    );
    let fog = tableside_core::fog::FogMask::new(&map.fog, map.fog_size);
    for pin in &map.pins {
        if fog.hidden(pin.x, pin.y) {
            continue;
        }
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
        if fog.hidden(token.x, token.y) {
            continue;
        }
        let center = Pos2::new(
            fitted.min.x + token.x * fitted.width(),
            fitted.min.y + token.y * fitted.height(),
        );
        let radius = (token.size * fitted.width() * 0.5).max(14.0);
        let portrait = local_texture(ui, Some(folder), token.image_src.as_deref(), textures);
        if let Some(portrait) = portrait {
            paint_circle_image(ui.painter(), &portrait, center, radius);
        } else {
            let color = match token.kind.as_str() {
                "pc" => Color32::from_rgb(0x4C, 0x8B, 0xF5),
                "monster" => Color32::from_rgb(0xC4, 0x4B, 0x3A),
                _ => Color32::from_rgb(0xC9, 0xA2, 0x27),
            };
            ui.painter().circle_filled(center, radius, color);
            ui.painter().text(
                center,
                egui::Align2::CENTER_CENTER,
                tableside_core::map::token_initials(&token.label),
                egui::FontId::proportional((radius * 0.9).max(12.0)),
                Color32::WHITE,
            );
        }
        ui.painter()
            .circle_stroke(center, radius, egui::Stroke::new(2.0, Color32::WHITE));
        let label = ui.painter().text(
            Pos2::new(center.x, center.y + radius + 2.0),
            egui::Align2::CENTER_TOP,
            &token.label,
            egui::FontId::proportional(13.0),
            Color32::WHITE,
        );
        if !token.overlay_tags.is_empty() {
            let tags = token
                .overlay_tags
                .iter()
                .map(|tag| tag.label.as_str())
                .collect::<Vec<_>>()
                .join(", ");
            ui.painter().text(
                Pos2::new(center.x, label.bottom() + 1.0),
                egui::Align2::CENTER_TOP,
                tags,
                egui::FontId::proportional(12.0),
                GOLD,
            );
        }
    }
    draw_fog(ui, fitted, &fog);
}

fn draw_fog(ui: &egui::Ui, fitted: Rect, fog: &tableside_core::fog::FogMask) {
    if !fog.any() {
        return;
    }
    let size = fog.size();
    let cw = fitted.width() / size as f32;
    let ch = fitted.height() / size as f32;
    for y in 0..size {
        let mut x = 0;
        while x < size {
            if !fog.cell(x, y) {
                x += 1;
                continue;
            }
            let start = x;
            while x < size && fog.cell(x, y) {
                x += 1;
            }
            let cell = Rect::from_min_max(
                Pos2::new(
                    fitted.min.x + start as f32 * cw,
                    fitted.min.y + y as f32 * ch,
                ),
                Pos2::new(
                    (fitted.min.x + x as f32 * cw + 0.5).min(fitted.max.x),
                    (fitted.min.y + (y + 1) as f32 * ch + 0.5).min(fitted.max.y),
                ),
            );
            ui.painter().rect_filled(cell, 0.0, Color32::BLACK);
        }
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
            let fitted = fit(rect, tex.resolution_vec2());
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
    let elapsed = (now_ms() - legend.started_at).max(0);
    let duration = crate::app::display::legend_duration(&legend.title, &legend.body);
    ui.painter().rect_filled(rect, 0.0, night);
    let card = rect.shrink((rect.height() * 0.05).min(36.0));
    ui.painter().rect_filled(card, 8.0, panel);
    let t = elapsed as f32 / 1000.0;
    for i in 0..60 {
        let seed = i as f32;
        let x = card.left()
            + ((seed * 0.618_034).fract() * card.width())
            + (t * 0.4 + seed).sin() * 8.0;
        let rise = (seed * 0.381_966 + t * (0.012 + (i % 5) as f32 * 0.004)).fract();
        let y = card.bottom() - rise * card.height();
        let alpha = 0.18 + 0.22 * ((t + seed).sin() * 0.5 + 0.5);
        ui.painter().circle_filled(
            Pos2::new(x, y),
            1.0 + (i % 3) as f32 * 0.7,
            title.gamma_multiply(alpha),
        );
    }

    let scale = (rect.height() / 720.0).clamp(0.4, 1.8);
    let width = (card.width() - 56.0 * scale).min(900.0 * scale).max(40.0);
    // The legend title is a label for the DM only.
    let mut blocks = Vec::new();
    let body_text = tableside_core::scenes::legend_plain_text(&legend.body);
    for paragraph in body_text
        .split("\n\n")
        .map(str::trim)
        .filter(|p| !p.is_empty())
    {
        let text = paragraph.lines().collect::<Vec<_>>().join(" ");
        blocks.push((
            ui.painter().layout(
                text,
                egui::FontId::new(24.0 * scale, crate::theme::display()),
                body,
                width,
            ),
            body,
        ));
    }
    let gap = 22.0 * scale;
    let total: f32 = blocks.iter().map(|(g, _)| g.size().y + gap).sum();
    let progress = ((elapsed - 2000) as f32 / duration as f32).clamp(0.0, 1.0);
    let mut y = if total <= card.height() - 40.0 * scale {
        card.center().y - total / 2.0
    } else {
        let start = card.top() + 24.0 * scale;
        let end = card.bottom() - total - 12.0 * scale;
        start + (end - start) * progress
    };
    let fade_in = (elapsed as f32 / 1200.0).clamp(0.0, 1.0);
    let end_at = 2000 + duration;
    let fade_out = if elapsed > end_at {
        (1.0 - (elapsed - end_at) as f32 / 5000.0).clamp(0.0, 1.0)
    } else {
        1.0
    };
    let painter = ui.painter().with_clip_rect(card.intersect(ui.clip_rect()));
    for (galley, color) in blocks {
        let height = galley.size().y;
        painter.galley_with_override_text_color(
            Pos2::new(card.center().x - galley.size().x / 2.0, y),
            galley,
            color.gamma_multiply(fade_in * fade_out),
        );
        y += height + gap;
    }
    ui.ctx().request_repaint();
}

fn legend_colors(look: &str) -> (Color32, Color32, Color32, Color32) {
    match tableside_core::scenes::parse_legend_look(look) {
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

fn hyperspace_phase(elapsed_ms: f64, speed: f64, index: usize, reach: f32) -> f32 {
    if reach <= 0.0 {
        return 0.0;
    }
    ((elapsed_ms * speed + index as f64 * 37.0).rem_euclid(reach as f64)) as f32
}

fn draw_hyperspace(
    ui: &mut egui::Ui,
    jump: &tableside_core::player::PlayerHyperspace,
    campaign_folder: Option<&std::path::Path>,
    textures: &mut TextureCache,
) {
    let rect = ui.max_rect();
    ui.painter().rect_filled(rect, 0.0, Color32::BLACK);
    let elapsed = now_ms() - jump.started_at;
    let now = if jump.started_at == 0 {
        ui.input(|i| i.time) * 1000.0
    } else {
        elapsed.max(0) as f64
    };
    let arrived_elapsed = jump.arrived_at.map(|at| (now_ms() - at).max(0));
    let jump_phase = if jump.started_at == 0 {
        tableside_core::scenes::HyperspacePhase::Tunnel
    } else {
        tableside_core::scenes::hyperspace_phase_at(elapsed.max(0), arrived_elapsed)
    };
    let warp = tableside_core::scenes::hyperspace_warp(jump_phase, elapsed.max(0));
    let center = rect.center();
    let reach = rect.width().max(rect.height());
    for i in 0..140 {
        let angle = (i as f32 / 140.0) * std::f32::consts::TAU + (i % 5) as f32 * 0.11;
        let dir = Vec2::new(angle.cos(), angle.sin());
        if warp < 0.04 {
            let radius = 10.0 + ((i * 17) % 97) as f32 / 97.0 * reach * 0.48;
            let pos = center + dir * radius;
            if rect.contains(pos) {
                ui.painter().circle_filled(
                    pos,
                    if i % 7 == 0 { 1.6 } else { 0.8 },
                    Color32::from_rgb(0xE6, 0xEE, 0xFF),
                );
            }
            continue;
        }
        let speed = 0.22 + (i % 9) as f64 * 0.03;
        let phase = hyperspace_phase(now, speed, i, reach);
        let dist = 8.0 + phase;
        let start = center + dir * dist;
        let length = (22.0 + (i % 6) as f32 * 8.0) * (0.35 + warp * 0.65);
        let end = center + dir * (dist + length);
        if rect.expand(40.0).contains(start) || rect.expand(40.0).contains(end) {
            ui.painter().line_segment(
                [start, end],
                egui::Stroke::new(
                    1.2 + warp * 0.8,
                    Color32::from_rgba_unmultiplied(0xC8, 0xDC, 0xFF, (80.0 + warp * 175.0) as u8),
                ),
            );
        }
    }
    if jump_phase == tableside_core::scenes::HyperspacePhase::Reveal {
        if let Some(tex) = local_texture(ui, campaign_folder, jump.planet_src.as_deref(), textures)
        {
            let alpha = arrived_elapsed
                .map(|arrived| {
                    ((arrived - tableside_core::scenes::HYPERSPACE_EXIT_STREAK_MS) as f32 / 1400.0)
                        .clamp(0.0, 1.0)
                })
                .unwrap_or(1.0);
            paint_image(ui, &tex, rect, alpha);
        }
    } else if matches!(
        jump_phase,
        tableside_core::scenes::HyperspacePhase::Cruise
            | tableside_core::scenes::HyperspacePhase::ExitStreaks
    ) || jump.started_at == 0
    {
        if let Some(tex) = local_texture(ui, campaign_folder, jump.ship_src.as_deref(), textures) {
            let alpha = if jump.started_at == 0 {
                1.0
            } else {
                ((elapsed - tableside_core::scenes::HYPERSPACE_SHIP_AT_MS) as f32 / 1200.0)
                    .clamp(0.0, 1.0)
            };
            paint_image(ui, &tex, rect.shrink(rect.height() * 0.12), alpha);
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
    let id = scene_id(ui, "tableside-gallery-slide");
    let now = now_ms();
    let (previous, changed) = ui
        .ctx()
        .data(|d| d.get_temp::<(String, i64)>(id))
        .unwrap_or_default();
    let changed = if previous != slide.src {
        ui.ctx()
            .data_mut(|d| d.insert_temp(id, (slide.src.clone(), now)));
        now
    } else {
        changed
    };
    let alpha = ((now - changed) as f32 / 280.0).clamp(0.0, 1.0);
    if let Some(tex) = local_texture(ui, campaign_folder, Some(&slide.src), textures) {
        paint_image(ui, &tex, rect.shrink(24.0), alpha);
    }
    if alpha < 1.0 {
        ui.ctx().request_repaint();
    }
    if gallery.show_title && !gallery.title.trim().is_empty() {
        let galley = ui.painter().layout_no_wrap(
            gallery.title.clone(),
            egui::FontId::proportional(26.0),
            GOLD,
        );
        let center = Pos2::new(rect.center().x, rect.max.y - 40.0);
        ui.painter().rect_filled(
            Rect::from_center_size(center, galley.size() + Vec2::new(28.0, 14.0)),
            6.0,
            Color32::from_black_alpha(180),
        );
        ui.painter()
            .galley(center - galley.size() / 2.0, galley, GOLD);
    }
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
        if phone.answered {
            "Connected"
        } else {
            "Incoming Call"
        },
        egui::FontId::proportional(16.0),
        Color32::from_rgb(0xB8, 0xC4, 0xD8),
    );
    let avatar = Pos2::new(screen.center().x, screen.center().y - 24.0);
    let photo = local_texture(ui, campaign_folder, phone.photo_src.as_deref(), textures);
    if let Some(tex) = photo {
        paint_circle_image(ui.painter(), &tex, avatar, 64.0);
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
        if phone.answered {
            "mobile"
        } else {
            "mobile · ringing"
        },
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
    ui.painter().rect_filled(
        rect,
        0.0,
        Color32::from_rgba_unmultiplied(0x0C, 0x08, 0x08, 190),
    );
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
    let now = now_ms();
    let phase = tableside_core::scenes::box_of_doom_phase(doom.d20.is_some(), doom.started_at, now);
    let tumbling = phase == tableside_core::scenes::BoxOfDoomPhase::Tumble;
    let verdict = phase == tableside_core::scenes::BoxOfDoomPhase::Verdict;
    let face = match phase {
        tableside_core::scenes::BoxOfDoomPhase::Wait => "?".into(),
        tableside_core::scenes::BoxOfDoomPhase::Tumble => {
            tableside_core::scenes::box_of_doom_tumble_face(doom.started_at, now, 0).to_string()
        }
        _ => doom
            .d20
            .map(|value| value.to_string())
            .unwrap_or_else(|| "?".into()),
    };
    let die = Rect::from_center_size(rect.center() - Vec2::new(0.0, 12.0), Vec2::splat(168.0));
    let tone = if verdict {
        match doom.success {
            Some(true) => Color32::from_rgb(0x2E, 0x6A, 0x3A),
            Some(false) => Color32::from_rgb(0x7A, 0x2A, 0x2A),
            None => Color32::from_rgb(0x3A, 0x2C, 0x20),
        }
    } else {
        Color32::from_rgb(0x3A, 0x2C, 0x20)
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
    if doom.second_d20.is_some() || tumbling && doom.second_d20.is_some() {
        let other = if tumbling {
            tableside_core::scenes::box_of_doom_tumble_face(doom.started_at, now, 1).to_string()
        } else {
            doom.second_d20
                .map(|value| value.to_string())
                .unwrap_or_else(|| "?".into())
        };
        let second = die.translate(Vec2::new(die.width() + 32.0, 24.0));
        let second = Rect::from_center_size(second.center(), die.size() * 0.6);
        ui.painter()
            .rect_filled(second, 12.0, Color32::from_rgb(0x3A, 0x30, 0x30));
        ui.painter().text(
            second.center(),
            egui::Align2::CENTER_CENTER,
            other,
            egui::FontId::proportional(40.0),
            Color32::GRAY,
        );
    }
    let signed = if doom.modifier >= 0 {
        format!("+ {}", doom.modifier)
    } else {
        format!("− {}", doom.modifier.abs())
    };
    let detail = if verdict {
        match (doom.d20, doom.total, doom.success) {
            (Some(d20), Some(total), Some(success)) => format!(
                "{d20} {signed} = {total}  ·  DC {}  ·  {}",
                doom.dc,
                if success { "Success" } else { "Failure" }
            ),
            _ => format!("DC {} · waiting to roll", doom.dc),
        }
    } else if tumbling {
        format!("DC {} · rolling", doom.dc)
    } else if phase == tableside_core::scenes::BoxOfDoomPhase::Reveal {
        match doom.d20 {
            Some(d20) => format!("{d20} {signed}  ·  DC {}", doom.dc),
            None => format!("DC {} · waiting to roll", doom.dc),
        }
    } else {
        format!("DC {} · waiting to roll", doom.dc)
    };
    ui.painter().text(
        Pos2::new(rect.center().x, die.max.y + 48.0),
        egui::Align2::CENTER_CENTER,
        detail,
        egui::FontId::proportional(26.0),
        Color32::WHITE,
    );
    if matches!(
        phase,
        tableside_core::scenes::BoxOfDoomPhase::Tumble
            | tableside_core::scenes::BoxOfDoomPhase::Reveal
    ) {
        ui.ctx().request_repaint();
    }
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
    let origin = Pos2::new(
        rect.center().x - glass_w / 2.0,
        rect.center().y - glass_h / 2.0 - 8.0,
    );
    let wood = Color32::from_rgb(0x3A, 0x26, 0x12);
    let brass = Color32::from_rgb(0xC4, 0xA0, 0x5A);
    ui.painter().rect_filled(
        Rect::from_min_size(
            origin + Vec2::new(-8.0, 0.0),
            Vec2::new(glass_w + 16.0, 16.0),
        ),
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
            Pos2::new(
                left + (neck_l - left) * ((upper_fill - top) / (neck_y - top)).clamp(0.0, 1.0),
                upper_fill,
            ),
            Pos2::new(
                right - (right - neck_r) * ((upper_fill - top) / (neck_y - top)).clamp(0.0, 1.0),
                upper_fill,
            ),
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
    crate::dice3d::draw(ui, dice, now_ms());
}

fn draw_initiative(ui: &mut egui::Ui, player: &PlayerState) {
    let hidden = player.hidden_combatants();
    let initiative: Vec<_> = player
        .initiative
        .iter()
        .filter(|entry| !hidden.contains(&entry.id))
        .collect();
    if initiative.is_empty() {
        return;
    }
    let rect = ui.max_rect();
    let scale = (rect.height() / 720.0).clamp(0.45, 1.6);
    let width = (rect.width() * 0.38).min(448.0 * scale);
    let padding = 18.0 * scale;
    let units: f32 = initiative
        .iter()
        .map(|entry| {
            if entry.conditions.is_empty() {
                1.0
            } else {
                1.5
            }
        })
        .sum::<f32>()
        .max(1.0);
    let row_height = ((rect.height() - padding * 2.0 - 40.0 * scale) / units)
        .min(42.0 * scale)
        .max(12.0);
    let panel_height = padding * 2.0 + 36.0 * scale + row_height * units;
    let panel = Rect::from_min_size(rect.min, Vec2::new(width, panel_height.min(rect.height())));
    ui.painter()
        .rect_filled(panel, 0.0, Color32::from_rgba_unmultiplied(5, 4, 3, 190));
    let painter = ui.painter().with_clip_rect(panel.intersect(ui.clip_rect()));
    painter.text(
        Pos2::new(rect.left() + padding, rect.top() + padding),
        egui::Align2::LEFT_TOP,
        if player.initiative_round > 0 {
            format!("ROUND {}", player.initiative_round)
        } else {
            "INITIATIVE".into()
        },
        egui::FontId::new(18.0 * scale, crate::theme::display()),
        GOLD,
    );
    let mut y = rect.top() + padding + 36.0 * scale;
    for entry in initiative {
        let height = if entry.conditions.is_empty() {
            row_height
        } else {
            row_height * 1.5
        };
        let full_row = Rect::from_min_size(
            Pos2::new(rect.left() + padding, y),
            Vec2::new(width - padding * 2.0, height - 3.0 * scale),
        );
        let row = Rect::from_min_size(
            full_row.min,
            Vec2::new(full_row.width(), row_height - 3.0 * scale),
        );
        let condition = entry.condition.as_deref().unwrap_or("");
        let lower = condition.to_lowercase();
        let down = matches!(lower.as_str(), "dead" | "unconscious" | "dying");
        let hurt = matches!(lower.as_str(), "bloodied" | "wounded");
        let color = if entry.active {
            GOLD
        } else if down {
            Color32::from_rgb(0xA0, 0x88, 0x88)
        } else if hurt {
            Color32::from_rgb(0xE8, 0xA0, 0x90)
        } else {
            Color32::from_rgb(0xF4, 0xE4, 0xB3)
        };
        if entry.active {
            painter.rect_filled(
                full_row,
                2.0,
                Color32::from_rgba_unmultiplied(230, 211, 138, 40),
            );
            painter.rect_filled(
                Rect::from_min_size(row.min, Vec2::new(3.0 * scale, full_row.height())),
                0.0,
                GOLD,
            );
        }
        let font_size = (19.0 * scale).min(row.height() * 0.72);
        let mut tags = Vec::new();
        if entry.active {
            tags.push("TURN".to_string());
        }
        if !condition.is_empty() {
            tags.push(condition.to_uppercase());
        }
        let tag_color = if down || hurt {
            Color32::from_rgb(0xE0, 0x5B, 0x55)
        } else {
            GOLD
        };
        let tag = painter.layout_no_wrap(
            tags.join(" · "),
            egui::FontId::proportional((11.0 * scale).min(font_size)),
            tag_color,
        );
        let tag_width = tag.size().x;
        painter.galley(
            Pos2::new(
                row.right() - 8.0 * scale - tag_width,
                row.center().y - tag.size().y / 2.0,
            ),
            tag,
            tag_color,
        );
        let name_rect = Rect::from_min_max(
            Pos2::new(row.left() + 10.0 * scale, row.top()),
            Pos2::new(
                (row.right() - tag_width - 14.0 * scale).max(row.left() + 10.0 * scale),
                row.bottom(),
            ),
        );
        let mut job = egui::text::LayoutJob::simple_singleline(
            entry.name.clone(),
            egui::FontId::proportional(font_size),
            color,
        );
        job.wrap = egui::text::TextWrapping::truncate_at_width(name_rect.width());
        let name = painter.layout_job(job);
        let pos = Pos2::new(name_rect.left(), row.center().y - name.size().y / 2.0);
        if down {
            painter.line_segment(
                [
                    Pos2::new(pos.x, row.center().y),
                    Pos2::new(pos.x + name.size().x, row.center().y),
                ],
                egui::Stroke::new(1.0, color),
            );
        }
        painter.galley(pos, name, color);
        if !entry.conditions.is_empty() {
            let available = full_row.width() - 18.0 * scale;
            let mut size = (13.0 * scale).min((full_row.bottom() - row.bottom()).max(6.0));
            let gap = 5.0 * scale;
            let layout = |size: f32| -> Vec<_> {
                entry
                    .conditions
                    .iter()
                    .map(|condition| {
                        painter.layout_no_wrap(
                            condition.clone(),
                            egui::FontId::proportional(size),
                            Color32::from_rgb(0xF4, 0xE4, 0xB3),
                        )
                    })
                    .collect()
            };
            let mut badges = layout(size);
            let total: f32 = badges
                .iter()
                .map(|badge| badge.size().x + 10.0 * scale + gap)
                .sum();
            if total > available && total > 0.0 {
                size *= (available / total).max(0.4);
                badges = layout(size);
            }
            let mut x = row.left() + 10.0 * scale;
            let center_y = (row.bottom() + full_row.bottom()) / 2.0;
            for badge in badges {
                let badge_size = badge.size();
                let badge_rect = Rect::from_min_size(
                    Pos2::new(x, center_y - badge_size.y / 2.0 - 1.0),
                    Vec2::new(badge_size.x + 8.0 * scale, badge_size.y + 2.0),
                );
                painter.rect_filled(badge_rect, 3.0, Color32::from_rgb(0x45, 0x40, 0x2B));
                painter.galley(
                    Pos2::new(x + 4.0 * scale, center_y - badge_size.y / 2.0),
                    badge,
                    Color32::from_rgb(0xF4, 0xE4, 0xB3),
                );
                x = badge_rect.right() + gap;
            }
        }
        y += height;
    }
}

fn fit(bounds: Rect, size: Vec2) -> Rect {
    if size.x <= 0.0 || size.y <= 0.0 {
        return bounds;
    }
    let scale = (bounds.width() / size.x).min(bounds.height() / size.y);
    Rect::from_center_size(bounds.center(), size * scale)
}

#[cfg(test)]
mod preview_tests {
    use super::*;

    fn texts(shape: &egui::Shape, out: &mut Vec<(String, Pos2)>) {
        match shape {
            egui::Shape::Text(t) => out.push((t.galley.text().to_string(), t.pos)),
            egui::Shape::Vec(v) => {
                for s in v {
                    texts(s, out);
                }
            }
            _ => {}
        }
    }

    #[test]
    fn preview_draws_scaled_scenes_and_overlays_inside_its_bounds() {
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx);
        let mut textures = TextureCache::new();
        let mut video = VideoPlayer::new();
        let preview = Rect::from_min_size(Pos2::new(20.0, 40.0), Vec2::new(320.0, 180.0));
        let mut player = PlayerState::default();
        player.box_of_doom = Some(tableside_core::player::PlayerBoxOfDoom {
            dc: 15,
            modifier: 0,
            d20: Some(18),
            total: Some(18),
            success: Some(true),
            label: "Box of Doom".into(),
            started_at: now_ms(),
            second_d20: None,
        });
        player.calendar_mark = Some(tableside_core::calendar::PlayerCalendarMark::Night);

        for hourglass in [false, true] {
            if hourglass {
                player.hourglass = Some(tableside_core::player::PlayerHourglass {
                    duration_ms: 60_000,
                    remaining_ms: 60_000,
                    running: true,
                });
            }
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1200.0, 800.0))),
                    ..Default::default()
                },
                |ui| {
                    draw_preview(ui, preview, &player, None, &mut textures, &mut video, None);
                },
            );
            let mut found = Vec::new();
            for clipped in &output.shapes {
                texts(&clipped.shape, &mut found);
                assert!(
                    preview.expand(0.1).contains_rect(clipped.clip_rect),
                    "clip {:?} outside preview {:?}",
                    clipped.clip_rect,
                    preview
                );
            }
            output.textures_delta.clear();
            assert!(found.iter().any(|(t, _)| t == "NIGHT"), "{found:?}");
            let expected = if hourglass { "01:00" } else { "Box of Doom" };
            assert!(found.iter().any(|(t, _)| t == expected), "{found:?}");
            for (text, pos) in &found {
                assert!(preview.contains(*pos), "{text} at {pos:?}");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(output: &egui::FullOutput) -> Vec<String> {
        output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_string()),
                _ => None,
            })
            .collect()
    }

    fn circle_meshes(output: &egui::FullOutput) -> usize {
        fn count(shape: &egui::Shape) -> usize {
            match shape {
                egui::Shape::Mesh(mesh) if mesh.vertices.len() >= 40 => 1,
                egui::Shape::Vec(shapes) => shapes.iter().map(count).sum(),
                _ => 0,
            }
        }
        output
            .shapes
            .iter()
            .map(|clipped| count(&clipped.shape))
            .sum()
    }

    #[test]
    fn legend_hides_dm_title_and_renders_plain_text() {
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx);
        let legend = tableside_core::player::PlayerLegend {
            title: "Secret DM label".into(),
            body: "**Long ago**, [[Lira]] found the well.".into(),
            look: "mist".into(),
            started_at: now_ms(),
            end_src: None,
        };
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 720.0));
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(rect),
                ..Default::default()
            },
            |ui| draw_legend(ui, &legend),
        );
        let found = texts(&output);
        output.textures_delta.clear();
        assert!(found.iter().any(|t| t == "Long ago, Lira found the well."));
        assert!(!found.iter().any(|t| t.contains("Secret DM label")));
    }

    #[test]
    fn token_initial_is_only_drawn_without_a_portrait() {
        let ctx = egui::Context::default();
        let folder =
            std::env::temp_dir().join(format!("tableside-tv-token-test-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        image::RgbaImage::from_pixel(4, 4, image::Rgba([255, 255, 255, 255]))
            .save(folder.join("portrait.png"))
            .unwrap();
        let image = egui::ColorImage::filled([4, 4], Color32::WHITE);
        let texture = ctx.load_texture("map", image, Default::default());
        let mut textures = TextureCache::new();
        let token =
            |label: &str, image_src: Option<String>| tableside_core::player::PlayerMapToken {
                id: label.into(),
                x: 0.5,
                y: 0.5,
                size: 0.1,
                label: label.into(),
                kind: "npc".into(),
                image_src,
                overlay_tags: Vec::new(),
                combatant_id: None,
                source_token: None,
            };
        let map = tableside_core::player::PlayerMapView {
            zoom: 1.0,
            center_x: 0.5,
            center_y: 0.5,
            fog: String::new(),
            fog_size: tableside_core::fog::DEFAULT_FOG_SIZE,
            tokens: vec![
                token(
                    "Bren",
                    Some(tableside_core::paths::tabledm_file_url("portrait.png")),
                ),
                token("Lira", None),
                token(
                    "Mara",
                    Some(tableside_core::paths::tabledm_file_url("missing.png")),
                ),
            ],
            pins: Vec::new(),
        };
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 720.0));
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(rect),
                ..Default::default()
            },
            |ui| draw_map(ui, &texture, &map, &folder, &mut textures),
        );
        let found = texts(&output);
        output.textures_delta.clear();
        let _ = std::fs::remove_dir_all(&folder);
        assert!(!found.iter().any(|t| t == "B" || t == "BR"));
        assert!(found.iter().any(|t| t == "Bren"));
        assert!(found.iter().any(|t| t == "LI"));
        assert!(found.iter().any(|t| t == "MA"));
        assert!(!found.iter().any(|t| t == "L" || t == "M"));
    }

    #[test]
    fn token_portraits_are_clipped_to_circles() {
        let ctx = egui::Context::default();
        let folder =
            std::env::temp_dir().join(format!("tableside-tv-circle-test-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        image::RgbaImage::from_pixel(8, 4, image::Rgba([255, 0, 0, 255]))
            .save(folder.join("portrait.png"))
            .unwrap();
        let image = egui::ColorImage::filled([8, 8], Color32::WHITE);
        let texture = ctx.load_texture("map", image, Default::default());
        let mut textures = TextureCache::new();
        let map = tableside_core::player::PlayerMapView {
            zoom: 1.0,
            center_x: 0.5,
            center_y: 0.5,
            fog: String::new(),
            fog_size: tableside_core::fog::DEFAULT_FOG_SIZE,
            tokens: vec![tableside_core::player::PlayerMapToken {
                id: "bren".into(),
                x: 0.5,
                y: 0.5,
                size: 0.1,
                label: "Bren".into(),
                kind: "npc".into(),
                image_src: Some(tableside_core::paths::tabledm_file_url("portrait.png")),
                overlay_tags: Vec::new(),
                combatant_id: None,
                source_token: None,
            }],
            pins: Vec::new(),
        };
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 720.0));
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(rect),
                ..Default::default()
            },
            |ui| draw_map(ui, &texture, &map, &folder, &mut textures),
        );
        let circles = circle_meshes(&output);
        output.textures_delta.clear();
        let _ = std::fs::remove_dir_all(&folder);
        assert!(circles >= 1, "token portrait should be a circular mesh");
    }

    #[test]
    fn phone_photos_are_circular_and_load_remote_urls() {
        let ctx = egui::Context::default();
        crate::theme::apply(&ctx);
        let folder =
            std::env::temp_dir().join(format!("tableside-tv-phone-test-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let mut textures = TextureCache::new();
        let local = tableside_core::player::PlayerPhone {
            title: "Mara".into(),
            photo_src: Some(tableside_core::paths::tabledm_file_url("caller.png")),
            answered: false,
        };
        image::RgbaImage::from_pixel(6, 6, image::Rgba([20, 80, 180, 255]))
            .save(folder.join("caller.png"))
            .unwrap();
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 720.0));
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(rect),
                ..Default::default()
            },
            |ui| draw_phone(ui, &local, Some(&folder), &mut textures),
        );
        let local_circles = circle_meshes(&output);
        output.textures_delta.clear();
        assert!(local_circles >= 1, "local caller photo should be circular");

        let url = "https://example.invalid/caller.png";
        let key = tableside_core::remote_images::register(url).unwrap();
        let id = key.rsplit('/').next().unwrap();
        let cache = std::env::temp_dir()
            .join(format!("tableside-remote-images-{}", std::process::id()))
            .join(format!("{id}.img"));
        std::fs::create_dir_all(cache.parent().unwrap()).unwrap();
        let mut png = Vec::new();
        image::RgbaImage::from_pixel(6, 6, image::Rgba([180, 80, 20, 255]))
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        std::fs::write(&cache, png).unwrap();
        let remote = tableside_core::player::PlayerPhone {
            title: "Remote".into(),
            photo_src: Some(url.into()),
            answered: false,
        };
        let mut output = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(rect),
                ..Default::default()
            },
            |ui| draw_phone(ui, &remote, Some(&folder), &mut textures),
        );
        let found = texts(&output);
        let remote_circles = circle_meshes(&output);
        output.textures_delta.clear();
        let _ = std::fs::remove_dir_all(&folder);
        let _ = std::fs::remove_file(&cache);
        assert!(
            remote_circles >= 1,
            "remote caller photo should load and clip to a circle: {found:?}"
        );
        assert!(!found.iter().any(|t| t == "R"));
    }

    #[test]
    fn hyperspace_streaks_move_between_consecutive_frames() {
        let first = hyperspace_phase(1000.0, 0.22, 0, 1280.0);
        let second = hyperspace_phase(1016.0, 0.22, 0, 1280.0);
        assert!(second > first);
        assert!((second - first - 3.52).abs() < 0.01);
    }
}
