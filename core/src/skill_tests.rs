//! Skill tests on a board that the players can see: push a piece along it, knock
//! others away, and score where the pieces come to rest.
//!
//! A book describes its boards in `surfaces`. A `launch` step has a player choose
//! three whole numbers: where the piece starts, what it is aimed at, and how hard it
//! is pushed. Dragging on a picture and typing the numbers give the same three, so
//! nobody needs a steady hand or a pointer to do well. How far a push can go astray
//! is the author's number, drawn by the table after the answer, and it is the same
//! however the answer was given.
//!
//! All sums are whole numbers, so the same launch ends in the same place on every
//! machine and in every replay.

use serde_json::{json, Value};

pub const KEYS: [&str; 7] = ["do", "surface", "as", "prompt", "wobble", "whose", "none"];
pub const DOES: [&str; 3] = ["push", "count", "clear"];
pub const WHOSE: [&str; 3] = ["own", "others", "all"];
pub const EDGES: [&str; 2] = ["off", "bounce"];
pub const SURFACE_KEYS: [&str; 10] = [
    "id", "label", "width", "length", "size", "slide", "edge", "short", "zones", "notes",
];
pub const ZONE_KEYS: [&str; 9] = [
    "id", "label", "points", "from", "to", "left", "right", "ring", "across",
];
/// The most pieces that lie on one board.
pub const MOST_PIECES: usize = 40;
pub const MOST_ZONES: usize = 16;
pub const MOST_LONG: i64 = 2000;
pub const MOST_WOBBLE: i64 = 50;
pub const NO_ROOM: &str = "There is no room to start a piece";
pub const IN_THE_WAY: &str = "Another piece is in the way";

/// How finely a place is worked out, in parts of one step on the board.
const FINE: i128 = 1_000_000;

fn whole(node: &Value, otherwise: i64) -> i64 {
    node.as_i64().unwrap_or(otherwise)
}

fn rows(node: &Value) -> impl Iterator<Item = &Value> {
    node.as_array().into_iter().flatten()
}

fn words<'a>(node: &'a Value, otherwise: &'a str) -> &'a str {
    node.as_str()
        .filter(|words| !words.trim().is_empty())
        .unwrap_or(otherwise)
}

/// What a player chooses. Every way of answering ends in these three numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Push {
    /// How far across the near edge the piece starts.
    pub from: i64,
    /// What it is aimed at: how far across the far edge.
    pub at: i64,
    /// How hard, from 1 to 100.
    pub strength: i64,
}

impl Push {
    pub fn read(node: &Value) -> Option<Self> {
        Some(Self {
            from: node["from"].as_i64()?,
            at: node["at"].as_i64()?,
            strength: node["strength"].as_i64()?,
        })
    }

    pub fn to_value(self) -> Value {
        json!({"from": self.from, "at": self.at, "strength": self.strength})
    }
}

/// How wide a piece is. Half of it lies on either side of its middle.
pub fn size(surface: &Value) -> i64 {
    whole(&surface["size"], 20)
}

pub fn width(surface: &Value) -> i64 {
    whole(&surface["width"], 200)
}

pub fn length(surface: &Value) -> i64 {
    whole(&surface["length"], 600)
}

/// The places across the near edge where the middle of a new piece can be.
pub fn starts(surface: &Value) -> (i64, i64) {
    let half = (size(surface) + 1) / 2;
    (half, width(surface) - half)
}

fn touches(surface: &Value, piece: &Value, x: i64) -> bool {
    let (dx, dy) = (
        whole(&piece["x"], 0) - x,
        whole(&piece["y"], 0) - (size(surface) + 1) / 2,
    );
    dx * dx + dy * dy < size(surface) * size(surface)
}

/// The start that is nearest to this one and free, if the near edge has room.
pub fn free_start(surface: &Value, pieces: &[Value], near: i64) -> Option<i64> {
    let (first, last) = starts(surface);
    (first..=last)
        .filter(|x| !pieces.iter().any(|piece| touches(surface, piece, *x)))
        .min_by_key(|x| ((x - near).abs(), *x))
}

/// Why this push cannot be made, if it cannot.
pub fn refused(surface: &Value, pieces: &[Value], push: Push) -> Result<(), String> {
    let (first, last) = starts(surface);
    if !(first..=last).contains(&push.from) {
        return Err(format!("Start between {first} and {last}"));
    }
    if !(0..=width(surface)).contains(&push.at) {
        return Err(format!("Aim between 0 and {}", width(surface)));
    }
    if !(1..=100).contains(&push.strength) {
        return Err("Push with a strength from 1 to 100".into());
    }
    if pieces
        .iter()
        .any(|piece| touches(surface, piece, push.from))
    {
        return Err(IN_THE_WAY.into());
    }
    Ok(())
}

/// A push down the middle at half strength, for where nobody is there to choose.
pub fn simplest(surface: &Value, pieces: &[Value]) -> Push {
    let middle = width(surface) / 2;
    Push {
        from: free_start(surface, pieces, middle).unwrap_or(middle),
        at: middle,
        strength: 50,
    }
}

/// The push that the table carries out, after it has gone astray by this much. Each
/// number lies between `-wobble` and `wobble`.
pub fn astray(surface: &Value, push: Push, aside: i64, harder: i64) -> Push {
    Push {
        from: push.from,
        at: push.at + aside * width(surface) / 100,
        strength: (push.strength + harder).clamp(1, 100),
    }
}

#[derive(Clone, Copy)]
struct Body {
    x: i128,
    y: i128,
    vx: i128,
    vy: i128,
    off: bool,
}

/// Push a piece and let everything come to rest. Gives back the pieces that are
/// still on the board, and the ids of those that left it.
pub fn launch(
    surface: &Value,
    pieces: &[Value],
    new: &Value,
    push: Push,
) -> (Vec<Value>, Vec<Value>) {
    let (wide, long) = (width(surface) as i128, length(surface) as i128);
    let (size, slide) = (size(surface) as i128, slide(surface) as i128);
    let (wide, long, across) = (wide * FINE, long * FINE, size * FINE);
    let half = across / 2;
    let bounces = surface["edge"] == "bounce";
    // So many turns that nothing moves further than half its own size in one.
    let turns = (4 * slide / size.max(1)).max(200);
    let brake = (2 * slide * FINE / (turns * turns)).max(1);
    let full = 2 * slide * FINE / turns;
    let speed = (full * full * push.strength as i128 / 100).isqrt();
    let (dx, dy) = ((push.at - push.from) as i128 * FINE, long - half);
    let far = (dx * dx + dy * dy).isqrt().max(1);
    let rest = |piece: &Value| Body {
        x: whole(&piece["x"], 0) as i128 * FINE,
        y: whole(&piece["y"], 0) as i128 * FINE,
        vx: 0,
        vy: 0,
        off: false,
    };
    let mut bodies: Vec<Body> = pieces.iter().map(rest).collect();
    bodies.push(Body {
        x: push.from as i128 * FINE,
        y: half,
        vx: speed * dx / far,
        vy: speed * dy / far,
        off: false,
    });
    // Everything slows down all the time, so this many turns are always enough.
    for _ in 0..turns * 3 {
        if bodies.iter().all(|one| one.vx == 0 && one.vy == 0) {
            break;
        }
        for one in bodies.iter_mut().filter(|one| !one.off) {
            one.x += one.vx;
            one.y += one.vy;
            if bounces {
                turn_back(&mut one.x, &mut one.vx, half, wide - half);
                turn_back(&mut one.y, &mut one.vy, half, long - half);
            } else if one.x < 0 || one.y < 0 || one.x > wide || one.y > long {
                one.off = true;
                (one.vx, one.vy) = (0, 0);
            }
        }
        for a in 0..bodies.len() {
            for b in a + 1..bodies.len() {
                let (left, right) = bodies.split_at_mut(b);
                knock(&mut left[a], &mut right[0], across);
            }
        }
        for one in &mut bodies {
            let speed = (one.vx * one.vx + one.vy * one.vy).isqrt();
            if speed <= brake {
                (one.vx, one.vy) = (0, 0);
            } else {
                one.vx -= one.vx * brake / speed;
                one.vy -= one.vy * brake / speed;
            }
        }
    }
    let short = whole(&surface["short"], 0);
    let (mut stay, mut left) = (vec![], vec![]);
    let all = pieces.iter().chain(std::iter::once(new));
    for (at, (piece, body)) in all.zip(&bodies).enumerate() {
        let (x, y) = (
            body.x.div_euclid(FINE) as i64,
            body.y.div_euclid(FINE) as i64,
        );
        // Only the piece that was pushed has to get past the line.
        if body.off || (at == pieces.len() && y < short) {
            left.push(piece["id"].clone());
            continue;
        }
        let mut piece = piece.clone();
        piece["x"] = json!(x);
        piece["y"] = json!(y);
        stay.push(piece);
    }
    (stay, left)
}

fn slide(surface: &Value) -> i64 {
    whole(&surface["slide"], length(surface) * 5 / 4)
}

fn turn_back(place: &mut i128, speed: &mut i128, low: i128, high: i128) {
    if *place < low {
        *place = (2 * low - *place).min(high);
        *speed = speed.abs() * 4 / 5;
    } else if *place > high {
        *place = (2 * high - *place).max(low);
        *speed = -speed.abs() * 4 / 5;
    }
}

/// Two pieces that run into each other. They weigh the same, and a knock keeps nine
/// tenths of its force.
fn knock(a: &mut Body, b: &mut Body, across: i128) {
    if a.off || b.off {
        return;
    }
    let (dx, dy) = (b.x - a.x, b.y - a.y);
    let apart = dx * dx + dy * dy;
    if apart >= across * across {
        return;
    }
    let closing = (a.vx - b.vx) * dx + (a.vy - b.vy) * dy;
    if closing <= 0 {
        return;
    }
    let gap = apart.isqrt().max(1);
    let hit = closing / gap * 19 / 20;
    let (px, py) = (hit * dx / gap, hit * dy / gap);
    a.vx -= px;
    a.vy -= py;
    b.vx += px;
    b.vy += py;
}

/// The part of the board that a place lies in. Where two overlap, the one that
/// comes first in the book counts.
pub fn zone<'a>(surface: &'a Value, x: i64, y: i64) -> Option<&'a Value> {
    rows(&surface["zones"]).find(|zone| match zone["ring"].as_i64() {
        Some(ring) => {
            let dx = x - whole(&zone["across"], width(surface) / 2);
            let dy = y - whole(&zone["from"], length(surface) / 2);
            dx * dx + dy * dy <= ring * ring
        }
        None => {
            let (from, to) = (whole(&zone["from"], 0), whole(&zone["to"], length(surface)));
            let (left, right) = (
                whole(&zone["left"], 0),
                whole(&zone["right"], width(surface)),
            );
            (from..=to).contains(&y) && (left..=right).contains(&x)
        }
    })
}

pub fn points(surface: &Value, piece: &Value) -> i64 {
    zone(surface, whole(&piece["x"], 0), whole(&piece["y"], 0))
        .map_or(0, |zone| whole(&zone["points"], 0))
}

/// What the pieces on a board are worth to somebody.
pub fn total(surface: &Value, pieces: &[Value], whose: &str, actor: &str) -> i64 {
    pieces
        .iter()
        .filter(|piece| match whose {
            "others" => piece["by"] != actor,
            "all" => true,
            _ => piece["by"] == actor,
        })
        .map(|piece| points(surface, piece))
        .sum()
}

/// The board as a player's screen gets it: what it looks like, and every piece with
/// its owner's name and what it is worth, so that words say all that the picture does.
pub fn shown(surface: &Value, pieces: &[Value], name: impl Fn(&str) -> String) -> Value {
    let told = pieces.iter().map(|piece| {
        let at = zone(surface, whole(&piece["x"], 0), whole(&piece["y"], 0));
        json!({"id": piece["id"], "x": piece["x"], "y": piece["y"], "by": piece["by"],
            "who": name(piece["by"].as_str().unwrap_or("")),
            "zone": at.map_or(Value::Null, |zone| json!(words(&zone["label"], ""))),
            "points": points(surface, piece)})
    });
    let mut out = json!({"id": surface["id"], "label": words(&surface["label"], "Board"),
        "pieces": told.collect::<Vec<_>>()});
    for key in ["width", "length", "size", "slide", "edge", "short", "zones"] {
        if !surface[key].is_null() {
            out[key] = surface[key].clone();
        }
    }
    out
}

/// The boards that have something on them.
pub fn boards(document: &Value, kept: &Value, name: impl Fn(&str) -> String) -> Vec<Value> {
    rows(document)
        .filter_map(|surface| {
            let pieces = kept[surface["id"].as_str()?]["pieces"].as_array()?;
            (!pieces.is_empty()).then(|| shown(surface, pieces, &name))
        })
        .collect()
}

/// What a request answers to an open push.
pub fn answer(pause: &Value, command: &Value) -> Option<Value> {
    (pause["launch"].is_object() && command["picked"].is_object())
        .then(|| json!({"push": command["picked"], "actor": command["actor"]}))
}

/// The line that the table hears when a piece has come to rest.
pub fn told(event: &Value, name: impl Fn(&str) -> String) -> Option<String> {
    let said = event.get("payload").filter(|said| said.is_object())?;
    let who = name(said["by"].as_str()?);
    let points = |n: i64| format!("{n} {}", if n == 1 { "point" } else { "points" });
    let mut line = match (&said["off"], said["zone"].as_str()) {
        (Value::Bool(true), _) => format!("{who} pushes a piece, and it does not stay on."),
        (_, Some(zone)) => format!(
            "{who} pushes a piece to {zone}: {}.",
            points(whole(&said["points"], 0))
        ),
        _ => format!("{who} pushes a piece. It scores nothing where it stops."),
    };
    let gone: Vec<String> = rows(&said["gone"])
        .filter_map(Value::as_str)
        .map(name)
        .collect();
    if !gone.is_empty() {
        let what = if gone.len() == 1 { "a piece" } else { "pieces" };
        line.push_str(&format!(" It knocks off {what} of {}.", gone.join(", ")));
    }
    Some(line)
}

/// What is wrong with a `launch` step, and where. `known` says whether the book has
/// the board that it names.
pub fn faults(step: &Value, known: bool) -> Vec<(&'static str, &'static str)> {
    let mut out = vec![];
    let does = words(&step["do"], "push");
    if !DOES.contains(&does) {
        out.push(("do", "choose what happens on the board"));
    }
    if !known {
        out.push(("surface", "choose a board that this book has"));
    }
    if does == "count" && step["as"].as_str().is_none_or(str::is_empty) {
        out.push(("as", "name the count so later steps can read it"));
    }
    if !step["whose"].is_null() && !WHOSE.iter().any(|one| step["whose"] == *one) {
        out.push(("whose", "choose whose pieces count"));
    }
    if !step["none"].is_null() && step["none"] != "skip" && step["none"] != "refuse" {
        out.push(("none", "choose what happens when there is no room"));
    }
    let wobble = &step["wobble"];
    if !wobble.is_null() && !(wobble.as_i64()).is_some_and(|n| (0..=MOST_WOBBLE).contains(&n)) {
        out.push(("wobble", "give a whole number from 0 to 50"));
    }
    out
}

/// What is wrong with the boards of a book, and where.
pub fn surface_faults(document: &Value) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = vec![];
    let mut seen = vec![];
    for (at, surface) in rows(&document["surfaces"]).enumerate() {
        let mut fault = |field: &str, text: &str| {
            out.push((format!("surfaces.{at}.{field}"), text.to_string()));
        };
        let id = surface["id"].as_str().unwrap_or("");
        if id.is_empty() || seen.contains(&id) {
            fault("id", "give this board a name of its own");
        }
        seen.push(id);
        for key in surface.as_object().into_iter().flat_map(|map| map.keys()) {
            if !SURFACE_KEYS.contains(&key.as_str()) {
                fault(key, "a board has no such setting");
            }
        }
        for key in ["width", "length", "size", "slide"] {
            if !surface[key].is_null() && surface[key].as_i64().is_none() {
                fault(key, "give a whole number");
            }
        }
        let (wide, long, size) = (width(surface), length(surface), size(surface));
        for (key, value) in [("width", wide), ("length", long)] {
            if !(20..=MOST_LONG).contains(&value) {
                fault(key, "a board measures from 20 to 2000");
            }
        }
        if size * 50 < long.max(wide) || size * 2 > wide.min(long) {
            fault(
                "size",
                "a piece is at least a fiftieth of the longer side, and at most half of the shorter one",
            );
        }
        if !(1..=long.saturating_mul(3).max(1)).contains(&slide(surface)) {
            fault(
                "slide",
                "a full push goes at most three lengths of the board",
            );
        }
        if !surface["edge"].is_null() && !EDGES.iter().any(|edge| surface["edge"] == *edge) {
            fault("edge", "choose what happens at the edge");
        }
        if !surface["short"].is_null()
            && !(surface["short"].as_i64()).is_some_and(|short| (0..long).contains(&short))
        {
            fault("short", "give a distance on the board");
        }
        let zones = rows(&surface["zones"]).count();
        if zones == 0 {
            fault("zones", "mark at least one place that scores");
        }
        if zones > MOST_ZONES {
            fault("zones", "a board has at most 16 places that score");
        }
        for (n, zone) in rows(&surface["zones"]).enumerate() {
            let mut fault = |field: &str, text: &str| {
                fault(&format!("zones.{n}.{field}"), text);
            };
            if words(&zone["label"], "").is_empty() {
                fault("label", "name this place");
            }
            for (key, value) in zone.as_object().into_iter().flatten() {
                if !ZONE_KEYS.contains(&key.as_str()) {
                    fault(key, "a place on a board has no such setting");
                } else if !matches!(key.as_str(), "id" | "label") && value.as_i64().is_none() {
                    fault(key, "give a whole number");
                }
            }
            if zone["points"].as_i64().is_none() {
                fault("points", "say what it is worth");
            }
            let upside = |low: &str, high: &str, most: i64| {
                zone["ring"].is_null() && whole(&zone[low], 0) > whole(&zone[high], most)
            };
            if upside("from", "to", long) {
                fault("to", "this place ends before it begins");
            }
            if upside("left", "right", wide) {
                fault("right", "this place ends before it begins");
            }
            if zone["ring"].as_i64().is_some_and(|ring| ring < 1) {
                fault("ring", "a ring is at least 1 wide");
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn board() -> Value {
        json!({"id": "lane", "label": "Lane", "width": 200, "length": 600, "size": 20,
            "slide": 600, "zones": [
                {"id": "eye", "label": "Eye", "points": 5, "ring": 30, "across": 100, "from": 400},
                {"id": "far", "label": "Far end", "points": 2, "from": 300, "to": 600}]})
    }

    fn push(from: i64, at: i64, strength: i64) -> Push {
        Push { from, at, strength }
    }

    #[test]
    fn a_push_goes_as_far_as_its_strength_says() {
        let new = json!({"id": "a", "by": "ada"});
        let (half, _) = launch(&board(), &[], &new, push(100, 100, 50));
        let y = half[0]["y"].as_i64().unwrap();
        assert!((300..=316).contains(&y), "{y}");
        assert_eq!(half[0]["x"], 100);
        let mut slow = board();
        slow["slide"] = json!(300);
        let (slow, _) = launch(&slow, &[], &new, push(100, 100, 50));
        let y = slow[0]["y"].as_i64().unwrap();
        assert!((155..=162).contains(&y), "{y}");
        assert_eq!(launch(&board(), &[], &new, push(100, 100, 50)).0, half);
    }

    #[test]
    fn a_piece_knocks_another_on_and_can_leave_the_board() {
        let there = [json!({"id": "a", "by": "bo", "x": 100, "y": 300})];
        let new = json!({"id": "b", "by": "ada"});
        let (stay, off) = launch(&board(), &there, &new, push(100, 100, 70));
        assert!(off.is_empty(), "{stay:?}");
        assert!(stay[0]["y"].as_i64() > Some(400), "{stay:?}");
        assert!(stay[1]["y"].as_i64() < Some(310), "{stay:?}");
        let near = [json!({"id": "a", "by": "bo", "x": 100, "y": 580})];
        let (stay, off) = launch(&board(), &near, &new, push(100, 100, 100));
        assert_eq!(off, [json!("a")], "{stay:?}");
        let mut walls = board();
        walls["edge"] = json!("bounce");
        let (stay, off) = launch(&walls, &near, &new, push(100, 100, 100));
        assert_eq!((stay.len(), off.len()), (2, 0));
    }

    #[test]
    fn every_push_comes_to_rest_on_or_off_the_board() {
        let mut walls = board();
        walls["edge"] = json!("bounce");
        walls["slide"] = json!(1800);
        let mut there = vec![];
        for n in 0..12 {
            let at = (n * 37) % 200;
            let near = free_start(&walls, &there, 20 + n * 15).unwrap();
            let new = json!({"id": n, "by": "ada"});
            (there, _) = launch(&walls, &there, &new, push(near, at, 40 + n * 5));
            for piece in &there {
                let (x, y) = (piece["x"].as_i64().unwrap(), piece["y"].as_i64().unwrap());
                assert!((0..=200).contains(&x) && (0..=600).contains(&y), "{piece}");
            }
        }
        assert_eq!(there.len(), 12);
    }

    #[test]
    fn a_start_has_to_be_free_and_on_the_board() {
        let there = [json!({"id": "a", "by": "bo", "x": 100, "y": 12})];
        let why = |from, at, hard| refused(&board(), &there, push(from, at, hard)).err();
        assert_eq!(why(100, 100, 50).as_deref(), Some(IN_THE_WAY));
        assert_eq!(why(5, 100, 50).as_deref(), Some("Start between 10 and 190"));
        assert_eq!(why(50, 201, 50).as_deref(), Some("Aim between 0 and 200"));
        assert!(why(50, 100, 0).is_some());
        assert_eq!(why(50, 100, 50), None);
        assert_eq!(free_start(&board(), &there, 100), Some(80));
        let full: Vec<Value> = (0..12).map(|n| json!({"x": n * 18, "y": 10})).collect();
        assert_eq!(free_start(&board(), &full, 100), None);
    }

    #[test]
    fn the_first_place_in_the_book_counts_where_two_overlap() {
        let at = |x: i64, y: i64| points(&board(), &json!({"x": x, "y": y}));
        assert_eq!([at(100, 400), at(20, 400), at(20, 100)], [5, 2, 0]);
    }

    #[test]
    fn a_board_that_cannot_work_is_named_where_it_is_wrong() {
        assert!(surface_faults(&json!({"surfaces": [board()]})).is_empty());
        let bad = json!({"surfaces": [{"id": "lane", "size": 400, "slide": 9999, "edge": "x",
            "zones": [{"from": 30, "to": 10}]}, {"id": "lane"}]});
        let at: Vec<String> = surface_faults(&bad).into_iter().map(|row| row.0).collect();
        for path in [
            "surfaces.0.size",
            "surfaces.0.slide",
            "surfaces.0.edge",
            "surfaces.0.zones.0.to",
            "surfaces.0.zones.0.label",
            "surfaces.0.zones.0.points",
            "surfaces.1.id",
            "surfaces.1.zones",
        ] {
            assert!(at.iter().any(|one| one == path), "{path} in {at:?}");
        }
    }
}
