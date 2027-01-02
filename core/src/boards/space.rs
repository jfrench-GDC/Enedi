//! Distance, connected parts, enclosure and regions.

use super::map::Map;
use super::model::*;
use super::Refusal;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, VecDeque};

/// How to measure between two places.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Metric {
    /// The fewest open crossings. Prices and pieces do not count.
    Crossings,
    /// Cells by sides alone, through walls. Squares and hexes only.
    Sides,
    /// Cells where a diagonal counts as one, through walls. Squares and hexes.
    Diagonals,
    /// A straight line, rounded up: in hundredths of a cell between the middles
    /// of two cells, or in parts between two points of a measured layout.
    Straight,
}

/// The whole root at or above `n`.
pub(super) fn root_up(n: i128) -> i64 {
    let root = n.isqrt();
    (root + i128::from(root * root < n)) as i64
}

impl Map {
    /// `None` when there is no such distance: no way leads there, or the two are
    /// on different layouts or on a layout without cells.
    pub fn distance(
        &self,
        metric: Metric,
        from: &Position,
        to: &Position,
    ) -> Result<Option<i64>, Refusal> {
        let (from, to) = (self.find(from)?, self.find(to)?);
        if metric == Metric::Straight {
            if let (Some((one, p)), Some((two, q))) = (from.1, to.1) {
                let (x, y) = (i128::from(q.x - p.x), i128::from(q.y - p.y));
                return Ok((one == two).then(|| root_up(x * x + y * y)));
            }
        }
        let (Some(from), Some(to)) = (from.0, to.0) else {
            return Ok(None);
        };
        if metric == Metric::Crossings {
            return Ok(self.fewest(from, to));
        }
        let (one, two) = (&self.places[from], &self.places[to]);
        let ends = one.cell.zip(two.cell);
        let Some(((a, b), (c, d))) = ends.filter(|_| one.surface == two.surface) else {
            return Ok(None);
        };
        let (x, y) = (c - a, d - b);
        let hexes = matches!(self.surfaces[one.surface].shape, Shape::Hexes { .. });
        Ok(Some(match (hexes, metric) {
            (true, Metric::Straight) => root_up(i128::from(x * x + x * y + y * y) * 10_000),
            (true, _) => (x.abs() + y.abs() + (x + y).abs()) / 2,
            (false, Metric::Straight) => root_up(i128::from(x * x + y * y) * 10_000),
            (false, Metric::Diagonals) => x.abs().max(y.abs()),
            (false, _) => x.abs() + y.abs(),
        }))
    }

    fn fewest(&self, from: usize, to: usize) -> Option<i64> {
        let mut seen = vec![false; self.places.len()];
        seen[from] = true;
        let mut waiting = VecDeque::from([(from, 0)]);
        while let Some((at, steps)) = waiting.pop_front() {
            if at == to {
                return Some(steps);
            }
            for row in self.out[at].iter().filter(|row| row.open) {
                if !std::mem::replace(&mut seen[row.to], true) {
                    waiting.push_back((row.to, steps + 1));
                }
            }
        }
        None
    }

    /// The places of an authored region that are on the board now.
    pub fn region(&self, id: &str) -> Result<Vec<&str>, Refusal> {
        let found = self.regions.iter().find(|(name, _)| name == id);
        let Some((_, places)) = found else {
            let text = format!("This board has no region {id}.");
            return Err(Refusal::new("UNKNOWN_REGION", text));
        };
        let names = places.iter().map(|&place| self.places[place].id.as_str());
        Ok(names.collect())
    }

    /// The regions that hold a place.
    pub fn regions_of(&self, place: &str) -> Result<Vec<&str>, Refusal> {
        let at = self.place(place)?;
        let holds = self.regions.iter().filter(|(_, places)| {
            // Kept sorted.
            places.binary_search(&at).is_ok()
        });
        Ok(holds.map(|(id, _)| id.as_str()).collect())
    }

    /// Splits places into the parts that hang together by open crossings inside
    /// the set. A crossing joins both its ends, whichever way it runs, and a
    /// diagonal joins whatever stands at its corner.
    pub fn parts(&self, places: &[String]) -> Result<Vec<Vec<&str>>, Refusal> {
        let mut inside = vec![false; self.places.len()];
        for place in places {
            inside[self.place(place)?] = true;
        }
        let groups = self.groups(&inside);
        let named = |group: Vec<usize>| {
            let names = group.into_iter().map(|at| self.places[at].id.as_str());
            names.collect()
        };
        Ok(groups.into_iter().map(named).collect())
    }

    /// The parts of one square or hex layout that a set of places, together with
    /// closed crossings, cuts off from its rim. A hole counts as rim.
    pub fn enclosed(&self, by: &[String]) -> Result<Vec<Vec<&str>>, Refusal> {
        let mut open = vec![false; self.places.len()];
        let mut surface = None;
        for place in by {
            let row = &self.places[self.place(place)?];
            if row.cell.is_none() || *surface.get_or_insert(row.surface) != row.surface {
                let text = "Only cells of one square or hex layout can enclose others.";
                return Err(Refusal::new("WRONG_GRID", text));
            }
        }
        let Some(surface) = surface else {
            return Ok(Vec::new());
        };
        for (at, place) in self.places.iter().enumerate() {
            open[at] = place.surface == surface;
        }
        for place in by {
            open[self.place(place)?] = false;
        }
        let grid = match self.surfaces[surface].shape {
            Shape::Hexes { .. } => Grid::Hexes,
            _ => Grid::Squares,
        };
        let on_rim = |at: usize| {
            let (a, b) = self.places[at].cell.unwrap_or_default();
            let mut around = super::map::sides(grid).iter();
            around.any(|(x, y)| !self.cells.contains_key(&(surface, a + x, b + y)))
        };
        let groups = self.groups(&open).into_iter();
        let inner = groups.filter(|group| !group.iter().any(|&at| on_rim(at)));
        let named = inner.map(|group| {
            let names = group.into_iter().map(|at| self.places[at].id.as_str());
            names.collect()
        });
        Ok(named.collect())
    }

    fn groups(&self, inside: &[bool]) -> Vec<Vec<usize>> {
        let mut back: HashMap<usize, Vec<usize>> = HashMap::new();
        for (from, rows) in self.out.iter().enumerate().filter(|(at, _)| inside[*at]) {
            for row in rows.iter().filter(|row| row.open && inside[row.to]) {
                back.entry(row.to).or_default().push(from);
            }
        }
        let mut seen = vec![false; inside.len()];
        let mut groups = Vec::new();
        for first in (0..inside.len()).filter(|&at| inside[at]) {
            if std::mem::replace(&mut seen[first], true) {
                continue;
            }
            let mut group = vec![first];
            let mut next = 0;
            while let Some(&at) = group.get(next) {
                next += 1;
                let out = self.out[at].iter().filter(|row| row.open);
                let out = out.map(|row| row.to).filter(|&to| inside[to]);
                let joined = out.chain(back.get(&at).into_iter().flatten().copied());
                for to in joined {
                    if !std::mem::replace(&mut seen[to], true) {
                        group.push(to);
                    }
                }
            }
            group.sort_unstable();
            groups.push(group);
        }
        groups
    }
}
