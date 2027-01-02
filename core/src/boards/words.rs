//! What a board step does, and which pieces a rule counts, in a sentence.

use serde::Deserialize;
use serde_json::{json, Value};

use super::play::{name, part_name, place_name};
use super::Board;

/// How a number in the book reads.
type Says<'a> = &'a dyn Fn(&Value) -> String;

fn text<'a>(node: &'a Value, key: &str) -> &'a str {
    node[key].as_str().unwrap_or("")
}

fn called(name: Option<&str>, id: &str) -> String {
    let name = name.filter(|name| !name.is_empty());
    name.unwrap_or(id).to_string()
}

/// The board that a step or a count is about.
fn board_of(doc: &Value, node: &Value) -> Option<Board> {
    let mut rows = doc["boards"].as_array()?.iter();
    let row = rows.find(|row| row["id"] == node["board"])?;
    Board::deserialize(row).ok()
}

/// Whose pieces, and which.
fn pieces(doc: &Value, node: &Value, many: bool) -> String {
    let whose = match text(node, "whose") {
        "others" => "another player's",
        "anyone" => "anybody's",
        super::pick::EACH => "each one's",
        "table" => "the shared",
        _ => "their own",
    };
    let one = match text(node, "piece") {
        "" => String::new(),
        _ => part_name(doc, node, "piece"),
    };
    match (one.as_str(), many) {
        ("", true) => format!("{whose} pieces"),
        ("", false) => format!("{whose} piece"),
        (one, true) => format!("{whose} {one} pieces"),
        (one, false) => format!("{whose} {one}"),
    }
}

/// Where the pieces are or go. Nothing when the book does not say.
fn place(doc: &Value, node: &Value, key: &str, says: Says) -> String {
    let Some(board) = board_of(doc, node) else {
        return String::new();
    };
    let held = &node[key];
    let mut parts = Vec::new();
    if let Some(at) = held["at"].as_str() {
        parts.push(format!("on {}", place_name(&board, at)));
    }
    if let Some(tag) = held["tag"].as_str() {
        parts.push(format!("on a place marked {tag}"));
    } else if held["tag"].is_object() {
        parts.push(format!("on a place marked with {}", says(&held["tag"])));
    }
    if let Some(id) = held["region"].as_str() {
        let row = board.regions.iter().find(|row| row.id == id);
        parts.push(format!("in {}", called(row.map(|row| &*row.name), id)));
    } else if held["region"].is_object() {
        parts.push(format!("in the region {}", says(&held["region"])));
    }
    let alone = match text(&held["alone"], "within") {
        "row" => "not in a row",
        "column" => "not in a column",
        "region" => "not in a region",
        "next" => "not side by side",
        _ => "",
    };
    if !alone.is_empty() {
        let what = match text(&held["alone"], "piece") {
            "" => "another piece of their own".to_string(),
            id => {
                let row = board.pieces.iter().find(|row| row.id == id);
                format!("their own {}", called(row.map(|row| &*row.name), id))
            }
        };
        parts.push(format!("{alone} with {what}"));
    }
    let near = &held["near"];
    if near.is_object() {
        let from = match near["of"].as_str() {
            Some(id) => {
                let row = board.pieces.iter().find(|row| row.id == id);
                format!("their own {}", called(row.map(|row| &*row.name), id))
            }
            None => "the piece that moved".into(),
        };
        let amount = |key: &str| match &near[key] {
            Value::Null => "0".to_string(),
            node => says(node),
        };
        let (least, most) = (amount("least"), amount("most"));
        parts.push(match (least.as_str(), most.as_str()) {
            (_, "0") => format!("in the same place as {from}"),
            ("1", "1") => format!("next to {from}"),
            ("0", most) => format!("within {most} of {from}"),
            (least, most) if least == most => format!("exactly {most} from {from}"),
            (least, most) => format!("{least} to {most} from {from}"),
        });
        let side = |key: &str| match text(near, key) {
            "ahead" => "straight ahead",
            "front" => "in front",
            "side" => "to the side",
            "back" => "behind",
            _ => "",
        };
        if !side("arc").is_empty() {
            parts.push(side("arc").into());
        }
        if !side("flank").is_empty() {
            parts.push(format!("with {from} {} of it", side("flank")));
        }
        if near["sees"] == true {
            parts.push("with nothing in the way".into());
        }
    }
    if held["tile"].is_string() {
        parts.push("on the tile that was just laid".into());
    }
    if !held["area"].is_null() {
        parts.push("in the area that was just hit".into());
    }
    if held["empty"] == true {
        parts.push("where nothing stands".into());
    }
    if held["off"] == true {
        parts.push("off the board".into());
    }
    match parts.is_empty() {
        true => String::new(),
        false => format!(" ({})", parts.join(", ")),
    }
}

/// What a step does, such as `the player puts their own Worker on The harbour
/// (on a place marked slot)`.
pub fn step(doc: &Value, step: &Value, says: Says) -> String {
    let board = name(doc, step);
    if step["do"] == "crossing" {
        let does = match text(step, "open") {
            "open" => "opens",
            "close" => "closes",
            _ => "opens or closes",
        };
        return format!("{does} {} on {board}", part_name(doc, step, "crossing"));
    }
    // A player who may say no `may put`, and any other `puts`.
    let does = |plain: &str, always: &str| match step["optional"] == true {
        true => format!("the player may {plain}"),
        false => format!("the player {always}"),
    };
    let what = match step["all"] == true {
        true => format!("all of {}", pieces(doc, step, true)),
        false => pieces(doc, step, false),
    };
    let from = || place(doc, step, "from", says);
    match text(step, "do") {
        "put" => {
            let to = place(doc, step, "to", says);
            format!("{} {what} on {board}{to}", does("put", "puts"))
        }
        "aim" => format!("{} {what}{} on {board}", does("aim at", "aims at"), from()),
        "face" => {
            let by = match &step["spaces"] {
                Value::Null => String::new(),
                by => format!(" {} sides to the right", says(by)),
            };
            format!("{} {what}{}{by} on {board}", does("turn", "turns"), from())
        }
        "drive" => {
            let parts = super::aim::parts(step).into_iter();
            let parts = parts.map(|part| match part.as_str() {
                "left" | "right" | "around" => format!("turn {part}"),
                _ => part,
            });
            let way = parts.collect::<Vec<_>>().join(", ");
            format!(
                "{} {what}{} on {board}: {way}",
                does("drive", "drives"),
                from()
            )
        }
        "sweep" => {
            let what = pieces(doc, step, true);
            let (size, to) = (says(&step["spaces"]), place(doc, step, "to", says));
            let area = match text(step, "area") {
                "line" => format!("a line of {size} places"),
                "cone" => format!("a cone of {size} places"),
                _ => format!("every place within {size} of one place"),
            };
            format!("{} {what} in {area}{to} on {board}", does("hit", "hits"))
        }
        "show" => {
            let before = match &step["spaces"] {
                Value::Null => String::new(),
                n => format!(" and the last {} places it was", says(n)),
            };
            let does = does("show", "shows");
            format!(
                "{does} everyone where {what}{} is{before} on {board}",
                from()
            )
        }
        "conceal" => format!("{} {what}{} on {board}", does("hide", "hides"), from()),
        "expose" => {
            let does = does("bring", "brings");
            format!("{does} {what}{} out of hiding on {board}", from())
        }
        "seek" => {
            let to = place(doc, step, "to", says);
            let what = match step["trail"] == true {
                true => format!("whether {what} ever was"),
                false => format!("for {what}"),
            };
            format!(
                "{} at one place{to} {what} on {board}",
                does("look", "looks")
            )
        }
        "take" => format!("{} {what}{} off {board}", does("take", "takes"), from()),
        "become" => {
            let into = part_name(doc, step, "into");
            let does = does("turn", "turns");
            format!("{does} {what}{} into {into} on {board}", from())
        }
        "push" => {
            let does = match step["toward"] == true {
                true => does("pull", "pulls"),
                false => does("push", "pushes"),
            };
            let far = says(&step["spaces"]);
            format!("{does} {what}{} up to {far} places on {board}", from())
        }
        "jump" => {
            let over = match step["over"].as_str() {
                Some("own") => "a piece of their own",
                Some("others") => "another player's piece",
                Some("table") => "a shared piece",
                _ => "any piece",
            };
            let takes = match step["capture"] == true {
                true => " and captures it",
                false => "",
            };
            format!(
                "{} {what} over {over} on {board}{takes}",
                does("jump", "jumps")
            )
        }
        does_tile if super::tiles::DOES.contains(&does_tile) => {
            let tile = match &step["tile"] {
                Value::String(id) => {
                    let row = board_of(doc, step)
                        .and_then(|board| board.tiles.into_iter().find(|tile| tile.id == *id));
                    called(row.as_ref().map(|row| &*row.name), id)
                }
                Value::Null => "a tile".into(),
                _ => "the tile on that card".into(),
            };
            let (plain, always) = match does_tile {
                "lay" => ("lay", "lays"),
                "turn" => ("turn", "turns"),
                "shift" => ("move", "moves"),
                "lift" => ("take away", "takes away"),
                _ => ("turn up", "turns up"),
            };
            let down = match step["hidden"] == true {
                true => " face down",
                false => "",
            };
            let beside = match step["beside"].is_object() {
                true => format!(" beside another tile{}", place(doc, step, "beside", says)),
                false => String::new(),
            };
            let does = does(plain, always);
            format!("{does} {tile}{}{down}{beside} on {board}", from())
        }
        _ => {
            let far = match (&step["points"], &step["spaces"]) {
                (Value::Null, Value::Null) => String::new(),
                (Value::Null, spaces) if step["exact"] == true => {
                    format!(" exactly {} places", says(spaces))
                }
                (Value::Null, spaces) => format!(" up to {} places", says(spaces)),
                (points, _) => format!(" with {} movement", says(points)),
            };
            let piece = part_name(doc, step, "piece");
            format!("{} {piece} on {board}{far}", does("move", "moves"))
        }
    }
}

/// How many pieces a rule counts.
pub fn count(doc: &Value, what: &Value, says: Says) -> String {
    let place = place(doc, what, "where", says);
    let on = match what["where"]["off"] == true {
        true => String::new(),
        false => format!(" on {}", name(doc, what)),
    };
    let pieces = format!("{}{on}{place}", pieces(doc, what, true));
    let end = |key: &str| {
        self::place(
            doc,
            &json!({"board": what["board"], key: what[key]}),
            key,
            says,
        )
    };
    match text(what, "measure") {
        "places" => format!("the number of places with {pieces}"),
        "group" => format!("the size of the largest group of {pieces}"),
        "groups" => format!("the number of groups of {pieces}"),
        "line" => format!("the length of the longest line of {pieces}"),
        "regions" => format!("the number of regions with {pieces}"),
        "full" => format!("the worth of the regions filled by {pieces}"),
        "enclosed" => format!("the number of empty places shut in by {pieces}"),
        "route" => {
            let by = match what["through"].is_object() {
                true => format!(", joined by places{}", end("through")),
                false => String::new(),
            };
            format!("the length of the longest route of {pieces}{by}")
        }
        "joins" => format!(
            "whether {pieces} join a place{} with one{}",
            end("first"),
            end("second")
        ),
        _ => format!("the number of {pieces}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_step_says_which_pieces_where_and_what_becomes_of_them() {
        let doc = json!({"boards": [{
            "id": "yard", "name": "The yard",
            "layouts": [{"id": "floor", "shape": {"kind": "squares", "columns": 3, "rows": 1}}],
            "pieces": [{"id": "pawn", "name": "Pawn"}, {"id": "queen", "name": "Queen"}],
            "tiles": [{"id": "bend", "name": "Bend", "grid": "squares",
                "cells": [{"across": 0, "down": 0}], "spots": []}],
        }]});
        let says = |node: &Value| {
            node["lit"]
                .as_i64()
                .map_or("a roll".into(), |n| n.to_string())
        };
        let said = |more: Value| {
            let mut row = json!({"op": "board", "board": "yard", "piece": "pawn"});
            row.as_object_mut()
                .unwrap()
                .extend(more.as_object().unwrap().clone());
            step(&doc, &row, &says)
        };
        for (row, line) in [
            (
                json!({"do": "put", "to": {"tag": "slot", "empty": true}}),
                "the player puts their own Pawn on The yard (on a place marked slot, where nothing stands)",
            ),
            (
                json!({"do": "take", "piece": null, "whose": "others", "all": true, "from": {"at": "floor/2,1"}}),
                "the player takes all of another player's pieces (on B1) off The yard",
            ),
            (
                json!({"do": "become", "into": "queen", "optional": true}),
                "the player may turn their own Pawn into Queen on The yard",
            ),
            (
                json!({"do": "push", "whose": "others", "spaces": {"ref": "x"},
                    "from": {"near": {"of": "pawn", "least": {"lit": 2}, "most": {"lit": 3}, "sees": true}}}),
                "the player pushes another player's Pawn (2 to 3 from their own Pawn, with nothing in the way) up to a roll places on The yard",
            ),
            (
                json!({"do": "jump", "over": "others", "capture": true}),
                "the player jumps their own Pawn over another player's piece on The yard and captures it",
            ),
            (json!({"do": "move", "points": {"lit": 2}}), "the player moves Pawn on The yard with 2 movement"),
            (
                json!({"do": "lay", "tile": "bend", "hidden": true, "beside": {"tag": "road"}}),
                "the player lays Bend face down beside another tile (on a place marked road) on The yard",
            ),
            (
                json!({"do": "turn", "from": {"tile": "last"}, "optional": true}),
                "the player may turn a tile (on the tile that was just laid) on The yard",
            ),
            (
                json!({"do": "aim", "whose": "others", "from": {"near": {"of": "pawn",
                    "least": {"lit": 1}, "most": {"lit": 4}, "arc": "front"}}}),
                "the player aims at another player's Pawn (1 to 4 from their own Pawn, in front) on The yard",
            ),
            (
                json!({"do": "sweep", "whose": "anyone", "area": "burst", "spaces": {"lit": 1},
                    "to": {"tag": "road"}}),
                "the player hits anybody's Pawn pieces in every place within 1 of one place (on a place marked road) on The yard",
            ),
            (
                json!({"do": "seek", "whose": "others", "to": {"tag": "road"}}),
                "the player looks at one place (on a place marked road) for another player's Pawn on The yard",
            ),
            (
                json!({"do": "show", "spaces": {"lit": 2}}),
                "the player shows everyone where their own Pawn is and the last 2 places it was on The yard",
            ),
            (
                json!({"do": "drive", "way": ["ahead", "left"]}),
                "the player drives their own Pawn on The yard: ahead, turn left",
            ),
            (json!({"do": "crossing", "crossing": "gate", "open": "close"}), "closes gate on The yard"),
        ] {
            assert_eq!(said(row), line);
        }
        let count = count(&doc, &json!({"board": "yard", "whose": "anyone"}), &says);
        assert_eq!(count, "the number of anybody's pieces on The yard");
    }
}
