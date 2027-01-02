//! What one seat can't see of a board: pieces that hide, pieces and ground out of
//! sight, and the boards of others. Every answer for a seat is worked out from
//! [`seen`], so nothing it leaves out can show in an offer, a count or a refusal.

use std::collections::{BTreeMap, BTreeSet};

use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::play::{fresh_map, place_name, Kept, Table, Token};
use super::*;

/// What a `board` step can do with what is hidden.
pub const DOES: [&str; 4] = ["show", "conceal", "expose", "seek"];
/// The places a hidden piece has been, at most.
const LONGEST_TRAIL: usize = 200;

/// Every player sees only what is in sight of their own pieces.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Sighted {
    /// How many places away a piece sees. 0 is as far as nothing blocks it.
    pub range: u32,
    /// Ground that a player has never seen stays unknown to them.
    pub ground: bool,
}

/// What one seat knows of a board beyond what it sees now.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Known {
    /// The places it sees now.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub lit: BTreeSet<String>,
    /// Every place it has seen.
    #[serde(skip_serializing_if = "BTreeSet::is_empty")]
    pub places: BTreeSet<String>,
    /// Pieces that it saw once, by their ids.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub pieces: BTreeMap<String, Glimpse>,
}

/// A piece as a seat last saw it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Glimpse {
    pub stock: String,
    pub owner: String,
    pub at: Position,
    /// Where it was before that, the latest first, as far as it was shown.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub before: Vec<String>,
}

fn stock<'a>(board: &'a Board, token: &Token) -> Option<&'a Stock> {
    board.pieces.iter().find(|row| row.id == token.stock)
}

/// Whether others can't see this piece at all now.
pub fn hidden(board: &Board, token: &Token) -> bool {
    token
        .hidden
        .unwrap_or_else(|| stock(board, token).is_some_and(|row| row.hidden))
}

/// Whether any seat may see less of this board than another.
pub fn hides(board: &Board, kept: &Kept) -> bool {
    board.sight.is_some()
        || board.secret
        || board.pieces.iter().any(|row| row.hidden)
        || kept.pieces.iter().any(|row| row.hidden == Some(true))
}

/// Whether a seat sees a piece where it stands.
fn sees(board: &Board, token: &Token, seat: &str, lit: &BTreeSet<String>) -> bool {
    token.owner == seat
        || (!hidden(board, token)
            && match &token.at {
                Some(Position::Place(place)) => board.sight.is_none() || lit.contains(place),
                _ => true,
            })
}

/// Keep for every seat what it sees now, before anything moves on.
pub fn remember(board: &Board, kept: &mut Kept) {
    if !hides(board, kept) {
        return;
    }
    let map = (board.sight.as_ref()).and_then(|sight| Some((sight, fresh_map(board, kept).ok()?)));
    for seat in kept.seats.clone() {
        let mut known = kept.known.remove(&seat).unwrap_or_default();
        let before = std::mem::take(&mut known.lit);
        if let Some((sight, map)) = &map {
            known.lit = lit(sight, map, kept, &seat);
            if sight.ground {
                known.places.extend(known.lit.iter().cloned());
            }
        }
        for token in &kept.pieces {
            let there = match &token.at {
                Some(at @ Position::Place(_)) => at,
                _ => {
                    // Everyone knows when a piece that does not hide is gone.
                    if !hidden(board, token) {
                        known.pieces.remove(&token.id);
                    }
                    continue;
                }
            };
            let seen = sees(board, token, &seat, &known.lit);
            if seen && token.owner != seat && board.sight.is_some() {
                let glimpse = glimpse(token, there, 0);
                known.pieces.insert(token.id.clone(), glimpse);
            } else if !seen && !hidden(board, token) {
                // The seat comes back to where it last saw the piece, and it is
                // gone. A piece that slips out of sight is remembered there.
                let own = |at: &Position| {
                    let mut all = kept.pieces.iter().filter(|row| row.owner == seat);
                    all.any(|row| row.at.as_ref() == Some(at))
                };
                let gone = known.pieces.get(&token.id).is_some_and(|row| {
                    let again = matches!(&row.at, Position::Place(place)
                        if known.lit.contains(place) && !before.contains(place));
                    again || own(&row.at)
                });
                if gone {
                    known.pieces.remove(&token.id);
                }
            }
        }
        if known != Known::default() {
            kept.known.insert(seat, known);
        }
    }
}

fn glimpse(token: &Token, at: &Position, before: usize) -> Glimpse {
    // The last of its trail is where it stands.
    let trail = token.trail.iter().rev().skip(1);
    Glimpse {
        stock: token.stock.clone(),
        owner: token.owner.clone(),
        at: at.clone(),
        before: trail.take(before).cloned().collect(),
    }
}

/// The places in sight of a seat's own pieces.
fn lit(sight: &Sighted, map: &Map, kept: &Kept, seat: &str) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    let own = kept.pieces.iter().filter(|token| token.owner == seat);
    for from in own.filter_map(|token| token.at.as_ref()) {
        for place in map.places() {
            let to = Position::Place(place.to_string());
            let near = || {
                let metrics = [Metric::Diagonals, Metric::Crossings];
                let mut far = (metrics.iter())
                    .filter_map(|metric| map.distance(*metric, from, &to).ok().flatten());
                far.next().is_some_and(|far| far <= i64::from(sight.range))
            };
            let clear = || *from == to || matches!(map.sight(from, &to), Ok(Sight::Clear));
            if !found.contains(place) && (sight.range == 0 || near()) && clear() {
                found.insert(place.to_string());
            }
        }
    }
    found
}

/// The boards as one seat knows them. Pieces it can't see are not there at all,
/// and it keeps only its own memory.
pub fn seen(document: &Value, kept: &Value, seat: &str) -> Value {
    let mut all = kept.clone();
    let Some(rows) = all.as_object_mut() else {
        return all;
    };
    rows.retain(|key, row| {
        let (id, own) = key.split_once('@').unwrap_or((key, seat));
        let mut boards = document["boards"].as_array().into_iter().flatten();
        let board = boards
            .find(|board| board["id"] == id)
            .and_then(|board| Board::deserialize(board).ok());
        let Some(board) = board else {
            return true;
        };
        if board.secret && own != seat {
            return false;
        }
        let Ok(mut held) = Kept::deserialize(&*row) else {
            return true;
        };
        if hides(&board, &held) {
            let known = held.known.remove(seat).unwrap_or_default();
            held.pieces
                .retain(|token| sees(&board, token, seat, &known.lit));
            held.known = BTreeMap::from([(seat.to_string(), known)]);
            held.viewer = Some(seat.to_string());
            *row = json!(held);
        }
        true
    });
    all
}

/// Take out of a player's copy of the game what only the rules need: whole boards,
/// the way a piece is on, and what a step on a board that hides something kept for
/// its own player. The player's screen gets its boards from the offers.
pub fn hide(value: &mut Value, seat: &str) {
    match value {
        Value::Object(map) => {
            if map.get("boards").is_some_and(Value::is_object) {
                map.remove("boards");
            }
            for key in ["board_piece", "board_area", "board_tile", "walk"] {
                map.remove(key);
            }
            let held = map.get("locals_meta").and_then(Value::as_object);
            let secret: Vec<String> = (held.into_iter().flatten())
                .filter(|(_, row)| row["visibility"] == OWNER && row["owner"] != seat)
                .map(|(name, _)| name.clone())
                .collect();
            for part in ["locals", "locals_meta"] {
                if let Some(rows) = map.get_mut(part).and_then(Value::as_object_mut) {
                    rows.retain(|name, _| !secret.contains(name));
                }
            }
            for key in ["pause", "waiting"] {
                let pause = map.get_mut(key).filter(|pause| pause["board"].is_string());
                if let Some(pause) = pause.filter(|pause| pause["recipient"] != seat) {
                    for field in ["options", "handles"] {
                        pause[field] = json!([]);
                    }
                }
            }
            map.values_mut().for_each(|child| hide(child, seat));
        }
        Value::Array(rows) => rows.iter_mut().for_each(|row| hide(row, seat)),
        _ => {}
    }
}

/// How a step marks a result that only its own player may read.
pub const OWNER: &str = "owner";

impl Kept {
    /// What the seat that looks at this copy knows, if it may not know all.
    fn eyes(&self) -> Option<&Known> {
        self.known.get(self.viewer.as_ref()?)
    }
}

impl Table {
    pub fn hides(&self) -> bool {
        hides(&self.board, &self.kept)
    }

    /// Whether the seat that looks has never seen this place.
    pub(super) fn unknown(&self, place: &str) -> bool {
        let ground = self.board.sight.as_ref().is_some_and(|sight| sight.ground);
        ground && (self.kept.eyes()).is_some_and(|known| !known.places.contains(place))
    }

    /// Note where a hidden piece goes.
    pub(super) fn track(&mut self, token: &str) {
        let Some(at) = self.kept.pieces.iter().position(|row| row.id == token) else {
            return;
        };
        if !hidden(&self.board, &self.kept.pieces[at]) {
            return;
        }
        let row = &mut self.kept.pieces[at];
        if let Some(Position::Place(place)) = &row.at {
            if row.trail.last() != Some(place) {
                row.trail.push(place.clone());
            }
            if row.trail.len() > LONGEST_TRAIL {
                row.trail.remove(0);
            }
        }
    }

    /// Let every seat, or one, know where a piece stands now, and the places it
    /// was before.
    pub fn show(&mut self, token: &str, before: usize, to: Option<&str>) {
        let Some(token) = self.token(token).cloned() else {
            return;
        };
        let Some(at @ Position::Place(_)) = &token.at else {
            return;
        };
        let shown = glimpse(&token, at, before);
        for seat in self.kept.seats.clone() {
            if seat != token.owner && to.is_none_or(|to| to == seat) {
                let known = self.kept.known.entry(seat).or_default();
                known.pieces.insert(token.id.clone(), shown.clone());
            }
        }
    }

    /// Hide a piece from the others, or stop hiding it. Its trail starts anew.
    pub fn conceal(&mut self, token: &str, hide: bool) {
        let open = self
            .token(token)
            .is_some_and(|row| !hidden(&self.board, row));
        if hide && open && self.board.sight.is_none() {
            // Everyone saw where it went into hiding.
            self.show(token, 0, None);
        }
        let row = self.kept.pieces.iter_mut().find(|row| row.id == token);
        if let Some(row) = row {
            row.hidden = Some(hide);
            row.trail.clear();
        }
        self.track(token);
        if !hide {
            for known in self.kept.known.values_mut() {
                known.pieces.remove(token);
            }
        }
    }

    /// The pieces that someone who looks at this place finds, or those that were
    /// ever there.
    pub fn found(&self, step: &Value, place: &str, actor: &str) -> Vec<&Token> {
        let text = |key: &str| step[key].as_str().unwrap_or("");
        let any = super::pick::Where::default();
        let all = self.picks(text("piece"), text("whose"), &any, actor, None);
        let here = |token: &&Token| {
            matches!(&token.at, Some(Position::Place(at)) if at == place)
                || (step["trail"] == true && token.trail.iter().any(|at| at == place))
        };
        all.into_iter().filter(here).collect()
    }

    /// Add to a board on a screen what its seat only remembers, and take out what
    /// it never saw.
    pub(super) fn veil(&self, shown: &mut Value, names: &dyn Fn(&str) -> String) {
        let Some(known) = self.kept.eyes() else {
            return;
        };
        let called = |place: &String| place_name(&self.board, place);
        let gone = (known.pieces.iter()).filter(|(id, _)| self.token(id).is_none());
        let ghosts = gone.filter_map(|(id, row)| {
            let Position::Place(place) = &row.at else {
                return None;
            };
            Some(
                json!({"id": id, "name": self.stock_name(&row.stock), "owner": row.owner,
                "whose": names(&row.owner), "at": place, "place": called(place),
                "before": row.before, "way": row.before.iter().map(called).collect::<Vec<_>>()}),
            )
        });
        shown["last_seen"] = ghosts.collect();
        if self.board.sight.is_none() {
            return;
        }
        let dark = self
            .map
            .places()
            .filter(|place| !known.lit.contains(*place));
        let (unknown, dark): (Vec<&str>, Vec<&str>) = dark.partition(|place| self.unknown(place));
        if !unknown.is_empty() {
            self.strip(shown, &unknown);
        }
        shown["unseen"] = json!(dark);
    }

    /// Leave nothing of places that the seat never saw but the empty cells.
    fn strip(&self, shown: &mut Value, unknown: &[&str]) {
        let out = |place: &Value| unknown.iter().any(|id| *place == **id);
        let mut cells: Vec<&str> = Vec::new();
        for layout in shown["layouts"].as_array_mut().into_iter().flatten() {
            let id = layout["id"].as_str().unwrap_or("").to_string();
            let hides = |spot: &Value| {
                let spot = spot.as_str().unwrap_or("");
                out(&json!(format!("{id}/{spot}")))
            };
            if let Some(rows) = layout.get_mut("spots").and_then(Value::as_array_mut) {
                rows.retain(|row| !hides(&row["id"]));
            }
            let lanes = layout["shape"].get_mut("lanes");
            if let Some(rows) = lanes.and_then(Value::as_array_mut) {
                rows.retain(|row| {
                    let spots = row["spots"].as_array().into_iter().flatten();
                    !{ spots }.any(hides)
                });
            } else if layout["shape"]["kind"] != "tiles" {
                let own = |place: &&&str| place.split('/').next() == Some(&*id);
                cells.extend(unknown.iter().filter(own));
            }
        }
        let crossings = shown.get_mut("crossings").and_then(Value::as_array_mut);
        if let Some(rows) = crossings {
            rows.retain(|row| !out(&row["from"]) && !out(&row["to"]));
        }
        if let Some(rows) = shown.get_mut("tiles").and_then(Value::as_array_mut) {
            rows.retain(|row| {
                let mut spots = row["spots"].as_array().into_iter().flatten().peekable();
                spots.peek().is_none() || spots.any(|spot| !out(&spot["place"]))
            });
        }
        shown["unknown"] = json!(cells);
    }
}

/// What is wrong with a step that shows or hides something.
pub(super) fn faults(step: &Value) -> Vec<(&'static str, &'static str)> {
    let mut out = Vec::new();
    if step["do"] == "seek" && step["to"]["off"] == true {
        out.push(("to", "choose where a player can look"));
    }
    out
}
