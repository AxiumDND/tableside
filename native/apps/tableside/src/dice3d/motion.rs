use super::geometry::*;
use super::math::*;
use std::f32::consts::PI;
use std::sync::Arc;

pub(super) const THROW_MS: i64 = 1600;

pub(super) struct Rng(pub u64);

impl Rng {
    pub fn next(&mut self) -> f32 {
        // SplitMix64 gives each throw a repeatable sequence.
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^= z >> 31;
        (z >> 40) as f32 / (1u64 << 24) as f32
    }
}

pub(super) struct Die {
    pub spec: Spec,
    pub mesh: Arc<Mesh>,
    pub start: V,
    pub end: V,
    pub start_q: Q,
    pub spin: V,
    pub land: f32,
    pub peak: f32,
    pub bounce2: f32,
    pub wobble: f32,
    pub phase: f32,
}

#[derive(Clone, Copy, Debug)]
pub(super) struct Pose {
    pub position: V,
    pub rotation: Q,
    pub scale: f32,
    pub glow: f32,
    pub shade: f32,
    pub punch: f32,
}

fn cubic(t: f32) -> f32 {
    1.0 - (1.0 - t.clamp(0.0, 1.0)).powi(3)
}

fn pulse(u: f32, duration: f32, height: f32) -> f32 {
    if duration <= 0.0 || height <= 0.0 || u <= 0.0 || u >= duration {
        0.0
    } else {
        height * (u / duration * PI).sin()
    }
}

fn flash(after: f32, settle: f32, duration: f32, linger: f32) -> f32 {
    pulse(after, duration, 1.0)
        .max((-linger * settle).exp() * 0.85)
        .clamp(0.0, 1.0)
}

pub(super) fn landing_grid(count: usize) -> Vec<V> {
    if count == 0 {
        return Vec::new();
    }
    let cols = count.min(if count <= 4 { count } else { 6 });
    let rows = count.div_ceil(cols);
    let gap_x = (14.0 * 0.62 / cols as f32).min(2.35);
    let gap_z = (8.0 * 0.7 / rows as f32).min(2.2);
    let shift = 14.0 * (0.5 - (1.0 - 0.26) / 2.0);
    (0..count)
        .map(|i| {
            let row = i / cols;
            let col = i % cols;
            let row_count = cols.min(count - row * cols);
            v(
                (col as f32 - (row_count as f32 - 1.0) / 2.0) * gap_x - shift,
                0.72,
                (row as f32 - (rows as f32 - 1.0) / 2.0) * gap_z,
            )
        })
        .collect()
}

impl Die {
    pub fn new(spec: Spec, mesh: Arc<Mesh>, index: usize, mut end: V, rng: &mut Rng) -> Self {
        let flair = spec.flair();
        let mut land = (0.5 + index as f32 * 0.032 + rng.next() * 0.028).min(0.68);
        let mut peak = 1.15 + rng.next() * 0.55;
        let mut bounce2 = if rng.next() < 0.7 {
            0.35 + rng.next() * 0.55
        } else {
            0.0
        };
        let mut wobble = 0.045 + rng.next() * 0.04;
        match flair {
            Flair::Crit => {
                land = (land + 0.03).min(0.68);
                peak = 1.85 + rng.next() * 0.4;
                bounce2 = 0.9 + rng.next() * 0.2;
                wobble = 0.09 + rng.next() * 0.04;
            }
            Flair::Fail => {
                land = (land - 0.05).max(0.4);
                peak = 0.55 + rng.next() * 0.25;
                bounce2 = 0.0;
                wobble = 0.12 + rng.next() * 0.05;
            }
            Flair::None => {}
        }
        let phase = rng.next() * PI * 2.0;
        if spec.sides <= 4 {
            end.y = mesh.faces[mesh.result].center.len() * body_scale(spec.sides) + 0.02;
        }
        let start = v(
            end.x + (rng.next() - 0.5) * 7.0,
            6.0 + rng.next() * 3.0,
            end.z - 4.0 - rng.next() * 3.0,
        );
        let start_q = Q::euler(v(rng.next() * 6.0, rng.next() * 6.0, rng.next() * 6.0));
        let boost = match flair {
            Flair::Crit => 1.55,
            Flair::Fail => 0.55,
            Flair::None => 1.0,
        };
        let spin = v(
            PI * (2.2 + rng.next() * 1.6),
            PI * (1.6 + rng.next() * 1.8),
            PI * (0.8 + rng.next() * 1.2),
        ) * boost;
        Self {
            spec,
            mesh,
            start,
            end,
            start_q,
            spin,
            land,
            peak,
            bounce2,
            wobble,
            phase,
        }
    }

    pub fn sample(&self, t: f32) -> Pose {
        let u = if t.is_finite() {
            t.clamp(0.0, 1.0)
        } else {
            1.0
        };
        let base = body_scale(self.spec.sides);
        if u >= 1.0 {
            return Pose {
                position: self.end,
                rotation: self.mesh.landing,
                scale: base,
                glow: 0.0,
                shade: 0.0,
                punch: 0.0,
            };
        }
        let flair = self.spec.flair();
        let land = self.land;
        let approach = (u / land).clamp(0.0, 1.0);
        let planar = if u >= land {
            1.0
        } else if flair == Flair::Fail {
            1.0 - (1.0 - approach.powf(0.9)).powi(5)
        } else {
            1.0 - (1.0 - approach).powi(5)
        };
        let gate = match flair {
            Flair::Crit => 0.86,
            Flair::Fail => 0.97,
            Flair::None => 0.92,
        };
        let orient = cubic(approach / gate);
        let mut spin = if u >= land {
            0.0
        } else {
            (1.0 - cubic(approach / 0.88)).powf(if flair == Flair::Crit { 0.95 } else { 1.15 })
        };
        let mut height = self.peak * (approach * PI).sin() * (0.92 + 0.08 * (1.0 - approach));
        let mut wobble = V::default();
        let mut scale = 1.0;
        let (mut glow, mut shade, mut punch) = (0.0, 0.0, 0.0);
        if u >= land {
            let after = u - land;
            let settle = (after / (1.0 - land)).clamp(0.0, 1.0);
            let (hscale, dscale) = match flair {
                Flair::Crit => (1.45, 1.15),
                Flair::Fail => (0.28, 0.7),
                Flair::None => (1.0, 1.0),
            };
            height = pulse(
                after,
                0.11 * dscale,
                0.55 * hscale * (0.75 + self.peak * 0.18),
            );
            if self.bounce2 > 0.0 {
                let crit = if flair == Flair::Crit { 1.0 } else { 0.0 };
                height = height.max(pulse(
                    after - 0.095,
                    0.085 * (1.0 + 0.1 * crit),
                    0.22 * self.bounce2 * (1.0 + 0.25 * crit),
                ));
            }
            let p = self.phase;
            match flair {
                Flair::Crit => {
                    spin = 0.35 * (-3.8 * settle).exp();
                    let amp = self.wobble * (-2.8 * settle).exp() * (1.0 - settle * 0.35) * 1.25;
                    wobble = v(
                        (settle * 18.0 + p).sin() * amp,
                        (settle * 14.0 + p * 1.7).sin() * amp * 0.6,
                        (settle * 16.0 + p * 0.7).cos() * amp * 0.7,
                    );
                    scale = 1.0 + 0.32 * pulse(after, 0.2, 1.0) + 0.14 * (-1.3 * settle).exp();
                    glow = flash(after, settle, 0.16, 1.2);
                    punch = flash(after, settle, 0.14, 1.8);
                }
                Flair::Fail => {
                    let amp = self.wobble * (-2.1 * settle).exp() * (1.0 - settle * 0.2) * 1.35;
                    wobble = v(
                        (settle * 10.0 + p).sin() * amp,
                        (settle * 7.0 + p * 1.3).sin() * amp * 0.4,
                        (0.65 + (settle * 8.0 + p * 0.5).cos() * 0.35) * amp,
                    );
                    scale = 1.0 - 0.26 * pulse(after, 0.18, 1.0) - 0.1 * (-1.6 * settle).exp();
                    shade = flash(after, settle, 0.14, 1.4);
                    punch = flash(after, settle, 0.12, 2.2);
                }
                Flair::None => {
                    let amp = self.wobble * (-4.2 * settle).exp() * (1.0 - settle * 0.4);
                    wobble = v(
                        (settle * 17.0 + p).sin() * amp,
                        (settle * 13.0 + p * 1.6).sin() * amp * 0.5,
                        (settle * 15.0 + p * 0.7).cos() * amp * 0.65,
                    );
                }
            }
            // Bring every die smoothly to an exactly readable resting result.
            let rest = 1.0 - cubic((settle - 0.7) / 0.3);
            spin *= rest;
            wobble = wobble * rest;
            scale = 1.0 + (scale - 1.0) * rest;
            glow *= rest;
            shade *= rest;
            punch *= rest;
        }
        let mut position = self.start.lerp(self.end, planar);
        position.y = lerp(self.start.y, self.end.y, planar) + height;
        Pose {
            position,
            rotation: self.start_q.slerp(self.mesh.landing, orient)
                * Q::euler(self.spin * spin)
                * Q::euler(wobble),
            scale: base * scale,
            glow,
            shade,
            punch,
        }
    }
}
