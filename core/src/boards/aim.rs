//! Pieces that face one way, what lies before or behind them, what shelters a
//! piece, and areas such as a blast or a cone.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::map::sides;
use super::pick::{settle, whole, Eval, Where};
use super::play::{Table, Token};
use super::sight::Met;
use super::*;

/// What a `board` step can do with these.
pub const DOES: [&str; 4] = ["face", "aim", "sweep", "drive"];
/// The areas that a `sweep` can cover.
pub const AREAS: [&str; 3] = ["burst", "line", "cone"];
/// What one part of a `drive` can be.
pub const PARTS: [&str; 5] = ["ahead", "back", "left", "right", "around"];
/// The longest list of parts.
const MAX_PARTS: usize = 40;

/// Where something lies, seen from a piece that faces one way.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Arc {
    /// Straight on from the side it faces.
    Ahead,
    Front,
    Side,
    Back,
}

/// Where a count of steps begins, and which way that piece faces.
#[derive(Clone, Debug)]
pub struct Anchor {
    pub at: Position,
    pub facing: Option<u8>,
}

impl Anchor {
    /// Just a place, which faces no way.
    fn of(place: &str) -> Anchor {
        Anchor {
            at: Position::Place(place.to_string()),
            facing: None,
        }
    }
}

/// An area that a player can choose.
#[derive(Clone, Debug)]
pub struct Area {
    /// The place that stands for it: the middle of a burst, or the first place of
    /// a line or a cone.
    pub place: String,
    /// Where it starts, when another area has the same first place and covers
    /// other places.
    pub from: Option<String>,
    pub places: Vec<String>,
}

impl Area {
    /// What an answer names it by.
    pub fn id(&self) -> String {
        match &self.from {
            Some(from) => format!("{} from {from}", self.place),
            None => self.place.clone(),
        }
    }
}

impl Arc {
    /// Whether a cell lies in this arc. `ahead` is the step of the side faced.
    fn holds(self, grid: Grid, ahead: (i64, i64), to: (i64, i64)) -> bool {
        if to == (0, 0) {
            return false;
        }
        let (a, b) = (ahead, to);
        // The part along `ahead` and the part across, in the same scale once they
        // are squared.
        let (along, across, turn) = match grid {
            Grid::Squares => (a.0 * b.0 + a.1 * b.1, a.0 * b.1 - a.1 * b.0, 1),
            // On hexes the two counting sides stand at a third of a round.
            Grid::Hexes => (
                2 * a.0 * b.0 + 2 * a.1 * b.1 + a.0 * b.1 + a.1 * b.0,
                a.0 * b.1 - a.1 * b.0,
                3,
            ),
        };
        let (square, wide) = (along * along, turn * across * across);
        match (self, grid) {
            (Arc::Ahead, _) => along > 0 && across == 0,
            (Arc::Front, Grid::Squares) => along > 0 && wide <= square,
            (Arc::Back, Grid::Squares) => along < 0 && wide <= square,
            (Arc::Side, Grid::Squares) => wide > square,
            // Three sides of a hex are its front, one its back, and two its sides.
            (Arc::Front, Grid::Hexes) => along > 0,
            (Arc::Back, Grid::Hexes) => along < 0 && 3 * wide <= square,
            (Arc::Side, Grid::Hexes) => along <= 0 && 3 * wide > square,
        }
    }
}

impl Map {
    /// Where two places lie apart on one grid, in cells.
    fn apart(&self, from: &str, to: &str) -> Option<(Grid, (i64, i64))> {
        let (one, two) = (self.place(from).ok()?, self.place(to).ok()?);
        let (one, two) = (&self.places[one], &self.places[two]);
        let ((a, b), (c, d)) = one.cell.zip(two.cell)?;
        let same = one.surface == two.surface;
        same.then(|| (self.grid_of(one.surface), (c - a, d - b)))
    }

    fn grid_of(&self, surface: usize) -> Grid {
        match self.surfaces[surface].shape {
            Shape::Hexes { .. } => Grid::Hexes,
            _ => Grid::Squares,
        }
    }

    /// The grid that a place is a cell of.
    fn grid_at(&self, place: &str) -> Option<Grid> {
        self.apart(place, place).map(|(grid, _)| grid)
    }

    /// The cell so many steps away on one side.
    fn onward(&self, from: &str, side: u8, steps: i64) -> Option<String> {
        let place = &self.places[self.place(from).ok()?];
        let (a, b) = place.cell?;
        let (x, y) = *sides(self.grid_of(place.surface)).get(usize::from(side))?;
        let cell = (place.surface, a + x * steps, b + y * steps);
        Some(self.places[*self.cells.get(&cell)?].id.clone())
    }

    /// How well a place is sheltered from a shot: the best cover on the line to
    /// it, its own ground included. Of two lines along a border the barer counts.
    pub fn cover(&self, from: &str, to: &str) -> i64 {
        let (Ok(from), Ok(to)) = (self.place(from), self.place(to)) else {
            return 0;
        };
        let own = self.places[to].spot.cover;
        let joined = self.out[from].iter().filter(|row| row.to == to);
        let (one, two) = (&self.places[from], &self.places[to]);
        if from == to || one.surface != two.surface || one.cell.is_none() {
            return i64::from(joined.map(|row| row.cover).max().unwrap_or(0).max(own));
        }
        let along = |left| {
            let mut best = own;
            self.side_walk(from, to, left, &mut |met| {
                best = best.max(match met {
                    Met::Wall(_, wall) => wall.cover,
                    Met::Place(at) => {
                        let pieces = self.on[at].iter().map(|&n| self.pieces[n].piece.cover);
                        pieces.max().unwrap_or(0).max(self.places[at].spot.cover)
                    }
                    Met::Lost => 0,
                });
                false
            });
            best
        };
        i64::from(along(true).min(along(false)))
    }
}

impl Table {
    /// Which way a piece faces, if its kind faces any.
    pub fn facing(&self, token: &Token) -> Option<u8> {
        let stock = self.board.pieces.iter().find(|row| row.id == token.stock)?;
        stock.faces.then(|| token.facing.unwrap_or(stock.facing))
    }

    pub(super) fn anchor(&self, token: &Token) -> Option<Anchor> {
        Some(Anchor {
            at: token.at.clone()?,
            facing: self.facing(token),
        })
    }

    /// Whether `to` lies in an arc of a piece that stands on `from`.
    pub(super) fn in_arc(&self, arc: Arc, from: &Anchor, to: &Position) -> bool {
        let (Position::Place(one), Position::Place(two)) = (&from.at, to) else {
            return false;
        };
        let found = self.map.apart(one, two).zip(from.facing);
        found.is_some_and(|((grid, to), side)| {
            let ahead = sides(grid).get(usize::from(side));
            ahead.is_some_and(|ahead| arc.holds(grid, *ahead, to))
        })
    }

    /// The sides of the cell that a piece stands on, counted from the first.
    fn round(&self, token: &Token) -> Option<u8> {
        let Some(Position::Place(place)) = &token.at else {
            return None;
        };
        Some(sides(self.map.grid_at(place)?).len() as u8)
    }

    /// What a side is called. On a page the first one is at the top.
    pub fn side_name(&self, place: &str, side: u8) -> &'static str {
        let names: &[&str] = match self.map.grid_at(place) {
            Some(Grid::Hexes) => &[
                "To the upper left",
                "To the upper right",
                "To the right",
                "To the lower right",
                "To the lower left",
                "To the left",
            ],
            _ => &["Up", "To the right", "Down", "To the left"],
        };
        names.get(usize::from(side)).copied().unwrap_or("")
    }

    /// The ways a piece can be turned to face now.
    pub fn turns(&self, step: &Value, token: &Token, eval: Eval) -> Result<Vec<u8>, String> {
        let (Some(now), Some(round)) = (self.facing(token), self.round(token)) else {
            return Ok(vec![]);
        };
        if !step["spaces"].is_null() {
            let by = whole(&eval(&step["spaces"])?)?;
            return Ok(vec![(i64::from(now) + by).rem_euclid(round.into()) as u8]);
        }
        Ok((0..round).filter(|side| *side != now).collect())
    }

    pub fn face(&mut self, token: &str, side: u8) {
        let row = self.kept.pieces.iter_mut().find(|row| row.id == token);
        if let Some(row) = row {
            row.facing = Some(side);
        }
    }

    /// Let a piece look the way it just went. Of two sides that fit it keeps the
    /// one it looked to.
    pub fn look_along(&mut self, token: &str, from: &str, to: &str) {
        let Some(token) = self.token(token).cloned() else {
            return;
        };
        let (Some(now), Some((grid, way))) = (self.facing(&token), self.map.apart(from, to)) else {
            return;
        };
        let along = |side: u8| {
            let (x, y) = sides(grid)[usize::from(side)];
            match grid {
                Grid::Squares => 2 * (x * way.0 + y * way.1),
                Grid::Hexes => 2 * x * way.0 + 2 * y * way.1 + x * way.1 + y * way.0,
            }
        };
        let round = sides(grid).len() as u8;
        let best = (0..round).max_by_key(|side| (along(*side), *side == now));
        if let Some(best) = best.filter(|_| way != (0, 0)) {
            self.face(&token.id, best);
        }
    }

    /// How far a piece is from whoever acts on it, and the cover it has there.
    /// Of several it counts from the nearest.
    pub fn aimed(&self, token: &Token, from: &[Anchor]) -> (i64, i64) {
        let Some(Position::Place(to)) = &token.at else {
            return (0, 0);
        };
        let near = from.iter().filter_map(|from| {
            let Position::Place(at) = &from.at else {
                return None;
            };
            Some((self.far(at, to)?, self.map.cover(at, to)))
        });
        near.min().unwrap_or((0, 0))
    }

    /// Steps through walls where there are cells, and crossings elsewhere.
    fn far(&self, from: &str, to: &str) -> Option<i64> {
        let place = |id: &str| Position::Place(id.to_string());
        let metrics = [self.straight(from), Metric::Crossings];
        let mut far = metrics.iter().filter_map(|metric| {
            let far = self.map.distance(*metric, &place(from), &place(to));
            far.ok().flatten()
        });
        far.next()
    }

    /// Every area that this step lets a player choose now.
    pub fn areas(
        &self,
        step: &Value,
        actor: &str,
        moved: Option<&str>,
        eval: Eval,
    ) -> Result<Vec<Area>, String> {
        let size = whole(&eval(&step["spaces"])?)?.clamp(0, MAX_PATH as i64);
        let to = settle(&step["to"], eval)?;
        let from = self.anchors(&to, actor, moved);
        let seen = |from: &str, to: &str| {
            let place = |id: &str| Position::Place(id.to_string());
            step["sees"] != true
                || from == to
                || matches!(self.map.sight(&place(from), &place(to)), Ok(Sight::Clear))
        };
        let within = |middle: &str| -> Vec<String> {
            let near = |place: &&str| {
                self.far(middle, place).is_some_and(|far| far <= size) && seen(middle, place)
            };
            self.map.places().filter(near).map(str::to_string).collect()
        };
        if step["area"] == "burst" {
            let middles = self
                .map
                .places()
                .filter(|at| to.place(self, at, &from, actor));
            return Ok(middles
                .map(|at| Area {
                    place: at.to_string(),
                    from: None,
                    places: within(at),
                })
                .collect());
        }
        // A line or a cone leaves a piece by one side, whatever stands there.
        let mut out: Vec<Area> = Vec::new();
        for anchor in &from {
            let Position::Place(start) = &anchor.at else {
                continue;
            };
            let round = self.map.grid_at(start).map_or(0, |grid| sides(grid).len());
            for side in 0..round as u8 {
                let Some(first) = self.map.onward(start, side, 1) else {
                    continue;
                };
                let arc = to.near.as_ref().and_then(|near| near.arc);
                let there = Position::Place(first.clone());
                if arc.is_some_and(|arc| !self.in_arc(arc, anchor, &there)) {
                    continue;
                }
                let mut places: Vec<String> = match step["area"] == "line" {
                    true => (1..=size)
                        .map_while(|n| self.map.onward(start, side, n))
                        .collect(),
                    false => {
                        let looks = Anchor {
                            facing: Some(side),
                            ..Anchor::of(start)
                        };
                        let cone = |place: &&String| {
                            let to = Position::Place((*place).clone());
                            self.in_cone(&looks, &to)
                        };
                        within(start).iter().filter(cone).cloned().collect()
                    }
                };
                places.retain(|place| seen(start, place));
                let same = |area: &Area| area.place == first && area.places == places;
                if !out.iter().any(same) {
                    out.push(Area {
                        place: first,
                        from: Some(start.clone()),
                        places,
                    });
                }
            }
        }
        // Where it starts is said only where the first place alone is not enough.
        let firsts: Vec<String> = out.iter().map(|area| area.place.clone()).collect();
        for area in &mut out {
            if firsts.iter().filter(|first| **first == area.place).count() == 1 {
                area.from = None;
            }
        }
        Ok(out)
    }

    /// A cone is as wide as one side of a cell: a quarter of a round on squares
    /// and a sixth on hexes.
    fn in_cone(&self, from: &Anchor, to: &Position) -> bool {
        let (Position::Place(one), Position::Place(two)) = (&from.at, to) else {
            return false;
        };
        match self.map.apart(one, two) {
            Some((Grid::Hexes, (x, y))) => {
                // The back of the side across is this cone.
                let back = Anchor {
                    at: from.at.clone(),
                    facing: from.facing.map(|side| (side + 3) % 6),
                };
                (x, y) != (0, 0) && self.in_arc(Arc::Back, &back, to)
            }
            _ => self.in_arc(Arc::Front, from, to),
        }
    }

    /// The pieces that an area hits, the one in its middle included.
    pub fn hit(&self, step: &Value, area: &Area, actor: &str) -> Vec<&Token> {
        let text = |key: &str| step[key].as_str().unwrap_or("");
        let all = self.picks(text("piece"), text("whose"), &Where::default(), actor, None);
        let on = |token: &&Token| match &token.at {
            Some(Position::Place(place)) => area.places.contains(place),
            _ => false,
        };
        all.into_iter().filter(on).collect()
    }

    /// The steps of a `drive` and how the piece faces after each, beginning with
    /// how it faces before the first. It ends where the piece can't go on.
    pub fn driven(&self, token: &Token, parts: &[String]) -> (Vec<Step>, Vec<u8>) {
        let (Some(mut side), Some(round)) = (self.facing(token), self.round(token)) else {
            return (vec![], vec![]);
        };
        let Some(Position::Place(at)) = &token.at else {
            return (vec![], vec![]);
        };
        let (mut at, mut path, mut faces) = (at.clone(), Vec::new(), vec![side]);
        for part in parts.iter().take(MAX_PARTS) {
            let turn = match part.as_str() {
                "left" => round - 1,
                "right" => 1,
                "around" => round / 2,
                _ => 0,
            };
            side = (side + turn) % round;
            if turn > 0 {
                *faces.last_mut().unwrap_or(&mut side) = side;
                continue;
            }
            let way = match part.as_str() {
                "back" => (side + round / 2) % round,
                _ => side,
            };
            let to = self.map.onward(&at, way, 1);
            let ways = self.map.neighbours(&at).unwrap_or_default();
            let way = ways
                .into_iter()
                .find(|way| to.as_deref() == Some(&*way.place));
            let goes = |way: &Neighbour| way.open && self.map.may_stand(&token.id, &way.place);
            let Some(way) = way.filter(goes) else {
                break;
            };
            at = way.place.clone();
            path.push(Step {
                to: way.place,
                by: Some(way.by),
            });
            faces.push(side);
        }
        (path, faces)
    }
}

/// The parts of a `drive` step.
pub fn parts(step: &Value) -> Vec<String> {
    let rows = step["way"].as_array().into_iter().flatten();
    rows.filter_map(|row| row.as_str().map(str::to_string))
        .collect()
}

/// What is wrong with a step that faces, aims, sweeps or drives.
pub(super) fn faults(board: &Value, step: &Value) -> Vec<(&'static str, &'static str)> {
    let mut out = Vec::new();
    let does = step["do"].as_str().unwrap_or("");
    let stock = |piece: &Value| {
        let mut rows = board["pieces"].as_array().into_iter().flatten();
        rows.find(|row| row["id"] == *piece).cloned()
    };
    let kind = stock(&step["piece"]);
    if matches!(does, "face" | "drive") {
        match &kind {
            None => out.push(("piece", "choose a piece of this board")),
            Some(row) if row["faces"] != true => {
                out.push(("piece", "choose a piece that faces one way"));
            }
            _ => {}
        }
    }
    if does == "sweep" {
        let area = step["area"].as_str().unwrap_or("");
        if !AREAS.contains(&area) {
            out.push(("area", "choose what the area looks like"));
        }
        if step["spaces"].is_null() {
            out.push(("spaces", "say how far the area reaches"));
        }
        if area != "burst" && !step["to"]["near"].is_object() {
            out.push(("to", "say from which piece it goes out"));
        }
    }
    let parts = step["way"].as_array().map_or(&[][..], Vec::as_slice);
    let known = |row: &Value| row.as_str().is_some_and(|part| PARTS.contains(&part));
    if does == "drive" && (parts.is_empty() || parts.len() > MAX_PARTS || !parts.iter().all(known))
    {
        out.push(("way", "say how it goes, such as ahead, left, ahead"));
    }
    out
}

/// What is wrong with an arc in a `where`: the piece it is seen from has to face
/// one way.
pub(super) fn arc_fault(board: &Board, said: &Where) -> Option<&'static str> {
    let near = said.near.as_ref()?;
    let of = near.of.as_ref().filter(|_| near.arc.is_some())?;
    let row = board.pieces.iter().find(|row| row.id == *of)?;
    (!row.faces).then_some("only a piece that faces one way has a front and a back")
}

/// An area as a question shows it.
pub fn label(name: &str, hits: usize) -> Value {
    match hits {
        0 => json!(format!("{name} · hits nothing")),
        1 => json!(format!("{name} · hits 1 piece")),
        n => json!(format!("{name} · hits {n} pieces")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Three sides of a hex are in front, two beside and one behind, whichever
    /// way it faces, and every cell is in exactly one of the three.
    #[test]
    fn the_arcs_share_out_the_cells_around_a_piece() {
        for (grid, shares) in [(Grid::Squares, [1, 2, 1]), (Grid::Hexes, [3, 2, 1])] {
            for ahead in sides(grid) {
                let arcs = [Arc::Front, Arc::Side, Arc::Back];
                let near = arcs.map(|arc| {
                    let held = sides(grid)
                        .iter()
                        .filter(|to| arc.holds(grid, *ahead, **to));
                    held.count()
                });
                assert_eq!(near, shares, "{grid:?} {ahead:?}");
                for x in -4..=4i64 {
                    for y in -4..=4i64 {
                        let held = arcs.iter().filter(|arc| arc.holds(grid, *ahead, (x, y)));
                        let all = usize::from((x, y) != (0, 0));
                        assert_eq!(held.count(), all, "{grid:?} {ahead:?} {x},{y}");
                    }
                }
                let straight = (ahead.0 * 3, ahead.1 * 3);
                assert!(Arc::Ahead.holds(grid, *ahead, straight));
                assert!(!Arc::Ahead.holds(grid, straight, (-ahead.0, -ahead.1)));
            }
        }
    }
}
