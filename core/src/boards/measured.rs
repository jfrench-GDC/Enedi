//! Exact geometry on a measured layout.
//!
//! Everything is a whole number, so a base that just touches a wall gives the
//! same answer on every machine. Points stay within [`MAX_COORDINATE`] parts,
//! which keeps every product below inside an `i128`.

use super::map::Map;
use super::model::*;
use super::route::{Going, Mover};
use super::sight::Sight;
use super::space::root_up;
use super::Refusal;
use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Travel {
    /// In parts. Each leg is rounded up to a whole part, so going by way of more
    /// points is never shorter.
    pub length: i64,
    /// The layout's price for one unit, for every part of the length. An
    /// allowance is counted the same way.
    pub cost: Price,
    pub end: Point,
}

type Pair = (i128, i128);

fn wide(p: Point) -> Pair {
    (p.x.into(), p.y.into())
}

fn less(p: Pair, q: Pair) -> Pair {
    (p.0 - q.0, p.1 - q.1)
}

fn cross(p: Pair, q: Pair) -> i128 {
    p.0 * q.1 - p.1 * q.0
}

fn dot(p: Pair, q: Pair) -> i128 {
    p.0 * q.0 + p.1 * q.1
}

fn walls(outline: &[Point]) -> impl Iterator<Item = (Pair, Pair)> + '_ {
    let next = outline.iter().cycle().skip(1);
    outline.iter().zip(next).map(|(p, q)| (wide(*p), wide(*q)))
}

/// Whether two closed segments share a point.
fn meet((a, b): (Pair, Pair), (c, d): (Pair, Pair)) -> bool {
    let side = |p: Pair, q: Pair, r: Pair| cross(less(q, p), less(r, p)).signum();
    let within = |p: Pair, q: Pair, r: Pair| {
        let inside = |a: i128, b: i128, c: i128| a.min(b) <= c && c <= a.max(b);
        inside(p.0, q.0, r.0) && inside(p.1, q.1, r.1)
    };
    let (one, two) = (side(a, b, c), side(a, b, d));
    let (three, four) = (side(c, d, a), side(c, d, b));
    (one * two < 0 && three * four < 0)
        || (one == 0 && within(a, b, c))
        || (two == 0 && within(a, b, d))
        || (three == 0 && within(c, d, a))
        || (four == 0 && within(c, d, b))
}

/// Compares the distance from a point to a segment with `radius`.
fn compare(p: Pair, (a, b): (Pair, Pair), radius: i128) -> std::cmp::Ordering {
    let (along, to) = (less(b, a), less(p, a));
    let (length, reached) = (dot(along, along), dot(to, along));
    if reached <= 0 || length == 0 {
        return dot(to, to).cmp(&(radius * radius));
    }
    if reached >= length {
        let to = less(p, b);
        return dot(to, to).cmp(&(radius * radius));
    }
    let away = cross(along, to);
    (away * away).cmp(&(radius * radius * length))
}

/// Whether a point, given as `p / by`, is inside and not on the outline.
fn inside(p: Pair, by: i128, outline: &[Point]) -> bool {
    let mut odd = false;
    for (a, b) in walls(outline) {
        let edge = less(b, a);
        let (a, b) = ((a.0 * by, a.1 * by), (b.0 * by, b.1 * by));
        let side = cross(edge, less(p, a));
        let level = a.1.min(b.1) <= p.1 && p.1 <= a.1.max(b.1);
        if side == 0 && level && a.0.min(b.0) <= p.0 && p.0 <= a.0.max(b.0) {
            return false;
        }
        if (a.1 > p.1) != (b.1 > p.1) && (side > 0) == (b.1 > a.1) {
            odd = !odd;
        }
    }
    odd
}

/// Whether a segment goes through the inside of an outline. Running along its
/// edge or through a corner alone does not count.
fn enters((a, b): (Pair, Pair), outline: &[Point]) -> bool {
    let along = less(b, a);
    let length = dot(along, along);
    if length == 0 {
        return inside(a, 1, outline);
    }
    // Where the segment touches the outline, as parts of its length. Between two
    // of these it is wholly inside or wholly outside.
    let mut touches: Vec<(i128, i128)> = vec![(0, 1), (1, 1)];
    for (c, d) in walls(outline) {
        let wall = less(d, c);
        let turn = cross(along, wall);
        if turn != 0 {
            let (t, u) = (cross(less(c, a), wall), cross(less(c, a), along));
            let (t, u, turn) = match turn < 0 {
                true => (-t, -u, -turn),
                false => (t, u, turn),
            };
            if (0..=turn).contains(&t) && (0..=turn).contains(&u) {
                touches.push((t, turn));
            }
        } else if cross(along, less(c, a)) == 0 {
            for end in [c, d] {
                let t = dot(less(end, a), along);
                if (0..=length).contains(&t) {
                    touches.push((t, length));
                }
            }
        }
    }
    touches.sort_by(|(t, n), (u, m)| (t * m).cmp(&(u * n)));
    touches.windows(2).any(|pair| {
        let ((t, n), (u, m)) = (pair[0], pair[1]);
        if t * m == u * n {
            return false;
        }
        let by = 2 * n * m;
        let middle = t * m + u * n;
        let point = (a.0 * by + along.0 * middle, a.1 * by + along.1 * middle);
        inside(point, by, outline)
    })
}

/// Whether a round base that slides along a segment overlaps an outline.
fn hits(leg: (Pair, Pair), radius: i64, outline: &[Point], touching: Touching) -> bool {
    let radius = i128::from(radius);
    let near = |order: std::cmp::Ordering| match touching {
        Touching::Clear => order.is_lt(),
        Touching::Blocks => order.is_le(),
    };
    let close = walls(outline).any(|wall| {
        if meet(leg, wall) {
            return radius > 0 || touching == Touching::Blocks;
        }
        near(compare(wall.0, leg, radius))
            || near(compare(leg.0, wall, radius))
            || near(compare(leg.1, wall, radius))
    });
    close || enters(leg, outline)
}

/// What is wrong with an outline, if anything.
pub(super) fn wrong_outline(outline: &[Point]) -> Option<String> {
    if !(3..=MAX_CORNERS).contains(&outline.len()) {
        return Some(format!("An outline has 3 to {MAX_CORNERS} corners."));
    }
    let size = 0..=MAX_COORDINATE;
    if !outline
        .iter()
        .all(|p| size.contains(&p.x) && size.contains(&p.y))
    {
        return Some(format!("A corner lies from 0 to {MAX_COORDINATE}."));
    }
    let all: Vec<_> = walls(outline).collect();
    for (n, one) in all.iter().enumerate() {
        if one.0 == one.1 {
            return Some("Two corners in a row are the same.".into());
        }
        for (m, two) in all.iter().enumerate().skip(n + 1) {
            let next = m == n + 1 || (n == 0 && m == all.len() - 1);
            let wrong = match next {
                // Neighbours share a corner. They may not fold back.
                true => {
                    let (p, q) = (less(one.1, one.0), less(two.1, two.0));
                    cross(p, q) == 0 && dot(p, q) < 0
                }
                false => meet(*one, *two),
            };
            if wrong {
                return Some("The outline crosses or touches itself.".into());
            }
        }
    }
    None
}

impl Map {
    /// Checks a way point by point. The whole base must stay on the table and
    /// clear of obstacles and pieces along every leg, and may end only where
    /// nothing else stands.
    pub fn travel(&self, mover: &Mover, from: &Position, way: &[Point]) -> Result<Travel, Refusal> {
        let going = Going::new(self, mover)?;
        let Some((surface, start)) = self.find(from)?.1 else {
            let text = "Only a piece on a measured layout moves by points.";
            return Err(Refusal::new("UNKNOWN_LAYOUT", text));
        };
        if way.is_empty() {
            return Err(Refusal::new("NO_PATH", "A move needs at least one point."));
        }
        if way.len() > MAX_PATH {
            let text = format!("A path may have at most {MAX_PATH} points.");
            return Err(Refusal::new("TOO_LARGE", text));
        }
        let count = way.len() as u64;
        let most = mover.steps.map_or(u64::MAX, u64::from);
        if count > most || (mover.exact && count != most) {
            return Err(Refusal::new(
                "BAD_STEPS",
                "This way has the wrong number of legs.",
            ));
        }
        let pairs = way
            .len()
            .saturating_mul(self.corners(surface) + self.pieces.len());
        if pairs > super::route::MAX_WORK {
            let text = "This way passes too much to check. Use fewer points.";
            return Err(Refusal::new("TOO_MANY_WAYS", text));
        }
        self.on_table(surface, start, mover.radius)?;
        let step = &self.surfaces[surface].step;
        let (mut at, mut length, mut cost) = (start, 0i64, vec![0i64; going.kinds.len()]);
        for (n, &next) in way.iter().enumerate() {
            let fail = |refusal: Refusal| refusal.at(n);
            self.on_table(surface, next, mover.radius).map_err(fail)?;
            self.slides(&going, mover.radius, surface, at, next)
                .map_err(fail)?;
            let along = less(wide(next), wide(at));
            length += root_up(dot(along, along));
            for (total, price) in cost.iter_mut().zip(step.iter()) {
                *total = length * price;
            }
            going.affords(&cost).map_err(fail)?;
            at = next;
        }
        self.clear_of_pieces(&going, mover.radius, surface, at)
            .map_err(|refusal| refusal.at(way.len() - 1))?;
        Ok(Travel {
            length,
            cost: self.to_price(&going.kinds, &cost),
            end: at,
        })
    }

    fn corners(&self, surface: usize) -> usize {
        match &self.surfaces[surface].shape {
            Shape::Measured { obstacles, .. } => obstacles.iter().map(|o| o.outline.len()).sum(),
            _ => 0,
        }
    }

    fn on_table(&self, surface: usize, at: Point, radius: i64) -> Result<(), Refusal> {
        let (_, width, height) = self.table(&self.surfaces[surface].id)?;
        let fits = |n: i64, size: i64| n >= radius && n <= size - radius;
        if fits(at.x, width) && fits(at.y, height) {
            return Ok(());
        }
        Err(Refusal::new(
            "OFF_BOARD",
            "The base would hang off the table.",
        ))
    }

    /// Whether a base may be put down here.
    pub(super) fn stands(&self, going: &Going, surface: usize, at: Point) -> Result<(), Refusal> {
        let radius = going.radius();
        self.on_table(surface, at, radius)?;
        self.slides(going, radius, surface, at, at)?;
        self.clear_of_pieces(going, radius, surface, at)
    }

    fn slides(
        &self,
        going: &Going,
        radius: i64,
        surface: usize,
        from: Point,
        to: Point,
    ) -> Result<(), Refusal> {
        let leg = (wide(from), wide(to));
        let (shape, touching) = (
            &self.surfaces[surface].shape,
            self.surfaces[surface].touching,
        );
        if let Shape::Measured { obstacles, .. } = shape {
            let mut solid = obstacles.iter().filter(|o| o.blocks_movement);
            if let Some(found) = solid.find(|o| hits(leg, radius, &o.outline, touching)) {
                let text = format!("{} is in the way.", found.id);
                return Err(Refusal::new("BLOCKED", text));
            }
        }
        let blocks = |piece: &Piece| {
            let holds = matches!(piece.blocks, Blocks::Passing | Blocks::Everything);
            holds && !going.goes_through(piece)
        };
        self.overlaps(going, radius, surface, leg, blocks)
    }

    fn clear_of_pieces(
        &self,
        going: &Going,
        radius: i64,
        surface: usize,
        at: Point,
    ) -> Result<(), Refusal> {
        let leg = (wide(at), wide(at));
        self.overlaps(going, radius, surface, leg, |piece| {
            matches!(piece.blocks, Blocks::Stopping | Blocks::Everything)
        })
    }

    fn overlaps(
        &self,
        going: &Going,
        radius: i64,
        surface: usize,
        leg: (Pair, Pair),
        blocks: impl Fn(&Piece) -> bool,
    ) -> Result<(), Refusal> {
        for stood in &self.pieces {
            let Some((_, point)) = stood.point.filter(|(at, _)| *at == surface) else {
                continue;
            };
            let piece = &stood.piece;
            if going.is_mover(piece) || !blocks(piece) {
                continue;
            }
            let both = i128::from(radius) + i128::from(piece.radius);
            let order = compare(wide(point), leg, both);
            let touches = self.surfaces[surface].touching == Touching::Blocks || both == 0;
            if order.is_lt() || (touches && order.is_eq()) {
                let text = "Another piece is in the way.";
                return Err(Refusal::new("OCCUPIED", text));
            }
        }
        Ok(())
    }

    pub(super) fn sight_line(&self, surface: usize, from: Point, to: Point) -> Sight {
        let line = (wide(from), wide(to));
        let touching = self.surfaces[surface].touching;
        if let Shape::Measured { obstacles, .. } = &self.surfaces[surface].shape {
            let mut tall = obstacles.iter().filter(|o| o.blocks_sight);
            if let Some(found) = tall.find(|o| hits(line, 0, &o.outline, touching)) {
                return Sight::Blocked(found.id.clone());
            }
        }
        for stood in &self.pieces {
            let piece = &stood.piece;
            let Some((_, point)) = stood.point.filter(|(at, _)| *at == surface) else {
                continue;
            };
            if !piece.blocks_sight || point == from || point == to {
                continue;
            }
            let order = compare(wide(point), line, i128::from(piece.radius));
            if order.is_lt() || (touching == Touching::Blocks && order.is_eq()) {
                return Sight::Blocked(piece.id.clone());
            }
        }
        Sight::Clear
    }
}
