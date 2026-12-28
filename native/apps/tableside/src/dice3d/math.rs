use std::ops::{Add, AddAssign, Div, Mul, Neg, Sub};

#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct V {
    pub x: f32,
    pub y: f32,
    pub z: f32,
}

pub(super) const fn v(x: f32, y: f32, z: f32) -> V {
    V { x, y, z }
}

pub(super) const X: V = v(1.0, 0.0, 0.0);
pub(super) const Y: V = v(0.0, 1.0, 0.0);
pub(super) const Z: V = v(0.0, 0.0, 1.0);

impl V {
    pub fn dot(self, o: Self) -> f32 {
        self.x * o.x + self.y * o.y + self.z * o.z
    }
    pub fn cross(self, o: Self) -> V {
        v(
            self.y * o.z - self.z * o.y,
            self.z * o.x - self.x * o.z,
            self.x * o.y - self.y * o.x,
        )
    }
    pub fn len(self) -> f32 {
        self.dot(self).sqrt()
    }
    pub fn norm(self) -> V {
        let l = self.len();
        if l > 1e-12 {
            self / l
        } else {
            V::default()
        }
    }
    pub fn lerp(self, o: Self, t: f32) -> V {
        self + (o - self) * t
    }
    pub fn mul(self, o: Self) -> V {
        v(self.x * o.x, self.y * o.y, self.z * o.z)
    }
    pub fn dist(self, o: Self) -> f32 {
        (self - o).len()
    }
}

impl Add for V {
    type Output = V;
    fn add(self, o: V) -> V {
        v(self.x + o.x, self.y + o.y, self.z + o.z)
    }
}
impl AddAssign for V {
    fn add_assign(&mut self, o: V) {
        *self = *self + o;
    }
}
impl Sub for V {
    type Output = V;
    fn sub(self, o: V) -> V {
        v(self.x - o.x, self.y - o.y, self.z - o.z)
    }
}
impl Mul<f32> for V {
    type Output = V;
    fn mul(self, o: f32) -> V {
        v(self.x * o, self.y * o, self.z * o)
    }
}
impl Div<f32> for V {
    type Output = V;
    fn div(self, o: f32) -> V {
        v(self.x / o, self.y / o, self.z / o)
    }
}
impl Neg for V {
    type Output = V;
    fn neg(self) -> V {
        v(-self.x, -self.y, -self.z)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(super) struct Q {
    pub x: f32,
    pub y: f32,
    pub z: f32,
    pub w: f32,
}

impl Q {
    pub fn axis(axis: V, angle: f32) -> Q {
        let a = axis.norm() * (angle * 0.5).sin();
        Q {
            x: a.x,
            y: a.y,
            z: a.z,
            w: (angle * 0.5).cos(),
        }
    }

    pub fn between(from: V, to: V) -> Q {
        let a = from.norm();
        let b = to.norm();
        let d = a.dot(b);
        if d < -0.999999 {
            let hint = if a.x.abs() < 0.9 { X } else { Y };
            return Q::axis(a.cross(hint), std::f32::consts::PI);
        }
        let c = a.cross(b);
        Q {
            x: c.x,
            y: c.y,
            z: c.z,
            w: 1.0 + d,
        }
        .norm()
    }

    pub fn euler(e: V) -> Q {
        Q::axis(X, e.x) * Q::axis(Y, e.y) * Q::axis(Z, e.z)
    }

    pub fn norm(self) -> Q {
        let l = (self.x * self.x + self.y * self.y + self.z * self.z + self.w * self.w).sqrt();
        Q {
            x: self.x / l,
            y: self.y / l,
            z: self.z / l,
            w: self.w / l,
        }
    }

    pub fn inv(self) -> Q {
        Q {
            x: -self.x,
            y: -self.y,
            z: -self.z,
            w: self.w,
        }
    }

    pub fn rot(self, p: V) -> V {
        let q = v(self.x, self.y, self.z);
        let t = q.cross(p) * 2.0;
        p + t * self.w + q.cross(t)
    }

    pub fn slerp(self, other: Q, t: f32) -> Q {
        let mut b = other;
        let mut d = self.x * b.x + self.y * b.y + self.z * b.z + self.w * b.w;
        if d < 0.0 {
            b = Q {
                x: -b.x,
                y: -b.y,
                z: -b.z,
                w: -b.w,
            };
            d = -d;
        }
        let (a0, a1) = if d > 0.9995 {
            (1.0 - t, t)
        } else {
            let theta = d.clamp(-1.0, 1.0).acos();
            let s = theta.sin();
            (((1.0 - t) * theta).sin() / s, (t * theta).sin() / s)
        };
        Q {
            x: self.x * a0 + b.x * a1,
            y: self.y * a0 + b.y * a1,
            z: self.z * a0 + b.z * a1,
            w: self.w * a0 + b.w * a1,
        }
        .norm()
    }
}

impl Mul for Q {
    type Output = Q;
    fn mul(self, b: Q) -> Q {
        let a = self;
        Q {
            w: a.w * b.w - a.x * b.x - a.y * b.y - a.z * b.z,
            x: a.w * b.x + a.x * b.w + a.y * b.z - a.z * b.y,
            y: a.w * b.y - a.x * b.z + a.y * b.w + a.z * b.x,
            z: a.w * b.z + a.x * b.y - a.y * b.x + a.z * b.w,
        }
    }
}

pub(super) fn lerp(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t
}

pub(super) fn average(points: &[V]) -> V {
    points.iter().fold(V::default(), |a, p| a + *p) / points.len().max(1) as f32
}

pub(super) fn order_ring(points: &[V], normal: V) -> Vec<V> {
    let mut unique: Vec<V> = Vec::new();
    for p in points {
        if !unique.iter().any(|q| q.dist(*p) < 0.001) {
            unique.push(*p);
        }
    }
    let center = average(&unique);
    let hint = if normal.y.abs() < 0.9 { Y } else { X };
    let tangent = hint.cross(normal).norm();
    let bitangent = normal.cross(tangent).norm();
    let angle = |p: &V| {
        let d = *p - center;
        d.dot(bitangent).atan2(d.dot(tangent))
    };
    unique.sort_by(|a, b| angle(a).total_cmp(&angle(b)));
    unique
}
