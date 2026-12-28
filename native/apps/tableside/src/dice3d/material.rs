use super::geometry::{Flair, Spec};
use super::math::*;
use eframe::egui;
use serde::Deserialize;
use std::collections::HashMap;
use std::f32::consts::PI;
use std::path::PathBuf;
use std::sync::{Arc, Mutex, OnceLock};

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Preset {
    pub id: String,
    pub label: String,
    pub blurb: String,
    pub body: u32,
    pub dropped_body: u32,
    pub roughness: f32,
    pub metalness: f32,
    pub clearcoat: f32,
    pub clearcoat_roughness: f32,
    pub sheen: f32,
    pub sheen_color: u32,
    pub ior: f32,
    pub transmission: f32,
    pub env_map_intensity: f32,
    pub specular_intensity: f32,
    pub grain_tint: String,
    pub grain_dots: f32,
    pub use_grain: bool,
    pub ink: String,
    pub gold: String,
    pub blood: String,
    pub faded: String,
    pub glyph_highlight: String,
}

pub(crate) fn presets() -> &'static [Preset] {
    static PRESETS: OnceLock<Vec<Preset>> = OnceLock::new();
    PRESETS.get_or_init(|| {
        serde_json::from_str(include_str!("presets.json")).expect("bundled dice presets are valid")
    })
}

pub(crate) fn preset_index(id: Option<&str>) -> usize {
    id.and_then(|id| presets().iter().position(|p| p.id == id))
        .unwrap_or(0)
}

pub(super) fn linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

pub(super) fn srgb(c: f32) -> f32 {
    let c = c.clamp(0.0, 1.0);
    if c <= 0.0031308 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

pub(super) fn hex(c: u32) -> V {
    v(
        linear(((c >> 16) & 255) as f32 / 255.0),
        linear(((c >> 8) & 255) as f32 / 255.0),
        linear((c & 255) as f32 / 255.0),
    )
}

pub(super) fn css(s: &str) -> (V, f32) {
    if let Some(h) = s.strip_prefix('#') {
        return (hex(u32::from_str_radix(h, 16).unwrap_or(0)), 1.0);
    }
    let values: Vec<f32> = s
        .trim_start_matches("rgba(")
        .trim_start_matches("rgb(")
        .trim_end_matches(')')
        .split(',')
        .filter_map(|p| p.trim().parse().ok())
        .collect();
    if values.len() >= 3 {
        (
            v(
                linear(values[0] / 255.0),
                linear(values[1] / 255.0),
                linear(values[2] / 255.0),
            ),
            values.get(3).copied().unwrap_or(1.0),
        )
    } else {
        (V::default(), 1.0)
    }
}

pub(super) const GLYPH: usize = 128;

pub(super) struct Glyph {
    /// Coverage, outer highlight, lower shadow, and engraving gradient.
    pub pixels: Vec<[f32; 4]>,
    pub gradient_y: Vec<f32>,
}

impl Glyph {
    pub fn sample(&self, u: f32, w: f32) -> ([f32; 4], f32) {
        if !(0.0..1.0).contains(&u) || !(0.0..1.0).contains(&w) {
            return ([0.0; 4], 0.0);
        }
        let x = u * GLYPH as f32 - 0.5;
        let y = w * GLYPH as f32 - 0.5;
        let x0 = x.floor();
        let y0 = y.floor();
        if x0 >= 0.0 && y0 >= 0.0 && (x0 as usize) + 1 < GLYPH && (y0 as usize) + 1 < GLYPH {
            let i = y0 as usize * GLYPH + x0 as usize;
            let a = self.pixels[i];
            let b = self.pixels[i + 1];
            let c = self.pixels[i + GLYPH];
            let d = self.pixels[i + GLYPH + 1];
            if a[1] + b[1] + c[1] + d[1] + a[2] + b[2] + c[2] + d[2] <= 0.0 {
                return ([0.0; 4], 0.0);
            }
        }
        let fx = x - x0;
        let fy = y - y0;
        let mut out = [0.0; 4];
        let mut gy = 0.0;
        for (dx, dy, weight) in [
            (0, 0, (1.0 - fx) * (1.0 - fy)),
            (1, 0, fx * (1.0 - fy)),
            (0, 1, (1.0 - fx) * fy),
            (1, 1, fx * fy),
        ] {
            let ix = x0 as i32 + dx;
            let iy = y0 as i32 + dy;
            if ix >= 0 && iy >= 0 && ix < GLYPH as i32 && iy < GLYPH as i32 {
                let i = iy as usize * GLYPH + ix as usize;
                for (k, value) in out.iter_mut().enumerate() {
                    *value += self.pixels[i][k] * weight;
                }
                gy += self.gradient_y[i] * weight;
            }
        }
        (out, gy)
    }
}

struct Digit {
    width: usize,
    height: usize,
    pixels: Vec<f32>,
    left: f32,
    top: f32,
    advance: f32,
}

struct Fonts {
    digits: Vec<Digit>,
    cap_top: f32,
    cap_bottom: f32,
}

const FONT_SIZE: f32 = 128.0;

fn fonts() -> &'static Fonts {
    static FONTS: OnceLock<Fonts> = OnceLock::new();
    FONTS.get_or_init(|| {
        let ctx = egui::Context::default();
        let windows =
            PathBuf::from(std::env::var_os("WINDIR").unwrap_or_else(|| "C:\\Windows".into()))
                .join("Fonts");
        let mut candidates: Vec<PathBuf> = ["georgiab.ttf", "timesbd.ttf", "palab.ttf"]
            .iter()
            .map(|name| windows.join(name))
            .collect();
        candidates.extend(
            [
                "/usr/share/fonts/truetype/liberation/LiberationSerif-Bold.ttf",
                "/usr/share/fonts/truetype/liberation2/LiberationSerif-Bold.ttf",
                "/usr/share/fonts/truetype/croscore/Tinos-Bold.ttf",
                "/usr/share/fonts/truetype/dejavu/DejaVuSerif-Bold.ttf",
                "/usr/share/fonts/liberation-serif/LiberationSerif-Bold.ttf",
                "/usr/share/fonts/TTF/DejaVuSerif-Bold.ttf",
            ]
            .iter()
            .map(PathBuf::from),
        );
        let mut definitions = egui::FontDefinitions::default();
        for path in candidates {
            if let Ok(bytes) = std::fs::read(path) {
                definitions.font_data.insert(
                    "dice-serif".into(),
                    Arc::new(egui::FontData::from_owned(bytes)),
                );
                definitions
                    .families
                    .entry(egui::FontFamily::Proportional)
                    .or_default()
                    .insert(0, "dice-serif".into());
                break;
            }
        }
        ctx.set_fonts(definitions);
        let mut output = ctx.run_ui(egui::RawInput::default(), |_| {});
        output.textures_delta.clear();
        ctx.fonts_mut(|f| {
            let font = egui::FontId::proportional(FONT_SIZE);
            let galleys: Vec<_> = (0..10)
                .map(|i| f.layout_no_wrap(i.to_string(), font.clone(), egui::Color32::WHITE))
                .collect();
            let atlas = f.image();
            let mut digits = Vec::new();
            for galley in galleys {
                let row = &galley.rows[0];
                let g = &row.glyphs[0];
                let uv = g.uv_rect;
                let width = (uv.max[0] - uv.min[0]) as usize;
                let height = (uv.max[1] - uv.min[1]) as usize;
                let mut pixels = Vec::with_capacity(width * height);
                for y in uv.min[1]..uv.max[1] {
                    for x in uv.min[0]..uv.max[0] {
                        let a = atlas[(x as usize, y as usize)].a() as f32 / 255.0;
                        // Undo egui's default dark-mode coverage adjustment.
                        pixels.push(1.0 - (1.0 - a).max(0.0).sqrt());
                    }
                }
                digits.push(Digit {
                    width,
                    height,
                    pixels,
                    left: uv.offset.x,
                    top: uv.offset.y,
                    advance: g.advance_width,
                });
            }
            let cap_top = digits[0].top;
            let cap_bottom = digits[0].top + digits[0].height as f32;
            Fonts {
                digits,
                cap_top,
                cap_bottom,
            }
        })
    })
}

pub(super) fn glyph_font_px(sides: u32, label: &str) -> f32 {
    let wide = label.len() > 1;
    let scale = match sides {
        0..=4 => 0.92,
        5..=6 => 1.32,
        7..=8 => 1.12,
        9..=10 => {
            if wide {
                0.78
            } else {
                1.0
            }
        }
        11..=12 => 1.08,
        _ => {
            if wide {
                0.88
            } else {
                1.0
            }
        }
    };
    ((if wide { 100.0_f32 } else { 124.0_f32 }) * scale).round()
}

fn make_glyph(sides: u32, label: &str) -> Glyph {
    let fonts = fonts();
    let n = GLYPH;
    let mut font_px = glyph_font_px(sides, label) * n as f32 / 256.0;
    let chars: Vec<&Digit> = label
        .chars()
        .filter_map(|c| c.to_digit(10).map(|d| &fonts.digits[d as usize]))
        .collect();
    let advance: f32 = chars.iter().map(|d| d.advance).sum();
    if advance * font_px / FONT_SIZE > n as f32 * 0.94 {
        font_px = n as f32 * 0.94 * FONT_SIZE / advance;
    }
    let scale = font_px / FONT_SIZE;
    let mut mask = vec![0.0_f32; n * n];
    let cy = n as f32 / 2.0 + 4.0 * n as f32 / 256.0;
    let mut cursor = n as f32 / 2.0 - advance * scale / 2.0;
    let top = cy - (fonts.cap_top + fonts.cap_bottom) * 0.5 * scale;
    for d in chars {
        let left = cursor + d.left * scale;
        let upper = top + d.top * scale;
        for y in 0..n {
            for x in 0..n {
                // Average a few samples to reduce aliasing when shrinking digits.
                let mut sum = 0.0;
                for (sx, sy) in [(0.25, 0.25), (0.75, 0.25), (0.25, 0.75), (0.75, 0.75)] {
                    let px = (x as f32 + sx - left) / scale - 0.5;
                    let py = (y as f32 + sy - upper) / scale - 0.5;
                    sum += sample_digit(d, px, py);
                }
                let i = y * n + x;
                mask[i] = mask[i].max(sum * 0.25);
            }
        }
        cursor += d.advance * scale;
    }
    if label == "6" || label == "9" {
        let radius = (1.5_f32).max(font_px * 0.055);
        let dot_y = cy + font_px * 0.42;
        for y in 0..n {
            for x in 0..n {
                let dx = x as f32 + 0.5 - n as f32 / 2.0;
                let dy = y as f32 + 0.5 - dot_y;
                let coverage = (radius + 0.5 - (dx * dx + dy * dy).sqrt()).clamp(0.0, 1.0);
                mask[y * n + x] = mask[y * n + x].max(coverage);
            }
        }
    }
    let at = |x: i32, y: i32| -> f32 {
        if x < 0 || y < 0 || x >= n as i32 || y >= n as i32 {
            0.0
        } else {
            mask[y as usize * n + x as usize]
        }
    };
    let mut pixels = vec![[0.0; 4]; n * n];
    let mut gradient_y = vec![0.0; n * n];
    for y in 0..n as i32 {
        for x in 0..n as i32 {
            let i = y as usize * n + x as usize;
            let m = at(x, y);
            let mut outline = m;
            for (dx, dy) in [
                (-1, 0),
                (1, 0),
                (0, -1),
                (0, 1),
                (-1, -1),
                (1, -1),
                (-1, 1),
                (1, 1),
            ] {
                outline = outline.max(at(x + dx, y + dy) * 0.9);
            }
            pixels[i] = [
                m,
                outline,
                at(x, y - 1).max(at(x, y - 2) * 0.6),
                (at(x - 1, y) - at(x + 1, y)) * 0.5,
            ];
            gradient_y[i] = (at(x, y - 1) - at(x, y + 1)) * 0.5;
        }
    }
    Glyph { pixels, gradient_y }
}

fn sample_digit(d: &Digit, x: f32, y: f32) -> f32 {
    let x0 = x.floor() as i32;
    let y0 = y.floor() as i32;
    let fx = x - x.floor();
    let fy = y - y.floor();
    let at = |x: i32, y: i32| {
        if x < 0 || y < 0 || x >= d.width as i32 || y >= d.height as i32 {
            0.0
        } else {
            d.pixels[y as usize * d.width + x as usize]
        }
    };
    lerp(
        lerp(at(x0, y0), at(x0 + 1, y0), fx),
        lerp(at(x0, y0 + 1), at(x0 + 1, y0 + 1), fx),
        fy,
    )
}

pub(super) fn glyph(sides: u32, label: &str) -> Arc<Glyph> {
    type Cache = HashMap<(u32, String), Arc<Glyph>>;
    static CACHE: OnceLock<Mutex<Cache>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let key = (super::geometry::shape_sides(sides), label.to_string());
    let mut cache = cache.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(g) = cache.get(&key) {
        return g.clone();
    }
    if cache.len() > 256 {
        cache.clear();
    }
    let g = Arc::new(make_glyph(sides, label));
    cache.insert(key, g.clone());
    g
}

pub(super) fn ink(look: &Preset, spec: &Spec, label: &str) -> (V, f32) {
    if spec.dropped {
        css(&look.faded)
    } else if label == spec.label && spec.flair() == Flair::Crit {
        css(&look.gold)
    } else if label == spec.label && spec.flair() == Flair::Fail {
        css(&look.blood)
    } else {
        css(&look.ink)
    }
}

pub(super) const GRAIN: usize = 128;

#[derive(Clone, Copy)]
pub(super) struct GrainPixel {
    pub albedo: V,
    pub roughness: f32,
    pub nx: f32,
    pub ny: f32,
}

pub(super) struct Material {
    pub look: &'static Preset,
    pub body: V,
    pub dropped: V,
    pub sheen: V,
    pub highlight: (V, f32),
    pub grain: Vec<GrainPixel>,
}

fn hash(x: i32, y: i32, period: i32, seed: f32) -> f32 {
    let x = x.rem_euclid(period) as f32;
    let y = y.rem_euclid(period) as f32;
    let n = (x * 127.1 + y * 311.7 + seed * 74.7).sin() * 43758.547;
    n - n.floor()
}

fn noise(x: f32, y: f32, period: i32, seed: f32) -> f32 {
    let x = x * period as f32;
    let y = y * period as f32;
    let ix = x.floor() as i32;
    let iy = y.floor() as i32;
    let tx = x - x.floor();
    let ty = y - y.floor();
    let sx = tx * tx * (3.0 - 2.0 * tx);
    let sy = ty * ty * (3.0 - 2.0 * ty);
    lerp(
        lerp(
            hash(ix, iy, period, seed),
            hash(ix + 1, iy, period, seed),
            sx,
        ),
        lerp(
            hash(ix, iy + 1, period, seed),
            hash(ix + 1, iy + 1, period, seed),
            sx,
        ),
        sy,
    )
}

impl Material {
    pub fn get(index: usize) -> Arc<Material> {
        static CACHE: OnceLock<Mutex<HashMap<usize, Arc<Material>>>> = OnceLock::new();
        let index = index.min(presets().len() - 1);
        let mut cache = CACHE
            .get_or_init(|| Mutex::new(HashMap::new()))
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        cache
            .entry(index)
            .or_insert_with(|| Arc::new(Material::new(&presets()[index])))
            .clone()
    }

    fn new(look: &'static Preset) -> Self {
        let seed = 2.4 + look.id.len() as f32 * 0.37;
        let r = ((look.body >> 16) & 255) as f32 / 255.0;
        let g = ((look.body >> 8) & 255) as f32 / 255.0;
        let b = (look.body & 255) as f32 / 255.0;
        let luma = 0.2126 * r + 0.7152 * g + 0.0722 * b;
        let contrast = if !look.use_grain {
            0.06
        } else if luma < 0.22 {
            (0.05 + look.grain_dots / 1400.0).min(0.1)
        } else {
            (0.13 + look.grain_dots / 600.0).min(0.26)
        };
        let tint =
            u32::from_str_radix(look.grain_tint.trim_start_matches('#'), 16).unwrap_or(0xffffff);
        let tint = v(
            ((tint >> 16) & 255) as f32 / 255.0,
            ((tint >> 8) & 255) as f32 / 255.0,
            (tint & 255) as f32 / 255.0,
        );
        let mut heights = vec![0.0; GRAIN * GRAIN];
        let mut grain = Vec::with_capacity(GRAIN * GRAIN);
        for y in 0..GRAIN {
            for x in 0..GRAIN {
                let u = x as f32 / GRAIN as f32;
                let w = y as f32 / GRAIN as f32;
                let mut value = 0.0;
                for (o, (period, amp)) in [(3, 0.22), (5, 0.32), (9, 0.24), (17, 0.14), (33, 0.08)]
                    .into_iter()
                    .enumerate()
                {
                    value += amp * noise(u, w, period, seed + o as f32 * 17.3);
                }
                let swirl = ((u * 6.0 + seed) * PI * 2.0).sin() * 0.5
                    + 0.5 * ((w * 4.0 + seed * 1.3) * PI * 2.0).sin();
                let swirl2 = ((u * -4.0 + w * 6.0 + seed * 1.7) * PI * 2.0).sin() * 0.5 + 0.5;
                let speck = noise(u, w, 64, seed * 3.1);
                let vein = (swirl * 0.5 + swirl2 * 0.5 - 0.5) * 0.5;
                let n = value + vein * 0.22 + (speck - 0.5) * 0.14;
                let base = 0.88 + (n - 0.5) * contrast;
                heights[y * GRAIN + x] = base;
                let rough = 0.5 * noise(u, w, 4, seed + 13.1)
                    + 0.3 * noise(u, w, 11, seed + 20.1)
                    + 0.2 * noise(u, w, 29, seed + 38.1);
                grain.push(GrainPixel {
                    albedo: v(
                        linear(base * tint.x),
                        linear(base * tint.y),
                        linear(base * tint.z),
                    ),
                    roughness: 0.42 + (rough - 0.5) * if look.use_grain { 0.3 } else { 0.12 },
                    nx: 0.0,
                    ny: 0.0,
                });
            }
        }
        let normal_scale = if !look.use_grain {
            0.22
        } else if look.metalness >= 0.5 {
            0.48
        } else if look.transmission > 0.2 {
            0.32
        } else {
            (0.4 + look.grain_dots / 380.0).min(0.72)
        };
        for y in 0..GRAIN {
            for x in 0..GRAIN {
                let h = |dx: isize, dy: isize| {
                    let xx = (x as isize + dx).rem_euclid(GRAIN as isize) as usize;
                    let yy = (y as isize + dy).rem_euclid(GRAIN as isize) as usize;
                    heights[yy * GRAIN + xx]
                };
                let p = &mut grain[y * GRAIN + x];
                p.nx = -(h(1, 0) - h(-1, 0)) * 4.4 * normal_scale;
                p.ny = -(h(0, 1) - h(0, -1)) * 4.4 * normal_scale;
            }
        }
        Self {
            look,
            body: hex(look.body),
            dropped: hex(look.dropped_body),
            sheen: hex(look.sheen_color),
            highlight: css(&look.glyph_highlight),
            grain,
        }
    }

    pub fn sample(&self, u: f32, w: f32) -> GrainPixel {
        let x = u.rem_euclid(1.0) * GRAIN as f32;
        let y = w.rem_euclid(1.0) * GRAIN as f32;
        let ix = (x as usize).min(GRAIN - 1);
        let iy = (y as usize).min(GRAIN - 1);
        let jx = (ix + 1) % GRAIN;
        let jy = (iy + 1) % GRAIN;
        let fx = x - ix as f32;
        let fy = y - iy as f32;
        let a = self.grain[iy * GRAIN + ix];
        let b = self.grain[iy * GRAIN + jx];
        let c = self.grain[jy * GRAIN + ix];
        let d = self.grain[jy * GRAIN + jx];
        GrainPixel {
            albedo: a
                .albedo
                .lerp(b.albedo, fx)
                .lerp(c.albedo.lerp(d.albedo, fx), fy),
            roughness: lerp(
                lerp(a.roughness, b.roughness, fx),
                lerp(c.roughness, d.roughness, fx),
                fy,
            ),
            nx: lerp(lerp(a.nx, b.nx, fx), lerp(c.nx, d.nx, fx), fy),
            ny: lerp(lerp(a.ny, b.ny, fx), lerp(c.ny, d.ny, fx), fy),
        }
    }
}
