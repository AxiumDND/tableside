//! Light-of-day overlay shared by the local TV and the remote player client.

use eframe::egui::{self, Color32, Pos2, Rect, Stroke, Vec2};
use tableside_core::calendar::PlayerCalendarMark;

pub fn draw(ctx: &egui::Context, rect: Rect, mark: PlayerCalendarMark) {
    draw_on_layer(
        ctx,
        rect,
        mark,
        egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::unique("player-calendar-light"),
        ),
    );
}

pub fn draw_on_layer(
    ctx: &egui::Context,
    rect: Rect,
    mark: PlayerCalendarMark,
    layer: egui::LayerId,
) {
    if !rect.is_positive() {
        return;
    }
    let painter = ctx.layer_painter(layer).with_clip_rect(rect);
    let icon = (rect.height() * 0.078).clamp(32.0, 120.0);
    let font_size = (rect.height() * 0.014).clamp(10.0, 18.0);
    let text = Color32::from_rgb(0xF4, 0xE6, 0xC3);
    let label = painter.layout_no_wrap(
        mark.label().to_uppercase(),
        egui::FontId::proportional(font_size),
        text,
    );
    let pad = (icon * 0.08).max(4.0);
    let width = icon.max(label.size().x) + pad * 2.0;
    let height = icon + label.size().y + pad * 2.0;
    let max = Pos2::new(
        rect.right() - (rect.width() * 0.0015).max(4.0),
        rect.top() + (rect.height() * 0.0015).max(4.0) + height,
    );
    let badge = Rect::from_min_max(Pos2::new(max.x - width, max.y - height), max);
    painter.rect_filled(badge, 6.0, Color32::from_rgba_unmultiplied(8, 6, 4, 158));
    let origin = Pos2::new(badge.center().x - icon / 2.0, badge.top() + pad);
    let scale = icon / 64.0;
    let p = |x: f32, y: f32| origin + Vec2::new(x * scale, y * scale);
    let color = match mark {
        PlayerCalendarMark::Sunrise | PlayerCalendarMark::Morning => {
            Color32::from_rgb(0xF0, 0xC1, 0x4B)
        }
        PlayerCalendarMark::Afternoon => Color32::from_rgb(0xE0, 0x8A, 0x3C),
        PlayerCalendarMark::Sunset => Color32::from_rgb(0xD4, 0x6A, 0x2E),
        PlayerCalendarMark::Night => Color32::from_rgb(0xC9, 0xD4, 0xE8),
    };
    let stroke = Stroke::new((2.6 * scale).max(1.0), color);
    let line = |a: (f32, f32), b: (f32, f32)| {
        painter.line_segment([p(a.0, a.1), p(b.0, b.1)], stroke);
    };
    match mark {
        PlayerCalendarMark::Sunrise | PlayerCalendarMark::Sunset => {
            let dy = if mark == PlayerCalendarMark::Sunset {
                2.0
            } else {
                0.0
            };
            line((32.0, 8.0 + dy), (32.0, 18.0));
            line((12.0, 20.0 + dy), (19.0, 27.0 + dy));
            line((52.0, 20.0 + dy), (45.0, 27.0 + dy));
            line((6.0, 38.0 + dy), (16.0, 38.0 + dy));
            line((58.0, 38.0 + dy), (48.0, 38.0 + dy));
            let horizon = 42.0 + dy;
            let points: Vec<Pos2> = (0..=24)
                .map(|i| {
                    let angle = std::f32::consts::PI * i as f32 / 24.0;
                    p(32.0 + 14.0 * angle.cos(), horizon - 14.0 * angle.sin())
                })
                .collect();
            painter.add(egui::Shape::convex_polygon(points, color, stroke));
            line((4.0, 44.0 + dy), (60.0, 44.0 + dy));
        }
        PlayerCalendarMark::Morning | PlayerCalendarMark::Afternoon => {
            let cy = if mark == PlayerCalendarMark::Morning {
                28.0
            } else {
                34.0
            };
            painter.circle_filled(p(32.0, cy), 11.0 * scale, color);
            for i in 0..8 {
                let angle = std::f32::consts::TAU * i as f32 / 8.0;
                let (sin, cos) = angle.sin_cos();
                line(
                    (32.0 + 16.0 * cos, cy + 16.0 * sin),
                    (32.0 + 22.0 * cos, cy + 22.0 * sin),
                );
            }
        }
        PlayerCalendarMark::Night => {
            // Outer circle and an offset inner circle form the crescent.
            let outer = (30.0_f32, 32.0_f32);
            let inner = (40.0_f32, 27.0_f32);
            let r1 = 19.0_f32;
            let r2 = 16.0_f32;
            let dx = inner.0 - outer.0;
            let dy = inner.1 - outer.1;
            let d = (dx * dx + dy * dy).sqrt();
            let a = (r1 * r1 - r2 * r2 + d * d) / (2.0 * d);
            let h = (r1 * r1 - a * a).sqrt();
            let mid = (outer.0 + a * dx / d, outer.1 + a * dy / d);
            let first = (mid.0 + h * dy / d, mid.1 - h * dx / d);
            let second = (mid.0 - h * dy / d, mid.1 + h * dx / d);
            let angle = |c: (f32, f32), q: (f32, f32)| (q.1 - c.1).atan2(q.0 - c.0);
            let tau = std::f32::consts::TAU;
            let o1 = angle(outer, first);
            let mut outer_sweep = (angle(outer, second) - o1).rem_euclid(tau);
            // Choose the long outer arc.
            let mut start_outer = o1;
            let mut end_outer = second;
            if outer_sweep < std::f32::consts::PI {
                outer_sweep = tau - outer_sweep;
                start_outer = angle(outer, second);
                end_outer = first;
            }
            let start_point = if outer_sweep >= 0.0 && (start_outer - o1).abs() < 0.001 {
                first
            } else {
                second
            };
            let mut outer_points = Vec::new();
            for i in 0..=32 {
                let t = start_outer + outer_sweep * i as f32 / 32.0;
                outer_points.push((outer.0 + r1 * t.cos(), outer.1 + r1 * t.sin()));
            }
            let i1 = angle(inner, end_outer);
            let mut inner_sweep = (angle(inner, start_point) - i1 + std::f32::consts::PI)
                .rem_euclid(tau)
                - std::f32::consts::PI;
            if inner_sweep.abs() < 0.0001 {
                inner_sweep = 0.0;
            }
            let mut inner_points = Vec::new();
            for i in 0..=32 {
                let t = i1 + inner_sweep * i as f32 / 32.0;
                inner_points.push((inner.0 + r2 * t.cos(), inner.1 + r2 * t.sin()));
            }
            // Pair corresponding points from the outer arc to build a triangle strip.
            let mut mesh = egui::Mesh::default();
            for i in 0..=32 {
                let o = outer_points[i];
                let n = inner_points[32 - i];
                mesh.colored_vertex(p(o.0, o.1), color);
                mesh.colored_vertex(p(n.0, n.1), color);
                if i < 32 {
                    let k = (i * 2) as u32;
                    mesh.add_triangle(k, k + 1, k + 2);
                    mesh.add_triangle(k + 1, k + 3, k + 2);
                }
            }
            painter.add(egui::Shape::mesh(mesh));
        }
    }
    painter.galley(
        Pos2::new(
            badge.center().x - label.size().x / 2.0,
            origin.y + icon + pad * 0.3,
        ),
        label,
        text,
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn draws_each_light_mark_in_the_top_right() {
        for mark in [
            PlayerCalendarMark::Sunrise,
            PlayerCalendarMark::Morning,
            PlayerCalendarMark::Afternoon,
            PlayerCalendarMark::Sunset,
            PlayerCalendarMark::Night,
        ] {
            let ctx = egui::Context::default();
            let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(1280.0, 720.0));
            let mut output = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(rect),
                    ..Default::default()
                },
                |ui| draw(ui.ctx(), rect, mark),
            );
            let found = output.shapes.iter().any(|shape| match &shape.shape {
                egui::Shape::Text(text) => {
                    text.galley.text() == mark.label().to_uppercase()
                        && text.pos.x > 1000.0
                        && text.pos.y < 200.0
                }
                _ => false,
            });
            output.textures_delta.clear();
            assert!(found, "{mark:?}");
        }
    }
}
