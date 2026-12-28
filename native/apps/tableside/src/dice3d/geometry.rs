use super::math::*;
use std::f32::consts::PI;

pub(super) const CAMERA: V = v(-1.2, 9.4, 12.6);
pub(super) const LOOK_AT: V = v(-1.4, 0.2, 0.0);

pub(super) fn landing_target() -> V {
    (CAMERA - LOOK_AT).norm()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(super) enum FaceSet {
    Standard,
    Tens,
    Ones,
}

#[derive(Clone, Debug, PartialEq)]
pub(super) struct Spec {
    pub sides: u32,
    pub value: i32,
    pub label: String,
    pub dropped: bool,
    pub set: FaceSet,
}

pub(super) fn plan(faces: &[(u32, i32)], dropped: &[usize]) -> Vec<Spec> {
    let mut out = Vec::new();
    for (index, &(sides, raw)) in faces.iter().enumerate() {
        let value = raw.saturating_abs();
        if sides >= 100 {
            let n = if value >= 100 { 0 } else { value };
            let tens = n / 10 * 10;
            let ones = n % 10;
            out.push(Spec {
                sides: 10,
                value: tens,
                label: format!("{tens:02}"),
                dropped: false,
                set: FaceSet::Tens,
            });
            out.push(Spec {
                sides: 10,
                value: ones,
                label: ones.to_string(),
                dropped: false,
                set: FaceSet::Ones,
            });
        } else {
            out.push(Spec {
                sides,
                value,
                label: value.to_string(),
                dropped: dropped.contains(&index),
                set: FaceSet::Standard,
            });
        }
        if out.len() >= 12 {
            break;
        }
    }
    out.truncate(12);
    out
}

impl Spec {
    pub fn labels(&self) -> Vec<String> {
        match self.set {
            FaceSet::Tens => (0..10).map(|i| format!("{:02}", i * 10)).collect(),
            FaceSet::Ones => (0..10).map(|i| i.to_string()).collect(),
            FaceSet::Standard => {
                // Unusual dice use the same polyhedron as Electron. Replace the
                // last label when the rolled value exceeds that polyhedron.
                let count = shape_sides(self.sides);
                let mut labels: Vec<String> = (1..=count).map(|i| i.to_string()).collect();
                if !labels.contains(&self.label) {
                    *labels.last_mut().unwrap() = self.label.clone();
                }
                labels
            }
        }
    }

    pub fn flair(&self) -> Flair {
        if self.dropped || self.sides != 20 {
            Flair::None
        } else if self.value == 20 {
            Flair::Crit
        } else if self.value == 1 {
            Flair::Fail
        } else {
            Flair::None
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Flair {
    None,
    Crit,
    Fail,
}

pub(super) fn shape_sides(sides: u32) -> u32 {
    match sides {
        0..=4 => 4,
        5..=6 => 6,
        7..=8 => 8,
        9..=10 => 10,
        11..=12 => 12,
        _ => 20,
    }
}

pub(super) fn body_scale(sides: u32) -> f32 {
    match sides {
        0..=4 => 1.18,
        5..=6 => 0.92,
        7..=8 => 1.0,
        9..=10 => 0.94,
        11..=12 => 0.96,
        _ => 1.0,
    }
}

#[derive(Clone, Debug)]
pub(super) struct Face {
    pub label: String,
    pub normal: V,
    pub center: V,
    pub size: f32,
    pub vertices: Vec<V>,
}

#[derive(Clone, Debug)]
pub(super) struct Triangle {
    pub p: [V; 3],
    pub normal: V,
    pub face: Option<usize>,
    pub tint: f32,
}

#[derive(Clone, Debug)]
pub(super) struct Decal {
    pub face: usize,
    pub center: V,
    pub right: V,
    pub up: V,
    pub size: f32,
    pub label: String,
}

#[derive(Clone, Debug)]
pub(super) struct Mesh {
    pub faces: Vec<Face>,
    pub triangles: Vec<Triangle>,
    pub decals: Vec<Decal>,
    pub result: usize,
    pub landing: Q,
}

fn sphere(points: &[V], radius: f32) -> Vec<V> {
    points.iter().map(|p| p.norm() * radius).collect()
}

/// Find the supporting planes of a convex set of vertices.
fn hull(points: &[V]) -> Vec<Vec<[V; 3]>> {
    let mut planes: Vec<(V, f32)> = Vec::new();
    let mut groups = Vec::new();
    for i in 0..points.len() {
        for j in i + 1..points.len() {
            for k in j + 1..points.len() {
                let c = (points[j] - points[i]).cross(points[k] - points[i]);
                if c.len() < 1e-5 {
                    continue;
                }
                let n = outward_normal([points[i], points[j], points[k]]);
                let d = n.dot(points[i]);
                if planes
                    .iter()
                    .any(|(m, e)| m.dot(n) > 0.9999 && (d - e).abs() < 0.001)
                {
                    continue;
                }
                if points.iter().any(|p| n.dot(*p) > d + 0.001) {
                    continue;
                }
                planes.push((n, d));
                let ring: Vec<V> = points
                    .iter()
                    .copied()
                    .filter(|p| (n.dot(*p) - d).abs() < 0.001)
                    .collect();
                let ring = order_ring(&ring, n);
                groups.push(
                    (1..ring.len() - 1)
                        .map(|m| [ring[0], ring[m], ring[m + 1]])
                        .collect(),
                );
            }
        }
    }
    groups
}

fn raw(sides: u32) -> Vec<Vec<[V; 3]>> {
    let phi = (1.0 + 5.0_f32.sqrt()) / 2.0;
    let signs = [-1.0_f32, 1.0];
    match shape_sides(sides) {
        4 => hull(&sphere(
            &[
                v(1.0, 1.0, 1.0),
                v(-1.0, -1.0, 1.0),
                v(-1.0, 1.0, -1.0),
                v(1.0, -1.0, -1.0),
            ],
            1.12,
        )),
        6 => {
            let mut p = Vec::new();
            for x in signs {
                for y in signs {
                    for z in signs {
                        p.push(v(x, y, z) * 0.64);
                    }
                }
            }
            hull(&p)
        }
        8 => hull(&sphere(&[X, -X, Y, -Y, Z, -Z], 1.12)),
        10 => {
            let top = v(0.0, 1.05, 0.0);
            let bottom = -top;
            let mut upper = Vec::new();
            let mut lower = Vec::new();
            for i in 0..5 {
                let a = i as f32 / 5.0 * PI * 2.0 - PI / 2.0;
                let b = a + PI / 5.0;
                upper.push(v(a.cos() * 0.88, 0.16, a.sin() * 0.88));
                lower.push(v(b.cos() * 0.88, -0.16, b.sin() * 0.88));
            }
            let mut groups = Vec::new();
            for i in 0..5 {
                let n = (i + 1) % 5;
                groups.push(vec![[top, lower[i], upper[i]], [top, upper[n], lower[i]]]);
                groups.push(vec![
                    [bottom, lower[i], upper[n]],
                    [bottom, upper[n], lower[n]],
                ]);
            }
            groups
        }
        12 => {
            let mut p = Vec::new();
            for a in signs {
                for b in signs {
                    p.push(v(0.0, a / phi, b * phi));
                    p.push(v(a / phi, b * phi, 0.0));
                    p.push(v(a * phi, 0.0, b / phi));
                }
            }
            for a in signs {
                for b in signs {
                    for c in signs {
                        p.push(v(a, b, c));
                    }
                }
            }
            hull(&sphere(&p, 1.14))
        }
        _ => {
            let mut p = Vec::new();
            for a in signs {
                for b in signs {
                    p.push(v(a, b * phi, 0.0));
                    p.push(v(0.0, a, b * phi));
                    p.push(v(b * phi, 0.0, a));
                }
            }
            hull(&sphere(&p, 1.2))
        }
    }
}

fn outward_normal(t: [V; 3]) -> V {
    let n = (t[1] - t[0]).cross(t[2] - t[0]).norm();
    if n.dot(average(&t)) < 0.0 {
        -n
    } else {
        n
    }
}

fn inset_ring(ring: &[V], normal: V, amount: f32) -> Vec<V> {
    (0..ring.len())
        .map(|i| {
            let prev = ring[(i + ring.len() - 1) % ring.len()];
            let curr = ring[i];
            let next = ring[(i + 1) % ring.len()];
            let n1 = normal.cross((curr - prev).norm()).norm();
            let n2 = normal.cross((next - curr).norm()).norm();
            let bisector = n1 + n2;
            if bisector.dot(bisector) < 1e-8 {
                return curr + n1 * amount;
            }
            let bisector = bisector.norm();
            let denom = bisector.dot(n1);
            let dist = if denom.abs() < 1e-4 {
                amount
            } else {
                amount / denom
            };
            curr + bisector * dist
        })
        .collect()
}

fn push(out: &mut Vec<Triangle>, a: V, b: V, c: V, face: Option<usize>, tint: f32) {
    if (b - a).cross(c - a).len() < 1e-8 {
        return;
    }
    out.push(Triangle {
        p: [a, b, c],
        normal: outward_normal([a, b, c]),
        face,
        tint,
    });
}

fn same(a: V, b: V) -> bool {
    a.dist(b) < 0.001
}

fn same_edge(a: V, b: V, c: V, d: V) -> bool {
    (same(a, c) && same(b, d)) || (same(a, d) && same(b, c))
}

fn d4_landing(result: &Face, faces: &[Face]) -> Q {
    let target = landing_target();
    let sit = Q::between(result.normal, -Y);
    let cam = v(target.x, 0.0, target.z).norm();
    let standing: Vec<&Face> = faces.iter().filter(|f| f.label != result.label).collect();
    let horizontal = |p: V| v(p.x, 0.0, p.z).norm();
    let mut best = sit;
    let mut best_score = f32::NEG_INFINITY;
    for i in 0..standing.len() {
        for j in i + 1..standing.len() {
            let ridge = (horizontal(sit.rot(standing[i].normal))
                + horizontal(sit.rot(standing[j].normal)))
            .norm();
            if ridge.len() < 1e-4 {
                continue;
            }
            let yaw = (cam.x * ridge.z - cam.z * ridge.x).atan2(cam.dot(ridge));
            let next = Q::axis(Y, yaw) * sit;
            let score = next
                .rot(standing[i].normal)
                .dot(target)
                .min(next.rot(standing[j].normal).dot(target));
            if score > best_score {
                best_score = score;
                best = next;
            }
        }
    }
    best
}

fn decal(face: usize, center: V, normal: V, desired: V, size: f32, label: String) -> Decal {
    let up = (desired - normal * desired.dot(normal)).norm();
    Decal {
        face,
        center,
        right: up.cross(normal).norm(),
        up,
        size,
        label,
    }
}

impl Mesh {
    pub fn new(spec: &Spec) -> Self {
        let labels = spec.labels();
        let mut faces: Vec<Face> = raw(spec.sides)
            .into_iter()
            .map(|group| {
                let mut area = 0.0;
                let mut center = V::default();
                let mut normal = V::default();
                let mut vertices = Vec::new();
                for t in group {
                    let a = (t[1] - t[0]).cross(t[2] - t[0]).len() * 0.5;
                    area += a;
                    center += average(&t) * a;
                    normal += outward_normal(t) * a;
                    for p in t {
                        if !vertices.iter().any(|q: &V| same(*q, p)) {
                            vertices.push(p);
                        }
                    }
                }
                Face {
                    label: String::new(),
                    normal: normal.norm(),
                    center: center / area,
                    size: (area.sqrt() * 0.92).max(0.28),
                    vertices,
                }
            })
            .collect();

        if shape_sides(spec.sides) != 10 {
            faces.sort_by(|a, b| {
                if (a.normal.y - b.normal.y).abs() > 0.04 {
                    b.normal.y.total_cmp(&a.normal.y)
                } else {
                    a.normal
                        .z
                        .atan2(a.normal.x)
                        .total_cmp(&b.normal.z.atan2(b.normal.x))
                }
            });
        }
        for (i, face) in faces.iter_mut().enumerate() {
            face.label = labels
                .get(i)
                .cloned()
                .unwrap_or_else(|| (i + 1).to_string());
            face.vertices = order_ring(&face.vertices, face.normal);
        }

        let mut triangles = Vec::new();
        if spec.sides <= 4 {
            for (i, f) in faces.iter().enumerate() {
                push(
                    &mut triangles,
                    f.vertices[0],
                    f.vertices[1],
                    f.vertices[2],
                    Some(i),
                    1.0,
                );
            }
        } else {
            let mut min_edge = f32::INFINITY;
            for f in &faces {
                for i in 0..f.vertices.len() {
                    min_edge =
                        min_edge.min(f.vertices[i].dist(f.vertices[(i + 1) % f.vertices.len()]));
                }
            }
            let amount = (min_edge * 0.024).clamp(0.012, 0.034);
            let insets: Vec<Vec<V>> = faces
                .iter()
                .map(|f| inset_ring(&f.vertices, f.normal, amount))
                .collect();
            for (i, inset) in insets.iter().enumerate() {
                let c = average(inset);
                for e in 0..inset.len() {
                    push(
                        &mut triangles,
                        c,
                        inset[e],
                        inset[(e + 1) % inset.len()],
                        Some(i),
                        0.985,
                    );
                }
            }
            for i in 0..faces.len() {
                let ring = &faces[i].vertices;
                for e in 0..ring.len() {
                    let a = ring[e];
                    let b = ring[(e + 1) % ring.len()];
                    for j in i + 1..faces.len() {
                        let other = &faces[j].vertices;
                        if let Some(k) = (0..other.len())
                            .find(|&k| same_edge(a, b, other[k], other[(k + 1) % other.len()]))
                        {
                            let k1 = (k + 1) % other.len();
                            let (oa, ob) = if same(a, other[k]) {
                                (insets[j][k], insets[j][k1])
                            } else {
                                (insets[j][k1], insets[j][k])
                            };
                            let a0 = insets[i][e];
                            let a1 = insets[i][(e + 1) % ring.len()];
                            push(&mut triangles, a0, a1, ob, None, 1.0);
                            push(&mut triangles, a0, ob, oa, None, 1.0);
                            break;
                        }
                    }
                }
            }
            let mut corners: Vec<(V, Vec<V>)> = Vec::new();
            for (i, f) in faces.iter().enumerate() {
                for (e, vertex) in f.vertices.iter().enumerate() {
                    if let Some((_, points)) = corners.iter_mut().find(|(p, _)| same(*p, *vertex)) {
                        points.push(insets[i][e]);
                    } else {
                        corners.push((*vertex, vec![insets[i][e]]));
                    }
                }
            }
            for (vertex, points) in corners {
                let ring = order_ring(&points, vertex.norm());
                let c = average(&ring);
                for i in 0..ring.len() {
                    push(
                        &mut triangles,
                        c,
                        ring[i],
                        ring[(i + 1) % ring.len()],
                        None,
                        0.95,
                    );
                }
            }
        }

        let mut decals = Vec::new();
        let target = landing_target();
        for (i, f) in faces.iter().enumerate() {
            if spec.sides <= 4 {
                for vertex in &f.vertices {
                    let opposite = faces
                        .iter()
                        .find(|o| !o.vertices.iter().any(|p| same(*p, *vertex)));
                    let toward = *vertex - f.center;
                    decals.push(decal(
                        i,
                        f.center + toward * 0.58,
                        f.normal,
                        toward,
                        f.size * 0.4,
                        opposite.unwrap_or(f).label.clone(),
                    ));
                }
            } else {
                let landing = Q::between(f.normal, target);
                let desired = landing.inv().rot((Y - target * target.y).norm());
                decals.push(decal(
                    i,
                    f.center,
                    f.normal,
                    desired,
                    f.size,
                    f.label.clone(),
                ));
            }
        }
        let result = faces
            .iter()
            .position(|f| f.label == spec.label)
            .unwrap_or(0);
        let landing = if spec.sides <= 4 {
            d4_landing(&faces[result], &faces)
        } else {
            Q::between(faces[result].normal, target)
        };
        Self {
            faces,
            triangles,
            decals,
            result,
            landing,
        }
    }
}

pub(super) fn set_result(mesh: &mut Mesh, spec: &Spec) {
    mesh.result = mesh
        .faces
        .iter()
        .position(|f| f.label == spec.label)
        .unwrap_or(0);
    let result = &mesh.faces[mesh.result];
    mesh.landing = if spec.sides <= 4 {
        d4_landing(result, &mesh.faces)
    } else {
        Q::between(result.normal, landing_target())
    };
}
