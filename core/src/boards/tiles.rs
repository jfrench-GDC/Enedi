//! Tiles in a game: where one may be laid, turned or moved, and which tile a
//! rule means.
//!
//! A piece stands on a tile's own spot, so it goes wherever the tile goes.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use super::map::{grid_from_cell, hex_from_grid, sides, turned};
use super::pick::{settle, Eval, Where};
use super::play::{place_name, Table};
use super::*;

/// What a `board` step can do with tiles.
pub const DOES: [&str; 5] = ["lay", "turn", "shift", "lift", "reveal"];

/// What a tile is called while nobody may know its kind.
const HIDDEN: &str = "face-down";

type Cells = BTreeSet<(i64, i64)>;

fn first_cell(grid: Grid, laid: &Laid) -> (i64, i64) {
    let (column, row) = (i64::from(laid.column), i64::from(laid.row));
    match grid {
        Grid::Squares => (column - 1, row - 1),
        Grid::Hexes => hex_from_grid(Stagger::Rows, column, row),
    }
}

impl Table {
    fn grid(&self, layout: &str) -> Option<(Grid, u32, u32)> {
        let copy = self.board.copies.iter().find(|copy| copy.id == layout);
        let of = copy.map_or(layout, |copy| copy.of.as_str());
        match self.board.layouts.iter().find(|row| row.id == of)?.shape {
            Shape::Tiles {
                columns,
                rows,
                grid,
                ..
            } => Some((grid, columns, rows)),
            _ => None,
        }
    }

    fn kind(&self, id: &str) -> Option<&Tile> {
        self.board.tiles.iter().find(|tile| tile.id == id)
    }

    pub fn tile_name(&self, id: &str) -> String {
        let name = self.kind(id).map_or("", |tile| tile.name.trim());
        if name.is_empty() { id } else { name }.to_string()
    }

    pub fn laid(&self, id: &str) -> Option<&Laid> {
        self.kept.tiles.iter().find(|row| row.id == id)
    }

    /// The cells that a tile covers, or nothing when it is no tile of this grid.
    fn covers(&self, laid: &Laid) -> Cells {
        let found = self.grid(&laid.layout).zip(self.kind(&laid.tile));
        let Some(((grid, ..), tile)) = found.filter(|((grid, ..), tile)| *grid == tile.grid) else {
            return Cells::new();
        };
        let first = first_cell(grid, laid);
        let cell = |cell: &Cell| {
            let (a, b) = turned(grid, (cell.across, cell.down), laid.turn);
            (first.0 + a, first.1 + b)
        };
        tile.cells.iter().map(cell).collect()
    }

    fn touches(&self, a: &Laid, b: &Laid) -> bool {
        let Some((grid, ..)) = self.grid(&a.layout).filter(|_| a.layout == b.layout) else {
            return false;
        };
        let there = self.covers(b);
        let beside = |(x, y): &(i64, i64)| {
            let mut around = sides(grid).iter();
            around.any(|(dx, dy)| there.contains(&(x + dx, y + dy)))
        };
        self.covers(a).iter().any(beside)
    }

    /// How many other tiles one tile touches.
    pub fn touching(&self, id: &str) -> usize {
        let Some(tile) = self.laid(id) else {
            return 0;
        };
        let others = self.kept.tiles.iter().filter(|row| row.id != id);
        others.filter(|row| self.touches(tile, row)).count()
    }

    /// Whether a tile has a place that a rule means. A tile that lies face down
    /// shows no places, so it is meant only when nothing is said.
    fn has(&self, laid: &Laid, filter: &Where, from: &[super::aim::Anchor], actor: &str) -> bool {
        let prefix = format!("{}/{}.", laid.layout, laid.id);
        let mut places = self.map.places().filter(|place| place.starts_with(&prefix));
        *filter == Where::default() || places.any(|place| filter.place(self, place, from, actor))
    }

    /// The tiles this step may be about, and, with `beside`, that touch a tile
    /// which that means.
    pub fn tiles(
        &self,
        step: &Value,
        actor: &str,
        moved: Option<&str>,
        eval: Eval,
    ) -> Result<Vec<Laid>, String> {
        let kind = step["tile"].as_str().unwrap_or("");
        let (from, beside) = (settle(&step["from"], eval)?, settle(&step["beside"], eval)?);
        let (near, next) = (
            self.anchors(&from, actor, moved),
            self.anchors(&beside, actor, moved),
        );
        let hidden = step["do"] == "reveal";
        let meant = |laid: &&Laid| {
            let mut others = self.kept.tiles.iter();
            // What lies face down is nobody's to know, so its kind says nothing.
            (hidden || kind.is_empty() || (laid.revealed && laid.tile == kind))
                && laid.revealed != hidden
                && (hidden || self.has(laid, &from, &near, actor))
                && (step["beside"].is_null()
                    || others.any(|other| {
                        other.id != laid.id
                            && self.has(other, &beside, &next, actor)
                            && self.touches(laid, other)
                    }))
        };
        Ok(self.kept.tiles.iter().filter(meant).cloned().collect())
    }

    /// Whether the board still holds together with this tile lying so.
    fn fits(&self, laid: &Laid) -> bool {
        let mut live = self.live();
        live.tiles.retain(|row| row.id != laid.id);
        live.tiles.push(laid.clone());
        Map::new(&self.board, &live).is_ok()
    }

    /// Every way one tile may lie now: a new one anywhere, one that is moved on
    /// another cell, and one that is turned with another turn.
    pub fn lies(
        &self,
        step: &Value,
        tile: &Laid,
        actor: &str,
        moved: Option<&str>,
        eval: Eval,
    ) -> Result<Vec<Laid>, String> {
        let does = step["do"].as_str().unwrap_or("");
        let beside = settle(&step["beside"], eval)?;
        let next = self.anchors(&beside, actor, moved);
        let spaces = match &step["spaces"] {
            Value::Null => None,
            node => Some(super::pick::whole(&eval(node)?)?),
        };
        let Some(kind) = self.kind(&tile.tile) else {
            return Err("This board has no such tile".into());
        };
        let round = sides(kind.grid).len() as u8;
        let turns: Vec<u8> = match does {
            // Nobody can tell how a tile lies that is face down.
            "lay" if tile.revealed => (0..round).collect(),
            "turn" => match spaces {
                // So many turns to the right, or to the left below nothing.
                Some(by) => {
                    let to = (i64::from(tile.turn) + by).rem_euclid(round.into());
                    vec![to as u8]
                }
                None => (0..round).filter(|turn| *turn != tile.turn).collect(),
            },
            "reveal" => {
                // As it lies, and only when that does not fit with another turn.
                let mut turns = vec![tile.turn];
                turns.extend((0..round).filter(|turn| *turn != tile.turn));
                turns
            }
            _ => vec![tile.turn],
        };
        let allowed = |turn: &u8| kind.turns.is_empty() || kind.turns.contains(turn);
        let turns: Vec<u8> = turns.into_iter().filter(allowed).collect();
        let mut others: Vec<&Laid> = self.kept.tiles.iter().collect();
        others.retain(|row| row.id != tile.id);
        // The first tile of all has nothing to lie beside.
        let joins = !step["beside"].is_null() && does != "turn" && does != "reveal";
        let joins = joins && !others.is_empty();
        let beside: Vec<&Laid> = match joins {
            true => (others.iter().copied())
                .filter(|row| self.has(row, &beside, &next, actor))
                .collect(),
            false => vec![],
        };
        let moves = matches!(does, "lay" | "shift");
        let layouts = self.board.layouts.iter().map(|row| row.id.as_str());
        let layouts = layouts.chain(self.board.copies.iter().map(|copy| copy.id.as_str()));
        let mut found = Vec::new();
        for layout in layouts.filter(|id| !moves || does == "lay" || *id == tile.layout) {
            let Some((grid, columns, rows)) = self.grid(layout).filter(|row| row.0 == kind.grid)
            else {
                continue;
            };
            if !moves && layout != tile.layout {
                continue;
            }
            let cells: Vec<(u32, u32)> = match moves {
                true => (1..=rows)
                    .flat_map(|row| (1..=columns).map(move |column| (column, row)))
                    .collect(),
                false => vec![(tile.column, tile.row)],
            };
            let at = |column: u32, row: u32| match grid {
                Grid::Squares => (i64::from(column), i64::from(row)),
                Grid::Hexes => hex_from_grid(Stagger::Rows, column.into(), row.into()),
            };
            let far = |column: u32, row: u32| {
                let (a, b) = (at(column, row), at(tile.column, tile.row));
                let (x, y) = (a.0 - b.0, a.1 - b.1);
                match grid {
                    Grid::Squares => x.abs() + y.abs(),
                    Grid::Hexes => x.abs().max(y.abs()).max((x + y).abs()),
                }
            };
            let taken: Cells = (others.iter())
                .filter(|row| row.layout == layout)
                .flat_map(|row| self.covers(row))
                .collect();
            for (column, row) in cells {
                let near = spaces.is_none_or(|most| far(column, row) <= most);
                if does == "shift" && (!near || (column, row) == (tile.column, tile.row)) {
                    continue;
                }
                for &turn in &turns {
                    let laid = Laid {
                        layout: layout.to_string(),
                        column,
                        row,
                        turn,
                        revealed: tile.revealed || does == "reveal",
                        ..tile.clone()
                    };
                    if !self.covers(&laid).is_disjoint(&taken)
                        || (joins && !beside.iter().any(|other| self.touches(&laid, other)))
                        || !self.fits(&laid)
                    {
                        continue;
                    }
                    found.push(laid);
                    if does == "reveal" {
                        return Ok(found);
                    }
                }
            }
        }
        Ok(found)
    }

    /// A tile of this kind that is not on the board yet. Its id starts with its
    /// kind, from which its places get their names.
    pub fn fresh_tile(&self, kind: &str, face_down: bool) -> Laid {
        let free = |id: &String| self.laid(id).is_none();
        let kinds = if face_down { HIDDEN } else { kind };
        let ids = (1..).map(|n| format!("{kinds}-{n}"));
        Laid {
            id: { ids }.find(free).unwrap_or_default(),
            tile: kind.into(),
            layout: String::new(),
            column: 0,
            row: 0,
            turn: 0,
            revealed: !face_down,
        }
    }

    /// Lay a tile, or let one that lies there lie differently. Gives back its id.
    pub fn set_tile(&mut self, mut laid: Laid) -> String {
        let known = self.laid(&laid.id).map(|row| row.revealed);
        let before = laid.id.clone();
        if known == Some(false) && laid.revealed && before.starts_with(HIDDEN) {
            // Nothing stands on it yet, so it can take the name of its kind.
            laid.id = self.fresh_tile(&laid.tile, false).id;
        }
        let id = laid.id.clone();
        match self.kept.tiles.iter_mut().find(|row| row.id == before) {
            Some(row) => *row = laid,
            None => self.kept.tiles.push(laid),
        }
        id
    }

    /// Take a tile away. Gives back the pieces that stood on it, which go off the
    /// board.
    pub fn lift(&mut self, id: &str) -> Vec<String> {
        let prefix = self
            .laid(id)
            .map(|row| format!("{}/{}.", row.layout, row.id));
        self.kept.tiles.retain(|row| row.id != id);
        let Some(prefix) = prefix else {
            return vec![];
        };
        let on = |at: &Option<Position>| matches!(at, Some(Position::Place(place)) if place.starts_with(&prefix));
        let tokens = self.kept.pieces.iter_mut().filter(|token| on(&token.at));
        tokens
            .map(|token| {
                token.at = None;
                token.owner.clone()
            })
            .collect()
    }

    /// How a turn is called beside another one.
    pub fn turn_name(&self, tile: &str, now: u8, turn: u8) -> String {
        let round = self.kind(tile).map_or(4, |kind| sides(kind.grid).len()) as i64;
        let right = (i64::from(turn) - i64::from(now)).rem_euclid(round);
        let (way, steps) = match right * 2 > round {
            true => ("left", round - right),
            false => ("right", right),
        };
        match (steps, round) {
            (0, _) => "As it is".into(),
            (n, round) if n * 2 == round => "Turned half round".into(),
            (1, 4) => format!("Turned a quarter to the {way}"),
            (1, _) => format!("Turned one side to the {way}"),
            (n, _) => format!("Turned {n} sides to the {way}"),
        }
    }

    /// What players see of the tiles. One that lies face down says only where.
    pub(super) fn shown_tiles(&self) -> Vec<Value> {
        let rows = self.kept.tiles.iter().map(|laid| {
            let cells = self.covers(laid).into_iter().map(|cell| {
                let grid = self.grid(&laid.layout).map_or(Grid::Squares, |row| row.0);
                let (column, row) = grid_from_cell(grid, cell);
                json!([column, row])
            });
            let mut row = json!({"id": laid.id, "layout": laid.layout, "face_down": !laid.revealed,
                "cells": cells.collect::<Vec<_>>()});
            if let Some(tile) = self.kind(&laid.tile).filter(|_| laid.revealed) {
                row["name"] = json!(self.tile_name(&laid.tile));
                row["turn"] = json!(laid.turn);
                let round = sides(tile.grid).len();
                let first = first_cell(tile.grid, laid);
                let ports = tile.ports.iter().map(|port| {
                    let side = (usize::from(port.side) + usize::from(laid.turn)) % round;
                    let cell = (port.cell.across, port.cell.down);
                    let (a, b) = turned(tile.grid, cell, laid.turn);
                    let (x, y) = grid_from_cell(tile.grid, (first.0 + a, first.1 + b));
                    json!({"side": side, "kind": port.kind, "cell": [x, y]})
                });
                row["ports"] = ports.collect();
                let spots = tile.spots.iter().map(|spot| {
                    let place = format!("{}/{}.{}", laid.layout, laid.id, spot.id);
                    json!({"place": place, "name": place_name(&self.board, &place)})
                });
                row["spots"] = spots.collect();
            }
            row
        });
        rows.collect()
    }
}
