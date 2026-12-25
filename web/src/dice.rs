//! Player-desk dice. Geometry, engraving, wear, and face content match
//! `engine/dmcore/web/dice.js` and the shared golden fixture.

use serde_json::Value;
use std::sync::OnceLock;

use crate::dice_icons;
use crate::html::esc;

pub type P2 = [f64; 2];
pub type P3 = [f64; 3];
pub type Q = [f64; 4];
pub type Color = [f64; 4];

#[derive(Clone, Debug)]
pub struct Facet {
    pub pts: Vec<P2>,
    pub reading: bool,
    pub bevel: bool,
}

#[derive(Clone, Debug)]
pub struct Model {
    pub outline: Vec<P2>,
    pub facets: Vec<Facet>,
    pub reading: P2,
    pub ring: Option<(P2, f64)>,
}

#[derive(Clone, Debug)]
struct Face3 {
    ids: Vec<usize>,
    n: P3,
    c: P3,
}

#[derive(Clone, Debug)]
struct Mesh {
    v: Vec<P3>,
    faces: Vec<Face3>,
}

fn add(a: P3, b: P3) -> P3 {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sub(a: P3, b: P3) -> P3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn mul(a: P3, s: f64) -> P3 {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn dot(a: P3, b: P3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: P3, b: P3) -> P3 {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn norm(a: P3) -> f64 {
    dot(a, a).sqrt()
}
fn unit(a: P3) -> P3 {
    mul(a, 1.0 / norm(a).max(1e-12))
}
fn mean(vs: &[P3]) -> P3 {
    mul(
        vs.iter().copied().fold([0.0, 0.0, 0.0], add),
        1.0 / vs.len() as f64,
    )
}

fn qmul(a: Q, b: Q) -> Q {
    [
        a[0] * b[0] - a[1] * b[1] - a[2] * b[2] - a[3] * b[3],
        a[0] * b[1] + a[1] * b[0] + a[2] * b[3] - a[3] * b[2],
        a[0] * b[2] - a[1] * b[3] + a[2] * b[0] + a[3] * b[1],
        a[0] * b[3] + a[1] * b[2] - a[2] * b[1] + a[3] * b[0],
    ]
}
fn qaxis(axis: P3, angle: f64) -> Q {
    let a = mul(unit(axis), (angle / 2.0).sin());
    [(angle / 2.0).cos(), a[0], a[1], a[2]]
}
fn rot(q: Q, v: P3) -> P3 {
    let r = qmul(
        qmul(q, [0.0, v[0], v[1], v[2]]),
        [q[0], -q[1], -q[2], -q[3]],
    );
    [r[1], r[2], r[3]]
}
fn qnorm(q: Q) -> Q {
    let n = (q[0] * q[0] + q[1] * q[1] + q[2] * q[2] + q[3] * q[3]).sqrt();
    [q[0] / n, q[1] / n, q[2] / n, q[3] / n]
}
fn align(a: P3, b: P3) -> Q {
    let d = dot(a, b);
    if d < -0.99999 {
        return qaxis(
            cross(
                a,
                if a[0].abs() < 0.9 {
                    [1.0, 0.0, 0.0]
                } else {
                    [0.0, 1.0, 0.0]
                },
            ),
            std::f64::consts::PI,
        );
    }
    let c = cross(a, b);
    qnorm([1.0 + d, c[0], c[1], c[2]])
}
fn slerp(a: Q, mut b: Q, t: f64) -> Q {
    let mut d = a[0] * b[0] + a[1] * b[1] + a[2] * b[2] + a[3] * b[3];
    if d < 0.0 {
        b = [-b[0], -b[1], -b[2], -b[3]];
        d = -d;
    }
    let blend = |x: f64, y: f64| {
        qnorm([
            a[0] * x + b[0] * y,
            a[1] * x + b[1] * y,
            a[2] * x + b[2] * y,
            a[3] * x + b[3] * y,
        ])
    };
    if d > 0.9995 {
        return blend(1.0 - t, t);
    }
    let theta = d.min(1.0).acos();
    blend(
        ((1.0 - t) * theta).sin() / theta.sin(),
        (t * theta).sin() / theta.sin(),
    )
}

fn hull(v: &[P3]) -> Vec<Face3> {
    let mut seen = std::collections::BTreeSet::new();
    let mut out = Vec::new();
    for i in 0..v.len() {
        for j in i + 1..v.len() {
            for k in j + 1..v.len() {
                let raw = cross(sub(v[j], v[i]), sub(v[k], v[i]));
                if norm(raw) < 1e-6 {
                    continue;
                }
                let mut n = unit(raw);
                let ds: Vec<f64> = v.iter().map(|x| dot(n, sub(*x, v[i]))).collect();
                let above = ds.iter().any(|d| *d > 1e-5);
                if above && ds.iter().any(|d| *d < -1e-5) {
                    continue;
                }
                if above {
                    n = mul(n, -1.0);
                }
                let mut ids: Vec<usize> = ds
                    .iter()
                    .enumerate()
                    .filter(|(_, d)| d.abs() < 1e-5)
                    .map(|(l, _)| l)
                    .collect();
                let key = ids
                    .iter()
                    .map(|id| id.to_string())
                    .collect::<Vec<_>>()
                    .join(",");
                if !seen.insert(key) {
                    continue;
                }
                let c = mean(&ids.iter().map(|q| v[*q]).collect::<Vec<_>>());
                let u = unit(sub(v[ids[0]], c));
                let w = cross(n, u);
                ids.sort_by(|a, b| {
                    let da = sub(v[*a], c);
                    let db = sub(v[*b], c);
                    dot(da, w)
                        .atan2(dot(da, u))
                        .partial_cmp(&dot(db, w).atan2(dot(db, u)))
                        .unwrap()
                });
                out.push(Face3 { ids, n, c });
            }
        }
    }
    out
}

fn mesh(mut v: Vec<P3>) -> Mesh {
    let c = mean(&v);
    v = v.into_iter().map(|x| sub(x, c)).collect();
    let far = v.iter().map(|x| norm(*x)).fold(0.0, f64::max);
    v = v.into_iter().map(|x| mul(x, 1.0 / far)).collect();
    let faces = hull(&v);
    Mesh { v, faces }
}

fn dual(m: &Mesh) -> Mesh {
    mesh(
        m.faces
            .iter()
            .map(|f| mul(f.n, 1.0 / dot(f.n, f.c)))
            .collect(),
    )
}

fn meshes() -> &'static [Mesh; 6] {
    static MESHES: OnceLock<[Mesh; 6]> = OnceLock::new();
    MESHES.get_or_init(|| {
        let phi = (1.0 + 5.0_f64.sqrt()) / 2.0;
        let mut ico = Vec::new();
        for a in [-1.0, 1.0] {
            for b in [-phi, phi] {
                ico.push([0.0, a, b]);
                ico.push([a, b, 0.0]);
                ico.push([b, 0.0, a]);
            }
        }
        let mut cube = Vec::new();
        for x in [-1.0, 1.0] {
            for y in [-1.0, 1.0] {
                for z in [-1.0, 1.0] {
                    cube.push([x, y, z]);
                }
            }
        }
        // Same pentagonal antiprism as dice.js. The corners are the IEEE values
        // Math.cos / Math.sin produce for these angles: a 1-ulp f64::cos drift
        // rotates a d10 face and misses engine/tests/fixtures/dice-golden.json.
        let anti = vec![
            [1.0, 0.0, -0.46],
            [0.8090169943749475, 0.5877852522924731, 0.46],
            [0.30901699437494745, 0.9510565162951535, -0.46],
            [-0.30901699437494734, 0.9510565162951536, 0.46],
            [-0.8090169943749473, 0.5877852522924732, -0.46],
            [-1.0, 1.2246467991473532e-16, 0.46],
            [-0.8090169943749475, -0.587785252292473, -0.46],
            [-0.30901699437494756, -0.9510565162951535, 0.46],
            [0.30901699437494723, -0.9510565162951536, -0.46],
            [0.8090169943749473, -0.5877852522924734, 0.46],
        ];
        let ico_mesh = mesh(ico);
        [
            mesh(vec![
                [1.0, 1.0, 1.0],
                [-1.0, -1.0, 1.0],
                [-1.0, 1.0, -1.0],
                [1.0, -1.0, -1.0],
            ]),
            mesh(cube),
            mesh(vec![
                [1.0, 0.0, 0.0],
                [-1.0, 0.0, 0.0],
                [0.0, 1.0, 0.0],
                [0.0, -1.0, 0.0],
                [0.0, 0.0, 1.0],
                [0.0, 0.0, -1.0],
            ]),
            dual(&mesh(anti)),
            dual(&ico_mesh),
            ico_mesh,
        ]
    })
}

pub fn family(sides: i64) -> &'static str {
    let sides = if sides == 0 { 20 } else { sides };
    if sides <= 2 {
        "coin"
    } else if sides == 3 || sides == 6 {
        "d6"
    } else if sides == 4 {
        "d4"
    } else if sides == 5 || sides == 9 || sides == 10 {
        "d10"
    } else if sides == 7 || sides == 8 {
        "d8"
    } else if sides == 11 || sides == 12 {
        "d12"
    } else {
        "d20"
    }
}

fn family_index(fam: &str) -> usize {
    match fam {
        "d4" => 0,
        "d6" => 1,
        "d8" => 2,
        "d10" => 3,
        "d12" => 4,
        _ => 5,
    }
}

fn centroid(pts: &[P2]) -> P2 {
    let n = pts.len().max(1) as f64;
    [
        pts.iter().map(|p| p[0]).sum::<f64>() / n,
        pts.iter().map(|p| p[1]).sum::<f64>() / n,
    ]
}
fn lerp2(a: P2, b: P2, t: f64) -> P2 {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}
fn polar(cx: f64, cy: f64, r: f64, deg: f64) -> P2 {
    let a = deg * std::f64::consts::PI / 180.0;
    [cx + r * a.cos(), cy + r * a.sin()]
}
fn area(pts: &[P2]) -> f64 {
    let mut sum = 0.0;
    for i in 0..pts.len() {
        let a = pts[i];
        let b = pts[(i + 1) % pts.len()];
        sum += a[0] * b[1] - b[0] * a[1];
    }
    (sum / 2.0).abs()
}

fn resting(fam: &str, m: &Mesh, face: &Face3) -> Q {
    let (yaw, pitch) = if fam == "d20" {
        (0.17, -0.12)
    } else if fam == "d4" {
        (0.64, -0.43)
    } else {
        (0.30, -0.24)
    };
    let mut flat = align(face.n, [0.0, 0.0, 1.0]);
    if fam != "d6" {
        let mut best = (-1.0, [0.0, 1.0]);
        for k in &face.ids {
            let d = rot(flat, sub(m.v[*k], face.c));
            let len = (d[0] * d[0] + d[1] * d[1]).sqrt();
            if len > best.0 + 1e-6 {
                best = (len, [d[0], d[1]]);
            }
        }
        let roll = std::f64::consts::PI / 2.0 - best.1[1].atan2(best.1[0]);
        flat = qmul(qaxis([0.0, 0.0, 1.0], roll), flat);
    }
    qmul(
        qaxis([0.0, 1.0, 0.0], yaw),
        qmul(qaxis([1.0, 0.0, 0.0], pitch), flat),
    )
}

fn hull2d(points: &[P2]) -> Vec<P2> {
    let mut pts = points.to_vec();
    pts.sort_by(|a, b| {
        a[0].partial_cmp(&b[0])
            .unwrap()
            .then(a[1].partial_cmp(&b[1]).unwrap())
    });
    let mut dedup = Vec::new();
    for p in pts {
        if let Some(last) = dedup.last() {
            let last: &P2 = last;
            if (last[0] - p[0]).abs() < 1e-4 && (last[1] - p[1]).abs() < 1e-4 {
                continue;
            }
        }
        dedup.push(p);
    }
    if dedup.len() < 3 {
        return dedup;
    }
    let turn = |o: P2, a: P2, b: P2| (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0]);
    let mut lower = Vec::new();
    for p in &dedup {
        while lower.len() >= 2 && turn(lower[lower.len() - 2], lower[lower.len() - 1], *p) <= 1e-4 {
            lower.pop();
        }
        lower.push(*p);
    }
    let mut upper = Vec::new();
    for p in dedup.iter().rev() {
        while upper.len() >= 2 && turn(upper[upper.len() - 2], upper[upper.len() - 1], *p) <= 1e-4 {
            upper.pop();
        }
        upper.push(*p);
    }
    lower.pop();
    upper.pop();
    lower.extend(upper);
    lower
}

fn coin() -> Model {
    let rim: Vec<P2> = (0..28)
        .map(|k| polar(50.0, 50.0, 44.0, -90.0 + 360.0 / 28.0 * k as f64))
        .collect();
    Model {
        outline: rim.clone(),
        facets: vec![Facet {
            pts: rim,
            reading: true,
            bevel: false,
        }],
        reading: [50.0, 50.0],
        ring: Some(([50.0, 50.0], 35.0)),
    }
}

pub fn model(fam: &str, plant: f64) -> Model {
    if fam == "coin" {
        return coin();
    }
    let m = &meshes()[family_index(fam)];
    let reading = &m.faces[0];
    let land = resting(fam, m, reading);
    let air = qmul(qaxis([0.7, 1.0, 0.35], 0.95), land);
    let q = slerp(air, land, plant.clamp(0.0, 1.0));
    let corners: Vec<P3> = m.v.iter().map(|v| rot(q, *v)).collect();
    let project = |v: P3| [50.0 + v[0] * 46.0, 50.0 - v[1] * 46.0];
    let mut facets = Vec::new();
    for (index, face) in m.faces.iter().enumerate() {
        if rot(q, face.n)[2] <= 0.001 {
            continue;
        }
        let pts: Vec<P2> = face.ids.iter().map(|k| project(corners[*k])).collect();
        if index != 0 && area(&pts) < 0.3 {
            continue;
        }
        facets.push(Facet {
            pts,
            reading: index == 0,
            bevel: index != 0,
        });
    }
    let all: Vec<P2> = facets.iter().flat_map(|f| f.pts.clone()).collect();
    let at = centroid(
        &facets
            .iter()
            .find(|f| f.reading)
            .map(|f| f.pts.clone())
            .unwrap_or_default(),
    );
    Model {
        outline: hull2d(&all),
        facets,
        reading: at,
        ring: None,
    }
}

fn clamp(x: f64, lo: f64, hi: f64) -> f64 {
    x.min(hi).max(lo)
}

pub fn parse_color(text: &str) -> Color {
    let t = text.trim();
    if t.len() == 4 && t.starts_with('#') {
        let mut out = [0.0, 0.0, 0.0, 1.0];
        for (i, ch) in t[1..].chars().enumerate() {
            let h = ch.to_digit(16).unwrap_or(0) as f64;
            out[i] = (h * 16.0 + h) / 255.0;
        }
        return out;
    }
    if t.starts_with('#') && (t.len() == 7 || t.len() == 9) {
        let n = u32::from_str_radix(&t[1..7], 16).unwrap_or(0);
        let a = if t.len() == 9 {
            u32::from_str_radix(&t[7..9], 16).unwrap_or(255) as f64 / 255.0
        } else {
            1.0
        };
        return [
            ((n >> 16) & 255) as f64 / 255.0,
            ((n >> 8) & 255) as f64 / 255.0,
            (n & 255) as f64 / 255.0,
            a,
        ];
    }
    if let Some(inner) = t
        .strip_prefix("rgba(")
        .or_else(|| t.strip_prefix("rgb("))
        .and_then(|s| s.strip_suffix(')'))
    {
        let p: Vec<f64> = inner
            .split(',')
            .filter_map(|x| x.trim().parse().ok())
            .collect();
        if p.len() >= 3 {
            return [
                p[0] / 255.0,
                p[1] / 255.0,
                p[2] / 255.0,
                if p.len() > 3 { p[3] } else { 1.0 },
            ];
        }
    }
    [0.0, 0.0, 0.0, 1.0]
}

pub fn css(c: Color) -> String {
    format!(
        "rgba({},{},{},{})",
        (c[0] * 255.0).round() as i64,
        (c[1] * 255.0).round() as i64,
        (c[2] * 255.0).round() as i64,
        (c[3] * 1000.0).round() / 1000.0
    )
}

fn with_alpha(c: Color, a: f64) -> Color {
    [c[0], c[1], c[2], a]
}
fn mix(a: Color, b: Color, t: f64) -> Color {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
        a[3] + (b[3] - a[3]) * t,
    ]
}

pub fn parse_pattern(text: &str) -> &'static str {
    match text.trim().to_ascii_lowercase().as_str() {
        "gold" => "gold",
        "obsidian" => "obsidian",
        "blood" => "blood",
        "bone" => "bone",
        _ => "solid",
    }
}

struct Pattern {
    angles: &'static [f64],
    spacing: f64,
    weight: f64,
    stipple: bool,
    ruled: bool,
}

fn pattern(name: &str) -> Pattern {
    match parse_pattern(name) {
        "gold" => Pattern {
            angles: &[35.0],
            spacing: 0.65,
            weight: 0.8,
            stipple: false,
            ruled: true,
        },
        "obsidian" => Pattern {
            angles: &[35.0, 125.0],
            spacing: 1.35,
            weight: 0.9,
            stipple: false,
            ruled: false,
        },
        "blood" => Pattern {
            angles: &[78.0],
            spacing: 0.85,
            weight: 1.2,
            stipple: false,
            ruled: false,
        },
        "bone" => Pattern {
            angles: &[],
            spacing: 1.0,
            weight: 1.0,
            stipple: true,
            ruled: false,
        },
        _ => Pattern {
            angles: &[35.0],
            spacing: 1.0,
            weight: 1.0,
            stipple: false,
            ruled: false,
        },
    }
}

pub fn tone(fill: Color, stroke: Color, facet: &Facet) -> Color {
    if facet.reading {
        return fill;
    }
    let c = centroid(&facet.pts);
    let toward = -(0.5 * (c[0] - 50.0) + 0.8 * (c[1] - 50.0)) / 55.0;
    let amount = clamp(0.24 - 0.2 * toward, 0.08, 0.46);
    let mut shaded = mix(fill, with_alpha(stroke, 1.0), amount);
    shaded[3] = fill[3];
    shaded
}

fn inside(point: P2, poly: &[P2]) -> bool {
    let mut hit = false;
    let mut j = poly.len() - 1;
    for i in 0..poly.len() {
        let a = poly[i];
        let b = poly[j];
        if (a[1] > point[1]) != (b[1] > point[1])
            && point[0] < (b[0] - a[0]) * (point[1] - a[1]) / (b[1] - a[1]) + a[0]
        {
            hit = !hit;
        }
        j = i;
    }
    hit
}

fn inradius(poly: &[P2], c: P2) -> f64 {
    let mut best = f64::INFINITY;
    for i in 0..poly.len() {
        let a = poly[i];
        let b = poly[(i + 1) % poly.len()];
        let dx = b[0] - a[0];
        let dy = b[1] - a[1];
        let len = (dx * dx + dy * dy).sqrt().max(1e-3);
        best = best.min(((c[0] - a[0]) * dy - (c[1] - a[1]) * dx).abs() / len);
    }
    best
}

fn ruling(pts: &[P2], degrees: f64, spacing: f64) -> Vec<(P2, P2)> {
    if pts.len() < 3 {
        return Vec::new();
    }
    let angle = degrees * std::f64::consts::PI / 180.0;
    let dir = [angle.cos(), angle.sin()];
    let across = [-dir[1], dir[0]];
    let along = |p: P2, axis: P2| p[0] * axis[0] + p[1] * axis[1];
    let lo = pts
        .iter()
        .map(|p| along(*p, across))
        .fold(f64::INFINITY, f64::min);
    let hi = pts
        .iter()
        .map(|p| along(*p, across))
        .fold(f64::NEG_INFINITY, f64::max);
    let mut out = Vec::new();
    let mut at = lo + spacing * 0.5;
    while at < hi {
        let mut hits = Vec::new();
        for i in 0..pts.len() {
            let p = pts[i];
            let q = pts[(i + 1) % pts.len()];
            let sp = along(p, across);
            let sq = along(q, across);
            if (sp - at) * (sq - at) < 0.0 {
                hits.push(lerp2(p, q, (at - sp) / (sq - sp)));
            }
        }
        if hits.len() >= 2 {
            hits.sort_by(|a, b| along(*a, dir).partial_cmp(&along(*b, dir)).unwrap());
            out.push((hits[0], hits[hits.len() - 1]));
        }
        at += spacing;
    }
    out
}

fn stipple(pts: &[P2], spacing: f64) -> Vec<P2> {
    let mut lo = [f64::INFINITY, f64::INFINITY];
    let mut hi = [f64::NEG_INFINITY, f64::NEG_INFINITY];
    for p in pts {
        for a in 0..2 {
            lo[a] = lo[a].min(p[a]);
            hi[a] = hi[a].max(p[a]);
        }
    }
    let mut out = Vec::new();
    let mut row = 0;
    let mut y = lo[1] + spacing * 0.5;
    while y < hi[1] {
        let mut x = lo[0] + spacing * if row % 2 == 0 { 0.5 } else { 1.0 };
        while x < hi[0] {
            if inside([x, y], pts) {
                out.push([x, y]);
            }
            x += spacing;
        }
        row += 1;
        y += spacing * 0.85;
    }
    out
}

pub struct Engrave {
    pub lines: Vec<(P2, P2)>,
    pub dots: Vec<P2>,
    pub weight: f64,
}

pub fn engrave(facet: &Facet, pattern_name: &str) -> Engrave {
    if facet.reading || facet.pts.len() < 3 {
        return Engrave {
            lines: Vec::new(),
            dots: Vec::new(),
            weight: 0.0,
        };
    }
    let c = centroid(&facet.pts);
    let light = -(0.5 * (c[0] - 50.0) + 0.8 * (c[1] - 50.0)) / 55.0;
    let base = if light > 0.3 {
        4.6
    } else if light > -0.2 {
        3.4
    } else {
        2.6
    };
    let cut = pattern(pattern_name);
    let spacing = base * cut.spacing;
    if cut.stipple {
        return Engrave {
            lines: Vec::new(),
            dots: stipple(&facet.pts, spacing * 0.9),
            weight: 1.0,
        };
    }
    let lines = cut
        .angles
        .iter()
        .flat_map(|angle| ruling(&facet.pts, *angle, spacing))
        .collect();
    Engrave {
        lines,
        dots: Vec::new(),
        weight: cut.weight,
    }
}

pub fn ruled_face(facet: &Facet, pattern_name: &str) -> Vec<(P2, P2)> {
    if !facet.reading || !pattern(pattern_name).ruled {
        return Vec::new();
    }
    ruling(&facet.pts, 35.0, 5.2)
}

pub fn crack(face: &[P2]) -> Vec<Vec<P2>> {
    let n = face.len();
    let start = lerp2(face[0], face[1], 0.62);
    let k = n / 2;
    let end = lerp2(face[k], face[(k + 1) % n], 0.5);
    let along = [end[0] - start[0], end[1] - start[1]];
    let len = (along[0] * along[0] + along[1] * along[1]).sqrt().max(1e-3);
    let side = [-along[1] / len * 3.2, along[0] / len * 3.2];
    let p = |t: f64, kink: f64| {
        let q = lerp2(start, end, t);
        [q[0] + side[0] * kink, q[1] + side[1] * kink]
    };
    let main = vec![
        start,
        p(0.22, 1.0),
        p(0.42, -1.0),
        p(0.62, 1.2),
        p(0.8, -0.8),
        end,
    ];
    let from = p(0.42, -1.0);
    let target = lerp2(face[n - 1], face[0], 0.5);
    vec![
        main,
        vec![from, lerp2(from, target, 0.5), lerp2(from, target, 0.92)],
    ]
}

pub fn specks(face: &[P2], count: usize) -> Vec<P2> {
    let mut lo = [f64::INFINITY, f64::INFINITY];
    let mut hi = [f64::NEG_INFINITY, f64::NEG_INFINITY];
    for p in face {
        for a in 0..2 {
            lo[a] = lo[a].min(p[a]);
            hi[a] = hi[a].max(p[a]);
        }
    }
    let mut state: u32 = 0x9E37_79B9;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        (state % 10000) as f64 / 10000.0
    };
    let mut out = Vec::new();
    let mut tries = 0;
    while out.len() < count && tries < count * 40 {
        tries += 1;
        let point = [
            lo[0] + (hi[0] - lo[0]) * next(),
            lo[1] + (hi[1] - lo[1]) * next(),
        ];
        if inside(point, face) {
            out.push(point);
        }
    }
    out
}

pub fn thorns(face: &[P2]) -> Vec<Vec<P2>> {
    let c = centroid(face);
    let n = face.len();
    let mut out = Vec::new();
    for i in 0..n {
        let a = face[i];
        let b = face[(i + 1) % n];
        let mut line = vec![a];
        for k in 0..4 {
            let base = lerp2(a, b, (k as f64 + 0.5) / 4.0);
            let tip = lerp2(base, c, 0.2);
            let lean = lerp2(a, b, (k as f64 + 0.85) / 4.0);
            line.push(base);
            line.push(lerp2(tip, lean, 0.25));
            line.push(lerp2(base, b, 0.18));
        }
        line.push(b);
        out.push(line);
    }
    out
}

pub fn burst_rays(face: &[P2], c: P2) -> Vec<(P2, P2)> {
    let r = inradius(face, c);
    (0..12)
        .map(|k| {
            let angle = (30.0 * k as f64 + 15.0) * std::f64::consts::PI / 180.0;
            let dir = [angle.cos(), angle.sin()];
            (
                [c[0] + dir[0] * r * 0.98, c[1] + dir[1] * r * 0.98],
                [c[0] + dir[0] * r * 1.38, c[1] + dir[1] * r * 1.38],
            )
        })
        .collect()
}

pub struct Swatch {
    pub fill: (&'static str, f64),
    pub rim: (&'static str, f64),
    pub caption: &'static str,
    pub caption_tint: (&'static str, f64),
    pub content_opacity: f64,
    pub burst: Option<(&'static str, f64)>,
}

/// Design tokens from `design/DESIGN.md`. Dice paint uses these, not the
/// retired cream, navy, and brass hexes.
pub const BONE: &str = "#F5E8D0";
pub const BONE_2: &str = "#FBF3E4";
pub const INK: &str = "#181511";
pub const OXBLOOD: &str = "#851F1B";
pub const MUTED_ON_PAPER: &str = "#5C5348";
pub const MUTED_ON_INK: &str = "#C9BBA8";
pub const KICKER: &str = "#C4AA88";
pub const READING_SOFT: &str = "#715F4D";
pub const DANGER_ON_PAPER: &str = "#8E241C";

pub fn swatches(spend: &str) -> Swatch {
    match spend {
        "spent" => Swatch {
            fill: (MUTED_ON_INK, 1.0),
            rim: (MUTED_ON_PAPER, 0.75),
            caption: "Used",
            caption_tint: (READING_SOFT, 1.0),
            content_opacity: 0.4,
            burst: None,
        },
        "spending" => Swatch {
            fill: (BONE_2, 1.0),
            rim: (OXBLOOD, 1.0),
            caption: "Spending",
            caption_tint: (DANGER_ON_PAPER, 1.0),
            content_opacity: 1.0,
            burst: Some((OXBLOOD, 1.0)),
        },
        "partial" => Swatch {
            fill: (KICKER, 1.0),
            rim: (OXBLOOD, 0.85),
            caption: "Part used",
            caption_tint: (DANGER_ON_PAPER, 1.0),
            content_opacity: 0.72,
            burst: None,
        },
        _ => Swatch {
            fill: (BONE, 1.0),
            rim: (INK, 0.55),
            caption: "",
            caption_tint: (BONE, 1.0),
            content_opacity: 1.0,
            burst: None,
        },
    }
}

pub fn paint(spend: &str) -> (Color, Color, f64) {
    let s = swatches(spend);
    (
        parse_color_alpha(s.fill.0, s.fill.1),
        parse_color_alpha(s.rim.0, s.rim.1),
        s.content_opacity,
    )
}

fn parse_color_alpha(hex: &str, alpha: f64) -> Color {
    with_alpha(parse_color(hex), alpha)
}

#[derive(Clone, Debug)]
pub enum FaceContent {
    Number { text: String },
    Fate { text: String },
    Marks(Vec<(String, i64)>),
    Blank,
    Text { text: String },
}

pub fn face_content(face: &Value) -> FaceContent {
    match face {
        Value::Number(n) => FaceContent::Number {
            text: n.to_string(),
        },
        Value::String(text) => {
            let t = text.trim();
            if t == "+" {
                FaceContent::Fate { text: "+".into() }
            } else if t == "-" || t == "\u{2212}" {
                FaceContent::Fate {
                    text: "\u{2212}".into(),
                }
            } else if t.chars().all(|c| c.is_ascii_digit()) && !t.is_empty() {
                FaceContent::Number { text: t.into() }
            } else {
                FaceContent::Blank
            }
        }
        Value::Object(map) => {
            let marks: Vec<(String, i64)> = map
                .iter()
                .filter(|(k, _)| k.as_str() != "raw")
                .filter_map(|(k, v)| {
                    let n = v
                        .as_i64()
                        .or_else(|| v.as_f64().map(|n| n as i64))
                        .unwrap_or(0);
                    if n > 0 {
                        Some((k.clone(), n))
                    } else {
                        None
                    }
                })
                .collect();
            if marks.is_empty() {
                FaceContent::Blank
            } else {
                FaceContent::Marks(marks)
            }
        }
        _ => FaceContent::Blank,
    }
}

pub fn face_wear(ailment: &Value) -> &'static str {
    let does = ailment.get("does").and_then(Value::as_str).unwrap_or("");
    if does == "curse-blank" {
        "cursed"
    } else if does.starts_with("damage-face:") {
        if ["Vision", "Resolve", "Insight"]
            .iter()
            .any(|n| does.contains(n))
        {
            "dulled"
        } else {
            "cracked"
        }
    } else {
        "none"
    }
}

fn pt(p: P2) -> String {
    format!("{},{}", round2(p[0]), round2(p[1]))
}
fn poly(pts: &[P2]) -> String {
    pts.iter().map(|p| pt(*p)).collect::<Vec<_>>().join(" ")
}
fn round2(x: f64) -> f64 {
    (x * 100.0).round() / 100.0
}

fn icon_path(attr: &str) -> &'static str {
    match attr.to_ascii_lowercase().as_str() {
        "brawn" => dice_icons::BRAWN,
        "finesse" => dice_icons::FINESSE,
        "vision" => dice_icons::VISION,
        "insight" | "resolve" => dice_icons::INSIGHT,
        _ => dice_icons::EMPTY,
    }
}

fn mark_icon(attr: &str, x: f64, y: f64, size: f64, ink: &str) -> String {
    format!(
        "<g transform=\"translate({} {}) scale({})\" fill=\"{ink}\"><path fill-rule=\"evenodd\" d=\"{}\"/></g>",
        round2(x - size / 2.0),
        round2(y - size / 2.0),
        ((size / 24.0) * 10000.0).round() / 10000.0,
        icon_path(attr)
    )
}

fn reading_scale(fam: &str) -> f64 {
    match fam {
        "d4" | "d20" => 0.78,
        "d8" => 0.8,
        "d10" => 0.62,
        _ => 0.95,
    }
}

fn content_svg(body: &Model, content: &FaceContent, ink: &str, opacity: f64, fam: &str) -> String {
    let face = body
        .facets
        .iter()
        .find(|f| f.reading)
        .map(|f| f.pts.as_slice())
        .unwrap_or(&[]);
    let c = body.reading;
    let room = inradius(face, c);
    let attrs = format!("class=\"face\" opacity=\"{opacity}\"");
    match content {
        FaceContent::Marks(marks) => {
            let mut flat = Vec::new();
            for (attr, n) in marks {
                for _ in 0..(*n).min(3) {
                    flat.push(attr.as_str());
                }
            }
            let size = clamp(
                room * 1.5 / (1.0_f64).max((flat.len().min(3) as f64) * 0.72),
                7.0,
                34.0,
            );
            let gap = size * 0.78;
            let x0 = c[0] - gap * (flat.len() as f64 - 1.0) / 2.0;
            let icons = flat
                .iter()
                .enumerate()
                .map(|(i, attr)| mark_icon(attr, x0 + gap * i as f64, c[1], size, ink))
                .collect::<String>();
            format!("<g {attrs}>{icons}</g>")
        }
        FaceContent::Blank => format!(
            "<g {attrs}>{}</g>",
            mark_icon("empty", c[0], c[1], clamp(room * 1.2, 7.0, 26.0), ink)
        ),
        FaceContent::Number { text } | FaceContent::Fate { text } | FaceContent::Text { text } => {
            let scale = reading_scale(fam);
            let size = clamp(room * 1.5 * scale, 8.0, 44.0)
                / (1.0 + 0.32 * (text.len() as f64 - 1.0).max(0.0));
            format!(
                "<text {attrs} x=\"{}\" y=\"{}\" text-anchor=\"middle\" dominant-baseline=\"central\" fill=\"{ink}\" font-size=\"{}\" font-weight=\"750\" font-family=\"var(--font-sans, Outfit, sans-serif)\" data-final=\"{}\">{}</text>",
                round2(c[0]),
                round2(c[1]),
                round2(size),
                esc(text),
                esc(text)
            )
        }
    }
}

pub struct Draw {
    pub sides: i64,
    pub fill: String,
    pub rim: String,
    pub rim_width: f64,
    pub plant: f64,
    pub pattern: String,
    pub wear: String,
    pub burst: Option<String>,
    pub curse: String,
    pub small: bool,
    pub ink: String,
    pub content: Option<FaceContent>,
    pub opacity: f64,
}

impl Default for Draw {
    fn default() -> Self {
        Self {
            sides: 20,
            fill: BONE.into(),
            rim: "rgba(24,21,17,.55)".into(),
            rim_width: 1.75,
            plant: 1.0,
            pattern: "solid".into(),
            wear: "none".into(),
            burst: None,
            curse: DANGER_ON_PAPER.into(),
            small: false,
            ink: INK.into(),
            content: None,
            opacity: 1.0,
        }
    }
}

pub fn svg(o: &Draw) -> String {
    let fam = family(o.sides);
    let body = model(fam, o.plant);
    let fill = parse_color(&o.fill);
    let stroke = parse_color(&o.rim);
    let rim_width = if o.rim_width > 0.0 { o.rim_width } else { 1.75 };
    let seam = (rim_width * 0.55).max(0.8);
    let seam_color = css(with_alpha(stroke, stroke[3] * 0.75));
    let mut out = String::new();
    for f in &body.facets {
        out.push_str(&format!(
            "<polygon points=\"{}\" fill=\"{}\"/>",
            poly(&f.pts),
            css(tone(fill, stroke, f))
        ));
    }
    if !o.small {
        let ink = css(with_alpha(stroke, stroke[3] * 0.45));
        for f in body.facets.iter().filter(|x| x.bevel) {
            let cut = engrave(f, &o.pattern);
            let w = (seam * 0.6 * cut.weight).max(0.5);
            for (a, b) in cut.lines {
                out.push_str(&format!(
                    "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"{ink}\" stroke-width=\"{}\" stroke-linecap=\"round\"/>",
                    round2(a[0]),
                    round2(a[1]),
                    round2(b[0]),
                    round2(b[1]),
                    round2(w)
                ));
            }
            for p in cut.dots {
                out.push_str(&format!(
                    "<polygon points=\"{}\" fill=\"{ink}\"/>",
                    poly(&[
                        [p[0], p[1] - 0.55],
                        [p[0] + 0.55, p[1]],
                        [p[0], p[1] + 0.55],
                        [p[0] - 0.55, p[1]]
                    ])
                ));
            }
        }
        for f in body.facets.iter().filter(|x| x.reading) {
            for (a, b) in ruled_face(f, &o.pattern) {
                out.push_str(&format!(
                    "<line x1=\"{}\" y1=\"{}\" x2=\"{}\" y2=\"{}\" stroke=\"{}\" stroke-width=\"{}\" stroke-linecap=\"round\"/>",
                    round2(a[0]),
                    round2(a[1]),
                    round2(b[0]),
                    round2(b[1]),
                    css(with_alpha(stroke, stroke[3] * 0.16)),
                    round2((seam * 0.4).max(0.4))
                ));
            }
        }
    }
    if body.facets.len() > 1 {
        for f in &body.facets {
            out.push_str(&format!(
                "<polygon points=\"{}\" fill=\"none\" stroke=\"{seam_color}\" stroke-width=\"{}\" stroke-linejoin=\"round\"/>",
                poly(&f.pts),
                round2(seam)
            ));
        }
    }
    if let Some((c, r)) = body.ring {
        let ring: Vec<P2> = (0..28)
            .map(|k| polar(c[0], c[1], r, 360.0 / 28.0 * k as f64))
            .collect();
        out.push_str(&format!(
            "<polygon points=\"{}\" fill=\"none\" stroke=\"{seam_color}\" stroke-width=\"{}\"/>",
            poly(&ring),
            round2(seam)
        ));
    }
    let face = body
        .facets
        .iter()
        .find(|f| f.reading)
        .map(|f| f.pts.clone())
        .unwrap_or_default();
    let line = |pts: &[P2], closed: bool, w: f64, color: &str| {
        let mut all = pts.to_vec();
        if closed && !pts.is_empty() {
            all.push(pts[0]);
        }
        format!(
            "<polyline points=\"{}\" fill=\"none\" stroke=\"{color}\" stroke-width=\"{}\" stroke-linecap=\"round\" stroke-linejoin=\"round\"/>",
            poly(&all),
            round2(w)
        )
    };
    if let Some(burst) = &o.burst {
        let burst = css(parse_color(burst));
        for (a, b) in burst_rays(&face, body.reading) {
            out.push_str(&line(&[a, b], false, seam.max(1.1), &burst));
        }
    }
    let stroke_css = css(stroke);
    match o.wear.as_str() {
        "cracked" => {
            for l in crack(&face) {
                out.push_str(&line(&l, false, seam.max(1.0), &stroke_css));
            }
        }
        "dulled" => {
            let r = if o.small { 1.6 } else { 1.1 };
            for p in specks(&face, if o.small { 8 } else { 22 }) {
                out.push_str(&format!(
                    "<polygon points=\"{}\" fill=\"{}\"/>",
                    poly(&[
                        [p[0], p[1] - r],
                        [p[0] + r, p[1]],
                        [p[0], p[1] + r],
                        [p[0] - r, p[1]]
                    ]),
                    css(with_alpha(stroke, stroke[3] * 0.45))
                ));
            }
        }
        "cursed" => {
            let curse = css(parse_color(&o.curse));
            out.push_str(&line(&face, true, seam * 1.6, &curse));
            if !o.small {
                for l in thorns(&face) {
                    out.push_str(&line(&l, false, seam, &curse));
                }
            }
        }
        _ => {}
    }
    out.push_str(&line(&body.outline, true, rim_width, &stroke_css));
    let content = o
        .content
        .as_ref()
        .map(|c| content_svg(&body, c, &o.ink, o.opacity, fam))
        .unwrap_or_default();
    format!(
        "<svg class=\"dsolid-body\" viewBox=\"0 0 100 100\" aria-hidden=\"true\" focusable=\"false\"><g class=\"dsolid-shape\">{out}</g>{content}</svg>"
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn r2(x: f64) -> f64 {
        (x * 100.0).round() / 100.0
    }
    fn pts(list: &[P2]) -> Vec<[f64; 2]> {
        list.iter().map(|p| [r2(p[0]), r2(p[1])]).collect()
    }
    fn q3(x: f64) -> f64 {
        (x * 1000.0).round() / 1000.0
    }

    #[test]
    fn web_dice_match_the_shared_fixture() {
        let golden: Value =
            serde_json::from_str(include_str!("../../engine/tests/fixtures/dice-golden.json"))
                .unwrap();
        let mut geometry = serde_json::Map::new();
        let mut wear = serde_json::Map::new();
        for name in ["d4", "d6", "d8", "d10", "d12", "d20"] {
            let mut plants = serde_json::Map::new();
            for plant in [0.0, 0.5, 1.0] {
                let body = model(name, plant);
                plants.insert(
                    plant.to_string(),
                    json!({
                        "outline": pts(&body.outline),
                        "reading": pts(&[body.reading]),
                        "facets": body.facets.iter().map(|f| json!({"reading": f.reading, "pts": pts(&f.pts)})).collect::<Vec<_>>(),
                    }),
                );
            }
            geometry.insert(name.into(), Value::Object(plants));
            let body = model(name, 1.0);
            let face = body.facets.iter().find(|f| f.reading).unwrap().pts.clone();
            wear.insert(
                name.into(),
                json!({
                    "crack": crack(&face).iter().map(|l| pts(l)).collect::<Vec<_>>(),
                    "thorns": thorns(&face).iter().map(|l| l.len()).collect::<Vec<_>>(),
                    "specks": pts(&specks(&face, 22)),
                    "burst": burst_rays(&face, body.reading).iter().map(|(a,b)| pts(&[*a,*b])).collect::<Vec<_>>(),
                }),
            );
        }
        let cream = [0.91, 0.86, 0.78, 1.0];
        let navy = [0.11, 0.16, 0.22, 0.9];
        let mut engraving = serde_json::Map::new();
        for key in ["solid", "gold", "obsidian", "blood", "bone"] {
            let body = model("d20", 1.0);
            engraving.insert(
                key.into(),
                Value::Array(
                    body.facets
                        .iter()
                        .map(|f| {
                            let cut = engrave(f, key);
                            json!({
                                "lines": cut.lines.len(),
                                "dots": cut.dots.len(),
                                "first": if cut.lines.is_empty() { Value::Null } else { json!(pts(&[cut.lines[0].0, cut.lines[0].1])) },
                                "weight": r2(cut.weight),
                                "ruled": ruled_face(f, key).len(),
                                "tone": tone(cream, navy, f).iter().map(|c| q3(*c)).collect::<Vec<_>>(),
                            })
                        })
                        .collect(),
                ),
            );
        }
        let ours = json!({
            "geometry": geometry,
            "wear": wear,
            "engraving": engraving,
        });
        let mut expected = golden.clone();
        if let Some(map) = expected.as_object_mut() {
            map.remove("paint");
        }
        let mut off = Vec::new();
        close("$", &ours, &expected, &mut off);
        assert!(
            off.is_empty(),
            "{}",
            off.into_iter().take(12).collect::<Vec<_>>().join("\n")
        );
        assert!(svg(&Draw::default()).contains("<svg"));
        let cracked = Draw {
            wear: "cracked".into(),
            ..Draw::default()
        };
        assert_ne!(svg(&cracked), svg(&Draw::default()));
        assert_eq!(parse_pattern("sparkles"), "solid");
        assert_eq!(face_wear(&json!({"does": "curse-blank"})), "cursed");
        assert_eq!(face_wear(&json!({"does": "damage-face:Brawn"})), "cracked");
        assert_eq!(face_wear(&json!({"does": "damage-face:Vision"})), "dulled");
    }

    #[test]
    fn spend_swatches_use_design_tokens() {
        let open = swatches("open");
        assert_eq!(open.fill.0, BONE);
        assert_eq!(open.rim.0, INK);
        let spent = swatches("spent");
        assert_eq!(spent.fill.0, MUTED_ON_INK);
        assert_eq!(spent.rim.0, MUTED_ON_PAPER);
        let spending = swatches("spending");
        assert_eq!(spending.rim.0, OXBLOOD);
        assert_eq!(swatches("partial").caption_tint.0, DANGER_ON_PAPER);
        assert_eq!(Draw::default().fill, BONE);
        assert_eq!(Draw::default().ink, INK);
        assert_eq!(Draw::default().curse, DANGER_ON_PAPER);
    }

    fn close(path: &str, a: &Value, b: &Value, off: &mut Vec<String>) {
        match (a, b) {
            (Value::Number(x), Value::Number(y)) => {
                let x = x.as_f64().unwrap();
                let y = y.as_f64().unwrap();
                if (x - y).abs() > 0.06 {
                    off.push(format!("{path}: {x} vs {y}"));
                }
            }
            (Value::Array(x), Value::Array(y)) => {
                if x.len() != y.len() {
                    off.push(format!("{path}: {} items vs {}", x.len(), y.len()));
                    return;
                }
                for (i, (l, r)) in x.iter().zip(y).enumerate() {
                    close(&format!("{path}[{i}]"), l, r, off);
                }
            }
            (Value::Object(x), Value::Object(y)) => {
                for k in x.keys().chain(y.keys()) {
                    match (x.get(k), y.get(k)) {
                        (Some(l), Some(r)) => close(&format!("{path}.{k}"), l, r, off),
                        _ => off.push(format!("{path}.{k}: missing on one side")),
                    }
                }
            }
            _ if a != b => off.push(format!("{path}: {a} vs {b}")),
            _ => {}
        }
    }
}
