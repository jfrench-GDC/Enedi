//! The solids a die can be: real polyhedra (tetra, cube, octa, trapezohedron, dodeca, icosa)
//! built from their vertices, turned in 3D and projected flat. The face the result is
//! printed on (the *reading face*) is chosen first and always lands toward the camera.
//!
//! Everything is in a 100×100 box. `model_at` is pure data: no colours, no rules.
//! `plant` 0 is the throw (turned away, in flight) and 1 is the die at rest.

use std::sync::OnceLock;

pub type P = [f32; 2];

/// The solids a die can be drawn as. Odd side counts borrow the nearest real die
/// (a d3 is a d6, a d5 and a d9 are d10s) — the number printed on the face is what counts.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Family {
    Coin,
    D4,
    D6,
    D8,
    D10,
    D12,
    D20,
}

impl Family {
    pub fn of(sides: usize) -> Family {
        match sides {
            0..=2 => Family::Coin,
            3 | 6 => Family::D6,
            4 => Family::D4,
            5 | 9 | 10 => Family::D10,
            7 | 8 => Family::D8,
            11 | 12 => Family::D12,
            _ => Family::D20,
        }
    }

    /// Every family, for tests and previews.
    #[cfg(test)]
    pub const ALL: [Family; 7] = [
        Family::Coin,
        Family::D4,
        Family::D6,
        Family::D8,
        Family::D10,
        Family::D12,
        Family::D20,
    ];

    #[cfg(test)]
    pub fn label(self) -> &'static str {
        match self {
            Family::Coin => "Coin",
            Family::D4 => "d4",
            Family::D6 => "d6",
            Family::D8 => "d8",
            Family::D10 => "d10",
            Family::D12 => "d12",
            Family::D20 => "d20",
        }
    }
}

/// One flat face of the solid.
#[derive(Clone, Debug)]
pub struct Facet {
    pub pts: Vec<P>,
    /// The face the result is printed on. Painted in the die's full colour.
    pub reading: bool,
    /// Every face that is not the reading face: engraved with hatching.
    pub bevel: bool,
}

#[derive(Clone, Debug)]
pub struct Model {
    /// Silhouette, clockwise. The rim is stroked along it.
    pub outline: Vec<P>,
    pub facets: Vec<Facet>,
    /// Centre of the reading face.
    pub reading: P,
    /// An inner ring (coin edge), if the solid has one.
    pub ring: Option<(P, f32)>,
}

impl Model {
    pub fn reading_face(&self) -> &Facet {
        self.facets
            .iter()
            .find(|f| f.reading)
            .expect("every die has a reading face")
    }
}

pub(super) fn centroid(pts: &[P]) -> P {
    let n = pts.len().max(1) as f32;
    [
        pts.iter().map(|p| p[0]).sum::<f32>() / n,
        pts.iter().map(|p| p[1]).sum::<f32>() / n,
    ]
}

pub(super) fn lerp2(a: P, b: P, t: f32) -> P {
    [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t]
}

pub(super) fn polar(cx: f32, cy: f32, radius: f32, degrees: f32) -> P {
    let angle = degrees.to_radians();
    [cx + radius * angle.cos(), cy + radius * angle.sin()]
}

/// Polygon area (shoelace).
pub fn area(pts: &[P]) -> f32 {
    let mut sum = 0.0;
    for i in 0..pts.len() {
        let a = pts[i];
        let b = pts[(i + 1) % pts.len()];
        sum += a[0] * b[1] - b[0] * a[1];
    }
    (sum / 2.0).abs()
}

// ---- 3D -------------------------------------------------------------------------------

type V = [f64; 3];
type Q = [f64; 4];

fn add(a: V, b: V) -> V {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn mul(a: V, s: f64) -> V {
    [a[0] * s, a[1] * s, a[2] * s]
}
fn dot(a: V, b: V) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn cross(a: V, b: V) -> V {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn norm(a: V) -> f64 {
    dot(a, a).sqrt()
}
fn unit(a: V) -> V {
    mul(a, 1.0 / norm(a).max(1e-12))
}
fn mean(vs: &[V]) -> V {
    mul(
        vs.iter().fold([0.0; 3], |acc, v| add(acc, *v)),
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
fn qaxis(axis: V, angle: f64) -> Q {
    let a = mul(unit(axis), (angle / 2.0).sin());
    [(angle / 2.0).cos(), a[0], a[1], a[2]]
}
fn rot(q: Q, v: V) -> V {
    let r = qmul(
        qmul(q, [0.0, v[0], v[1], v[2]]),
        [q[0], -q[1], -q[2], -q[3]],
    );
    [r[1], r[2], r[3]]
}
/// The turn that carries direction `a` onto direction `b`.
fn align(a: V, b: V) -> Q {
    let d = dot(a, b);
    if d < -0.99999 {
        let side = if a[0].abs() < 0.9 {
            [1.0, 0.0, 0.0]
        } else {
            [0.0, 1.0, 0.0]
        };
        return qaxis(cross(a, side), std::f64::consts::PI);
    }
    let c = cross(a, b);
    let q = [1.0 + d, c[0], c[1], c[2]];
    let n = q.iter().map(|x| x * x).sum::<f64>().sqrt();
    [q[0] / n, q[1] / n, q[2] / n, q[3] / n]
}
fn slerp(a: Q, b: Q, t: f64) -> Q {
    let mut b = b;
    let mut d: f64 = (0..4).map(|i| a[i] * b[i]).sum();
    if d < 0.0 {
        b = [-b[0], -b[1], -b[2], -b[3]];
        d = -d;
    }
    let blend = |x: f64, y: f64| -> Q {
        let mut out = [0.0; 4];
        for i in 0..4 {
            out[i] = a[i] * x + b[i] * y;
        }
        out
    };
    if d > 0.9995 {
        let q = blend(1.0 - t, t);
        let n = q.iter().map(|x| x * x).sum::<f64>().sqrt();
        return [q[0] / n, q[1] / n, q[2] / n, q[3] / n];
    }
    let theta = d.min(1.0).acos();
    blend(
        ((1.0 - t) * theta).sin() / theta.sin(),
        (t * theta).sin() / theta.sin(),
    )
}

/// One flat face of a solid: its corners in order, outward normal and centre.
struct Face {
    ids: Vec<usize>,
    n: V,
    c: V,
}

struct Mesh {
    v: Vec<V>,
    faces: Vec<Face>,
}

/// Every face of the convex solid with these corners: each plane through three corners
/// that has all the others on one side, with the corners lying on it gathered in order.
fn hull(v: &[V]) -> Vec<Face> {
    let mut seen: Vec<Vec<usize>> = Vec::new();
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
                if seen.contains(&ids) {
                    continue;
                }
                seen.push(ids.clone());
                let corners: Vec<V> = ids.iter().map(|q| v[*q]).collect();
                let c = mean(&corners);
                let u = unit(sub(v[ids[0]], c));
                let w = cross(n, u);
                ids.sort_by(|a, b| {
                    let angle = |q: usize| {
                        let d = sub(v[q], c);
                        dot(d, w).atan2(dot(d, u))
                    };
                    angle(*a)
                        .partial_cmp(&angle(*b))
                        .unwrap_or(std::cmp::Ordering::Equal)
                });
                out.push(Face { ids, n, c });
            }
        }
    }
    out
}

/// Centre the corners on the origin and scale so the farthest sits at distance 1.
fn mesh(v: Vec<V>) -> Mesh {
    let c = mean(&v);
    let v: Vec<V> = v.into_iter().map(|x| sub(x, c)).collect();
    let far = v.iter().map(|x| norm(*x)).fold(0.0, f64::max);
    let v: Vec<V> = v.into_iter().map(|x| mul(x, 1.0 / far)).collect();
    let faces = hull(&v);
    Mesh { v, faces }
}

/// The solid whose corners are the face-planes of `m`.
fn dual(m: &Mesh) -> Mesh {
    mesh(
        m.faces
            .iter()
            .map(|f| mul(f.n, 1.0 / dot(f.n, f.c)))
            .collect(),
    )
}

fn family_index(family: Family) -> usize {
    match family {
        Family::Coin => 0,
        Family::D4 => 0,
        Family::D6 => 1,
        Family::D8 => 2,
        Family::D10 => 3,
        Family::D12 => 4,
        Family::D20 => 5,
    }
}

fn meshes() -> &'static [Mesh; 6] {
    static MESHES: OnceLock<[Mesh; 6]> = OnceLock::new();
    MESHES.get_or_init(|| {
        let phi = (1.0 + 5f64.sqrt()) / 2.0;
        let mut ico: Vec<V> = Vec::new();
        for a in [-1.0, 1.0] {
            for b in [-phi, phi] {
                ico.push([0.0, a, b]);
                ico.push([a, b, 0.0]);
                ico.push([b, 0.0, a]);
            }
        }
        let mut cube: Vec<V> = Vec::new();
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
        let ico = mesh(ico);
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
            dual(&ico),
            ico,
        ]
    })
}

/// How many faces the real solid has.
#[cfg(test)]
pub fn face_count(family: Family) -> usize {
    match family {
        Family::Coin => 1,
        other => meshes()[family_index(other)].faces.len(),
    }
}

/// Where the die sits at rest: reading face to the camera with its longest corner
/// pointing up (a kite's pole, a triangle's tip; a cube stays square), turned a little so
/// the neighbouring faces show.
fn resting(family: Family, mesh: &Mesh, face: &Face) -> Q {
    // The d4 is turned further than the rest: it stands on a face with a corner up, so a
    // gentle turn would hide the other faces completely.
    let (yaw, pitch) = match family {
        Family::D20 => (0.17, -0.12),
        Family::D4 => (0.64, -0.43),
        _ => (0.30, -0.24),
    };
    let mut flat = align(face.n, [0.0, 0.0, 1.0]);
    if family != Family::D6 {
        let mut best = (-1.0, [0.0, 1.0]);
        for k in &face.ids {
            let d = rot(flat, sub(mesh.v[*k], face.c));
            let len = (d[0] * d[0] + d[1] * d[1]).sqrt();
            if len > best.0 + 1e-6 {
                best = (len, [d[0], d[1]]);
            }
        }
        let roll = std::f64::consts::FRAC_PI_2 - best.1[1].atan2(best.1[0]);
        flat = qmul(qaxis([0.0, 0.0, 1.0], roll), flat);
    }
    qmul(
        qaxis([0.0, 1.0, 0.0], yaw),
        qmul(qaxis([1.0, 0.0, 0.0], pitch), flat),
    )
}

/// Hull of 2D points (monotone chain), counter-clockwise.
fn hull2d(points: &[P]) -> Vec<P> {
    let mut pts = points.to_vec();
    pts.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    pts.dedup_by(|a, b| (a[0] - b[0]).abs() < 1e-4 && (a[1] - b[1]).abs() < 1e-4);
    if pts.len() < 3 {
        return pts;
    }
    let turn = |o: P, a: P, b: P| (a[0] - o[0]) * (b[1] - o[1]) - (a[1] - o[1]) * (b[0] - o[0]);
    let mut lower: Vec<P> = Vec::new();
    for p in &pts {
        while lower.len() >= 2 && turn(lower[lower.len() - 2], lower[lower.len() - 1], *p) <= 1e-4 {
            lower.pop();
        }
        lower.push(*p);
    }
    let mut upper: Vec<P> = Vec::new();
    for p in pts.iter().rev() {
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

/// A coin: one round face with an edge ring.
fn coin() -> Model {
    let mut rim = Vec::with_capacity(28);
    for k in 0..28 {
        rim.push(polar(50.0, 50.0, 44.0, -90.0 + 360.0 / 28.0 * k as f32));
    }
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

/// The body for a family. `plant` 0 is in flight, the solid turned away from you; 1 is at
/// rest with the reading face square on. The reading face never changes in between.
pub fn model_at(family: Family, plant: f32) -> Model {
    if family == Family::Coin {
        return coin();
    }
    let mesh = &meshes()[family_index(family)];
    let reading = &mesh.faces[0];
    let land = resting(family, mesh, reading);
    let air = qmul(qaxis([0.7, 1.0, 0.35], 0.95), land);
    let q = slerp(air, land, plant.clamp(0.0, 1.0) as f64);
    let corners: Vec<V> = mesh.v.iter().map(|v| rot(q, *v)).collect();
    let project = |v: V| -> P { [50.0 + v[0] as f32 * 46.0, 50.0 - v[1] as f32 * 46.0] };
    let mut facets = Vec::new();
    for (index, face) in mesh.faces.iter().enumerate() {
        if rot(q, face.n)[2] <= 0.001 {
            continue;
        }
        let pts: Vec<P> = face.ids.iter().map(|k| project(corners[*k])).collect();
        // A face seen almost edge-on is a sliver; it adds nothing but noise.
        if index != 0 && area(&pts) < 0.3 {
            continue;
        }
        facets.push(Facet {
            pts,
            reading: index == 0,
            bevel: index != 0,
        });
    }
    let all: Vec<P> = facets.iter().flat_map(|f| f.pts.iter().copied()).collect();
    let reading_at = centroid(
        &facets
            .iter()
            .find(|f| f.reading)
            .expect("reading face faces the camera")
            .pts,
    );
    Model {
        outline: hull2d(&all),
        facets,
        reading: reading_at,
        ring: None,
    }
}

/// How far from the tile centre the result sits, in points, for a tile `tile` wide.
pub fn reading_offset(sides: usize, plant: f32, tile: f32) -> (f32, f32) {
    let [cx, cy] = model_at(Family::of(sides), plant).reading;
    ((cx - 50.0) / 100.0 * tile, (cy - 50.0) / 100.0 * tile)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inside_poly(point: P, poly: &[P]) -> bool {
        let mut hit = false;
        let mut j = poly.len() - 1;
        for i in 0..poly.len() {
            let (a, b) = (poly[i], poly[j]);
            if (a[1] > point[1]) != (b[1] > point[1])
                && point[0] < (b[0] - a[0]) * (point[1] - a[1]) / (b[1] - a[1]) + a[0]
            {
                hit = !hit;
            }
            j = i;
        }
        hit
    }

    fn model(family: Family) -> Model {
        model_at(family, 1.0)
    }

    #[test]
    fn every_side_count_maps_to_a_family() {
        assert_eq!(Family::of(2), Family::Coin);
        assert_eq!(Family::of(3), Family::D6);
        assert_eq!(Family::of(4), Family::D4);
        assert_eq!(Family::of(5), Family::D10);
        assert_eq!(Family::of(6), Family::D6);
        assert_eq!(Family::of(8), Family::D8);
        assert_eq!(Family::of(10), Family::D10);
        assert_eq!(Family::of(12), Family::D12);
        assert_eq!(Family::of(20), Family::D20);
        assert_eq!(Family::of(100), Family::D20);
    }

    #[test]
    fn facets_tile_the_silhouette_exactly() {
        for family in Family::ALL {
            for plant in [0.0, 0.5, 1.0] {
                let body = model_at(family, plant);
                let silhouette = area(&body.outline);
                let painted: f32 = body.facets.iter().map(|f| area(&f.pts)).sum();
                assert!(
                    (silhouette - painted).abs() < silhouette * 0.01,
                    "{} at {plant}: facets cover {painted}, silhouette is {silhouette}",
                    family.label(),
                );
            }
        }
    }

    #[test]
    fn every_die_has_exactly_one_reading_face_and_the_number_sits_on_it() {
        for family in Family::ALL {
            for plant in [0.0, 1.0] {
                let body = model_at(family, plant);
                let reading: Vec<_> = body.facets.iter().filter(|f| f.reading).collect();
                assert_eq!(reading.len(), 1, "{} reading faces", family.label());
                assert!(
                    inside_poly(body.reading, &reading[0].pts),
                    "{}: the result point is off the reading face",
                    family.label(),
                );
            }
        }
    }

    #[test]
    fn solids_have_the_faces_their_name_says() {
        for (family, faces) in [
            (Family::D4, 4),
            (Family::D6, 6),
            (Family::D8, 8),
            (Family::D10, 10),
            (Family::D12, 12),
            (Family::D20, 20),
        ] {
            assert_eq!(face_count(family), faces, "{}", family.label());
            let shown = model(family).facets.len();
            assert!(
                shown >= 1 && shown <= faces / 2 + 3,
                "{} shows {shown} faces",
                family.label()
            );
        }
        assert_eq!(
            model(Family::D20).facets.len() > 4,
            true,
            "a d20 shows several faces"
        );
        assert!(
            model(Family::D6).facets.len() >= 2,
            "a cube turned a little shows its sides"
        );
    }

    #[test]
    fn everything_stays_inside_the_tile() {
        for family in Family::ALL {
            for plant in [0.0, 1.0] {
                let body = model_at(family, plant);
                for facet in &body.facets {
                    for p in &facet.pts {
                        assert!(
                            (0.0..=100.0).contains(&p[0]) && (0.0..=100.0).contains(&p[1]),
                            "{} point {p:?}",
                            family.label(),
                        );
                    }
                }
            }
        }
    }

    #[test]
    fn the_reading_face_stays_toward_the_camera_while_the_die_lands() {
        for family in Family::ALL {
            let mut last: Option<P> = None;
            for step in 0..=10 {
                let body = model_at(family, step as f32 / 10.0);
                let reading = body.reading_face();
                assert!(
                    area(&reading.pts) > 20.0,
                    "{} reading face visible at {step}",
                    family.label()
                );
                if let Some(prev) = last {
                    let jump: f32 =
                        (body.reading[0] - prev[0]).abs() + (body.reading[1] - prev[1]).abs();
                    assert!(
                        jump < 14.0,
                        "{} result jumps {jump} between frames",
                        family.label()
                    );
                }
                last = Some(body.reading);
            }
        }
    }

    #[test]
    fn the_d4_changes_pose_as_it_lands() {
        assert_ne!(reading_offset(4, 0.0, 100.0), reading_offset(4, 1.0, 100.0));
        let rest = model_at(Family::D4, 1.0).facets.len();
        assert!(
            rest >= 2,
            "a d4 at rest is turned enough to show a neighbouring face"
        );
    }

    #[test]
    fn a_resting_die_reads_near_the_middle_of_its_tile() {
        for family in Family::ALL {
            let (dx, dy) = reading_offset(
                match family {
                    Family::Coin => 2,
                    Family::D4 => 4,
                    Family::D6 => 6,
                    Family::D8 => 8,
                    Family::D10 => 10,
                    Family::D12 => 12,
                    Family::D20 => 20,
                },
                1.0,
                100.0,
            );
            assert!(
                dx.abs() < 25.0 && dy.abs() < 25.0,
                "{}: ({dx}, {dy})",
                family.label()
            );
        }
    }
}
