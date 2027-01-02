//! Which pieces and places a rule means, such as `another player's piece in the
//! harbour` or `an empty place next to the one that just moved`.

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use super::play::{Table, Token};
use super::*;

/// Whose pieces a rule means, seen from the character who acts.
pub const WHOSE: [&str; 4] = ["own", "others", "anyone", "table"];

/// Where a piece or a place is. Everything that is said has to hold.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Where {
    /// Exactly this place.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    /// A place with this tag.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub region: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub near: Option<Near>,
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
}

/// Work out the numbers in a book's `where`, and read it.
pub fn settle(
    node: &Value,
    eval: &mut dyn FnMut(&Value) -> Result<i64, String>,
) -> Result<Where, String> {
    let mut node = node.clone();
    if node.is_null() {
        return Ok(Where::default());
    }
    for key in ["least", "most"] {
        if node["near"][key].is_object() {
            node["near"][key] = json!(eval(&node["near"][key])?);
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

/// What is wrong with a `where` in a book, if anything.
pub fn fault(board: &Board, node: &Value) -> Option<&'static str> {
    let Ok(said) = settle(node, &mut |_| Ok(0)) else {
        return Some("say where with the choices of the board page");
    };
    let map = Map::new(board, &Live::default()).ok()?;
    let stock = |id: &String| board.pieces.iter().any(|row| row.id == *id);
    if said.at.is_some_and(|at| map.place(&at).is_err()) {
        return Some("choose a place that is on this board");
    }
    if (said.region).is_some_and(|id| !board.regions.iter().any(|row| row.id == id)) {
        return Some("choose a region of this board");
    }
    if (said.near.and_then(|near| near.of)).is_some_and(|of| !stock(&of)) {
        return Some("choose the piece to count from");
    }
    None
}

/// How many pieces a book's `pieces` reading means.
pub fn count(
    document: &Value,
    boards: &Value,
    what: &Value,
    actor: &str,
    moved: Option<&str>,
    eval: &mut dyn FnMut(&Value) -> Result<i64, String>,
) -> Result<usize, String> {
    let text = |key: &str| what[key].as_str().unwrap_or("");
    let table = Table::new(document, boards, text("board"))?;
    let filter = settle(&what["where"], eval)?;
    let found = table.picks(text("piece"), text("whose"), &filter, actor, moved);
    let on = |token: &&&Token| filter.off || token.at.is_some();
    Ok(found.iter().filter(on).count())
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
    if !WHOSE.contains(&what["whose"].as_str().unwrap_or("own")) {
        return Some("choose whose pieces these are");
    }
    let keys = ["board", "piece", "whose", "where"];
    let mut given = what.as_object().into_iter().flatten();
    if given.any(|(key, _)| !keys.contains(&key.as_str())) {
        return Some("a count of pieces has a board, a piece, whose and where");
    }
    fault(&board, &what["where"])
}

impl Where {
    /// Whether this place of the board is meant. `from` is where the pieces
    /// stand that `near` counts from.
    pub fn place(&self, table: &Table, place: &str, from: &[Position]) -> bool {
        let map = &table.map;
        let Ok(at) = map.place(place) else {
            return false;
        };
        let spot = &map.places[at].spot;
        let in_region = |id: &String| map.regions_of(place).is_ok_and(|all| all.contains(&&**id));
        !self.off
            && self.at.as_ref().is_none_or(|at| at == place)
            && self.tag.as_ref().is_none_or(|tag| spot.tags.contains(tag))
            && self.region.as_ref().is_none_or(in_region)
            && (!self.empty || map.pieces_on(place).is_ok_and(|all| all.is_empty()))
            && (self.near.as_ref()).is_none_or(|near| near.reaches(table, from, place))
    }

    fn piece(&self, table: &Table, token: &Token, from: &[Position]) -> bool {
        match &token.at {
            None => self.off,
            Some(Position::Place(place)) => self.place(table, place, from),
            Some(_) => *self == Where::default(),
        }
    }
}

impl Near {
    fn reaches(&self, table: &Table, from: &[Position], place: &str) -> bool {
        let to = Position::Place(place.to_string());
        let metrics: &[Metric] = match self.through {
            true => &[table.straight(place), Metric::Crossings],
            false => &[Metric::Crossings],
        };
        from.iter().any(|from| {
            // Places with no cells have only crossings to count.
            let mut far = metrics.iter().filter_map(|metric| {
                let far = table.map.distance(*metric, from, &to);
                far.ok().flatten()
            });
            let close = far
                .next()
                .is_some_and(|far| (self.least..=self.most).contains(&far));
            close && (!self.sees || matches!(table.map.sight(from, &to), Ok(Sight::Clear)))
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
    fn straight(&self, place: &str) -> Metric {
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
    pub fn anchors(&self, filter: &Where, actor: &str, moved: Option<&str>) -> Vec<Position> {
        let Some(near) = &filter.near else {
            return vec![];
        };
        let own = |token: &&Token| match &near.of {
            Some(stock) => token.stock == *stock && token.owner == actor,
            None => Some(token.id.as_str()) == moved,
        };
        let found = self.kept.pieces.iter().filter(own);
        found.filter_map(|token| token.at.clone()).collect()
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
            "own" => token.owner == actor,
            _ => token.owner.is_empty() || token.owner == actor,
        };
        let meant = |token: &&Token| {
            (stock.is_empty() || token.stock == stock)
                && owned(token)
                // A piece is not next to itself.
                && !(filter.near.is_some() && Some(token.id.as_str()) == moved)
                && filter.piece(self, token, &from)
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
                && filter.place(self, place, &from)
        };
        let places = self.map.places().filter(open);
        places.map(str::to_string).collect()
    }

    /// Where a `put`, `push` or `jump` step may send a piece, and how.
    pub fn ends(
        &self,
        step: &Value,
        token: &Token,
        actor: &str,
        moved: Option<&str>,
        eval: &mut dyn FnMut(&Value) -> Result<i64, String>,
    ) -> Result<Vec<End>, String> {
        match step["do"].as_str() {
            Some("push") => {
                let spaces = eval(&step["spaces"])?.clamp(0, MAX_PATH as i64) as usize;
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
    fn pushed(&self, token: &Token, from: &[Position], spaces: usize, toward: bool) -> Vec<End> {
        let Some(Position::Place(start)) = &token.at else {
            return vec![];
        };
        let apart = |from: &Position, place: &str| {
            let to = Position::Place(place.to_string());
            let metrics = [Metric::Straight, Metric::Crossings];
            let mut far = (metrics.iter())
                .filter_map(|metric| self.map.distance(*metric, from, &to).ok().flatten());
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
