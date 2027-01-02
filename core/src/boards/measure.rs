//! What the pieces on a board make together: groups, lines, joined places and
//! whole regions.

use std::collections::BTreeSet;

use serde_json::Value;

use super::pick::{Alone, Where, Within};
use super::play::{Table, Token};
use super::*;

/// What a rule can count about the pieces it means, the plain number first.
pub const MEASURES: [&str; 9] = [
    // How many pieces.
    "pieces",  // How many different places they stand on.
    "places",  // How many places the largest group covers that hangs together.
    "group",   // How many such groups there are.
    "groups",  // How many places the longest straight line without a gap covers.
    "line",    // How many regions hold at least one.
    "regions", // What the regions are worth that have a piece on every place.
    "full",    // How many empty cells they shut in.
    "enclosed",
    // 1 when one group stands on both of two kinds of place, and 0 otherwise.
    "joins",
];

impl Table {
    /// Whether none of a character's own pieces share a place's row, column,
    /// region or neighbours.
    pub(super) fn alone(&self, alone: &Alone, place: &str, actor: &str) -> bool {
        let map = &self.map;
        let cell = |place: &str| {
            let row = &map.places[map.place(place).ok()?];
            row.cell.map(|(across, down)| (row.surface, across, down))
        };
        let regions = |place: &str| map.regions_of(place).unwrap_or_default();
        let near = map.neighbours(place).unwrap_or_default();
        let shares = |other: &str| match (alone.within, cell(place), cell(other)) {
            (Within::Row, Some(a), Some(b)) => (a.0, a.2) == (b.0, b.2),
            (Within::Column, Some(a), Some(b)) => (a.0, a.1) == (b.0, b.1),
            (Within::Row | Within::Column, ..) => false,
            (Within::Region, ..) => regions(place).iter().any(|id| regions(other).contains(id)),
            (Within::Next, ..) => near.iter().any(|way| way.open && way.place == other),
        };
        !self.kept.pieces.iter().any(|token| {
            let meant = token.owner == actor
                && (alone.piece.as_ref()).is_none_or(|piece| *piece == token.stock);
            meant && matches!(&token.at, Some(Position::Place(at)) if shares(at))
        })
    }

    /// One number about these pieces.
    pub(super) fn measured(
        &self,
        what: &Value,
        pieces: &[&Token],
        joins: &[Where],
        actor: &str,
    ) -> Result<i64, String> {
        let measure = what["measure"].as_str().unwrap_or(MEASURES[0]);
        let places: BTreeSet<&str> = (pieces.iter())
            .filter_map(|token| match &token.at {
                Some(Position::Place(place)) => Some(place.as_str()),
                _ => None,
            })
            .collect();
        let listed: Vec<String> = places.iter().map(|place| place.to_string()).collect();
        let groups = || self.map.parts(&listed).map_err(|why| why.message);
        let whole = |count: usize| count as i64;
        Ok(match measure {
            "pieces" => whole(pieces.len()),
            "places" => whole(places.len()),
            "group" => whole(groups()?.iter().map(Vec::len).max().unwrap_or(0)),
            "groups" => whole(groups()?.len()),
            "line" => self.longest(&places, what["slant"] == true),
            "regions" => {
                let held = |region: &&Region| {
                    let found = self.map.region(&region.id).unwrap_or_default();
                    found.iter().any(|place| places.contains(place))
                };
                whole(self.board.all_regions().iter().filter(held).count())
            }
            "full" => {
                let full = |region: &&Region| {
                    let found = self.map.region(&region.id).unwrap_or_default();
                    !found.is_empty() && found.iter().all(|place| places.contains(place))
                };
                let regions = self.board.all_regions();
                let worth = regions.iter().filter(full).map(|row| row.worth);
                worth.fold(0, i64::saturating_add)
            }
            "enclosed" => {
                // Every layout has a rim of its own.
                let layout = |place: &str| place.split('/').next().unwrap_or("").to_string();
                let layouts: BTreeSet<String> = listed.iter().map(|place| layout(place)).collect();
                let mut shut = 0;
                for id in layouts {
                    let by = listed.iter().filter(|place| layout(place) == id);
                    let by: Vec<String> = by.cloned().collect();
                    let inner = self.map.enclosed(&by).map_err(|why| why.message)?;
                    let empty = |place: &&&str| {
                        let on = self.map.pieces_on(place);
                        on.is_ok_and(|all| all.is_empty())
                    };
                    shut += inner.iter().flatten().filter(empty).count();
                }
                whole(shut)
            }
            "joins" => {
                let on = |filter: &Where, group: &[&str]| {
                    let from = self.anchors(filter, actor, None);
                    let meant = |place: &&str| filter.place(self, place, &from, actor);
                    group.iter().any(meant)
                };
                let both = |group: &Vec<&str>| joins.iter().all(|filter| on(filter, group));
                i64::from(groups()?.iter().any(both))
            }
            _ => return Err("Choose what to count about these pieces".into()),
        })
    }

    /// The places of the longest straight line. `slant` lets a line of squares
    /// run from corner to corner too.
    fn longest(&self, places: &BTreeSet<&str>, slant: bool) -> i64 {
        let map = &self.map;
        let mut best = 0;
        for place in places {
            let Ok(at) = map.place(place) else {
                continue;
            };
            let row = &map.places[at];
            let Some((across, down)) = row.cell else {
                best = best.max(1);
                continue;
            };
            let hexes = matches!(
                map.surfaces[row.surface].shape,
                Shape::Hexes { .. }
                    | Shape::Tiles {
                        grid: Grid::Hexes,
                        ..
                    }
            );
            let ways: &[(i64, i64)] = match (hexes, slant) {
                (true, _) => &super::map::sides(Grid::Hexes)[..3],
                (false, true) => &[(1, 0), (0, 1), (1, 1), (1, -1)],
                (false, false) => &[(1, 0), (0, 1)],
            };
            let held = |n: i64, (x, y): (i64, i64)| {
                let cell = (row.surface, across + n * x, down + n * y);
                let found = map.cells.get(&cell);
                found.is_some_and(|&at| places.contains(map.places[at].id.as_str()))
            };
            for &way in ways {
                // Count each line once, from its first place.
                if !held(-1, way) {
                    let long = (0..).take_while(|&n| held(n, way)).count();
                    best = best.max(long as i64);
                }
            }
        }
        best
    }
}
