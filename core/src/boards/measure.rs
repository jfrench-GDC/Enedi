//! What the pieces on a board make together: groups, lines, joined places and
//! whole regions.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::Value;

use super::pick::{Alone, Where, Within};
use super::play::{Table, Token};
use super::*;

/// What a rule can count about the pieces it means, the plain number first.
pub const MEASURES: [&str; 10] = [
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
    // How many pieces the longest route without a gap has, using no place twice.
    "route",
];

/// How much looking a route may take, so that a crowded board can't stop a table.
const LOOKS: u32 = 2_000_000;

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
        let [first, second, through] = joins else {
            return Err("This count needs its places".into());
        };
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
                let both = |group: &Vec<&str>| on(first, group) && on(second, group);
                i64::from(groups()?.iter().any(both))
            }
            "route" => {
                let given = what["through"].is_object();
                self.longest_route(pieces, given.then_some(through), actor)?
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

    /// The longest route along these pieces. Two of their places follow each other
    /// when they are next to each other, or when both are next to one place that
    /// `through` means, such as the town between two roads. Nobody passes
    /// a place that someone else's piece shuts.
    fn longest_route(
        &self,
        pieces: &[&Token],
        through: Option<&Where>,
        actor: &str,
    ) -> Result<i64, String> {
        let map = &self.map;
        let owners: BTreeSet<&str> = pieces.iter().map(|token| token.owner.as_str()).collect();
        let shuts = |token: &Token| {
            let stock = self.board.pieces.iter().find(|row| row.id == token.stock);
            !owners.contains(token.owner.as_str())
                && stock
                    .is_some_and(|row| matches!(row.blocks, Blocks::Passing | Blocks::Everything))
        };
        let shut: BTreeSet<&str> = (self.kept.pieces.iter())
            .filter(|token| shuts(token))
            .filter_map(|token| match &token.at {
                Some(Position::Place(place)) => Some(place.as_str()),
                _ => None,
            })
            .collect();
        let from = through.map_or(vec![], |filter| self.anchors(filter, actor, None));
        let joint = |place: &str| through.is_some_and(|way| way.place(self, place, &from, actor));

        // The places with these pieces, and how many stand on each.
        let mut worth: BTreeMap<&str, i64> = BTreeMap::new();
        for token in pieces {
            if let Some(Position::Place(place)) = &token.at {
                if !joint(place) {
                    *worth.entry(place.as_str()).or_default() += 1;
                }
            }
        }
        let names: Vec<&str> = worth.keys().copied().collect();
        // A way between two places counts from either side.
        let mut next: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
        for place in map.places() {
            for way in map.neighbours(place).map_err(|why| why.message)? {
                if way.open {
                    let to = &map.places[map.place(&way.place).map_err(|why| why.message)?];
                    next.entry(place).or_default().insert(&to.id);
                    next.entry(&to.id).or_default().insert(place);
                }
            }
        }
        let around = |place: &str| next.get(place).into_iter().flatten().copied();
        let at = |place: &str| names.binary_search(&place).ok();
        // For each place, the ones that follow it and the joint between them.
        let follows = names.iter().map(|&place| {
            let mut all: Vec<(Option<&str>, usize)> = Vec::new();
            for near in around(place) {
                if let Some(at) = at(near) {
                    all.push((None, at));
                } else if joint(near) && !shut.contains(near) {
                    let beyond = around(near).filter(|&other| other != place).filter_map(at);
                    all.extend(beyond.map(|at| (Some(near), at)));
                }
            }
            all
        });
        let mut search = Search {
            follows: follows.collect(),
            worth: worth.into_values().collect(),
            used: vec![false; names.len()],
            left: LOOKS,
            best: 0,
        };
        for start in 0..names.len() {
            search.go(start, None, 0);
        }
        match search.left {
            0 => Err("This board is too crowded to find the longest route".into()),
            _ => Ok(search.best),
        }
    }
}

/// A search for the longest route, from one place on to the next.
struct Search<'a> {
    follows: Vec<Vec<(Option<&'a str>, usize)>>,
    worth: Vec<i64>,
    used: Vec<bool>,
    left: u32,
    best: i64,
}

impl Search<'_> {
    fn go(&mut self, at: usize, entered: Option<&str>, before: i64) {
        // Nothing can be longer than every piece there is.
        if self.left == 0 || self.best == self.worth.iter().sum::<i64>() {
            return;
        }
        self.left -= 1;
        let long = before + self.worth[at];
        self.best = self.best.max(long);
        self.used[at] = true;
        for n in 0..self.follows[at].len() {
            let (by, to) = self.follows[at][n];
            // A road that came into a town leaves from its other end.
            if !self.used[to] && (by.is_none() || by != entered) {
                self.go(to, by, long);
            }
        }
        self.used[at] = false;
    }
}
