use super::geometry::*;
use super::material::*;
use super::math::*;
use super::motion::*;
use eframe::egui::Color32;
use std::sync::{Arc, OnceLock};

#[derive(Clone, Copy, Debug)]
pub(super) struct Camera {
    pub position: V,
    pub forward: V,
    pub right: V,
    pub up: V,
    pub focal: f32,
    pub width: f32,
    pub height: f32,
}

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Projected {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

impl Camera {
    pub fn new(width: f32, height: f32, dice: &[Die], poses: &[Pose]) -> Self {
        let mut position = CAMERA;
        let mut look = LOOK_AT;
        let mut fov = 32.0_f32;
        let punch = poses.iter().map(|p| p.punch).fold(0.0, f32::max);
        if punch > 0.01 {
            if let Some(die) = dice.iter().find(|d| d.spec.flair() != Flair::None) {
                look = v(
                    lerp(LOOK_AT.x, die.end.x, punch * 0.55),
                    LOOK_AT.y + punch * 0.35,
                    lerp(LOOK_AT.z, die.end.z, punch * 0.55),
                );
                let target = v(
                    die.end.x * 0.35 + CAMERA.x * 0.65,
                    CAMERA.y - punch * 1.4,
                    CAMERA.z - punch * 2.8,
                );
                position = CAMERA.lerp(target, punch * 0.85);
                fov -= punch * 5.5;
            }
        }
        let forward = (look - position).norm();
        let right = forward.cross(Y).norm();
        let up = right.cross(forward).norm();
        Self {
            position,
            forward,
            right,
            up,
            focal: height * 0.5 / (fov.to_radians() * 0.5).tan(),
            width,
            height,
        }
    }

    pub fn project(&self, p: V) -> Projected {
        let d = p - self.position;
        let z = d.dot(self.forward).max(0.01);
        Projected {
            x: self.width * 0.5 + d.dot(self.right) * self.focal / z,
            y: self.height * 0.5 - d.dot(self.up) * self.focal / z,
            z,
        }
    }
}

#[derive(Clone)]
pub(super) struct Sprite {
    pub x: usize,
    pub y: usize,
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<Color32>,
}

#[derive(Clone, Copy)]
struct Lighting {
    key: V,
    fill: V,
    rim: V,
    flash: V,
    flash_dir: V,
    exposure: f32,
}

fn environment(d: V) -> V {
    static COLORS: OnceLock<[V; 7]> = OnceLock::new();
    let c = COLORS.get_or_init(|| {
        [
            hex(0xd8dde4),
            hex(0xa8b8c8),
            hex(0xc4c8d0),
            hex(0x1a1c22),
            hex(0xe8eef8),
            hex(0xb8cae0),
            hex(0xdce4f0),
        ]
    });
    // Cool daylight studio: bright ceiling, darker floor, and soft side panels.
    let sky = if d.y > 0.35 {
        c[0].lerp(c[1], (d.y - 0.35) / 0.65)
    } else if d.y > -0.15 {
        c[2].lerp(c[0], (d.y + 0.15) / 0.5)
    } else {
        c[3].lerp(c[2], ((d.y + 0.65) / 0.5).clamp(0.0, 1.0))
    };
    let panel = |dir: V, power: i32| d.dot(dir.norm()).max(0.0).powi(power);
    sky * 0.65
        + v(1.0, 1.0, 1.0) * (panel(v(0.0, 1.0, 0.0), 12) * 1.5)
        + c[4] * (panel(v(-6.5, 6.0, 5.0), 18) * 1.8)
        + c[5] * (panel(v(7.0, 4.5, -3.5), 14) * 1.1)
        + c[6] * (panel(v(1.0, 3.2, -8.0), 12) * 0.8)
}

fn reflect(view: V, n: V) -> V {
    n * (2.0 * view.dot(n)) - view
}

fn tone(color: V, exposure: f32) -> V {
    let mut c = color * exposure;
    let x = c.x.min(c.y).min(c.z);
    let offset = if x < 0.08 { x - 6.25 * x * x } else { 0.04 };
    c = c - v(offset, offset, offset);
    let peak = c.x.max(c.y).max(c.z);
    let start = 0.76;
    if peak >= start {
        let d = 1.0 - start;
        let new_peak = 1.0 - d * d / (peak + d - start);
        c = c * (new_peak / peak);
        let g = 1.0 - 1.0 / (0.15 * (peak - new_peak) + 1.0);
        c = c.lerp(v(new_peak, new_peak, new_peak), g);
    }
    c
}

fn encode(c: f32) -> u8 {
    static LUT: OnceLock<Vec<u8>> = OnceLock::new();
    let lut = LUT.get_or_init(|| {
        (0..=4096)
            .map(|i| (srgb(i as f32 / 4096.0) * 255.0 + 0.5) as u8)
            .collect()
    });
    lut[(c.clamp(0.0, 1.0) * 4096.0 + 0.5) as usize]
}

pub(super) fn premultiply(r: u8, g: u8, b: u8, alpha: f32) -> Color32 {
    let a = alpha.clamp(0.0, 1.0);
    Color32::from_rgba_premultiplied(
        (r as f32 * a + 0.5) as u8,
        (g as f32 * a + 0.5) as u8,
        (b as f32 * a + 0.5) as u8,
        (255.0 * a + 0.5) as u8,
    )
}

struct Surface {
    albedo: V,
    metal: f32,
    roughness: f32,
    clearcoat: f32,
    env: f32,
}

fn shade(s: &Surface, n: V, view: V, light: &Lighting, mat: &Material) -> V {
    let look = mat.look;
    let hemi = n.y * 0.5 + 0.5;
    let ambient = hex_constants().1.lerp(hex_constants().0, hemi) * 0.36;
    let env_diffuse = hex_constants().2.lerp(hex_constants().3, hemi);
    let mut diffuse = ambient + env_diffuse * (3.0 * s.env);
    let mut specular = V::default();
    let f0 = {
        let f = ((look.ior - 1.0) / (look.ior + 1.0)).powi(2);
        v(f, f, f).lerp(s.albedo, s.metal)
    };
    let nv = n.dot(view).clamp(0.0, 1.0);
    let rough = s.roughness.clamp(0.06, 1.0);
    let shininess = (2.0 / rough.powi(4).max(0.002) - 2.0).clamp(4.0, 600.0);
    let coat_shininess = (2.0 / look.clearcoat_roughness.powi(4).max(0.004)).clamp(8.0, 500.0);
    let lights = [
        (light.key, v(0.92, 0.94, 0.97)),
        (light.fill, v(0.20, 0.25, 0.38)),
        (light.rim, v(0.35, 0.40, 0.48)),
        (light.flash_dir, light.flash),
    ];
    for (dir, intensity) in lights {
        let nl = n.dot(dir).max(0.0);
        if nl <= 0.0 {
            continue;
        }
        diffuse += intensity * (nl / std::f32::consts::PI);
        let h = (dir + view).norm();
        let nh = n.dot(h).max(0.0);
        let spec = nh.powf(shininess) * (shininess + 8.0) / 32.0;
        let coat = nh.powf(coat_shininess) * 0.65;
        specular += intensity.mul(
            f0 * (spec * nl * look.specular_intensity)
                + v(1.0, 1.0, 1.0) * (coat * nl * s.clearcoat),
        );
    }
    let r = reflect(view, n);
    let env = environment(r) * (0.68 * s.env);
    let fresnel = (1.0 - nv).powi(5);
    let reflection = f0 + (v(1.0, 1.0, 1.0) - f0) * (fresnel * (1.0 - rough));
    let broad_env = env.lerp(env_diffuse * (0.9 * s.env), 0.55);
    let env_spec = broad_env.mul(reflection)
        * (look.specular_intensity * (1.0 - rough * 0.35) * lerp(1.0, 1.8, s.metal));
    let coat_env = broad_env * (s.clearcoat * (0.06 + 0.94 * fresnel) * 0.8);
    let sheen = mat.sheen * (look.sheen * (1.0 - nv).powi(3) * 0.5);
    let metal_fill = s.albedo.mul(diffuse) * (s.metal * 0.35);
    s.albedo.mul(diffuse) * (1.0 - s.metal) + metal_fill + specular + env_spec + coat_env + sheen
}

/// Flat faces allow the expensive lighting calculation to be reused across pixels.
#[derive(Clone, Copy)]
struct LightCache {
    dark: V,
    range: V,
    ink_dark: V,
    ink_range: V,
}

impl LightCache {
    fn new(
        tri: &Triangle,
        pose: &Pose,
        camera: &Camera,
        light: &Lighting,
        mat: &Material,
        dropped: bool,
    ) -> Self {
        let look = mat.look;
        let normal = pose.rotation.rot(tri.normal);
        let center = pose.position + pose.rotation.rot(average(&tri.p)) * pose.scale;
        let view = (camera.position - center).norm();
        let pair = |metal: f32| {
            let mut surface = Surface {
                albedo: V::default(),
                metal,
                roughness: (look.roughness * 1.07).max(0.08),
                clearcoat: if dropped {
                    look.clearcoat.min(0.25)
                } else {
                    look.clearcoat
                },
                env: look.env_map_intensity,
            };
            let dark = shade(&surface, normal, view, light, mat);
            surface.albedo = v(1.0, 1.0, 1.0);
            let bright = shade(&surface, normal, view, light, mat);
            (dark, bright - dark)
        };
        let (dark, range) = pair(look.metalness);
        let (ink_dark, ink_range) = if look.metalness > 0.15 {
            pair(0.15)
        } else {
            (dark, range)
        };
        Self {
            dark,
            range,
            ink_dark,
            ink_range,
        }
    }

    fn color(&self, surface: &Surface, body_metal: f32, bump: f32) -> V {
        let body = self.dark + self.range.mul(surface.albedo);
        let color = if body_metal > 0.15 {
            let ink = self.ink_dark + self.ink_range.mul(surface.albedo);
            let t = ((body_metal - surface.metal) / (body_metal - 0.15)).clamp(0.0, 1.0);
            body.lerp(ink, t)
        } else {
            body
        };
        let factor = 1.0 + bump;
        v(
            (color.x * factor).max(0.0),
            (color.y * factor).max(0.0),
            (color.z * factor).max(0.0),
        )
    }
}

fn hex_constants() -> (V, V, V, V) {
    static C: OnceLock<(V, V, V, V)> = OnceLock::new();
    *C.get_or_init(|| {
        (
            hex(0xe4ecf6),
            hex(0x161820),
            v(0.20, 0.20, 0.22),
            v(1.05, 1.08, 1.13),
        )
    })
}

pub(super) struct PreparedDie {
    pub glyphs: Vec<Arc<Glyph>>,
    pub inks: Vec<(V, f32)>,
    pub face_decals: Vec<Vec<usize>>,
}

impl PreparedDie {
    pub fn new(die: &Die, mat: &Material) -> Self {
        let mut face_decals = vec![Vec::new(); die.mesh.faces.len()];
        for (i, d) in die.mesh.decals.iter().enumerate() {
            face_decals[d.face].push(i);
        }
        Self {
            glyphs: die
                .mesh
                .decals
                .iter()
                .map(|d| glyph(die.spec.sides, &d.label))
                .collect(),
            inks: die
                .mesh
                .decals
                .iter()
                .map(|d| ink(mat.look, &die.spec, &d.label))
                .collect(),
            face_decals,
        }
    }
}

fn convex_hull(mut points: Vec<(f32, f32)>) -> Vec<(f32, f32)> {
    points.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.total_cmp(&b.1)));
    points.dedup();
    if points.len() < 3 {
        return points;
    }
    let cross = |o: (f32, f32), a: (f32, f32), b: (f32, f32)| {
        (a.0 - o.0) * (b.1 - o.1) - (a.1 - o.1) * (b.0 - o.0)
    };
    let mut hull: Vec<(f32, f32)> = Vec::new();
    for &p in &points {
        while hull.len() >= 2 && cross(hull[hull.len() - 2], hull[hull.len() - 1], p) <= 0.0 {
            hull.pop();
        }
        hull.push(p);
    }
    let lower = hull.len() + 1;
    for &p in points.iter().rev().skip(1) {
        while hull.len() >= lower && cross(hull[hull.len() - 2], hull[hull.len() - 1], p) <= 0.0 {
            hull.pop();
        }
        hull.push(p);
    }
    hull.pop();
    hull
}

#[derive(Clone, Copy)]
struct Fragment {
    depth: f32,
    local: V,
    triangle: u32,
}

pub(super) fn render_die(
    die: &Die,
    prepared: &PreparedDie,
    pose: &Pose,
    camera: &Camera,
    mat: &Material,
    poses: &[Pose],
) -> Option<Sprite> {
    let world: Vec<[V; 3]> = die
        .mesh
        .triangles
        .iter()
        .map(|t| {
            t.p.map(|p| pose.position + pose.rotation.rot(p) * pose.scale)
        })
        .collect();
    let projected: Vec<[Projected; 3]> =
        world.iter().map(|t| t.map(|p| camera.project(p))).collect();
    let mut min_x = f32::INFINITY;
    let mut min_y = f32::INFINITY;
    let mut max_x = f32::NEG_INFINITY;
    let mut max_y = f32::NEG_INFINITY;
    for t in &projected {
        for p in t {
            min_x = min_x.min(p.x);
            min_y = min_y.min(p.y);
            max_x = max_x.max(p.x);
            max_y = max_y.max(p.y);
        }
    }
    if !min_x.is_finite() || !min_y.is_finite() || !max_x.is_finite() || !max_y.is_finite() {
        return None;
    }
    let x0 = (min_x.floor() - 1.0).clamp(0.0, camera.width) as usize;
    let y0 = (min_y.floor() - 1.0).clamp(0.0, camera.height) as usize;
    let x1 = (max_x.ceil() + 1.0).clamp(0.0, camera.width) as usize;
    let y1 = (max_y.ceil() + 1.0).clamp(0.0, camera.height) as usize;
    if x1 <= x0 || y1 <= y0 {
        return None;
    }
    let width = x1 - x0;
    let height = y1 - y0;
    let mut buffer = vec![
        Fragment {
            depth: 0.0,
            local: V::default(),
            triangle: u32::MAX,
        };
        width * height
    ];

    for (index, tri) in die.mesh.triangles.iter().enumerate() {
        let normal = pose.rotation.rot(tri.normal);
        if normal.dot(camera.position - world[index][0]) <= 0.0 {
            continue;
        }
        let [a, b, c] = projected[index];
        let area = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
        if area.abs() < 1e-6 {
            continue;
        }
        let inv = 1.0 / area;
        let left = (a.x.min(b.x).min(c.x).floor().max(x0 as f32)) as usize;
        let right = (a.x.max(b.x).max(c.x).ceil().min(x1 as f32)) as usize;
        let top = (a.y.min(b.y).min(c.y).floor().max(y0 as f32)) as usize;
        let bottom = (a.y.max(b.y).max(c.y).ceil().min(y1 as f32)) as usize;
        for y in top..bottom {
            let py = y as f32 + 0.5;
            let mut scan_left = f32::INFINITY;
            let mut scan_right = f32::NEG_INFINITY;
            for (p, q) in [(a, b), (b, c), (c, a)] {
                if (p.y <= py && q.y >= py) || (q.y <= py && p.y >= py) {
                    if (q.y - p.y).abs() > 1e-6 {
                        let x = p.x + (py - p.y) * (q.x - p.x) / (q.y - p.y);
                        scan_left = scan_left.min(x);
                        scan_right = scan_right.max(x);
                    } else {
                        scan_left = scan_left.min(p.x.min(q.x));
                        scan_right = scan_right.max(p.x.max(q.x));
                    }
                }
            }
            if scan_left > scan_right {
                continue;
            }
            let row_left = ((scan_left - 1.0).floor().max(left as f32)) as usize;
            let row_right = ((scan_right + 1.0).ceil().min(right as f32).max(0.0)) as usize;
            for x in row_left..row_right {
                let px = x as f32 + 0.5;
                let w0 = ((b.x - px) * (c.y - py) - (b.y - py) * (c.x - px)) * inv;
                let w1 = ((c.x - px) * (a.y - py) - (c.y - py) * (a.x - px)) * inv;
                let w2 = 1.0 - w0 - w1;
                if w0 < -1e-5 || w1 < -1e-5 || w2 < -1e-5 {
                    continue;
                }
                let q0 = w0 / a.z;
                let q1 = w1 / b.z;
                let q2 = w2 / c.z;
                let depth = q0 + q1 + q2;
                let fragment = &mut buffer[(y - y0) * width + x - x0];
                if depth > fragment.depth {
                    fragment.depth = depth;
                    fragment.local = (tri.p[0] * q0 + tri.p[1] * q1 + tri.p[2] * q2) / depth;
                    fragment.triangle = index as u32;
                }
            }
        }
    }

    let glow = poses.iter().map(|p| p.glow).fold(0.0, f32::max);
    let dark = poses.iter().map(|p| p.shade).fold(0.0, f32::max);
    let (flash, exposure) = if glow >= dark && glow > 0.01 {
        (hex(0xffd78a) * (glow * 0.65), 1.08 + glow * 0.25)
    } else if dark > 0.01 {
        (hex(0x6a1018) * (dark * 0.8), 1.08 - dark * 0.22)
    } else {
        (V::default(), 1.08)
    };
    let lighting = Lighting {
        key: v(-5.0, 13.0, 9.0).norm(),
        fill: v(8.0, 5.0, -4.0).norm(),
        rim: v(2.0, 4.0, -10.0).norm(),
        flash,
        flash_dir: v(-2.0, 10.0, 6.0).norm(),
        exposure,
    };

    // Per-triangle world normals and tangent frames.
    let frames: Vec<(V, V, V)> = die
        .mesh
        .triangles
        .iter()
        .map(|t| {
            let n = t.normal;
            let (tu, tv) = if n.x.abs() >= n.y.abs() && n.x.abs() >= n.z.abs() {
                (Z, Y)
            } else if n.y.abs() >= n.x.abs() && n.y.abs() >= n.z.abs() {
                (X, Z)
            } else {
                (X, Y)
            };
            (
                pose.rotation.rot(n),
                pose.rotation.rot(tu),
                pose.rotation.rot(tv),
            )
        })
        .collect();

    let hull = convex_hull(
        projected
            .iter()
            .flat_map(|t| t.iter().map(|p| (p.x, p.y)))
            .collect(),
    );
    let edges: Vec<(f32, f32, f32)> = (0..hull.len())
        .map(|i| {
            let a = hull[i];
            let b = hull[(i + 1) % hull.len()];
            let dx = b.0 - a.0;
            let dy = b.1 - a.1;
            let len = (dx * dx + dy * dy).sqrt().max(1e-6);
            let nx = -dy / len;
            let ny = dx / len;
            (nx, ny, -nx * a.0 - ny * a.1)
        })
        .collect();

    let look = mat.look;
    let dropped = die.spec.dropped;
    let mut light_cache: Vec<Option<LightCache>> = vec![None; die.mesh.triangles.len()];
    let mut pixels = vec![Color32::TRANSPARENT; width * height];
    for y in 0..height {
        for x in 0..width {
            let i = y * width + x;
            let f = buffer[i];
            if f.triangle == u32::MAX {
                continue;
            }
            let ti = f.triangle as usize;
            let tri = &die.mesh.triangles[ti];
            let (normal, tu, tv) = frames[ti];
            let p = f.local;
            let n = tri.normal;
            let (u, w) = if n.x.abs() >= n.y.abs() && n.x.abs() >= n.z.abs() {
                (p.z, p.y)
            } else if n.y.abs() >= n.x.abs() && n.y.abs() >= n.z.abs() {
                (p.x, p.z)
            } else {
                (p.x, p.y)
            };
            let grain = mat.sample(u * 0.9 * 2.6, w * 0.9 * 2.6);
            let base = if dropped { mat.dropped } else { mat.body };
            let mut albedo = base.mul(grain.albedo) * tri.tint;
            let mut bumped = (normal + tu * grain.nx + tv * grain.ny).norm();
            let transmission = if dropped { 0.0 } else { look.transmission };
            if transmission > 0.0 {
                let world_p = pose.position + pose.rotation.rot(p) * pose.scale;
                let view = (camera.position - world_p).norm();
                let facing = normal.dot(view).clamp(0.0, 1.0);
                // Approximate light passing through the center of translucent resin.
                albedo = albedo + base * (transmission * facing * facing * 0.65);
            }

            let mut surface = Surface {
                albedo,
                metal: look.metalness,
                roughness: (look.roughness * (0.65 + grain.roughness)).max(0.08),
                clearcoat: if dropped {
                    look.clearcoat.min(0.25)
                } else {
                    look.clearcoat
                },
                env: look.env_map_intensity,
            };

            if let Some(face) = tri.face {
                for &di in &prepared.face_decals[face] {
                    let d = &die.mesh.decals[di];
                    let delta = p - d.center;
                    let du = delta.dot(d.right) / d.size + 0.5;
                    let dv = 0.5 - delta.dot(d.up) / d.size;
                    if !(0.0..1.0).contains(&du) || !(0.0..1.0).contains(&dv) {
                        continue;
                    }
                    let (g, gy) = prepared.glyphs[di].sample(du, dv);
                    if g[1] <= 0.001 && g[2] <= 0.001 {
                        continue;
                    }
                    let (highlight, ha) = mat.highlight;
                    let (ink, ia) = prepared.inks[di];
                    surface.albedo = surface.albedo.lerp(highlight, g[1] * ha);
                    surface.albedo = surface.albedo * (1.0 - 0.38 * g[2] * (1.0 - g[0]));
                    let coverage = g[0] * ia;
                    surface.albedo = surface.albedo.lerp(ink, coverage);
                    surface.metal = lerp(surface.metal, look.metalness.min(0.15), coverage);
                    let engraving = (d.right * g[3] - d.up * gy) * (0.65 * ia.max(0.3));
                    bumped = (bumped + pose.rotation.rot(engraving)).norm();
                }
            }

            let cached = light_cache[ti]
                .get_or_insert_with(|| LightCache::new(tri, pose, camera, &lighting, mat, dropped));
            let bump = (bumped - normal).dot(lighting.key) * 0.65;
            let color = tone(
                cached.color(&surface, look.metalness, bump),
                lighting.exposure,
            );
            let px = (x + x0) as f32 + 0.5;
            let py = (y + y0) as f32 + 0.5;
            let mut distance = f32::INFINITY;
            for &(a, b, c) in &edges {
                distance = distance.min(a * px + b * py + c);
            }
            let coverage = (distance + 0.5).clamp(0.0, 1.0);
            let opacity = if dropped {
                0.5
            } else {
                1.0 - transmission * 0.18
            };
            pixels[i] = premultiply(
                encode(color.x),
                encode(color.y),
                encode(color.z),
                coverage * opacity,
            );
        }
    }
    Some(Sprite {
        x: x0,
        y: y0,
        width,
        height,
        pixels,
    })
}

pub(super) fn shadow_center(die: &Die, pose: &Pose) -> V {
    let offset = if die.spec.sides <= 4 {
        -die.mesh.faces[die.mesh.result].center.len() * body_scale(die.spec.sides)
    } else {
        -0.72
    };
    pose.position + v(0.0, offset, 0.0)
}

pub(super) fn shadow_radius(die: &Die) -> f32 {
    (if die.spec.sides <= 4 { 0.82 } else { 1.05 }) * body_scale(die.spec.sides)
}

pub(super) fn shadow_image() -> eframe::egui::ColorImage {
    let n = 128;
    let mut pixels = Vec::with_capacity(n * n);
    for y in 0..n {
        for x in 0..n {
            let dx = (x as f32 + 0.5 - 64.0) / 64.0;
            let dy = (y as f32 + 0.5 - 64.0) / 64.0;
            let r = (dx * dx + dy * dy).sqrt() * 64.0;
            let t = ((r - 6.0) / 56.0).clamp(0.0, 1.0);
            let a = if t < 0.45 {
                lerp(0.55, 0.22, t / 0.45)
            } else {
                lerp(0.22, 0.0, (t - 0.45) / 0.55)
            };
            pixels.push(Color32::from_black_alpha((a * 255.0 + 0.5) as u8));
        }
    }
    eframe::egui::ColorImage::new([n, n], pixels)
}
