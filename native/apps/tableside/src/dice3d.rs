//! Self-contained 3D dice renderer for the local player TV.

#[path = "dice3d/geometry.rs"]
mod geometry;
#[path = "dice3d/material.rs"]
mod material;
#[path = "dice3d/math.rs"]
mod math;
#[path = "dice3d/motion.rs"]
mod motion;
#[path = "dice3d/render.rs"]
mod render;

#[cfg(test)]
#[path = "dice3d/tests.rs"]
mod tests;

use std::collections::HashMap;
use std::sync::Arc;

use eframe::egui::{self, Align2, Color32, FontId, Pos2, Rect, Vec2};
use parking_lot::Mutex;
use tableside_core::player::DiceThrow;

use geometry::*;
use material::*;
use math::*;
use motion::*;
use render::*;

fn cache_id(ctx: &egui::Context) -> egui::Id {
    if crate::tv::is_preview(ctx) {
        egui::Id::unique("tableside-preview-dice-3d")
    } else {
        egui::Id::unique("tableside-tv-dice-3d")
    }
}

fn preference_id() -> egui::Id {
    egui::Id::unique("tableside-tv-dice-preference")
}

/// Publish the saved dice bag to the local TV viewport.
pub(crate) fn sync_preference(ctx: &egui::Context, prefs: &serde_json::Value) {
    let index = preset_index(prefs["diceLookPreset"].as_str());
    ctx.data_mut(|d| d.insert_temp(preference_id(), index));
}

pub(crate) fn clear(ctx: &egui::Context) {
    let id = cache_id(ctx);
    ctx.data_mut(|d| d.remove::<Arc<Mutex<Scene>>>(id));
}

pub(crate) fn picker(ui: &mut egui::Ui, prefs: &serde_json::Value) -> Option<&'static str> {
    let current = preset_index(prefs["diceLookPreset"].as_str());
    let mut selected = None;
    ui.horizontal_wrapped(|ui| {
        let (rect, _) = ui.allocate_exact_size(Vec2::splat(18.0), egui::Sense::hover());
        swatch(ui, rect, &presets()[current]);
        ui.label("Dice bag");
        let width = ui.available_width().clamp(100.0, 160.0);
        egui::ComboBox::from_id_salt("dice-look-preset")
            .selected_text(&presets()[current].label)
            .width(width)
            .show_ui(ui, |ui| {
                for (i, preset) in presets().iter().enumerate() {
                    ui.horizontal(|ui| {
                        let (rect, _) =
                            ui.allocate_exact_size(Vec2::splat(16.0), egui::Sense::hover());
                        swatch(ui, rect, preset);
                        if ui
                            .selectable_label(i == current, &preset.label)
                            .on_hover_text(&preset.blurb)
                            .clicked()
                        {
                            selected = Some(preset.id.as_str());
                        }
                    });
                }
            });
    });
    selected
}

fn swatch(ui: &egui::Ui, rect: Rect, preset: &Preset) {
    let c = preset.body;
    let color = Color32::from_rgb((c >> 16) as u8, (c >> 8) as u8, c as u8);
    let points = (0..6)
        .map(|i| {
            let a = -std::f32::consts::FRAC_PI_2 + i as f32 * std::f32::consts::TAU / 6.0;
            rect.center() + Vec2::new(a.cos(), a.sin()) * rect.width() * 0.48
        })
        .collect();
    ui.painter().add(egui::Shape::convex_polygon(
        points,
        color,
        egui::Stroke::new(1.0, Color32::from_gray(150)),
    ));
}

struct Scene {
    started_at: i64,
    faces: Vec<(u32, i32)>,
    dropped: Vec<usize>,
    dice: Vec<Die>,
    prepared: Vec<PreparedDie>,
    material: MaterialHandle,
    textures: Vec<Option<(egui::TextureHandle, Rect)>>,
    shadow: Option<egui::TextureHandle>,
    rendered: Option<(i64, usize, usize)>,
    order: Vec<usize>,
    camera: Option<Camera>,
    poses: Vec<Pose>,
}

type MaterialHandle = Arc<Material>;

impl Scene {
    fn new(throw: &DiceThrow, preset: usize) -> Self {
        let specs = plan(&throw.faces, &throw.dropped);
        let grid = landing_grid(specs.len());
        let mut rng = Rng(throw.started_at as u64);
        let mut meshes: HashMap<(u32, FaceSet, Option<String>), Arc<Mesh>> = HashMap::new();
        let mut dice = Vec::new();
        for (i, spec) in specs.into_iter().enumerate() {
            let shape = shape_sides(spec.sides);
            let unusual = (spec.set == FaceSet::Standard
                && (spec.value < 1 || spec.value > shape as i32))
                .then(|| spec.label.clone());
            let key = (shape, spec.set, unusual);
            let mesh = if let Some(mesh) = meshes.get(&key) {
                // The geometry and labels are shared, but each result has its own landing.
                let mut copy = (**mesh).clone();
                set_result(&mut copy, &spec);
                Arc::new(copy)
            } else {
                let mesh = Arc::new(Mesh::new(&spec));
                meshes.insert(key, mesh.clone());
                mesh
            };
            dice.push(Die::new(spec, mesh, i, grid[i], &mut rng));
        }
        let material = Material::get(preset);
        let prepared = dice
            .iter()
            .map(|d| PreparedDie::new(d, &material))
            .collect();
        let textures = (0..dice.len()).map(|_| None).collect();
        Self {
            started_at: throw.started_at,
            faces: throw.faces.clone(),
            dropped: throw.dropped.clone(),
            dice,
            prepared,
            material,
            textures,
            shadow: None,
            rendered: None,
            order: Vec::new(),
            camera: None,
            poses: Vec::new(),
        }
    }

    fn set_preset(&mut self, preset: usize) {
        if self.material.look.id != presets()[preset].id {
            self.material = Material::get(preset);
            self.prepared = self
                .dice
                .iter()
                .map(|d| PreparedDie::new(d, &self.material))
                .collect();
            self.rendered = None;
        }
    }

    fn frame(&mut self, elapsed: i64, width: usize, height: usize) -> Vec<Option<Sprite>> {
        let t = (elapsed as f32 / THROW_MS as f32).clamp(0.0, 1.0);
        let poses: Vec<Pose> = self.dice.iter().map(|d| d.sample(t)).collect();
        let camera = Camera::new(width as f32, height as f32, &self.dice, &poses);
        let render = |i: usize| {
            render_die(
                &self.dice[i],
                &self.prepared[i],
                &poses[i],
                &camera,
                &self.material,
                &poses,
            )
        };
        let workers = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(1)
            .min(4)
            .min(self.dice.len());
        let sprites = if workers <= 1 {
            (0..self.dice.len()).map(render).collect()
        } else {
            let mut out: Vec<Option<Sprite>> = (0..self.dice.len()).map(|_| None).collect();
            std::thread::scope(|scope| {
                let mut handles = Vec::new();
                for worker in 0..workers {
                    let render = &render;
                    let count = self.dice.len();
                    handles.push(scope.spawn(move || {
                        (worker..count)
                            .step_by(workers)
                            .map(|i| (i, render(i)))
                            .collect::<Vec<_>>()
                    }));
                }
                for handle in handles {
                    if let Ok(items) = handle.join() {
                        for (i, sprite) in items {
                            out[i] = sprite;
                        }
                    }
                }
            });
            out
        };
        self.order = (0..self.dice.len()).collect();
        self.order.sort_by(|&a, &b| {
            camera
                .project(poses[b].position)
                .z
                .total_cmp(&camera.project(poses[a].position).z)
        });
        self.camera = Some(camera);
        self.poses = poses;
        sprites
    }
}

pub(crate) fn draw(ui: &mut egui::Ui, throw: &DiceThrow, now: i64) {
    let rect = ui.max_rect();
    if !rect.is_positive() || !rect.width().is_finite() || !rect.height().is_finite() {
        return;
    }
    let ctx = ui.ctx().clone();
    let preset = ctx
        .data(|d| d.get_temp::<usize>(preference_id()))
        .unwrap_or_else(|| preset_index(throw.look_preset.as_deref()));
    let id = cache_id(&ctx);
    let existing = ctx.data(|d| d.get_temp::<Arc<Mutex<Scene>>>(id));
    let scene = match existing {
        Some(scene)
            if {
                let s = scene.lock();
                s.started_at == throw.started_at
                    && s.faces == throw.faces
                    && s.dropped == throw.dropped
            } =>
        {
            scene
        }
        _ => {
            let scene = Arc::new(Mutex::new(Scene::new(throw, preset)));
            ctx.data_mut(|d| d.insert_temp(id, scene.clone()));
            scene
        }
    };
    let elapsed = now - throw.started_at;
    let mut scene = scene.lock();
    scene.set_preset(preset);

    let mut scale = ctx.pixels_per_point().min(2.0);
    let limit = if elapsed < THROW_MS {
        if scene.dice.len() > 6 {
            Vec2::new(1024.0, 640.0)
        } else {
            Vec2::new(1280.0, 800.0)
        }
    } else if scene.dice.len() > 6 {
        Vec2::new(1280.0, 800.0)
    } else {
        Vec2::new(1920.0, 1200.0)
    };
    scale = scale
        .min(limit.x / rect.width())
        .min(limit.y / rect.height());
    let max_texture = ctx.input(|i| i.max_texture_side).max(1) as f32;
    scale = scale
        .min(max_texture / rect.width())
        .min(max_texture / rect.height());
    let width = (rect.width() * scale).round().max(1.0) as usize;
    let height = (rect.height() * scale).round().max(1.0) as usize;
    let time = elapsed.clamp(0, THROW_MS);
    let key = (time, width, height);

    if scene.rendered != Some(key) {
        let sprites = scene.frame(time, width, height);
        for (i, sprite) in sprites.into_iter().enumerate() {
            match sprite {
                Some(sprite) => {
                    let image = egui::ColorImage::new([sprite.width, sprite.height], sprite.pixels);
                    let local = Rect::from_min_max(
                        Pos2::new(
                            sprite.x as f32 / width as f32,
                            sprite.y as f32 / height as f32,
                        ),
                        Pos2::new(
                            (sprite.x + sprite.width) as f32 / width as f32,
                            (sprite.y + sprite.height) as f32 / height as f32,
                        ),
                    );
                    if let Some((texture, bounds)) = &mut scene.textures[i] {
                        texture.set(image, egui::TextureOptions::LINEAR);
                        *bounds = local;
                    } else {
                        let texture = ctx.load_texture(
                            format!("tableside-die-{i}"),
                            image,
                            egui::TextureOptions::LINEAR,
                        );
                        scene.textures[i] = Some((texture, local));
                    }
                }
                None => scene.textures[i] = None,
            }
        }
        scene.rendered = Some(key);
    }
    if scene.shadow.is_none() {
        scene.shadow = Some(ctx.load_texture(
            "tableside-dice-shadow",
            shadow_image(),
            egui::TextureOptions::LINEAR,
        ));
    }

    let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
    if let (Some(camera), Some(shadow)) = (scene.camera, &scene.shadow) {
        let mut mesh = egui::Mesh::with_texture(shadow.id());
        for (i, die) in scene.dice.iter().enumerate() {
            let Some(pose) = scene.poses.get(i) else {
                continue;
            };
            let center = shadow_center(die, pose);
            let radius = shadow_radius(die);
            let opacity = if die.spec.dropped { 0.35 } else { 0.85 };
            let corners = [(-1.0, -1.0), (1.0, -1.0), (1.0, 1.0), (-1.0, 1.0)];
            let base = mesh.vertices.len() as u32;
            let mut visible = true;
            for (dx, dz) in corners {
                let p = center + v(dx * radius, 0.0, dz * radius);
                if (p - camera.position).dot(camera.forward) <= 0.1 {
                    visible = false;
                }
            }
            if !visible {
                continue;
            }
            for (dx, dz) in corners {
                let p = camera.project(center + v(dx * radius, 0.0, dz * radius));
                mesh.vertices.push(egui::epaint::Vertex {
                    pos: Pos2::new(
                        rect.left() + p.x / width as f32 * rect.width(),
                        rect.top() + p.y / height as f32 * rect.height(),
                    ),
                    uv: Pos2::new((dx + 1.0) * 0.5, (dz + 1.0) * 0.5),
                    color: Color32::WHITE.gamma_multiply(opacity),
                });
            }
            mesh.indices
                .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
        }
        painter.add(egui::Shape::mesh(mesh));
    }
    for &i in &scene.order {
        if let Some((texture, bounds)) = &scene.textures[i] {
            let target = Rect::from_min_max(
                rect.min + bounds.min.to_vec2() * rect.size(),
                rect.min + bounds.max.to_vec2() * rect.size(),
            );
            painter.image(
                texture.id(),
                target,
                Rect::from_min_max(Pos2::ZERO, Pos2::new(1.0, 1.0)),
                Color32::WHITE,
            );
        }
    }
    drop(scene);
    let mut card = ui.new_child(egui::UiBuilder::new().max_rect(rect));
    card.set_clip_rect(rect.intersect(ui.clip_rect()));
    card.multiply_opacity((elapsed as f32 / 800.0).clamp(0.0, 1.0));
    draw_result(&mut card, throw, elapsed);
}

fn display_font(ui: &egui::Ui, size: f32) -> FontId {
    let family = crate::theme::display();
    let exists = ui
        .ctx()
        .fonts(|f| f.definitions().families.contains_key(&family));
    if exists {
        FontId::new(size, family)
    } else {
        FontId::proportional(size)
    }
}

fn fitted_text(
    painter: &egui::Painter,
    center: Pos2,
    text: &str,
    mut font: FontId,
    max_width: f32,
    color: Color32,
) {
    let galley = painter.layout_no_wrap(text.to_owned(), font.clone(), color);
    if galley.size().x > max_width && galley.size().x > 0.0 {
        font.size *= (max_width / galley.size().x).max(0.3);
    }
    painter.text(center, Align2::CENTER_CENTER, text, font, color);
}

fn card_shape(sides: u32, rect: Rect) -> Vec<Pos2> {
    let points: &[(f32, f32)] = match sides {
        0..=4 => &[(0.5, 0.0), (1.0, 1.0), (0.0, 1.0)],
        5..=6 => &[(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)],
        7..=10 => &[(0.5, 0.0), (1.0, 0.5), (0.5, 1.0), (0.0, 0.5)],
        11..=12 => &[
            (0.5, 0.0),
            (0.95, 0.25),
            (0.95, 0.75),
            (0.5, 1.0),
            (0.05, 0.75),
            (0.05, 0.25),
        ],
        100.. => {
            return (0..24)
                .map(|i| {
                    let a = i as f32 / 24.0 * std::f32::consts::TAU;
                    rect.center() + Vec2::new(a.cos(), a.sin()) * rect.width() * 0.5
                })
                .collect()
        }
        _ => &[
            (0.5, 0.0),
            (0.93, 0.25),
            (0.93, 0.75),
            (0.5, 1.0),
            (0.07, 0.75),
            (0.07, 0.25),
        ],
    };
    points
        .iter()
        .map(|&(x, y)| rect.min + Vec2::new(x * rect.width(), y * rect.height()))
        .collect()
}

fn draw_result(ui: &mut egui::Ui, throw: &DiceThrow, elapsed: i64) {
    let rect = ui.max_rect();
    let unit = rect.width().min(rect.height()).max(1.0);
    let width = (rect.width() * 0.22).min(rect.height() * 0.28).max(1.0);
    let padding = unit * 0.016;
    let inner = (width - padding * 2.0).max(1.0);
    let gap = rect.height() * 0.008;
    let reveal = if plan_is_empty(throw) {
        1.0
    } else {
        ((elapsed - THROW_MS) as f32 / 350.0).clamp(0.0, 1.0)
    };
    let shown = throw.faces.len().min(12);
    let mut die_size = unit * 0.054;
    let mut columns = ((inner + gap) / (die_size + gap)).floor().max(1.0) as usize;
    if shown > 0 && columns > shown {
        columns = shown;
    }
    die_size = die_size.min(inner);
    let rows = shown.div_ceil(columns.max(1));
    let mode = match throw.mode.as_deref() {
        Some("advantage") => Some("ADVANTAGE"),
        Some("disadvantage") => Some("DISADVANTAGE"),
        Some("crit") => Some("CRIT"),
        _ => None,
    };
    let natural = if throw.detail.contains("Crit success") {
        Some(("CRIT SUCCESS", Color32::from_rgb(0x7c, 0xb8, 0x7a)))
    } else if throw.detail.contains("Crit fail") {
        Some(("CRIT FAIL", Color32::from_rgb(0xc4, 0x5c, 0x5c)))
    } else {
        None
    };
    let kept_sum: i64 = throw
        .faces
        .iter()
        .enumerate()
        .filter(|(i, _)| !throw.dropped.contains(i))
        .map(|(_, (_, value))| *value as i64)
        .sum();
    let bonus = if throw.faces.is_empty() {
        0
    } else {
        throw.total as i64 - kept_sum
    };

    let small = (unit * 0.013).max(8.0);
    let mut header = padding + small + gap + unit * 0.017 + gap;
    if mode.is_some() {
        header += small + gap;
    }
    let mut body = 0.0;
    if natural.is_some() {
        body += small + gap;
    }
    if rows > 0 {
        body += rows as f32 * (die_size + gap);
    }
    if throw.faces.len() > shown {
        body += unit * 0.016 + gap;
    }
    if bonus != 0 {
        body += unit * 0.016 + gap;
    }
    body += unit * 0.046 + gap;
    let height = header + body * reveal + padding;
    let card = Rect::from_min_size(
        Pos2::new(
            rect.right() - rect.width() * 0.024 - width,
            rect.top() + rect.height() * 0.06,
        ),
        Vec2::new(width, height),
    );
    let painter = ui.painter().with_clip_rect(card.intersect(ui.clip_rect()));
    ui.painter().rect_filled(
        card.translate(Vec2::new(0.0, unit * 0.006))
            .expand(unit * 0.004),
        unit * 0.016,
        Color32::from_black_alpha(45),
    );
    ui.painter().rect_filled(
        card,
        unit * 0.012,
        Color32::from_rgba_unmultiplied(8, 6, 4, 184),
    );

    let muted = Color32::from_rgb(0xc4, 0xa5, 0x74);
    let cream = Color32::from_rgb(0xf4, 0xe6, 0xc3);
    let cx = card.center().x;
    let mut y = card.top() + padding;
    let source = if throw.source.trim().is_empty() {
        "DICE".to_string()
    } else {
        throw.source.trim().to_uppercase()
    };
    let text = |ui: &egui::Ui, y: &mut f32, value: &str, font: FontId, color: Color32| {
        let h = font.size;
        let clipped = ui.painter().with_clip_rect(painter.clip_rect());
        fitted_text(
            &clipped,
            Pos2::new(cx, *y + h * 0.5),
            value,
            font,
            inner,
            color,
        );
        *y += h + gap;
    };
    text(ui, &mut y, &source, FontId::proportional(small), muted);
    text(
        ui,
        &mut y,
        &throw.expr,
        FontId::proportional(unit * 0.017),
        Color32::from_rgb(0xe8, 0xd4, 0xa8),
    );
    if let Some(mode) = mode {
        text(ui, &mut y, mode, FontId::proportional(small), muted);
    }
    if reveal <= 0.0 {
        return;
    }
    let mut result = ui.new_child(egui::UiBuilder::new().max_rect(card));
    result.set_clip_rect(card.intersect(ui.clip_rect()));
    result.multiply_opacity(reveal);
    if let Some((label, color)) = natural {
        text(&result, &mut y, label, FontId::proportional(small), color);
    }
    for row in 0..rows {
        let start = row * columns;
        let end = (start + columns).min(shown);
        let count = end - start;
        let row_width = count as f32 * die_size + (count.saturating_sub(1)) as f32 * gap;
        for (col, index) in (start..end).enumerate() {
            let (sides, value) = throw.faces[index];
            let cell = Rect::from_min_size(
                Pos2::new(cx - row_width / 2.0 + col as f32 * (die_size + gap), y),
                Vec2::splat(die_size),
            );
            let dropped = throw.dropped.contains(&index);
            let alpha = if dropped { 0.35 } else { 1.0 };
            let border = if sides == 20 && !dropped && natural.is_some() {
                if value.abs() == 20 && throw.detail.contains("Crit success") {
                    Color32::from_rgb(0x7c, 0xb8, 0x7a)
                } else if value.abs() == 1 && throw.detail.contains("Crit fail") {
                    Color32::from_rgb(0xc4, 0x5c, 0x5c)
                } else {
                    Color32::from_rgb(0xd4, 0xb0, 0x6a)
                }
            } else {
                Color32::from_rgb(0xd4, 0xb0, 0x6a)
            };
            result.painter().add(egui::Shape::convex_polygon(
                card_shape(sides, cell),
                Color32::from_rgb(0x2a, 0x1e, 0x0e).gamma_multiply(alpha),
                egui::Stroke::new((unit * 0.0015).max(1.0), border.gamma_multiply(alpha)),
            ));
            let label = if sides >= 100 {
                if value.abs() >= 100 {
                    "00".to_string()
                } else {
                    format!("{:02}", value.abs())
                }
            } else {
                value.to_string()
            };
            let center = if sides <= 4 {
                cell.center() + Vec2::new(0.0, die_size * 0.16)
            } else {
                cell.center()
            };
            fitted_text(
                result.painter(),
                center,
                &label,
                display_font(&result, unit * 0.022),
                die_size * 0.8,
                cream.gamma_multiply(alpha),
            );
        }
        y += die_size + gap;
    }
    if throw.faces.len() > shown {
        text(
            &result,
            &mut y,
            &format!("+{}", throw.faces.len() - shown),
            FontId::proportional(unit * 0.016),
            muted,
        );
    }
    if bonus != 0 {
        text(
            &result,
            &mut y,
            &format!("{bonus:+}"),
            FontId::proportional(unit * 0.016),
            muted,
        );
    }
    text(
        &result,
        &mut y,
        &throw.total.to_string(),
        display_font(&result, unit * 0.046),
        Color32::from_rgb(0xe8, 0xc5, 0x6b),
    );
}

fn plan_is_empty(throw: &DiceThrow) -> bool {
    throw.faces.is_empty()
}

pub(crate) fn dropped_faces(faces: &[(u32, i32)], detail: &str) -> Vec<usize> {
    if faces.len() != 2 || !faces.iter().all(|(sides, _)| *sides == 20) {
        return Vec::new();
    }
    let kept = if detail.contains("(advantage:") {
        faces[0].1.max(faces[1].1)
    } else if detail.contains("(disadvantage:") {
        faces[0].1.min(faces[1].1)
    } else {
        return Vec::new();
    };
    faces
        .iter()
        .enumerate()
        .filter(|(_, (_, value))| *value != kept)
        .map(|(i, _)| i)
        .collect()
}
