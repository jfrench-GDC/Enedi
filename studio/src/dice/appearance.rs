//! How a die is drawn: ink, fill, rim, engraving and wear, over a body from `geometry`.
//!
//! This knows nothing about rolls or rules. `Pattern` is the `pattern` of a die kind and
//! only changes how the engraving is cut. `Dressing` adds the states a face can be in
//! (spent burst, cracked, dulled, cursed).

use rune::{Color, LineCap, Shape};

use super::geometry::{Facet, Family, P, centroid, lerp2, model_at, polar};

/// What has happened to the face on top. Painted over the reading face.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Wear {
    #[default]
    None,
    /// A fracture runs across the face.
    Cracked,
    /// The face is worn smooth and speckled.
    Dulled,
    /// Thorns grow in from the edge, in `Dressing::curse`.
    Cursed,
}

/// Extras drawn on top of the bare body.
#[derive(Clone, Copy, Debug)]
pub struct Dressing {
    pub wear: Wear,
    /// Rays around the result, in this colour: the face is being spent.
    pub burst: Option<Color>,
    /// Colour of the thorns on a cursed face.
    pub curse: Color,
    /// Skip hatching and ornament — for icons a dozen points wide.
    pub small: bool,
    /// How the engraving is cut. Purely a look: it never touches the rules.
    pub pattern: Pattern,
}

impl Default for Dressing {
    fn default() -> Self {
        Dressing {
            wear: Wear::None,
            burst: None,
            curse: Color {
                r: 0.54,
                g: 0.11,
                b: 0.11,
                a: 1.0,
            },
            small: false,
            pattern: Pattern::Solid,
        }
    }
}

impl Dressing {
    pub fn small() -> Dressing {
        Dressing {
            small: true,
            ..Dressing::default()
        }
    }
}

/// Darker facets sit away from the light (upper left). The reading face keeps the
/// die's own colour.
fn tone(fill: Color, stroke: Color, facet: &Facet) -> Color {
    if facet.reading {
        return fill;
    }
    let [cx, cy] = centroid(&facet.pts);
    let toward_light = -(0.5 * (cx - 50.0) + 0.8 * (cy - 50.0)) / 55.0;
    let amount = (0.24 - 0.2 * toward_light).clamp(0.08, 0.46);
    let mut shaded = fill.mix(stroke.alpha(1.0), amount);
    shaded.a = fill.a;
    shaded
}

/// How much of a rolled die's face has been paid out of the pool.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Spend {
    /// Its face is still fully available.
    Open,
    /// Some of its points have already paid for an action.
    Partial,
    /// Every point on the face has been used.
    Spent,
    /// A staged action is about to spend this die.
    Spending,
}

/// A colour as written down: a hex and an opacity. The web player keeps the same table.
#[derive(Clone, Copy, Debug)]
pub struct Swatch {
    pub hex: &'static str,
    pub alpha: f32,
}

impl Swatch {
    const fn of(hex: &'static str) -> Swatch {
        Swatch { hex, alpha: 1.0 }
    }
    const fn faded(hex: &'static str, alpha: f32) -> Swatch {
        Swatch { hex, alpha }
    }
    pub fn color(self) -> Color {
        crate::shell::color(self.hex).alpha(self.alpha)
    }
}

/// The paint for a die in one `Spend` state.
#[derive(Clone, Copy, Debug)]
pub struct Paint {
    pub fill: Swatch,
    pub rim: Swatch,
    pub caption: &'static str,
    pub caption_tint: Swatch,
    /// How solid the result on the face is.
    pub content_opacity: f32,
    /// Rays around the result, while the die is being spent.
    pub burst: Option<Swatch>,
}

const SPEND_RED: Swatch = Swatch::of("#A8322A");

impl Spend {
    #[cfg(test)]
    pub const ALL: [Spend; 4] = [Spend::Open, Spend::Partial, Spend::Spending, Spend::Spent];

    #[cfg(test)]
    pub fn key(self) -> &'static str {
        match self {
            Spend::Open => "open",
            Spend::Partial => "partial",
            Spend::Spending => "spending",
            Spend::Spent => "spent",
        }
    }

    pub fn paint(self) -> Paint {
        match self {
            Spend::Spent => Paint {
                fill: Swatch::of("#B7AA9A"),
                rim: Swatch::faded("#5c5146", 0.75),
                caption: "Used",
                caption_tint: Swatch::of("#8a8074"),
                content_opacity: 0.4,
                burst: None,
            },
            Spend::Spending => Paint {
                fill: Swatch::of("#F3E6C8"),
                rim: SPEND_RED,
                caption: "Spending",
                caption_tint: Swatch::of("#D2685A"),
                content_opacity: 1.0,
                burst: Some(SPEND_RED),
            },
            Spend::Partial => Paint {
                fill: Swatch::of("#D9CBB6"),
                rim: Swatch::faded("#A8322A", 0.85),
                caption: "Part used",
                caption_tint: Swatch::of("#D2685A"),
                content_opacity: 0.72,
                burst: None,
            },
            Spend::Open => Paint {
                fill: Swatch::of("#E8DCC8"),
                rim: Swatch::faded("#1B2838", 0.55),
                caption: "",
                caption_tint: Swatch::of("#E8DCC8"),
                content_opacity: 1.0,
                burst: None,
            },
        }
    }
}

/// How a die's engraving is cut. This is the `pattern` of a die kind: it changes how the
/// faces away from you are cut and how the reading face is dressed, and nothing else.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pattern {
    /// Plain copper-plate hatching.
    #[default]
    Solid,
    /// Fine, close hatching and an engine-turned ruling on the reading face.
    Gold,
    /// Cross-hatching, slow and dark.
    Obsidian,
    /// Steep, heavy strokes.
    Blood,
    /// Stippled, no lines.
    Bone,
}

impl Pattern {
    pub const ALL: [Pattern; 5] = [
        Pattern::Solid,
        Pattern::Gold,
        Pattern::Obsidian,
        Pattern::Blood,
        Pattern::Bone,
    ];

    /// The word stored in a die kind. Anything unknown draws as `Solid`.
    pub fn parse(text: &str) -> Pattern {
        match text.trim().to_lowercase().as_str() {
            "gold" => Pattern::Gold,
            "obsidian" => Pattern::Obsidian,
            "blood" => Pattern::Blood,
            "bone" => Pattern::Bone,
            _ => Pattern::Solid,
        }
    }

    pub fn key(self) -> &'static str {
        match self {
            Pattern::Solid => "solid",
            Pattern::Gold => "gold",
            Pattern::Obsidian => "obsidian",
            Pattern::Blood => "blood",
            Pattern::Bone => "bone",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Pattern::Solid => "Solid",
            Pattern::Gold => "Gold",
            Pattern::Obsidian => "Obsidian",
            Pattern::Blood => "Blood",
            Pattern::Bone => "Bone",
        }
    }

    fn cut(self) -> Cut {
        match self {
            Pattern::Solid => Cut {
                angles: &[35.0],
                spacing: 1.0,
                weight: 1.0,
                stipple: false,
                ruled: false,
            },
            Pattern::Gold => Cut {
                angles: &[35.0],
                spacing: 0.65,
                weight: 0.8,
                stipple: false,
                ruled: true,
            },
            Pattern::Obsidian => Cut {
                angles: &[35.0, 125.0],
                spacing: 1.35,
                weight: 0.9,
                stipple: false,
                ruled: false,
            },
            Pattern::Blood => Cut {
                angles: &[78.0],
                spacing: 0.85,
                weight: 1.2,
                stipple: false,
                ruled: false,
            },
            Pattern::Bone => Cut {
                angles: &[],
                spacing: 1.0,
                weight: 1.0,
                stipple: true,
                ruled: false,
            },
        }
    }
}

/// How one pattern is cut: line angles, spacing and weight relative to `Solid`, whether it
/// stipples instead, and whether the reading face is ruled.
struct Cut {
    angles: &'static [f32],
    spacing: f32,
    weight: f32,
    stipple: bool,
    ruled: bool,
}

/// What is cut into one face: strokes and dots.
#[derive(Clone, Debug, Default)]
pub struct Engraving {
    pub lines: Vec<(P, P)>,
    pub dots: Vec<P>,
    /// Stroke width multiplier for `lines`.
    pub weight: f32,
}

/// How far a face turns toward the light (upper left), -1..1.
fn toward_light(facet: &Facet) -> f32 {
    let [cx, cy] = centroid(&facet.pts);
    -(0.5 * (cx - 50.0) + 0.8 * (cy - 50.0)) / 55.0
}

/// Parallel lines across a convex polygon at `degrees`, `spacing` apart.
fn ruling(pts: &[P], degrees: f32, spacing: f32) -> Vec<(P, P)> {
    if pts.len() < 3 {
        return Vec::new();
    }
    let angle = degrees.to_radians();
    let dir = [angle.cos(), angle.sin()];
    let across = [-dir[1], dir[0]];
    let along = |p: P, axis: [f32; 2]| p[0] * axis[0] + p[1] * axis[1];
    let lo = pts
        .iter()
        .map(|p| along(*p, across))
        .fold(f32::MAX, f32::min);
    let hi = pts
        .iter()
        .map(|p| along(*p, across))
        .fold(f32::MIN, f32::max);
    let mut out = Vec::new();
    let mut at = lo + spacing * 0.5;
    while at < hi {
        let mut hits: Vec<P> = Vec::new();
        for i in 0..pts.len() {
            let (p, q) = (pts[i], pts[(i + 1) % pts.len()]);
            let (sp, sq) = (along(p, across), along(q, across));
            if (sp - at) * (sq - at) < 0.0 {
                hits.push(lerp2(p, q, (at - sp) / (sq - sp)));
            }
        }
        if hits.len() >= 2 {
            hits.sort_by(|a, b| {
                along(*a, dir)
                    .partial_cmp(&along(*b, dir))
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            out.push((hits[0], hits[hits.len() - 1]));
        }
        at += spacing;
    }
    out
}

/// Stipple a polygon on a staggered grid, `spacing` apart.
fn stipple(pts: &[P], spacing: f32) -> Vec<P> {
    let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
    for p in pts {
        for axis in 0..2 {
            lo[axis] = lo[axis].min(p[axis]);
            hi[axis] = hi[axis].max(p[axis]);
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
        y += spacing * 0.85;
        row += 1;
    }
    out
}

/// The engraving on a face away from you, denser where it turns from the light. The
/// reading face is left clean (`ruled_face` handles the one pattern that dresses it).
pub fn engrave(facet: &Facet, pattern: Pattern) -> Engraving {
    if facet.reading || facet.pts.len() < 3 {
        return Engraving::default();
    }
    let light = toward_light(facet);
    let spacing = if light > 0.3 {
        4.6
    } else if light > -0.2 {
        3.4
    } else {
        2.6
    };
    let cut = pattern.cut();
    let spacing = spacing * cut.spacing;
    if cut.stipple {
        return Engraving {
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
    Engraving {
        lines,
        dots: Vec::new(),
        weight: cut.weight,
    }
}

/// A faint engine-turned ruling across the reading face, for the patterns that have one.
pub fn ruled_face(facet: &Facet, pattern: Pattern) -> Vec<(P, P)> {
    if !facet.reading || !pattern.cut().ruled {
        return Vec::new();
    }
    ruling(&facet.pts, 35.0, 5.2)
}

fn inside(point: P, poly: &[P]) -> bool {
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

/// Distance from `c` to the nearest edge of the polygon — how big a mark can be before it
/// leaves the face.
fn inradius(poly: &[P], c: P) -> f32 {
    let mut best = f32::MAX;
    for i in 0..poly.len() {
        let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let len = (dx * dx + dy * dy).sqrt().max(1e-3);
        let dist = ((c[0] - a[0]) * dy - (c[1] - a[1]) * dx).abs() / len;
        best = best.min(dist);
    }
    best
}

/// A fracture from one edge of the face to another, with a branch.
pub fn crack(face: &[P]) -> Vec<Vec<P>> {
    let n = face.len();
    let start = lerp2(face[0], face[1], 0.62);
    let k = n / 2;
    let end = lerp2(face[k], face[(k + 1) % n], 0.5);
    let along = [end[0] - start[0], end[1] - start[1]];
    let len = (along[0] * along[0] + along[1] * along[1]).sqrt().max(1e-3);
    let side = [-along[1] / len * 3.2, along[0] / len * 3.2];
    let p = |t: f32, kink: f32| {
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
    let branch_from = p(0.42, -1.0);
    let target = lerp2(face[n - 1], face[0], 0.5);
    let branch = vec![
        branch_from,
        lerp2(branch_from, target, 0.5),
        lerp2(branch_from, target, 0.92),
    ];
    vec![main, branch]
}

/// Specks scattered over the face, the same every time for the same face.
pub fn specks(face: &[P], count: usize) -> Vec<P> {
    let (mut lo, mut hi) = ([f32::MAX; 2], [f32::MIN; 2]);
    for p in face {
        for axis in 0..2 {
            lo[axis] = lo[axis].min(p[axis]);
            hi[axis] = hi[axis].max(p[axis]);
        }
    }
    let mut state = 0x9E37_79B9u32;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 17;
        state ^= state << 5;
        (state % 10_000) as f32 / 10_000.0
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

/// Thorns leaning in from every edge of the face: zig-zag lines, one per edge.
pub fn thorns(face: &[P]) -> Vec<Vec<P>> {
    let c = centroid(face);
    let n = face.len();
    let mut out = Vec::new();
    for i in 0..n {
        let (a, b) = (face[i], face[(i + 1) % n]);
        let mut line = vec![a];
        let spikes = 4;
        for k in 0..spikes {
            let base = lerp2(a, b, (k as f32 + 0.5) / spikes as f32);
            let tip = lerp2(base, c, 0.2);
            let lean = lerp2(a, b, (k as f32 + 0.85) / spikes as f32);
            line.push(base);
            line.push(lerp2(tip, lean, 0.25));
            line.push(lerp2(base, b, 0.18 + 0.0 * k as f32));
        }
        line.push(b);
        out.push(line);
    }
    out
}

/// Rays around the result.
pub fn burst_rays(face: &[P], c: P) -> Vec<(P, P)> {
    let r = inradius(face, c);
    (0..12)
        .map(|k| {
            let angle = (30.0 * k as f32 + 15.0).to_radians();
            let dir = [angle.cos(), angle.sin()];
            (
                [c[0] + dir[0] * r * 0.98, c[1] + dir[1] * r * 0.98],
                [c[0] + dir[0] * r * 1.38, c[1] + dir[1] * r * 1.38],
            )
        })
        .collect()
}

/// The die body, undressed. `plant` only matters for the d4; `rim` is the silhouette
/// stroke width in points.
pub fn shape(sides: usize, fill: Color, stroke: Color, plant: f32, rim: f32) -> Shape {
    shape_dressed(sides, fill, stroke, plant, rim, &Dressing::default())
}

pub fn shape_dressed(
    sides: usize,
    fill: Color,
    stroke: Color,
    plant: f32,
    rim: f32,
    dressing: &Dressing,
) -> Shape {
    let family = Family::of(sides);
    let body = model_at(family, plant);
    let mut shape = Shape::new().view_box(100.0, 100.0);
    for f in &body.facets {
        shape = shape.fill(f.pts.clone(), tone(fill, stroke, f));
    }
    let seam = (rim * 0.55).max(0.8);
    let seam_color = stroke.alpha(stroke.a * 0.75);
    if !dressing.small {
        let ink = stroke.alpha(stroke.a * 0.45);
        for f in body.facets.iter().filter(|f| f.bevel) {
            let cut = engrave(f, dressing.pattern);
            for (a, b) in cut.lines {
                shape = shape.line(
                    a,
                    b,
                    (seam * 0.6 * cut.weight).max(0.5),
                    LineCap::Round,
                    ink,
                );
            }
            for p in cut.dots {
                let r = 0.55;
                shape = shape.fill(
                    vec![
                        [p[0], p[1] - r],
                        [p[0] + r, p[1]],
                        [p[0], p[1] + r],
                        [p[0] - r, p[1]],
                    ],
                    ink,
                );
            }
        }
        for f in body.facets.iter().filter(|f| f.reading) {
            for (a, b) in ruled_face(f, dressing.pattern) {
                shape = shape.line(
                    a,
                    b,
                    (seam * 0.4).max(0.4),
                    LineCap::Round,
                    stroke.alpha(stroke.a * 0.16),
                );
            }
        }
    }
    if body.facets.len() > 1 {
        for f in &body.facets {
            shape = shape.stroke_with(f.pts.clone(), true, seam, LineCap::Round, seam_color);
        }
    }
    if let Some((centre, radius)) = body.ring {
        let ring: Vec<P> = (0..28)
            .map(|k| polar(centre[0], centre[1], radius, 360.0 / 28.0 * k as f32))
            .collect();
        shape = shape.stroke_with(ring, true, seam, LineCap::Round, seam_color);
    }
    let face = body.reading_face().pts.clone();
    if let Some(accent) = dressing.burst {
        for (a, b) in burst_rays(&face, body.reading) {
            shape = shape.line(a, b, seam.max(1.1), LineCap::Round, accent);
        }
    }
    match dressing.wear {
        Wear::None => {}
        Wear::Cracked => {
            for line in crack(&face) {
                shape = shape.stroke_with(line, false, seam.max(1.0), LineCap::Round, stroke);
            }
        }
        Wear::Dulled => {
            for p in specks(&face, if dressing.small { 8 } else { 22 }) {
                let r = if dressing.small { 1.6 } else { 1.1 };
                shape = shape.fill(
                    vec![
                        [p[0], p[1] - r],
                        [p[0] + r, p[1]],
                        [p[0], p[1] + r],
                        [p[0] - r, p[1]],
                    ],
                    stroke.alpha(stroke.a * 0.45),
                );
            }
        }
        Wear::Cursed => {
            shape = shape.stroke_with(
                face.clone(),
                true,
                seam * 1.6,
                LineCap::Round,
                dressing.curse,
            );
            if !dressing.small {
                for line in thorns(&face) {
                    shape = shape.stroke_with(line, false, seam, LineCap::Round, dressing.curse);
                }
            }
        }
    }
    shape.stroke_with(body.outline, true, rim, LineCap::Round, stroke)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::dice::{Family, model_at};

    fn model(family: Family) -> crate::dice::Model {
        model_at(family, 1.0)
    }

    #[test]
    fn only_engraved_faces_are_hatched() {
        let body = model_at(Family::D20, 1.0);
        for facet in body.facets.iter().filter(|f| f.reading) {
            let cut = engrave(facet, Pattern::Solid);
            assert!(
                cut.lines.is_empty() && cut.dots.is_empty(),
                "the reading face stays clean"
            );
        }
        assert!(
            body.facets
                .iter()
                .any(|f| !f.reading && !engrave(f, Pattern::Solid).lines.is_empty())
        );
    }

    #[test]
    fn patterns_are_read_from_the_die_kind_and_unknown_ones_are_solid() {
        assert_eq!(Pattern::parse("gold"), Pattern::Gold);
        assert_eq!(Pattern::parse(" Obsidian "), Pattern::Obsidian);
        assert_eq!(Pattern::parse("BLOOD"), Pattern::Blood);
        assert_eq!(Pattern::parse("bone"), Pattern::Bone);
        assert_eq!(Pattern::parse("solid"), Pattern::Solid);
        assert_eq!(Pattern::parse("sparkles"), Pattern::Solid);
        for pattern in Pattern::ALL {
            assert_eq!(
                Pattern::parse(pattern.key()),
                pattern,
                "{} round-trips",
                pattern.label()
            );
        }
    }

    #[test]
    fn each_pattern_cuts_the_far_faces_its_own_way() {
        let body = model_at(Family::D20, 1.0);
        let side = body.facets.iter().filter(|f| !f.reading).max_by(|a, b| {
            crate::dice::area(&a.pts)
                .partial_cmp(&crate::dice::area(&b.pts))
                .unwrap()
        });
        let side = side.expect("a d20 shows other faces");
        let solid = engrave(side, Pattern::Solid);
        let gold = engrave(side, Pattern::Gold);
        let obsidian = engrave(side, Pattern::Obsidian);
        let bone = engrave(side, Pattern::Bone);
        assert!(
            gold.lines.len() > solid.lines.len(),
            "gold is cut finer than solid"
        );
        assert!(obsidian.lines.len() > 0 && obsidian.weight < solid.weight + 0.2);
        assert!(
            bone.lines.is_empty() && !bone.dots.is_empty(),
            "bone is stippled, not ruled"
        );
        assert!(
            engrave(side, Pattern::Blood).weight > solid.weight,
            "blood is cut heavier"
        );
    }

    #[test]
    fn only_gold_rules_the_reading_face() {
        let body = model_at(Family::D8, 1.0);
        let face = body.reading_face();
        for pattern in Pattern::ALL {
            assert_eq!(
                !ruled_face(face, pattern).is_empty(),
                pattern == Pattern::Gold,
                "{}",
                pattern.label()
            );
        }
    }

    #[test]
    fn wear_marks_stay_on_the_face() {
        for family in Family::ALL {
            let face = model(family).reading_face().pts.clone();
            for line in crack(&face) {
                for p in line {
                    assert!(
                        (0.0..=100.0).contains(&p[0]) && (0.0..=100.0).contains(&p[1]),
                        "{} crack {p:?}",
                        family.label()
                    );
                }
            }
            let dots = specks(&face, 22);
            assert!(dots.len() >= 8, "{} speckles", family.label());
            assert!(dots.iter().all(|p| inside(*p, &face)));
            assert!(!thorns(&face).is_empty());
            assert_eq!(burst_rays(&face, model(family).reading).len(), 12);
        }
    }

    // ---- parity with the website -----------------------------------------------------
    //
    // `web/src/dice.rs` draws the same dice for the website. Both are held to one
    // fixture, `engine/tests/fixtures/dice-golden.json`, so a change to either side
    // fails until the other agrees. Regenerate with `DICE_GOLDEN_WRITE=1 cargo test dice_golden`.

    fn r2(x: f32) -> f64 {
        ((x as f64) * 100.0).round() / 100.0
    }

    fn pts_json(pts: &[P]) -> serde_json::Value {
        serde_json::json!(pts.iter().map(|p| [r2(p[0]), r2(p[1])]).collect::<Vec<_>>())
    }

    fn rgba(c: Color) -> serde_json::Value {
        let q = |x: f32| ((x as f64) * 1000.0).round() / 1000.0;
        serde_json::json!([q(c.r), q(c.g), q(c.b), q(c.a)])
    }

    fn golden() -> serde_json::Value {
        use serde_json::json;
        let families = [
            ("d4", Family::D4),
            ("d6", Family::D6),
            ("d8", Family::D8),
            ("d10", Family::D10),
            ("d12", Family::D12),
            ("d20", Family::D20),
        ];
        let mut geometry = serde_json::Map::new();
        let mut wear = serde_json::Map::new();
        for (name, family) in families {
            let mut by_plant = serde_json::Map::new();
            for plant in [0.0f32, 0.5, 1.0] {
                let body = model_at(family, plant);
                by_plant.insert(
                    format!("{plant}"),
                    json!({
                        "outline": pts_json(&body.outline),
                        "reading": pts_json(&[body.reading]),
                        "facets": body.facets.iter().map(|f| json!({
                            "reading": f.reading,
                            "pts": pts_json(&f.pts),
                        })).collect::<Vec<_>>(),
                    }),
                );
            }
            geometry.insert(name.into(), by_plant.into());
            let body = model_at(family, 1.0);
            let face = body.reading_face().pts.clone();
            wear.insert(
                name.into(),
                json!({
                    "crack": crack(&face).iter().map(|l| pts_json(l)).collect::<Vec<_>>(),
                    "thorns": thorns(&face).iter().map(|l| l.len()).collect::<Vec<_>>(),
                    "specks": pts_json(&specks(&face, 22)),
                    "burst": burst_rays(&face, body.reading).iter().map(|(a, b)| pts_json(&[*a, *b])).collect::<Vec<_>>(),
                }),
            );
        }
        let cream = Color {
            r: 0.91,
            g: 0.86,
            b: 0.78,
            a: 1.0,
        };
        let navy = Color {
            r: 0.11,
            g: 0.16,
            b: 0.22,
            a: 0.9,
        };
        let mut engraving = serde_json::Map::new();
        for pattern in Pattern::ALL {
            let body = model_at(Family::D20, 1.0);
            engraving.insert(
                pattern.key().into(),
                json!(
                    body.facets
                        .iter()
                        .map(|f| {
                            let cut = engrave(f, pattern);
                            json!({
                                "lines": cut.lines.len(),
                                "dots": cut.dots.len(),
                                "first": cut.lines.first().map(|(a, b)| pts_json(&[*a, *b])),
                                "weight": r2(cut.weight),
                                "ruled": ruled_face(f, pattern).len(),
                                "tone": rgba(tone(cream, navy, f)),
                            })
                        })
                        .collect::<Vec<_>>()
                ),
            );
        }
        let mut paint = serde_json::Map::new();
        for spend in Spend::ALL {
            let p = spend.paint();
            paint.insert(
                spend.key().into(),
                json!({
                    "fill": [p.fill.hex, r2(p.fill.alpha)],
                    "rim": [p.rim.hex, r2(p.rim.alpha)],
                    "caption": p.caption,
                    "caption_tint": [p.caption_tint.hex, r2(p.caption_tint.alpha)],
                    "content_opacity": r2(p.content_opacity),
                    "burst": p.burst.map(|b| json!([b.hex, r2(b.alpha)])),
                }),
            );
        }
        json!({ "geometry": geometry, "wear": wear, "engraving": engraving, "paint": paint })
    }

    fn close(path: &str, a: &serde_json::Value, b: &serde_json::Value, out: &mut Vec<String>) {
        use serde_json::Value::*;
        match (a, b) {
            (Number(x), Number(y)) => {
                let (x, y) = (x.as_f64().unwrap(), y.as_f64().unwrap());
                if (x - y).abs() > 0.06 {
                    out.push(format!("{path}: {x} vs {y}"));
                }
            }
            (Array(x), Array(y)) => {
                if x.len() != y.len() {
                    out.push(format!("{path}: {} items vs {}", x.len(), y.len()));
                    return;
                }
                for (i, (p, q)) in x.iter().zip(y).enumerate() {
                    close(&format!("{path}[{i}]"), p, q, out);
                }
            }
            (Object(x), Object(y)) => {
                for key in x
                    .keys()
                    .chain(y.keys())
                    .collect::<std::collections::BTreeSet<_>>()
                {
                    match (x.get(key), y.get(key)) {
                        (Some(p), Some(q)) => close(&format!("{path}.{key}"), p, q, out),
                        _ => out.push(format!("{path}.{key}: missing on one side")),
                    }
                }
            }
            _ => {
                if a != b {
                    out.push(format!("{path}: {a} vs {b}"));
                }
            }
        }
    }

    #[test]
    fn dice_golden() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../engine/tests/fixtures/dice-golden.json");
        let now = golden();
        if std::env::var("DICE_GOLDEN_WRITE").is_ok() {
            std::fs::create_dir_all(path.parent().unwrap()).unwrap();
            std::fs::write(&path, serde_json::to_string_pretty(&now).unwrap() + "\n").unwrap();
            return;
        }
        let saved: serde_json::Value = serde_json::from_str(
            &std::fs::read_to_string(&path)
                .expect("run with DICE_GOLDEN_WRITE=1 to create the dice fixture"),
        )
        .unwrap();
        let mut off = Vec::new();
        close("$", &now, &saved, &mut off);
        assert!(
            off.is_empty(),
            "Studio dice drifted from the fixture the web player also checks:\n{}",
            off.iter().take(12).cloned().collect::<Vec<_>>().join("\n")
        );
    }

    /// Developer aid: `cargo test dump_dice_sheet -- --ignored` writes every die body, and
    /// the Dicebound states on a d4, to `target/dice-sheet.svg` so they can be eyeballed.
    #[test]
    #[ignore]
    fn dump_dice_sheet() {
        let hex = |c: Color| {
            format!(
                "#{:02x}{:02x}{:02x}",
                (c.r.clamp(0.0, 1.0) * 255.0) as u8,
                (c.g.clamp(0.0, 1.0) * 255.0) as u8,
                (c.b.clamp(0.0, 1.0) * 255.0) as u8
            )
        };
        let pts = |pts: &[P], dx: f32, dy: f32| {
            pts.iter()
                .map(|p| format!("{:.1},{:.1}", p[0] + dx, p[1] + dy))
                .collect::<Vec<_>>()
                .join(" ")
        };
        let cream = Color {
            r: 0.91,
            g: 0.86,
            b: 0.78,
            a: 1.0,
        };
        let navy = Color {
            r: 0.11,
            g: 0.16,
            b: 0.22,
            a: 1.0,
        };
        let red = Color {
            r: 0.66,
            g: 0.2,
            b: 0.16,
            a: 1.0,
        };
        let mut out = String::from(
            "<svg xmlns='http://www.w3.org/2000/svg' width='900' height='420' viewBox='0 0 900 420'><rect width='100%' height='100%' fill='#1B2838'/>",
        );
        let mut draw = |out: &mut String,
                        family: Family,
                        plant: f32,
                        dx: f32,
                        dy: f32,
                        wear: Wear,
                        burst: bool,
                        rim: Color,
                        label: &str| {
            let body = model_at(family, plant);
            for f in &body.facets {
                out.push_str(&format!(
                    "<polygon points='{}' fill='{}' stroke='{}' stroke-width='0.9' stroke-linejoin='round'/>",
                    pts(&f.pts, dx, dy),
                    hex(tone(cream, navy, f)),
                    hex(navy)
                ));
                for (a, b) in engrave(f, Pattern::Solid)
                    .lines
                    .into_iter()
                    .filter(|_| f.bevel)
                {
                    out.push_str(&format!(
                        "<line x1='{}' y1='{}' x2='{}' y2='{}' stroke='{}' stroke-opacity='0.5' stroke-width='0.6'/>",
                        a[0] + dx, a[1] + dy, b[0] + dx, b[1] + dy, hex(navy)
                    ));
                }
            }
            let face = body.reading_face().pts.clone();
            if burst {
                for (a, b) in burst_rays(&face, body.reading) {
                    out.push_str(&format!(
                        "<line x1='{}' y1='{}' x2='{}' y2='{}' stroke='{}' stroke-width='1.3'/>",
                        a[0] + dx,
                        a[1] + dy,
                        b[0] + dx,
                        b[1] + dy,
                        hex(red)
                    ));
                }
            }
            match wear {
                Wear::Cracked => {
                    for line in crack(&face) {
                        out.push_str(&format!(
                            "<polyline points='{}' fill='none' stroke='{}' stroke-width='1.2'/>",
                            pts(&line, dx, dy),
                            hex(navy)
                        ));
                    }
                }
                Wear::Dulled => {
                    for p in specks(&face, 22) {
                        out.push_str(&format!(
                            "<circle cx='{}' cy='{}' r='1.1' fill='{}' fill-opacity='0.5'/>",
                            p[0] + dx,
                            p[1] + dy,
                            hex(navy)
                        ));
                    }
                }
                Wear::Cursed => {
                    out.push_str(&format!(
                        "<polygon points='{}' fill='none' stroke='{}' stroke-width='1.6'/>",
                        pts(&face, dx, dy),
                        hex(red)
                    ));
                    for line in thorns(&face) {
                        out.push_str(&format!(
                            "<polyline points='{}' fill='none' stroke='{}' stroke-width='1'/>",
                            pts(&line, dx, dy),
                            hex(red)
                        ));
                    }
                }
                Wear::None => {}
            }
            out.push_str(&format!(
                "<polygon points='{}' fill='none' stroke='{}' stroke-width='2.2' stroke-linejoin='round'/>",
                pts(&body.outline, dx, dy),
                hex(rim)
            ));
            out.push_str(&format!(
                "<text x='{:.1}' y='{:.1}' font-size='18' font-weight='700' text-anchor='middle' fill='#222'>{}</text>",
                body.reading[0] + dx,
                body.reading[1] + dy + 6.0,
                label
            ));
        };
        for (i, family) in Family::ALL.iter().enumerate() {
            let label = match family {
                Family::Coin => "H",
                Family::D4 => "4",
                Family::D6 => "6",
                Family::D8 => "8",
                Family::D10 => "10",
                Family::D12 => "12",
                Family::D20 => "20",
            };
            draw(
                &mut out,
                *family,
                1.0,
                10.0 + i as f32 * 120.0,
                10.0,
                Wear::None,
                false,
                navy,
                label,
            );
        }
        let states: [(Wear, bool, Color); 6] = [
            (Wear::None, false, navy),
            (Wear::None, false, red),
            (Wear::None, true, red),
            (Wear::Cracked, false, navy),
            (Wear::Dulled, false, navy),
            (Wear::Cursed, false, red),
        ];
        for (i, (wear, burst, rim)) in states.iter().enumerate() {
            draw(
                &mut out,
                Family::D4,
                1.0,
                10.0 + i as f32 * 120.0,
                150.0,
                *wear,
                *burst,
                *rim,
                "F",
            );
        }
        for (i, plant) in [0.0, 0.5, 1.0].iter().enumerate() {
            draw(
                &mut out,
                Family::D4,
                *plant,
                10.0 + i as f32 * 120.0,
                290.0,
                Wear::None,
                false,
                navy,
                "F",
            );
        }
        out.push_str("</svg>");
        std::fs::write("target/dice-sheet.svg", out).unwrap();
    }
}
