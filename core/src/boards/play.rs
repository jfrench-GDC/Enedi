//! Boards in a game: who has which pieces, where they may go now, and what the
//! author's `board` steps say.
//!
//! A book lists its boards in `boards`. A table keeps what changed on each, by
//! the board's id: the pieces, the laid tiles and the changed crossings. A price
//! is in movement, which one move has so much of, or in one of the book's own
//! resources, which the character who moves pays.

use std::collections::{BTreeMap, BTreeSet};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::*;

/// The kind of price that is movement. Any other kind is a resource.
pub const MOVE: &str = "move";
/// What a `board` step can do.
pub const DOES: [&str; 12] = [
    "move", "put", "take", "become", "push", "jump", "crossing", "lay", "turn", "shift", "lift",
    "reveal",
];
/// What a `crossing` step can do to a crossing.
pub const OPENS: [&str; 3] = ["open", "close", "switch"];
/// The fields of a `board` step, after the ones every step has.
pub const STEP_KEYS: [&str; 25] = [
    "do", "board", "piece", "points", "spaces", "exact", "optional", "crossing", "open", "prompt",
    "whose", "from", "to", "into", "all", "toward", "over", "capture", "tile", "beside", "hidden",
    "area", "sees", "way", "trail",
];

/// What a move keeps under its name for later steps, and the kind of each.
pub const GIVES: [(&str, &str); 4] = [
    ("", "boolean"),
    (".place", "entity"),
    (".spent", "number"),
    (".spaces", "number"),
];

/// The answer under which a step keeps whose pieces it was about, so that later
/// steps can change something for those characters.
pub const OWNERS: &str = "theirs";

/// What a step keeps, and the kind of each part.
pub fn gives(step: &Value) -> &'static [(&'static str, &'static str)] {
    match step["do"].as_str() {
        Some("move") => &GIVES,
        Some("put" | "jump") => &GIVES[..2],
        Some("push" | "drive") => &[
            ("", "boolean"),
            (".place", "entity"),
            (".spaces", "number"),
            (".hit", "boolean"),
        ],
        Some("face" | "show" | "conceal" | "expose") => &GIVES[..1],
        Some("seek") => &GIVES[..2],
        Some("aim") => &[
            ("", "boolean"),
            (".place", "entity"),
            (".spaces", "number"),
            (".cover", "number"),
        ],
        Some("sweep") => &[("", "boolean"), (".place", "entity"), (".count", "number")],
        Some("lay" | "turn" | "shift" | "lift" | "reveal") => {
            &[("", "boolean"), (".touching", "number")]
        }
        Some("take" | "become") => &[("", "boolean"), (".count", "number")],
        _ => &GIVES[..1],
    }
}

/// A piece as a table keeps it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Token {
    pub id: String,
    /// The kind of piece in the book.
    pub stock: String,
    /// The character it belongs to. Empty when the table shares it.
    #[serde(default)]
    pub owner: String,
    /// Nowhere while it is off the board.
    #[serde(default)]
    pub at: Option<Position>,
    /// The side it was turned to. Without one it faces as it did at the start.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub facing: Option<u8>,
    /// Whether others can't see it. Without one it is as its kind is.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hidden: Option<bool>,
    /// The places it has been while it was hidden, up to where it stands.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub trail: Vec<String>,
}

/// What a table keeps of one board.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct Kept {
    pub pieces: Vec<Token>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tiles: Vec<Laid>,
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub crossings: BTreeMap<String, Change>,
    /// The characters who have been given their pieces.
    pub seats: Vec<String>,
    /// What each of them knows, on a board that hides something.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub known: BTreeMap<String, super::unseen::Known>,
    /// Whose copy this is, when it holds only what one seat may know.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub viewer: Option<String>,
}

/// One place a move may end, with the way there.
#[derive(Clone, Debug, PartialEq)]
pub struct Way {
    /// The place, with a number behind it when there is more than one way.
    pub id: String,
    pub label: String,
    pub arrival: Arrival,
}

/// Where a table keeps a board: under its own id, or, when every player has one,
/// under the id and the player.
pub fn key(board: &Board, actor: &str) -> String {
    match board.each {
        true => format!("{}@{actor}", board.id),
        false => board.id.clone(),
    }
}

/// A board as a table has it now.
pub struct Table {
    /// Where the table keeps it.
    pub key: String,
    pub board: Board,
    pub kept: Kept,
    pub(super) map: Map,
}

fn rows<'a>(node: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    node[key].as_array().into_iter().flatten()
}

/// Whether this book has a board.
pub fn used(document: &Value) -> bool {
    rows(document, "boards").next().is_some()
}

fn read(document: &Value, id: &str) -> Result<Board, String> {
    let row = rows(document, "boards").find(|row| row["id"] == id);
    let row = row.ok_or_else(|| "This book has no such board".to_string())?;
    Board::deserialize(row).map_err(|err| err.to_string())
}

/// Give every seat the pieces it starts with, where it has not had them yet.
/// `kept` is what the table saved, and may be nothing.
pub fn deal(document: &Value, kept: &Value, seats: &[String]) -> Value {
    let mut all = json!({});
    for row in rows(document, "boards") {
        let id = row["id"].as_str().unwrap_or("");
        // A board that cannot be read is refused when something uses it.
        let Ok(board) = Board::deserialize(row) else {
            all[id] = kept[id].clone();
            continue;
        };
        if board.each {
            for seat in seats {
                let key = key(&board, seat);
                all[&key] = json!(dealt(&board, &kept[&key], std::slice::from_ref(seat)));
            }
            continue;
        }
        all[id] = json!(dealt(&board, &kept[id], seats));
    }
    all
}

fn dealt(board: &Board, kept: &Value, seats: &[String]) -> Kept {
    let fresh = !kept.is_object();
    let mut table = Kept::deserialize(kept).unwrap_or_default();
    if fresh {
        table.tiles = board.laid.clone();
    }
    let before = table.pieces.len();
    for stock in &board.pieces {
        let owners: Vec<(usize, &str)> = match stock.owner {
            Owner::Table if fresh => vec![(0, "")],
            Owner::Table => vec![],
            Owner::Player => (seats.iter().enumerate())
                .filter(|(_, seat)| !table.seats.contains(seat))
                .map(|(at, seat)| (at, seat.as_str()))
                .collect(),
        };
        for (seat, owner) in owners {
            for n in 0..stock.each as usize {
                let turn = seat * stock.each as usize + n;
                let start = stock.start.get(turn % stock.start.len().max(1));
                table.pieces.push(Token {
                    id: format!("{}:{owner}:{}", stock.id, n + 1),
                    stock: stock.id.clone(),
                    owner: owner.into(),
                    at: start.cloned().map(Position::Place),
                    facing: None,
                    hidden: None,
                    trail: start
                        .filter(|_| stock.hidden)
                        .cloned()
                        .into_iter()
                        .collect(),
                });
            }
        }
    }
    for seat in seats {
        if !table.seats.contains(seat) {
            table.seats.push(seat.clone());
        }
    }
    let begun: Vec<String> = table.pieces.iter().map(|row| row.id.clone()).collect();
    if begun.len() != before {
        super::unseen::remember(board, &mut table);
    }
    table
}

/// `A` to `Z`, then `AA`, as on a spreadsheet.
fn letters(column: u64) -> String {
    let mut n = column;
    let mut out = Vec::new();
    while n > 0 {
        n -= 1;
        out.push((b'A' + (n % 26) as u8) as char);
        n /= 26;
    }
    out.iter().rev().collect()
}

/// What players call a place: its own name, or `B3` on a grid.
pub fn place_name(board: &Board, place: &str) -> String {
    let (layout, spot) = place.split_once('/').unwrap_or(("", place));
    let copy = board.copies.iter().find(|copy| copy.id == layout);
    let of = copy.map_or(layout, |copy| copy.of.as_str());
    let found = board.layouts.iter().find(|row| row.id == of);
    let named = found.and_then(|row| row.spots.iter().find(|row| row.id == spot));
    let cell = spot
        .split_once(',')
        .and_then(|(column, row)| Some((column.parse::<u64>().ok()?, row.parse::<u64>().ok()?)));
    // A tile that was laid in play is called after its kind.
    let on_tile = spot.split_once('.').map(|(id, on)| {
        let kind = id.rsplit_once('-').map_or(id, |(kind, _)| kind);
        let laid = board.laid.iter().find(|row| row.id == id);
        let kind = laid.map_or(kind, |row| row.tile.as_str());
        let tile = board.tiles.iter().find(|row| row.id == kind);
        let spot = tile.and_then(|tile| tile.spots.iter().find(|row| row.id == on));
        let on = spot.map_or(on, |row| or_id(&row.name, on));
        let n = id
            .rsplit_once('-')
            .map_or(String::new(), |(_, n)| format!(" {n}"));
        let n = if laid.is_some() { String::new() } else { n };
        format!("{on} on {}{n}", tile.map_or(id, |row| or_id(&row.name, id)))
    });
    let name = match (named, cell) {
        _ if on_tile.is_some() => on_tile.unwrap_or_default(),
        (Some(row), _) if !row.name.is_empty() => row.name.clone(),
        (_, Some((column, row))) => format!("{}{row}", letters(column)),
        _ => spot.to_string(),
    };
    if board.layouts.len() + board.copies.len() < 2 {
        return name;
    }
    let of = found.filter(|row| copy.is_none() && !row.name.is_empty());
    format!("{} {name}", of.map_or(layout, |row| row.name.as_str()))
}

fn or_id<'a>(name: &'a str, id: &'a str) -> &'a str {
    match name.trim().is_empty() {
        true => id,
        false => name,
    }
}

/// What a price says, such as `2 movement and 1 Coin`. `names` maps a resource
/// to what players call it.
pub fn price_words(price: &Price, names: &dyn Fn(&str) -> String) -> String {
    let mut some: Vec<(&String, &i64)> = price.iter().filter(|(_, n)| **n > 0).collect();
    some.sort_by_key(|(kind, _)| *kind != MOVE);
    let parts: Vec<String> = some
        .into_iter()
        .map(|(kind, n)| match kind.as_str() {
            MOVE => format!("{n} movement"),
            kind => format!("{n} {}", names(kind)),
        })
        .collect();
    match parts.is_empty() {
        true => "free".into(),
        false => parts.join(" and "),
    }
}

/// The board with everything that a game has on it.
pub(super) fn fresh_map(board: &Board, kept: &Kept) -> Result<Map, String> {
    let pieces = kept.pieces.iter().filter_map(|token| {
        let kind = board.pieces.iter().find(|row| row.id == token.stock)?;
        Some(Piece {
            id: token.id.clone(),
            at: token.at.clone()?,
            blocks: kind.blocks,
            blocks_sight: kind.blocks_sight,
            radius: 0,
            cover: kind.cover,
            tags: kind.tags.clone(),
        })
    });
    let live = Live {
        pieces: pieces.collect(),
        tiles: kept.tiles.clone(),
        crossings: kept.crossings.clone(),
    };
    Map::new(board, &live).map_err(|why| why[0].message.clone())
}

impl Table {
    /// Read one board of a book as a table has it, or `actor`'s own one when every
    /// player has one. `kept` holds every board.
    pub fn new(document: &Value, kept: &Value, id: &str, actor: &str) -> Result<Table, String> {
        let board = read(document, id)?;
        let key = key(&board, actor);
        let mut kept = Kept::deserialize(&kept[&key]).map_err(|err| err.to_string())?;
        let stock = |id: &str| board.pieces.iter().find(|row| row.id == id);
        // A kind that the book dropped is off the table.
        kept.pieces.retain(|token| stock(&token.stock).is_some());
        let map = fresh_map(&board, &kept)?;
        Ok(Table {
            key,
            board,
            kept,
            map,
        })
    }

    /// What this game has added to the board.
    pub(super) fn live(&self) -> Live {
        Live {
            pieces: self.map.all_pieces(),
            tiles: self.kept.tiles.clone(),
            crossings: self.kept.crossings.clone(),
        }
    }

    /// The pieces of one kind that a character may move.
    pub fn pieces(&self, stock: &str, actor: &str) -> Vec<&Token> {
        let own = |token: &&Token| token.owner.is_empty() || token.owner == actor;
        let rows = self.kept.pieces.iter().filter(|row| row.stock == stock);
        rows.filter(own).filter(|row| self.free(row)).collect()
    }

    pub(super) fn stock_name(&self, id: &str) -> String {
        let stock = self.board.pieces.iter().find(|row| row.id == id);
        or_id(stock.map_or("", |row| &row.name), id).to_string()
    }

    pub fn place_of(&self, token: &Token) -> String {
        match &token.at {
            Some(Position::Place(place)) => place_name(&self.board, place),
            Some(Position::Point { x, y, .. }) => format!("{x}, {y}"),
            None => "off the board".into(),
        }
    }

    /// Who is moving and what this move may use. `have` says how much of a
    /// resource its character can pay.
    pub fn mover(&self, token: &Token, limits: Limits, have: &dyn Fn(&str) -> i64) -> Mover {
        let kinds = self.map.kinds.iter().map(|kind| {
            let most = match kind.as_str() {
                MOVE => limits.points.unwrap_or(MAX_PRICE),
                kind => have(kind),
            };
            (kind.clone(), most.clamp(0, MAX_PRICE))
        });
        Mover {
            piece: Some(token.id.clone()),
            allowance: Some(kinds.collect()),
            steps: limits.steps.map(|n| n.clamp(0, MAX_PATH as i64) as u32),
            exact: limits.exact,
            ..Mover::default()
        }
    }

    /// Every place a piece may go now, and the ways there that differ.
    pub fn ways(
        &self,
        token: &Token,
        mover: &Mover,
        names: &dyn Fn(&str) -> String,
    ) -> Result<Vec<Way>, String> {
        let Some(at) = &token.at else {
            return Ok(vec![]);
        };
        let found = self.map.reach(mover, at).map_err(|why| why.message)?;
        // Nobody goes straight through ground that they have never seen.
        let known = |arrival: &&Arrival| !arrival.path.iter().any(|step| self.unknown(&step.to));
        let mut times: BTreeMap<&str, usize> = BTreeMap::new();
        for arrival in found.iter().filter(known) {
            *times.entry(&arrival.place).or_default() += 1;
        }
        let mut shown: BTreeMap<&str, usize> = BTreeMap::new();
        let ways = found.iter().filter(known).map(|arrival| {
            let place = arrival.place.as_str();
            let n = shown.entry(place).or_default();
            *n += 1;
            let id = match *n {
                1 => place.to_string(),
                n => format!("{place}#{n}"),
            };
            let mut label = place_name(&self.board, place);
            if times[place] > 1 {
                label += &format!(" by {}", self.route(arrival));
            }
            Way {
                id,
                label: format!("{label} · {}", price_words(&arrival.cost, names)),
                arrival: arrival.clone(),
            }
        });
        Ok(ways.collect())
    }

    /// The crossings with a name that a way uses, or the places it goes through.
    fn route(&self, arrival: &Arrival) -> String {
        let links = self.board.crossings();
        let crossed = arrival.path.iter().filter_map(|step| {
            let by = step.by.as_deref()?;
            let link = links.iter().find(|link| link.id == by)?;
            Some(crossing_name(&self.board, link))
        });
        let mut through: Vec<String> = crossed.collect();
        if through.is_empty() {
            let before = &arrival.path[..arrival.path.len().saturating_sub(1)];
            let names = before.iter().map(|step| place_name(&self.board, &step.to));
            through = names.collect();
        }
        match through.is_empty() {
            true => "the straight way".into(),
            false => through.join(", "),
        }
    }

    /// The rules a piece sets off by one step: the way it takes, and for the
    /// other three the place it leaves, enters or stops on.
    pub fn sets_off(&self, token: &Token, when: When, place: &str, by: Option<&str>) -> Vec<&str> {
        let spot = self
            .map
            .place(place)
            .ok()
            .map(|at| &self.map.places[at].spot);
        let links = self.board.crossings();
        let link = by.and_then(|by| links.iter().find(|link| link.id == by));
        let (id, tags) = match when {
            When::Crosses => (by, link.map(|link| &link.marks)),
            _ => (Some(place), spot.map(|spot| &spot.tags)),
        };
        let here = |row: &&Happening| {
            row.when == when
                && row.piece.as_ref().is_none_or(|piece| *piece == token.stock)
                && row.at.as_deref().is_none_or(|at| Some(at) == id)
                && (row.tag.as_ref()).is_none_or(|tag| tags.is_some_and(|tags| tags.contains(tag)))
        };
        let rows = self.board.happens.iter().filter(here);
        rows.map(|row| row.procedure.as_str()).collect()
    }

    pub fn token(&self, id: &str) -> Option<&Token> {
        self.kept.pieces.iter().find(|row| row.id == id)
    }

    /// Take one step of a way that was checked before, if it can still be taken.
    /// Returns where it led and what that step cost.
    pub fn take(
        &mut self,
        token: &str,
        mover: &Mover,
        step: &Step,
        (first, last): (bool, bool),
    ) -> Result<Arrival, String> {
        let row = self.token(token).ok_or("That piece is not on this board")?;
        let from = row.at.clone().ok_or("That piece is not on this board")?;
        let taken = self.map.cross(mover, &from, step, (first, last));
        let taken = taken.map_err(|why| why.message)?;
        self.put(token, Some(&taken.place));
        Ok(taken)
    }

    /// The pieces that a `put`, `take` or `become` step may be about now.
    pub fn chosen(
        &self,
        step: &Value,
        actor: &str,
        moved: Option<&str>,
        eval: super::pick::Eval,
    ) -> Result<Vec<&Token>, String> {
        let text = |key: &str| step[key].as_str().unwrap_or("");
        let off = json!({"off": true});
        let from = match (&step["from"], text("do")) {
            // A piece that is put somewhere comes from off the board, unless
            // the author says otherwise.
            (Value::Null, "put") => &off,
            (from, _) => from,
        };
        let from = super::pick::settle(from, eval)?;
        let found = self.picks(text("piece"), text("whose"), &from, actor, moved);
        let found = found.into_iter().filter(|token| self.free(token));
        let on = |token: &&Token| from.off || token.at.is_some();
        Ok(found.filter(on).collect())
    }

    /// Put a piece on a place, on top of what is there, or take it off the board.
    pub fn put(&mut self, token: &str, place: Option<&str>) {
        if let Some(at) = self.kept.pieces.iter().position(|row| row.id == token) {
            let mut row = self.kept.pieces.remove(at);
            row.at = place.map(|place| Position::Place(place.to_string()));
            self.kept.pieces.push(row);
        }
        self.track(token);
    }

    /// Turn a piece into another kind.
    pub fn change(&mut self, token: &str, into: &str) {
        let row = self.kept.pieces.iter_mut().find(|row| row.id == token);
        if let Some(row) = row {
            row.stock = into.to_string();
        }
    }

    /// Check every step of a way once more, in order.
    pub fn check(&self, token: &str, mover: &Mover, path: &[Step]) -> Result<Arrival, String> {
        let from = self.token(token).and_then(|row| row.at.clone());
        let from = from.ok_or("That piece is not on this board")?;
        self.map.walk(mover, &from, path).map_err(|why| why.message)
    }

    /// Open a crossing, close it, or whichever it is not.
    pub fn open(&mut self, id: &str, how: &str) -> Result<bool, String> {
        let links = self.board.crossings();
        let link = links.iter().find(|link| link.id == id);
        let link = link.ok_or("This board has no such crossing")?;
        let kept = self.kept.crossings.entry(id.to_string()).or_default();
        let open = match how {
            "open" => true,
            "close" => false,
            _ => !kept.open.unwrap_or(link.open),
        };
        kept.open = Some(open);
        Ok(open)
    }

    /// What players see of this board.
    fn shown(&self, names: &dyn Fn(&str) -> String) -> Value {
        let pieces = self.kept.pieces.iter().map(|token| {
            let stock = self.board.pieces.iter().find(|row| row.id == token.stock);
            let name = stock.map_or("", |row| or_id(&row.name, &row.id));
            let owner = names(&token.owner);
            json!({"id": token.id, "name": name, "owner": token.owner, "whose": owner,
                "at": token.at, "place": self.place_of(token), "facing": self.facing(token),
                "hidden": super::unseen::hidden(&self.board, token)})
        });
        let crossings = self.board.crossings();
        let crossings = crossings.iter().map(|link| {
            let change = self.kept.crossings.get(&link.id);
            let open = change.and_then(|row| row.open).unwrap_or(link.open);
            json!({"id": link.id, "name": crossing_name(&self.board, link), "from": link.from,
                "to": link.to, "open": open})
        });
        let copies = self.board.copies.iter().filter_map(|copy| {
            let of = self.board.layouts.iter().find(|row| row.id == copy.of)?;
            let (id, name) = (copy.id.clone(), String::new());
            Some(Layout {
                id,
                name,
                ..of.clone()
            })
        });
        let layouts = self.board.layouts.iter().cloned().chain(copies);
        let mut shown = json!({
            "id": self.board.id, "name": or_id(&self.board.name, &self.board.id),
            "layouts": layouts.collect::<Vec<_>>(), "pieces": pieces.collect::<Vec<_>>(),
            "crossings": crossings.collect::<Vec<_>>(), "tiles": self.shown_tiles(),
        });
        self.veil(&mut shown, names);
        shown
    }

    /// Whether a piece may stand there, with everything that is really there.
    pub fn may_stand(&self, token: &str, place: &str) -> bool {
        self.map.may_stand(token, place)
    }
}

/// How far one move may go.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Limits {
    /// The most movement it may spend.
    pub points: Option<i64>,
    /// The most crossings it may make, or exactly how many.
    pub steps: Option<i64>,
    pub exact: bool,
}

/// What players call a crossing: its name, or the two places that it joins.
pub fn crossing_name(board: &Board, link: &super::Link) -> String {
    if !link.name.trim().is_empty() {
        return link.name.clone();
    }
    let (from, to) = (place_name(board, &link.from), place_name(board, &link.to));
    format!("the crossing from {from} to {to}")
}

/// What a step's piece or crossing is called.
pub fn part_name(document: &Value, step: &Value, key: &str) -> String {
    let id = step[key].as_str().unwrap_or("");
    let row = rows(document, "boards").find(|row| row["id"] == step["board"]);
    let board = row.and_then(|row| serde_json::from_value::<Board>(row.clone()).ok());
    let found = board.and_then(|board| match key {
        "piece" | "into" => {
            let stock = board.pieces.iter().find(|stock| stock.id == id)?;
            Some(or_id(&stock.name, id).to_string())
        }
        _ => {
            let links = board.crossings();
            Some(crossing_name(
                &board,
                links.iter().find(|link| link.id == id)?,
            ))
        }
    });
    found.unwrap_or_else(|| id.to_string())
}

/// The regions of a board, as things that a rule can look at one by one.
pub fn regions(document: &Value, id: &str) -> Vec<Value> {
    let found = read(document, id).map_or_else(|_| vec![], |board| board.all_regions());
    let thing = |row: &Region| {
        let label = or_id(&row.name, &row.id);
        json!({"id": row.id, "value": row.id, "label": label, "kind": "region", "worth": row.worth})
    };
    found.iter().map(thing).collect()
}

/// What a step's board is called.
pub fn name(document: &Value, step: &Value) -> String {
    let id = step["board"].as_str().unwrap_or("");
    let row = rows(document, "boards").find(|row| row["id"] == id);
    or_id(row.and_then(|row| row["name"].as_str()).unwrap_or(""), id).to_string()
}

/// What players call a resource.
pub fn resource_name(resources: &Value, id: &str) -> String {
    let row = match resources {
        Value::Array(rows) => rows.iter().find(|row| row["id"] == id),
        rows => rows.get(id),
    };
    let label = row.and_then(|row| row["label"].as_str()).unwrap_or("");
    or_id(label, id).to_string()
}

/// What a table calls a character.
pub fn seat_name(view: &Value, seat: &str) -> String {
    let mut seats = rows(view, "seats").chain(rows(view, "scene_actors"));
    let row = seats.find(|row| row["id"] == seat);
    let name = row.and_then(|row| row["name"].as_str());
    name.unwrap_or(seat).to_string()
}

/// The boards on a seat's own screen.
pub fn shown(view: &Value) -> Option<Value> {
    if !used(view) {
        return None;
    }
    let name = |seat: &str| seat_name(view, seat);
    let kept = &view["on_boards"];
    let mut boards = Vec::new();
    for row in rows(view, "boards") {
        let id = row["id"].as_str().unwrap_or("");
        // One for the table, or one for each player who has been given theirs.
        let own = format!("{id}@");
        let seats: Vec<&str> = match row["each"] == true {
            true => (kept.as_object().into_iter().flatten())
                .filter_map(|(key, _)| key.strip_prefix(&own))
                .collect(),
            false => vec![""],
        };
        for seat in seats {
            if let Ok(table) = Table::new(view, kept, id, seat) {
                let mut shown = table.shown(&name);
                if !seat.is_empty() {
                    let called = shown["name"].as_str().unwrap_or("");
                    shown["name"] = json!(format!("{}: {called}", name(seat)));
                    shown["id"] = json!(table.key);
                    shown["owner"] = json!(seat);
                }
                boards.push(shown);
            }
        }
    }
    Some(Value::Array(boards))
}

/// Why an action that begins with a move can do nothing now. It says nothing
/// when that hangs on something the action works out first.
pub fn stuck(
    view: &Value,
    actor: &str,
    row: &Value,
    eval: &dyn Fn(&Value) -> Option<Value>,
) -> Option<String> {
    let step = rows(row, "steps").find(|step| step["op"] != "set")?;
    if step["op"] != "board" || step["optional"] == true {
        return None;
    }
    match step["do"].as_str() {
        Some("move") => {}
        Some(
            "put" | "take" | "become" | "push" | "jump" | "face" | "aim" | "drive" | "show"
            | "conceal" | "expose",
        ) => return idle(view, actor, step, eval),
        Some(does) if super::tiles::DOES.contains(&does) => {
            return no_tile(view, actor, step, eval)
        }
        _ => return None,
    }
    let table = Table::new(view, &view["on_boards"], step["board"].as_str()?, actor).ok()?;
    let eval = |node: &Value| eval(node).and_then(|value| super::pick::whole(&value).ok());
    let limit = |key: &str| match &step[key] {
        Value::Null => Some(None),
        node => eval(node).map(Some),
    };
    let limits = Limits {
        points: limit("points")?,
        steps: limit("spaces")?,
        exact: step["exact"] == true,
    };
    let have = |id: &str| {
        let min = view["resources"][id]["min"].as_i64().unwrap_or(0);
        crate::offers::amount(view, id, actor) - min
    };
    let pieces = table.pieces(step["piece"].as_str()?, actor);
    let open = pieces.iter().any(|token| {
        let mover = table.mover(token, limits, &have);
        // A search that is refused is refused again, in words, when it is tried.
        (table.ways(token, &mover, &|id| id.into())).map_or(true, |ways| !ways.is_empty())
    });
    (!open).then(|| "There is nowhere to go".into())
}

/// Why a step that puts, takes or changes pieces can do nothing now.
fn idle(
    view: &Value,
    actor: &str,
    step: &Value,
    eval: &dyn Fn(&Value) -> Option<Value>,
) -> Option<String> {
    let table = Table::new(view, &view["on_boards"], step["board"].as_str()?, actor).ok()?;
    let mut number = |node: &Value| eval(node).ok_or_else(String::new);
    let tokens = table.chosen(step, actor, None, &mut number).ok()?;
    if tokens.is_empty() {
        return Some("There is no piece for this".into());
    }
    if !matches!(step["do"].as_str(), Some("put" | "jump")) {
        return None;
    }
    let mut none = true;
    for token in &tokens {
        let spots = table.ends(step, token, actor, None, &mut number).ok()?;
        none &= spots.is_empty();
    }
    none.then(|| "There is nowhere for it to go".into())
}

/// Why a step about tiles can do nothing now.
fn no_tile(
    view: &Value,
    actor: &str,
    step: &Value,
    eval: &dyn Fn(&Value) -> Option<Value>,
) -> Option<String> {
    let table = Table::new(view, &view["on_boards"], step["board"].as_str()?, actor).ok()?;
    let mut eval = |node: &Value| eval(node).ok_or_else(String::new);
    let tiles = match step["do"] == "lay" {
        // A tile that is drawn first is not known yet.
        true => vec![table.fresh_tile(step["tile"].as_str()?, false)],
        false => table.tiles(step, actor, None, &mut eval).ok()?,
    };
    if tiles.is_empty() {
        return Some("There is no tile for this".into());
    }
    for tile in tiles {
        let lifts = step["do"] == "lift";
        let ways = || table.lies(step, &tile, actor, None, &mut eval);
        if lifts || !{ ways }().ok()?.is_empty() {
            return None;
        }
    }
    Some("There is nowhere for the tile to go".into())
}

type Faults = Vec<(String, String)>;

/// What is wrong with the boards an author wrote, and where.
pub fn faults(document: &Value) -> Faults {
    let mut out = Faults::new();
    let Some(boards) = document["boards"].as_array() else {
        if document
            .get("boards")
            .is_some_and(|boards| !boards.is_null())
        {
            out.push(("boards".into(), "list the boards of this book".into()));
        }
        return out;
    };
    let procedures: BTreeSet<&str> = rows(document, "procedures")
        .filter_map(|row| row["id"].as_str())
        .collect();
    let resources: BTreeSet<&str> = rows(document, "resources")
        .filter_map(|row| row["id"].as_str())
        .collect();
    let mut seen = BTreeSet::new();
    for (index, row) in boards.iter().enumerate() {
        let at = format!("boards.{index}");
        let board = match Board::deserialize(row) {
            Ok(board) => board,
            Err(err) => {
                out.push((at, err.to_string()));
                continue;
            }
        };
        if !seen.insert(board.id.clone()) {
            out.push((format!("{at}.id"), "two boards have this id".into()));
        }
        let map = match Map::new(&board, &board.start()) {
            Ok(map) => map,
            Err(why) => {
                let rows = why.into_iter().map(|why| {
                    let path = why.path.replace("/live/tiles", "/laid").replace('/', ".");
                    (format!("{at}{path}"), why.message)
                });
                out.extend(rows);
                continue;
            }
        };
        for kind in &map.kinds {
            let text = match (kind == MOVE, resources.contains(kind.as_str())) {
                (true, true) => {
                    "a resource cannot be called move here, because a price in move is movement"
                        .into()
                }
                (false, false) => format!(
                    "a price is in movement or in a resource of this book, and {kind} is neither"
                ),
                _ => continue,
            };
            out.push((at.clone(), text));
        }
        for (n, row) in board.happens.iter().enumerate() {
            let at = format!("{at}.happens.{n}");
            let mut wrong = |field: &str, text: &str| {
                out.push((format!("{at}.{field}"), text.into()));
            };
            let links = board.crossings();
            let found = row.at.as_ref().is_none_or(|id| match row.when {
                When::Crosses => links.iter().any(|link| link.id == *id),
                _ => map.place(id).is_ok(),
            });
            if !found {
                let text = match row.when {
                    When::Crosses => "choose a crossing of this board",
                    _ => "choose a place that is on this board",
                };
                wrong("at", text);
            }
            let stocks = || board.pieces.iter().map(|stock| &stock.id);
            if (row.piece.as_ref()).is_some_and(|piece| !stocks().any(|id| id == piece)) {
                wrong("piece", "choose a piece of this board");
            }
            if !procedures.contains(row.procedure.as_str()) {
                wrong("procedure", "choose the rule that runs");
            }
        }
        let mut kinds = BTreeSet::new();
        for (n, stock) in board.pieces.iter().enumerate() {
            let at = format!("{at}.pieces.{n}");
            if stock.id.trim().is_empty() || stock.id.contains(':') || !kinds.insert(&stock.id) {
                let text = "each kind of piece needs an id of its own, without a colon";
                out.push((format!("{at}.id"), text.into()));
            }
            if !(1..=100).contains(&stock.each) {
                let text = "a player or the table has 1 to 100 of a piece";
                out.push((format!("{at}.each"), text.into()));
            }
            for (i, place) in stock.start.iter().enumerate() {
                if map.place(place).is_err() {
                    let text = "choose a place that is on this board";
                    out.push((format!("{at}.start.{i}"), text.into()));
                }
            }
        }
    }
    out
}

/// What is wrong with the steps that use a board, and where.
pub fn step_faults(document: &Value) -> Faults {
    fn walk(document: &Value, steps: &Value, path: &str, out: &mut Faults) {
        for (index, step) in steps.as_array().into_iter().flatten().enumerate() {
            let at = format!("{path}.{index}");
            if step["op"] == "board" {
                let found = step_fault(document, step).into_iter();
                out.extend(found.map(|(field, text)| (format!("{at}.{field}"), text.into())));
            }
            for key in ["steps", "then", "else"] {
                walk(document, &step[key], &format!("{at}.{key}"), out);
            }
        }
    }
    fn counts(document: &Value, node: &Value, path: &str, out: &mut Faults) {
        match node {
            Value::Array(rows) => {
                for (at, row) in rows.iter().enumerate() {
                    counts(document, row, &format!("{path}.{at}"), out);
                }
            }
            Value::Object(map) if !map.contains_key("lit") => {
                for (key, row) in map {
                    let path = format!("{path}.{key}");
                    if key == "pieces" && row.is_object() {
                        let text = super::pick::count_fault(document, row);
                        out.extend(text.map(|text| (path.clone(), text.into())));
                    }
                    counts(document, row, &path, out);
                }
            }
            _ => {}
        }
    }
    let mut out = Faults::new();
    for row in rows(document, "procedures") {
        let id = row["id"].as_str().unwrap_or("?");
        counts(document, row, &format!("procedures.{id}"), &mut out);
        let path = format!("procedures.{}.steps", row["id"].as_str().unwrap_or("?"));
        walk(document, &row["steps"], &path, &mut out);
    }
    out
}

/// What is wrong with one `board` step: the field, and why.
fn step_fault(document: &Value, step: &Value) -> Vec<(&'static str, &'static str)> {
    let mut out = Vec::new();
    let board = rows(document, "boards").find(|row| row["id"] == step["board"]);
    let Some(board) = board.filter(|_| step["board"].is_string()) else {
        out.push(("board", "choose a board from the Boards page"));
        return out;
    };
    let has = |list: &str, key: &str| {
        let id = &step[key];
        id.is_string() && rows(board, list).any(|row| row["id"] == *id)
    };
    let places = |key: &'static str, out: &mut Vec<_>| {
        let text = match Board::deserialize(board) {
            Ok(board) => super::pick::fault(&board, &step[key]),
            Err(_) => None,
        };
        out.extend(text.map(|text| (key, text)));
    };
    let known = |key: &str| step[key].is_null() || has("pieces", key);
    match step["do"].as_str() {
        Some(
            does @ ("put" | "take" | "become" | "push" | "jump" | "face" | "aim" | "sweep"
            | "drive" | "show" | "conceal" | "expose" | "seek"),
        ) => {
            out.extend(super::aim::faults(board, step));
            out.extend(super::unseen::faults(step));
            if !known("piece") || (does == "put" && step["piece"].is_null()) {
                out.push(("piece", "choose a piece of this board"));
            }
            let whose = step["whose"].as_str().unwrap_or("own");
            if !super::pick::WHOSE.contains(&whose) {
                out.push(("whose", "choose whose pieces these are"));
            }
            places("from", &mut out);
            if matches!(does, "put" | "sweep" | "seek") {
                places("to", &mut out);
                if step["to"]["off"] == true {
                    out.push(("to", "take a piece away to have it off the board"));
                }
            }
            if does == "push" && step["spaces"].is_null() {
                out.push(("spaces", "say how many places it is pushed"));
            }
            let over = step["over"].as_str().unwrap_or("anyone");
            if !super::pick::WHOSE.contains(&over) {
                out.push(("over", "choose whose pieces it can jump over"));
            }
            if does == "become" && !has("pieces", "into") {
                out.push(("into", "choose what it turns into"));
            }
        }
        Some(does) if super::tiles::DOES.contains(&does) => {
            let tile = &step["tile"];
            let named = tile.is_string() && has("tiles", "tile");
            if !(named || (tile.is_null() && does != "lay") || (tile.is_object() && does == "lay"))
            {
                out.push(("tile", "choose a tile of this board"));
            }
            if rows(board, "tiles").next().is_none() {
                out.push(("board", "add a tile to this board first"));
            }
            places("from", &mut out);
            places("beside", &mut out);
        }
        Some("move") => {
            if !has("pieces", "piece") {
                out.push(("piece", "choose which piece moves"));
            }
            if step["exact"] == true && step["spaces"].is_null() {
                out.push(("exact", "say exactly how many spaces"));
            }
        }
        Some("crossing") => {
            let links = Board::deserialize(board).map(|board| board.crossings());
            let known = |id: &str| links.iter().flatten().any(|link| link.id == id);
            if !step["crossing"].as_str().is_some_and(known) {
                out.push(("crossing", "choose a crossing of this board"));
            }
            if !step["open"]
                .as_str()
                .is_some_and(|how| OPENS.contains(&how))
            {
                out.push(("open", "say whether the crossing opens or closes"));
            }
        }
        _ => out.push(("do", "choose what happens on the board")),
    }
    out
}
