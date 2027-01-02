//! What can be seen from where.
//!
//! On squares and hexes a line runs from the middle of one cell to the middle of
//! the other. A cell or wall on it may block. When the line runs exactly along
//! the border of two cells, or through a corner, it is tried a hair to each side,
//! and the layout's `touching` says whether one clear side is enough.
//!
//! Everywhere else a place sees what one crossing shows. A measured layout uses
//! the exact line between two points.

use super::map::{sides, Map};
use super::model::*;
use super::Refusal;
use serde::Serialize;

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum Sight {
    Clear,
    /// The place, piece, crossing or obstacle in the way. It may be something
    /// that the asking seat must not learn.
    Blocked(String),
    /// No line joins the two.
    Apart,
}

/// What a line of sight meets on its way.
pub(super) enum Met<'a> {
    /// The side between two cells, left from this one.
    Wall(usize, &'a super::map::Crossing),
    /// A cell between the two ends.
    Place(usize),
    /// The line could not be followed, which never happens on a sound board.
    Lost,
}

impl Map {
    pub fn sight(&self, from: &Position, to: &Position) -> Result<Sight, Refusal> {
        let (from, to) = (self.find(from)?, self.find(to)?);
        if let (Some((one, p)), Some((two, q))) = (from.1, to.1) {
            if one == two {
                return Ok(self.sight_line(one, p, q));
            }
        }
        let (Some(from), Some(to)) = (from.0, to.0) else {
            return Ok(Sight::Apart);
        };
        if from == to {
            return Ok(Sight::Clear);
        }
        // A link may show a place that the grid hides, such as a window above.
        let shows = |row: &super::map::Crossing| match row.sees {
            Sees::Always => true,
            Sees::WhenOpen => row.open,
            Sees::Never => false,
        };
        let joined = self.out[from].iter().filter(|row| row.to == to);
        let mut joined = joined.filter(|row| row.made == super::map::Made::Joined);
        if joined.clone().any(shows) {
            return Ok(Sight::Clear);
        }
        let (one, two) = (&self.places[from], &self.places[to]);
        if one.surface != two.surface || one.cell.is_none() {
            let way = joined.next();
            return Ok(way.map_or(Sight::Apart, |way| {
                Sight::Blocked(self.crossing_id(from, way))
            }));
        }
        let (left, right) = (
            self.side_line(from, to, true),
            self.side_line(from, to, false),
        );
        let blocks = self.surfaces[one.surface].touching == Touching::Blocks;
        Ok(match (left, right) {
            (None, None) => Sight::Clear,
            (Some(by), None) | (None, Some(by)) if blocks => Sight::Blocked(by),
            (None, _) | (_, None) => Sight::Clear,
            (Some(by), Some(_)) => Sight::Blocked(by),
        })
    }

    /// What blocks the line when it is moved a hair to one side.
    fn side_line(&self, from: usize, to: usize, left: bool) -> Option<String> {
        let (one, two) = (&self.places[from], &self.places[to]);
        let highest = one.spot.height.max(two.spot.height);
        let mut blocked = None;
        self.side_walk(from, to, left, &mut |met| {
            blocked = match met {
                Met::Wall(here, wall) => {
                    let hidden = match wall.sees {
                        Sees::Always => false,
                        Sees::WhenOpen => !wall.open,
                        Sees::Never => true,
                    };
                    hidden.then(|| self.crossing_id(here, wall))
                }
                Met::Place(at) => {
                    let place = &self.places[at];
                    let mut pieces = self.on[at].iter().map(|&n| &self.pieces[n].piece);
                    match place.spot.opaque || place.spot.height > highest {
                        true => Some(place.id.clone()),
                        false => pieces
                            .find(|piece| piece.blocks_sight)
                            .map(|piece| piece.id.clone()),
                    }
                }
                // Blocking is the safe answer.
                Met::Lost => Some(two.id.clone()),
            };
            blocked.is_some()
        });
        blocked
    }

    /// Follow the line, moved a hair to one side, until `met` has seen enough.
    pub(super) fn side_walk(
        &self,
        from: usize,
        to: usize,
        left: bool,
        met: &mut dyn FnMut(Met) -> bool,
    ) {
        let (one, two) = (&self.places[from], &self.places[to]);
        let surface = one.surface;
        let Some(((a, b), (c, d))) = one.cell.zip(two.cell) else {
            return;
        };
        let (x, y) = (c - a, d - b);
        let (grid, scale, corners): (_, _, &[(i64, i64)]) = match self.surfaces[surface].shape {
            // Corners of a hex lie at thirds of the two sides it is counted by.
            Shape::Hexes { .. } => (
                Grid::Hexes,
                3,
                &[(1, 1), (2, -1), (1, -2), (-1, -1), (-2, 1), (-1, 2)],
            ),
            _ => (Grid::Squares, 2, &[(1, 1), (1, -1), (-1, -1), (-1, 1)]),
        };
        // The line leaves a cell by a side that faces forward, so the next cell
        // is the forward neighbour that the line also meets.
        let meets = |u: i64, v: i64| {
            let across = corners
                .iter()
                .map(|(p, q)| (u * scale + p) * y - (v * scale + q) * x);
            let (mut low, mut high) = (i64::MAX, i64::MIN);
            for value in across {
                low = low.min(value);
                high = high.max(value);
            }
            match left {
                true => high > 0 && low <= 0,
                false => high >= 0 && low < 0,
            }
        };
        let ahead = |u: i64, v: i64| match grid {
            Grid::Squares => u * x + v * y,
            Grid::Hexes => 2 * u * x + 2 * v * y + u * y + v * x,
        };
        let (mut u, mut v) = (0, 0);
        while (u, v) != (x, y) {
            let next = sides(grid)
                .iter()
                .map(|(p, q)| (u + p, v + q))
                .filter(|&(p, q)| ahead(p - u, q - v) > 0 && meets(p, q))
                // On hexes it may meet two of them, one after the other.
                .min_by_key(|&(p, q)| ahead(p, q));
            // The line always goes on.
            let Some((p, q)) = next else {
                met(Met::Lost);
                return;
            };
            let cell = |u, v| self.cells.get(&(surface, a + u, b + v)).copied();
            if let (Some(here), Some(there)) = (cell(u, v), cell(p, q)) {
                let rows = self.out[here].iter();
                let mut wall = rows.filter(|row| row.to == there);
                let wall = wall.find(|row| row.made == super::map::Made::Side);
                if wall.is_some_and(|wall| met(Met::Wall(here, wall))) {
                    return;
                }
            }
            (u, v) = (p, q);
            let Some(at) = cell(u, v).filter(|_| (u, v) != (x, y)) else {
                continue;
            };
            if met(Met::Place(at)) {
                return;
            }
        }
    }
}
