//! Which pieces and places a rule means, such as `another player's piece in the
//! harbour` or `an empty place next to the one that just moved`.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::aim::{Anchor, Arc};
use super::play::{Table, Token};
use super::*;

/// Whose pieces a rule means, seen from the character who acts.
pub const WHOSE: [&str; 4] = ["own", "others", "anyone", "table"];
/// In a count, the pieces of the character that the rule is looking at.
pub const EACH: &str = "each";

/// Works out an expression of the book.
pub type Eval<'a> = &'a mut dyn FnMut(&Value) -> Result<Value, String>;

/// A whole number that an expression gave.
pub fn whole(value: &Value) -> Result<i64, String> {
    value
        .as_i64()
        .or_else(|| value.as_f64().map(|n| n as i64))
        .ok_or_else(|| "how far is a number".to_string())
}

/// Where a piece or a place is. Everything that is said has to hold.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Where {
    /// Exactly this place.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    /// A place with this tag. In a book it may be worked out, and a number then
    /// means the tag that is written the same.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub region: Option<String>,
    /// A place on this laid tile. In a book it is `last`, the tile that this
    /// action last laid, turned or moved.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tile: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub near: Option<Near>,
    /// A place in the area that this action last swept. In a book it is `last`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub area: Option<Vec<String>>,
    /// A place whose row, column, region or neighbours hold none of the acting
    /// character's own pieces yet.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub alone: Option<Alone>,
    /// A place with nothing on it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub empty: bool,
    /// Not on the board at all. Nothing else can be said with it.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub off: bool,
}

/// Within reach of a piece.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Near {
    /// Any of the acting character's own pieces of this kind. Without it, the
    /// piece that this action last moved, or that set this rule off.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub of: Option<String>,
    /// How many steps away at least and at most. 0 is the same place. In a book
    /// either may be worked out.
    pub least: i64,
    pub most: i64,
    /// Count cells as if no way between them were shut.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub through: bool,
    /// Nothing may block the line between the two.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub sees: bool,
    /// Only this way from the piece that is counted from.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub arc: Option<Arc>,
    /// Only a piece that has the one counted from in this arc of its own, such as
    /// one that is taken from the back.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub flank: Option<Arc>,
}

/// What a place may not share with a piece that is already there.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Alone {
    pub within: Within,
    /// Only this kind of piece counts.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub piece: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(rename_all = "snake_case")]
pub enum Within {
    Row,
    Column,
    Region,
    /// The places one step away.
    Next,
}

/// Work out what a book's `where` leaves to play, and read it.
pub fn settle(node: &Value, eval: Eval) -> Result<Where, String> {
    let mut node = node.clone();
    if node.is_null() {
        return Ok(Where::default());
    }
    if node["area"].is_string() {
        // Nothing was swept yet.
        node["area"] = json!([]);
    }
    for key in ["least", "most"] {
        if node["near"][key].is_object() {
            node["near"][key] = json!(whole(&eval(&node["near"][key])?)?);
        }
    }
    for key in ["tag", "region"] {
        if node[key].is_object() {
            let found = eval(&node[key])?;
            let words = found.as_str().map(str::to_string);
            node[key] = json!(words.unwrap_or_else(|| found.to_string()));
        }
    }
    Where::deserialize(node).map_err(|err| err.to_string())
}

/// The numbers in a book's `where` that are worked out when it is read.
pub fn numbers(node: &Value) -> impl Iterator<Item = (&'static str, &Value)> {
    let near = &node["near"];
    let each = ["least", "most"]
        .into_iter()
        .map(move |key| (key, &near[key]));
    each.filter(|(_, node)| node.is_object())
}

/// The tag and the region of a book's `where`, when play works them out.
pub fn named_later(node: &Value) -> impl Iterator<Item = (&'static str, &Value)> {
    let each = ["tag", "region"]
        .into_iter()
        .map(move |key| (key, &node[key]));
    each.filter(|(_, node)| node.is_object())
}

/// What is wrong with a `where` in a book, if anything.
pub fn fault(board: &Board, node: &Value) -> Option<&'static str> {
    let Ok(said) = settle(node, &mut |_| Ok(json!(0))) else {
        return Some("say where with the choices of the board page");
    };
    let map = Map::new(board, &board.start()).ok()?;
    if let Some(text) = super::aim::arc_fault(board, &said) {
        return Some(text);
    }
    let stock = |id: &String| board.pieces.iter().any(|row| row.id == *id);
    if said.at.is_some_and(|at| map.place(&at).is_err()) {
        return Some("choose a place that is on this board");
    }
    let known = !node["region"].is_object();
    if (said.region).is_some_and(|id| known && !board.all_regions().iter().any(|row| row.id == id))
    {
        return Some("choose a region of this board");
    }
    if (said.near.and_then(|near| near.of)).is_some_and(|of| !stock(&of)) {
        return Some("choose the piece to count from");
    }
    if let Some(alone) = said.alone {
        if alone.piece.is_some_and(|of| !stock(&of)) {
            return Some("choose which piece may not be there yet");
        }
        let squares = |row: &Layout| matches!(row.shape, Shape::Squares { .. });
        let lines = matches!(alone.within, Within::Row | Within::Column);
        if lines && !board.layouts.iter().all(squares) {
            return Some("only a board of squares has rows and columns");
        }
    }
    None
}

/// What a book's `pieces` reading comes to. `looked` is the character that the
/// rule is looking at, whose pieces `each` means.
pub fn count(
    document: &Value,
    boards: &Value,
    what: &Value,
    actor: &str,
    looked: Option<&str>,
    moved: Option<&str>,
    eval: Eval,
) -> Result<i64, String> {
    let text = |key: &str| what[key].as_str().unwrap_or("");
    let (actor, whose) = match text("whose") {
        EACH => (looked.ok_or("There is nobody to look at here")?, "own"),
        whose => (actor, whose),
    };
    let table = Table::new(document, boards, text("board"), actor)?;
    let filter = settle(&what["where"], eval)?;
    let found = table.picks(text("piece"), whose, &filter, actor, moved);
    let on = |token: &&Token| filter.off || token.at.is_some();
    let found: Vec<&Token> = found.into_iter().filter(on).collect();
    let mut joins = Vec::new();
    for key in ["first", "second", "through"] {
        joins.push(settle(&what[key], eval)?);
    }
    table.measured(what, &found, &joins, actor)
}

/// What is wrong with a `pieces` reading, if anything.
pub fn count_fault(document: &Value, what: &Value) -> Option<&'static str> {
    let boards = document["boards"].as_array().into_iter().flatten();
    let row = boards.into_iter().find(|row| row["id"] == what["board"]);
    let board = row.and_then(|row| Board::deserialize(row).ok());
    let Some(board) = board.filter(|_| what["board"].is_string()) else {
        return Some("choose a board from the Boards page");
    };
    let piece = &what["piece"];
    if !piece.is_null() && !board.pieces.iter().any(|row| *piece == row.id.as_str()) {
        return Some("choose a piece of this board");
    }
    let whose = what["whose"].as_str().unwrap_or("own");
    if whose != EACH && !WHOSE.contains(&whose) {
        return Some("choose whose pieces these are");
    }
    let measure = what["measure"].as_str().unwrap_or(measure::MEASURES[0]);
    if !measure::MEASURES.contains(&measure) {
        return Some("choose what to count");
    }
    for key in ["first", "second", "through"] {
        if key != "through" && measure == "joins" && !what[key].is_object() {
            return Some("choose the two places that the pieces join");
        }
        if let Some(text) = fault(&board, &what[key]) {
            return Some(text);
        }
    }
    let keys = [
        "board", "piece", "whose", "where", "measure", "slant", "first", "second", "through",
    ];
    let mut given = what.as_object().into_iter().flatten();
    if given.any(|(key, _)| !keys.contains(&key.as_str())) {
        return Some("say which pieces to count with the choices of the board page");
    }
    fault(&board, &what["where"])
}

impl Where {
    /// Whether this place of the board is meant. `from` is where the pieces
    /// stand that `near` counts from.
    pub fn place(&self, table: &Table, place: &str, from: &[Anchor], actor: &str) -> bool {
        let map = &table.map;
        let Ok(at) = map.place(place) else {
            return false;
        };
        let spot = &map.places[at].spot;
        let in_region = |id: &String| map.regions_of(place).is_ok_and(|all| all.contains(&&**id));
        let on_tile = |id: &String| {
            let spot = place.split_once('/').map_or("", |(_, spot)| spot);
            spot.split_once('.').is_some_and(|(tile, _)| tile == id)
        };
        !self.off
            && !table.unknown(place)
            && self.at.as_ref().is_none_or(|at| at == place)
            && self.tag.as_ref().is_none_or(|tag| spot.tags.contains(tag))
            && self.region.as_ref().is_none_or(in_region)
            && self.tile.as_ref().is_none_or(on_tile)
            && (self.area.as_ref()).is_none_or(|all| all.iter().any(|at| at == place))
            && (self.alone.as_ref()).is_none_or(|alone| table.alone(alone, place, actor))
            && (!self.empty || map.pieces_on(place).is_ok_and(|all| all.is_empty()))
            && (self.near.as_ref()).is_none_or(|near| near.reaches(table, from, place))
    }

    fn piece(&self, table: &Table, token: &Token, from: &[Anchor], actor: &str) -> bool {
        match &token.at {
            None => self.off,
            Some(Position::Place(place)) => {
                let flank = self.near.as_ref().and_then(|near| near.flank);
                let own = table.anchor(token);
                let taken = |flank: Arc| {
                    let mut from = from.iter();
                    own.is_some_and(|own| from.any(|from| table.in_arc(flank, &own, &from.at)))
                };
                self.place(table, place, from, actor) && flank.is_none_or(taken)
            }
            Some(_) => *self == Where::default(),
        }
    }
}

impl Near {
    fn reaches(&self, table: &Table, from: &[Anchor], place: &str) -> bool {
        let to = Position::Place(place.to_string());
        let metrics: &[Metric] = match self.through {
            true => &[table.straight(place), Metric::Crossings],
            false => &[Metric::Crossings],
        };
        from.iter().any(|from| {
            // Places with no cells have only crossings to count.
            let mut far = metrics.iter().filter_map(|metric| {
                let far = table.map.distance(*metric, &from.at, &to);
                far.ok().flatten()
            });
            let close = far
                .next()
                .is_some_and(|far| (self.least..=self.most).contains(&far));
            close
                && self.arc.is_none_or(|arc| table.in_arc(arc, from, &to))
                && (!self.sees || matches!(table.map.sight(&from.at, &to), Ok(Sight::Clear)))
        })
    }
}

/// Pieces that an answer need not tell apart: the same kind, owner and place.
pub struct Group {
    pub id: String,
    pub label: String,
    /// Its character, whose name goes before the label. The table knows names.
    pub owner: String,
    pub at: Option<Position>,
}

impl Table {
    /// How cells are counted through walls: with diagonals where pieces can go
    /// diagonally.
    pub(super) fn straight(&self, place: &str) -> Metric {
        let layout = place.split('/').next().unwrap_or("");
        let copy = self.board.copies.iter().find(|copy| copy.id == layout);
        let of = copy.map_or(layout, |copy| copy.of.as_str());
        let found = self.board.layouts.iter().find(|row| row.id == of);
        match found.map(|row| &row.shape) {
            Some(Shape::Squares { diagonals, .. }) if *diagonals != Diagonals::No => {
                Metric::Diagonals
            }
            _ => Metric::Sides,
        }
    }

    /// Whether nothing stands on this piece. Later pieces stand on earlier ones.
    pub fn free(&self, token: &Token) -> bool {
        let later = self.kept.pieces.iter().skip_while(|row| row.id != token.id);
        let mut later = later.skip(1);
        token.at.is_none()
            || !later.any(|row| {
                let stock = self.board.pieces.iter().find(|stock| stock.id == row.stock);
                row.at == token.at && stock.is_some_and(|stock| stock.stacks)
            })
    }

    /// Where `near` counts from: a character's own pieces of a kind, or the one
    /// piece that moved.
    pub fn anchors(&self, filter: &Where, actor: &str, moved: Option<&str>) -> Vec<Anchor> {
        let Some(near) = &filter.near else {
            return vec![];
        };
        let own = |token: &&Token| match &near.of {
            Some(stock) => token.stock == *stock && token.owner == actor,
            None => Some(token.id.as_str()) == moved,
        };
        let found = self.kept.pieces.iter().filter(own);
        found.filter_map(|token| self.anchor(token)).collect()
    }

    /// The pieces a rule means. An empty `stock` means every kind.
    pub fn picks(
        &self,
        stock: &str,
        whose: &str,
        filter: &Where,
        actor: &str,
        moved: Option<&str>,
    ) -> Vec<&Token> {
        let from = self.anchors(filter, actor, moved);
        let owned = |token: &Token| match whose {
            "others" => !token.owner.is_empty() && token.owner != actor,
            "anyone" => true,
            "table" => token.owner.is_empty(),
            _ => token.owner == actor,
        };
        let meant = |token: &&Token| {
            (stock.is_empty() || token.stock == stock)
                && owned(token)
                // A piece is not next to itself.
                && !(filter.near.is_some() && Some(token.id.as_str()) == moved)
                && filter.piece(self, token, &from, actor)
        };
        self.kept.pieces.iter().filter(meant).collect()
    }

    /// One row for each piece that differs, with what sets it apart.
    pub fn groups(&self, tokens: &[Token]) -> Vec<Group> {
        let mut seen: Vec<(&str, &str, &Option<Position>)> = Vec::new();
        let mut out = Vec::new();
        for token in tokens {
            let what = (token.stock.as_str(), token.owner.as_str(), &token.at);
            if seen.contains(&what) {
                continue;
            }
            seen.push(what);
            let name = self.stock_name(&token.stock);
            let label = match &token.at {
                None => format!("{name} from off the board"),
                Some(_) => format!("{name} on {}", self.place_of(token)),
            };
            out.push(Group {
                id: token.id.clone(),
                label,
                owner: token.owner.clone(),
                at: token.at.clone(),
            });
        }
        out
    }

    /// The places where a piece may be put.
    pub fn spots(
        &self,
        token: &Token,
        filter: &Where,
        actor: &str,
        moved: Option<&str>,
    ) -> Vec<String> {
        let from = self.anchors(filter, actor, moved);
        let here = match &token.at {
            Some(Position::Place(place)) => place.as_str(),
            _ => "",
        };
        let open = |place: &&str| {
            *place != here
                && self.map.may_stand(&token.id, place)
                && filter.place(self, place, &from, actor)
        };
        let places = self.map.places().filter(open);
        places.map(str::to_string).collect()
    }

    /// Every place that a rule means, whatever stands there.
    pub fn looks(&self, filter: &Where, actor: &str, moved: Option<&str>) -> Vec<String> {
        let from = self.anchors(filter, actor, moved);
        let meant = |place: &&str| filter.place(self, place, &from, actor);
        self.map
            .places()
            .filter(meant)
            .map(str::to_string)
            .collect()
    }

    /// Where a `put`, `push` or `jump` step may send a piece, and how.
    pub fn ends(
        &self,
        step: &Value,
        token: &Token,
        actor: &str,
        moved: Option<&str>,
        eval: Eval,
    ) -> Result<Vec<End>, String> {
        match step["do"].as_str() {
            Some("push") => {
                let spaces = whole(&eval(&step["spaces"])?)?.clamp(0, MAX_PATH as i64) as usize;
                let from = settle(&step["from"], eval)?;
                // It goes away from the piece it was found near.
                let near = from.near.unwrap_or_default();
                let of = Where {
                    near: Some(near),
                    ..Where::default()
                };
                let from = self.anchors(&of, actor, moved);
                Ok(self.pushed(token, &from, spaces, step["toward"] == true))
            }
            Some("jump") => Ok(self.jumps(token, step["over"].as_str().unwrap_or("anyone"), actor)),
            _ => {
                let to = settle(&step["to"], eval)?;
                let spots = self.spots(token, &to, actor, moved).into_iter();
                let end = |place| End {
                    place,
                    ..End::default()
                };
                Ok(spots.map(end).collect())
            }
        }
    }

    /// The places a push can end on. Every step leads further from where the push
    /// comes, or nearer to it, and the piece goes as far as it can.
    fn pushed(&self, token: &Token, from: &[Anchor], spaces: usize, toward: bool) -> Vec<End> {
        let Some(Position::Place(start)) = &token.at else {
            return vec![];
        };
        let apart = |from: &Anchor, place: &str| {
            let to = Position::Place(place.to_string());
            let metrics = [Metric::Straight, Metric::Crossings];
            let mut far = (metrics.iter())
                .filter_map(|metric| self.map.distance(*metric, &from.at, &to).ok().flatten());
            far.next()
        };
        let nearest = (from.iter()).min_by_key(|from| apart(from, start).unwrap_or(i64::MAX));
        let Some(from) = nearest else {
            return vec![];
        };
        let far = |place: &str| apart(from, place);
        let mut ends = vec![End {
            place: start.clone(),
            ..End::default()
        }];
        for _ in 0..spaces {
            let mut next: Vec<End> = Vec::new();
            for end in &ends {
                let here = far(&end.place);
                for way in self.map.neighbours(&end.place).unwrap_or_default() {
                    let there = far(&way.place);
                    let on = match toward {
                        true => there < here,
                        false => there > here,
                    };
                    let new = next.iter().all(|end| end.place != way.place);
                    if on && new && way.open && self.map.may_stand(&token.id, &way.place) {
                        let mut path = end.path.clone();
                        path.push(Step {
                            to: way.place.clone(),
                            by: Some(way.by.clone()),
                        });
                        next.push(End {
                            place: way.place,
                            path,
                            over: None,
                        });
                    }
                }
            }
            if next.is_empty() {
                break;
            }
            ends = next;
        }
        ends.retain(|end| !end.path.is_empty());
        ends
    }

    /// The places just beyond a neighbouring piece, in a straight line.
    fn jumps(&self, token: &Token, over: &str, actor: &str) -> Vec<End> {
        let Some(Position::Place(start)) = &token.at else {
            return vec![];
        };
        let others = self.picks("", over, &Where::default(), actor, None);
        let found = others.into_iter().rev().filter_map(|other| {
            let Some(Position::Place(at)) = &other.at else {
                return None;
            };
            let near = self.map.neighbours(start).ok()?;
            let near = near.iter().any(|way| way.place == *at && way.open);
            let place = self.map.beyond(start, at).filter(|_| near)?;
            let way = self.map.neighbours(at).ok()?;
            let way = way.iter().any(|way| way.place == place && way.open);
            let lands = way && self.map.may_stand(&token.id, &place);
            lands.then(|| End {
                place,
                path: vec![],
                over: Some(other.id.clone()),
            })
        });
        let mut ends: Vec<End> = Vec::new();
        for end in found {
            // Of a pile only the piece on top is jumped over.
            if ends.iter().all(|seen| seen.place != end.place) {
                ends.push(end);
            }
        }
        ends
    }
}

/// One place where a piece can be sent.
#[derive(Clone, Debug, Default)]
pub struct End {
    pub place: String,
    /// The steps of a push.
    pub path: Vec<Step>,
    /// The piece that is jumped over.
    pub over: Option<String>,
}
