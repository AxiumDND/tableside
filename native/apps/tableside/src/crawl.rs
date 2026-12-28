use std::time::{SystemTime, UNIX_EPOCH};

use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect};

use crate::theme::TV_GOLD as GOLD;

const HOLD_MS: i64 = 2000;
const PREFACE_MS: i64 = 8000;
const LOGO_MS: i64 = 2500;
const CRAWL_MS: i64 = 28_000;
const TILT: f32 = 50.0 * std::f32::consts::PI / 180.0;

pub fn draw_crawl(
    ui: &mut egui::Ui,
    title: &str,
    body: &str,
    preface: Option<&str>,
    started_at: i64,
) {
    let rect = ui.max_rect();
    ui.painter().rect_filled(rect, 0.0, Color32::BLACK);
    draw_stars(ui, rect);
    let started_at = if started_at > 0 { started_at } else { now_ms() };
    let elapsed = now_ms().saturating_sub(started_at).max(0);
    let preface_ms = if preface.filter(|line| !line.is_empty()).is_some() {
        PREFACE_MS
    } else {
        0
    };
    if elapsed < HOLD_MS {
        ui.ctx().request_repaint();
        return;
    }
    if elapsed < HOLD_MS + preface_ms {
        if let Some(preface) = preface {
            ui.painter().text(
                rect.center(),
                Align2::CENTER_CENTER,
                preface,
                FontId::proportional(26.0),
                Color32::from_rgb(0x8A, 0xC4, 0xFF),
            );
        }
        ui.ctx().request_repaint();
        return;
    }
    if elapsed < HOLD_MS + preface_ms + LOGO_MS {
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            title,
            FontId::proportional(42.0),
            GOLD,
        );
        ui.ctx().request_repaint();
        return;
    }
    let crawl_elapsed = (elapsed - HOLD_MS - preface_ms - LOGO_MS) as f32;
    let progress = (crawl_elapsed / CRAWL_MS as f32).clamp(0.0, 1.15);
    draw_perspective_crawl(ui, rect, title, body, progress);
    ui.ctx().request_repaint();
}

fn draw_perspective_crawl(ui: &mut egui::Ui, rect: Rect, title: &str, body: &str, progress: f32) {
    let mut lines = Vec::new();
    if !title.is_empty() {
        lines.push(title.to_string());
        lines.push(String::new());
    }
    for line in body.lines() {
        lines.push(line.to_string());
    }
    let travel = rect.height() * 1.85;
    let start_plane = -rect.height() * 0.05 + progress * travel;
    let line_gap = 78.0;
    for (index, line) in lines.iter().enumerate() {
        let plane_y = start_plane - index as f32 * line_gap;
        if plane_y < -80.0 || plane_y > rect.height() * 1.4 {
            continue;
        }
        let color = if index == 0 {
            GOLD
        } else {
            Color32::from_rgb(0xF4, 0xE4, 0xB3)
        };
        draw_angled_line(ui, rect, line, plane_y, 64.0, color);
    }
}

fn draw_angled_line(ui: &egui::Ui, rect: Rect, line: &str, plane_y: f32, base_size: f32, color: Color32) {
    if line.is_empty() {
        return;
    }
    let galley = ui
        .painter()
        .layout_no_wrap(line.to_string(), FontId::proportional(base_size), color);
    let width = galley.size().x;
    let height = galley.size().y.max(1.0);
    let tex = ui.ctx().fonts(|fonts| fonts.font_image_resolution());
    let tex_w = tex[0].max(1) as f32;
    let tex_h = tex[1].max(1) as f32;
    for placed in &galley.rows {
        let mut mesh = placed.row.visuals.mesh.clone();
        for vertex in &mut mesh.vertices {
            let local_x = placed.pos.x + vertex.pos.x - width * 0.5;
            let local_y = placed.pos.y + vertex.pos.y;
            let vertex_plane = plane_y + (height - local_y);
            let Some((screen, _scale, fade)) = project(rect, local_x, vertex_plane) else {
                vertex.color = Color32::TRANSPARENT;
                continue;
            };
            vertex.pos = screen;
            vertex.uv = Pos2::new(vertex.uv.x / tex_w, vertex.uv.y / tex_h);
            vertex.color = Color32::from_rgba_unmultiplied(
                color.r(),
                color.g(),
                color.b(),
                (fade * 255.0) as u8,
            );
        }
        ui.painter().add(egui::Shape::mesh(mesh));
    }
}

fn project(rect: Rect, local_x: f32, plane_y: f32) -> Option<(Pos2, f32, f32)> {
    let tilt_y = plane_y * TILT.cos();
    let depth = (plane_y * TILT.sin()).max(0.0);
    let perspective = (rect.width() * 0.62).max(220.0);
    let scale = perspective / (perspective + depth);
    let fade = if plane_y > rect.height() * 0.78 {
        ((rect.height() * 1.05 - plane_y) / (rect.height() * 0.27)).clamp(0.0, 1.0)
    } else if plane_y < rect.height() * 0.18 {
        (plane_y / (rect.height() * 0.18)).clamp(0.0, 1.0)
    } else {
        1.0
    };
    let screen = Pos2::new(
        rect.center().x + local_x * scale,
        rect.max.y - tilt_y * scale,
    );
    if screen.y < rect.min.y - 40.0 || screen.y > rect.max.y + 40.0 {
        return None;
    }
    Some((screen, scale, fade))
}

fn draw_stars(ui: &egui::Ui, rect: Rect) {
    for i in 0..48 {
        let x = rect.min.x + ((i * 97) % 1000) as f32 / 1000.0 * rect.width();
        let y = rect.min.y + ((i * 53) % 1000) as f32 / 1000.0 * rect.height();
        ui.painter().circle_filled(
            Pos2::new(x, y),
            if i % 5 == 0 { 1.6 } else { 1.0 },
            Color32::from_white_alpha(140),
        );
    }
}

fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn crawl_narrows_toward_the_top() {
        let rect = Rect::from_min_max(Pos2::ZERO, Pos2::new(1000.0, 800.0));
        let near = project(rect, 200.0, 80.0).unwrap();
        let far = project(rect, 200.0, 520.0).unwrap();
        assert!(far.1 < near.1, "farther crawl lines should shrink");
        assert!(far.0.x.abs() - rect.center().x.abs() < (near.0.x - rect.center().x).abs());
        assert!(far.0.y < near.0.y, "farther crawl lines should sit higher");
    }
}
