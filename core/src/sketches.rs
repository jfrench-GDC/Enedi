//! Drawings that the table keeps: a shared map, a picture to guess, notes of one
//! player's own.
//!
//! A book describes its drawings in `canvases`, each with the layers that it has and
//! who sees them. A `sketch` step has players add marks, take one away, put one back
//! or point at one. Every mark keeps who made it and, unless the game is about
//! guessing it, what it is in words. A line never means anything to the rules by
//! itself: a later step learns only what somebody points at or counts.
//!
//! Nothing is rubbed out. A mark that was taken away can be put back, so two people
//! who change the same drawing never lose each other's work.

use serde_json::{json, Map, Value};

use crate::table_talk::readable;

pub const KEYS: [&str; 10] = [
    "do", "canvas", "layer", "by", "most", "whose", "quiet", "prompt", "as", "none",
];
pub const DOES: [&str; 5] = ["draw", "choose", "remove", "restore", "count"];
pub const WHOSE: [&str; 3] = ["all", "own", "others"];
/// Who sees a layer.
pub const SEEN: [&str; 3] = ["all", "team", "own"];
pub const CANVAS_KEYS: [&str; 6] = ["id", "label", "width", "height", "layers", "notes"];
pub const LAYER_KEYS: [&str; 4] = ["id", "label", "seen", "notes"];
/// The most marks that one drawing holds, those that were taken away included.
pub const MOST_MARKS: usize = 200;
/// The most marks in one answer.
pub const MOST_AT_ONCE: i64 = 12;
pub const MOST_POINTS: usize = 60;
pub const MOST_WORDS: usize = 80;
pub const MOST_LAYERS: usize = 8;
pub const FULL: &str = "This drawing is full";
pub const NO_MARK: &str = "There is no mark to choose";

fn rows(node: &Value) -> impl Iterator<Item = &Value> {
    node.as_array().into_iter().flatten()
}

fn words<'a>(node: &'a Value, otherwise: &'a str) -> &'a str {
    node.as_str()
        .map(str::trim)
        .filter(|words| !words.is_empty())
        .unwrap_or(otherwise)
}

pub fn width(canvas: &Value) -> i64 {
    canvas["width"].as_i64().unwrap_or(400)
}

pub fn height(canvas: &Value) -> i64 {
    canvas["height"].as_i64().unwrap_or(300)
}

pub fn layer<'a>(canvas: &'a Value, step: &Value) -> Option<&'a Value> {
    rows(&canvas["layers"]).find(|row| row["id"] == step["layer"])
}

/// Who may see what is drawn on this layer, if not everybody. `mates` are the
/// others of the team.
pub fn meant_for(layer: Option<&Value>, by: &str, mates: &[String]) -> Value {
    match layer.and_then(|row| row["seen"].as_str()) {
        Some("own") => json!([by]),
        Some("team") => std::iter::once(by)
            .chain(mates.iter().map(String::as_str))
            .collect(),
        _ => Value::Null,
    }
}

/// The marks this seat can see, or every mark for the GM.
pub fn seen<'a>(kept: &'a Value, seat: Option<&'a str>) -> impl Iterator<Item = &'a Value> {
    rows(&kept["marks"]).filter(move |mark| seat.is_none_or(|seat| readable(mark, seat)))
}

/// The marks that a step is about, for the seat that acts.
pub fn meant<'a>(kept: &'a Value, step: &'a Value, seat: &'a str) -> Vec<&'a Value> {
    let gone = step["do"] == "restore";
    let layer = &step["layer"];
    seen(kept, Some(seat))
        .filter(|mark| mark["gone"].is_null() != gone)
        .filter(|mark| layer.is_null() || mark["layer"] == *layer)
        .filter(|mark| match step["whose"].as_str() {
            Some("own") => mark["by"] == seat,
            Some("others") => mark["by"] != seat,
            _ => true,
        })
        .collect()
}

/// What a mark is called, for somebody who cannot see it.
pub fn says(mark: &Value) -> String {
    let what = match rows(&mark["points"]).count() {
        1 => "a spot",
        _ => "a line",
    };
    match words(&mark["says"], "") {
        "" => what.into(),
        said => said.into(),
    }
}

/// Where a mark is, in words.
pub fn place(mark: &Value) -> String {
    let at = |point: &Value| format!("{} across, {} up", point[0], point[1]);
    let mut points = rows(&mark["points"]);
    let Some(first) = points.next() else {
        return String::new();
    };
    match points.last() {
        Some(last) => format!("from {} to {}", at(first), at(last)),
        None => at(first),
    }
}

/// The drawing as an open question shows it to one seat.
pub fn open(canvas: &Value, kept: &Value, step: &Value, seat: &str) -> Value {
    let marks: Vec<Value> = seen(kept, Some(seat))
        .filter(|mark| mark["gone"].is_null())
        .cloned()
        .collect();
    json!({"sketch": {
        "id": canvas["id"], "label": canvas["label"],
        "width": width(canvas), "height": height(canvas), "marks": marks,
        "most": step["most"].as_i64().unwrap_or(1).clamp(1, MOST_AT_ONCE),
        "quiet": step["quiet"] == true,
        "layer": layer(canvas, step).map_or(Value::Null, |row| row["label"].clone()),
        "seen": layer(canvas, step).map_or(Value::Null, |row| row["seen"].clone()),
    }})
}

/// Read what a seat drew. Anything that is not a mark on this drawing is refused.
pub fn drawn(open: &Value, marks: &Value) -> Result<Vec<Value>, String> {
    let (wide, high) = (width(open), height(open));
    let found: Vec<&Value> = rows(marks).collect();
    let most = open["most"].as_i64().unwrap_or(1);
    if found.is_empty() {
        return Err("Draw something first".into());
    }
    if found.len() as i64 > most {
        return Err(match most {
            1 => "Draw one mark".into(),
            most => format!("Draw at most {most} marks"),
        });
    }
    let held = rows(&open["marks"]).count();
    if held + found.len() > MOST_MARKS {
        return Err(FULL.into());
    }
    let read = |mark: &Value| -> Result<Value, String> {
        let mut points = vec![];
        for point in rows(&mark["points"]) {
            let (Some(x), Some(y)) = (point[0].as_i64(), point[1].as_i64()) else {
                return Err("A mark is made of whole numbers".into());
            };
            if !(0..=wide).contains(&x) || !(0..=high).contains(&y) {
                return Err("Stay on the drawing".into());
            }
            points.push(json!([x, y]));
        }
        if points.is_empty() || points.len() > MOST_POINTS {
            return Err(format!("A mark has from 1 to {MOST_POINTS} points"));
        }
        let said = words(&mark["says"], "");
        if said.chars().count() > MOST_WORDS {
            return Err(format!("Say what it is in at most {MOST_WORDS} characters"));
        }
        if open["quiet"] == true {
            return Ok(json!({ "points": points }));
        }
        if said.is_empty() {
            return Err("Say what each mark is, for who cannot see it".into());
        }
        Ok(json!({"points": points, "says": said}))
    };
    found.into_iter().map(read).collect()
}

/// A mark for where nobody is there to draw one.
pub fn simplest(open: &Value) -> Value {
    json!([{"points": [[width(open) / 2, height(open) / 2]], "says": "A mark"}])
}

/// Every drawing as one seat sees it, or as the GM does.
pub fn shown(
    canvases: &Value,
    kept: &Value,
    seat: Option<&str>,
    name: impl Fn(&str) -> String,
) -> Vec<Value> {
    rows(canvases)
        .filter_map(|canvas| {
            let held = &kept[canvas["id"].as_str()?];
            let layers = |mark: &Value| {
                let row = rows(&canvas["layers"]).find(|row| row["id"] == mark["layer"]);
                row.map_or(Value::Null, |row| row["label"].clone())
            };
            let marks: Vec<Value> = seen(held, seat)
                .filter(|mark| mark["gone"].is_null())
                .map(|mark| {
                    let mut mark = mark.clone();
                    mark["who"] = json!(name(mark["by"].as_str().unwrap_or("")));
                    mark["on"] = layers(&mark);
                    mark
                })
                .collect();
            (!marks.is_empty()).then(|| {
                json!({"id": canvas["id"], "label": canvas["label"],
                    "width": width(canvas), "height": height(canvas), "marks": marks})
            })
        })
        .collect()
}

/// The line that the table hears when a drawing changes.
pub fn told(event: &Value, name: impl Fn(&str) -> String) -> Option<String> {
    let said = event.get("payload").filter(|said| said.is_object())?;
    let who = name(said["by"].as_str()?);
    let on = words(&said["label"], "the drawing");
    if said["to"].is_array() {
        return Some(format!(
            "{who} changes a part of {on} that not everyone sees."
        ));
    }
    let marks: Vec<String> = rows(&said["marks"]).map(says).collect();
    let marks = marks.join(", ");
    Some(match said["does"].as_str()? {
        "remove" => format!("{who} takes this off {on}: {marks}."),
        "restore" => format!("{who} puts this back on {on}: {marks}."),
        "choose" => format!("{who} points at this on {on}: {marks}."),
        _ => format!("{who} draws on {on}: {marks}."),
    })
}

/// Take out of a view the marks that are for others.
pub fn hide(map: &mut Map<String, Value>, seat: &str) {
    if let Some(all) = map.get_mut("drawings").and_then(Value::as_object_mut) {
        for held in all.values_mut() {
            if let Some(marks) = held.get_mut("marks").and_then(Value::as_array_mut) {
                marks.retain(|mark| readable(mark, seat));
            }
        }
    }
    if map.get("id").is_some_and(|id| id == "sketched") && !readable(&map["payload"], seat) {
        if let Some(said) = map.get_mut("payload").and_then(Value::as_object_mut) {
            said.remove("marks");
        }
    }
}

/// Why this action cannot be begun yet.
pub fn blocked(kept: &Value, procedure: &Value, seat: &str) -> Option<String> {
    let needs = |step: &&Value| {
        step["op"] == "sketch"
            && ["choose", "remove", "restore"]
                .iter()
                .any(|does| step["do"] == *does)
            && step["none"] != "skip"
    };
    // A step that draws first may leave the mark that a later one needs.
    let first = rows(&procedure["steps"]).find(|step| step["op"] == "sketch")?;
    let held = &kept[first["canvas"].as_str().unwrap_or("")];
    (needs(&first) && meant(held, first, seat).is_empty()).then(|| NO_MARK.to_string())
}

/// What later steps can read, by what it adds to the name of the result.
pub fn results(step: &Value) -> &'static [(&'static str, &'static str)] {
    match step["do"] == "choose" {
        true => &[
            ("", "text"),
            (".by", "text"),
            (".across", "number"),
            (".up", "number"),
        ],
        false => &[("", "number")],
    }
}

/// What is wrong with a `sketch` step, and where. `known` and `layered` say whether
/// the book has its drawing and its layer.
pub fn faults(step: &Value, known: bool, layered: bool) -> Vec<(&'static str, &'static str)> {
    let mut out = vec![];
    let does = step["do"].as_str().unwrap_or("draw");
    if !DOES.contains(&does) {
        out.push(("do", "choose what happens to the drawing"));
    }
    if !known {
        out.push(("canvas", "choose a drawing of this book"));
    } else if !layered {
        out.push(("layer", "choose a layer of this drawing"));
    }
    let named = step["as"].as_str().is_some_and(|name| !name.is_empty());
    if ["choose", "count"].contains(&does) && !named {
        out.push(("as", "name the result so later steps can read it"));
    }
    if !step["most"].is_null()
        && !(step["most"].as_i64()).is_some_and(|most| (1..=MOST_AT_ONCE).contains(&most))
    {
        out.push(("most", "a player draws from 1 to 12 marks at once"));
    }
    let who = &step["by"]["who"];
    let known = who
        .as_str()
        .is_some_and(|who| crate::seats::WHO.contains(&who));
    if !step["by"].is_null() && !known {
        out.push(("by.who", "choose who draws"));
    }
    if !step["whose"].is_null() && !WHOSE.iter().any(|whose| step["whose"] == *whose) {
        out.push(("whose", "choose whose marks are meant"));
    }
    if !step["quiet"].is_null() && !step["quiet"].is_boolean() {
        out.push(("quiet", "this is on or off"));
    }
    if !step["none"].is_null() && !["refuse", "skip"].iter().any(|none| step["none"] == *none) {
        out.push(("none", "choose what happens when there is no mark"));
    }
    out
}

/// What is wrong with the drawings of a book, and where.
pub fn canvas_faults(document: &Value) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = vec![];
    let mut named = vec![];
    for (at, canvas) in rows(&document["canvases"]).enumerate() {
        let mut fault = |field: &str, text: &str| {
            out.push((format!("canvases.{at}.{field}"), text.to_string()));
        };
        let id = canvas["id"].as_str().unwrap_or("");
        if id.is_empty() || named.contains(&id) {
            fault("id", "give this drawing a name of its own");
        }
        named.push(id);
        for key in canvas.as_object().into_iter().flat_map(Map::keys) {
            if !CANVAS_KEYS.contains(&key.as_str()) {
                fault(key, "a drawing has no such setting");
            }
        }
        for key in ["width", "height"] {
            if !canvas[key].is_null()
                && !(canvas[key].as_i64()).is_some_and(|size| (20..=2000).contains(&size))
            {
                fault(key, "a drawing measures from 20 to 2000");
            }
        }
        if rows(&canvas["layers"]).count() > MOST_LAYERS {
            fault("layers", "a drawing has at most 8 layers");
        }
        let mut layers = vec![];
        for (n, layer) in rows(&canvas["layers"]).enumerate() {
            let mut fault = |field: &str, text: &str| fault(&format!("layers.{n}.{field}"), text);
            let id = layer["id"].as_str().unwrap_or("");
            if id.is_empty() || layers.contains(&id) {
                fault("id", "give this layer a name of its own");
            }
            layers.push(id);
            for key in layer.as_object().into_iter().flat_map(Map::keys) {
                if !LAYER_KEYS.contains(&key.as_str()) {
                    fault(key, "a layer has no such setting");
                }
            }
            if !layer["seen"].is_null() && !SEEN.iter().any(|seen| layer["seen"] == *seen) {
                fault("seen", "choose who sees this layer");
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mark_stays_on_the_drawing_and_says_what_it_is() {
        let canvas = json!({"id": "map", "width": 100, "height": 50});
        let asks = open(&canvas, &Value::Null, &json!({"most": 2}), "ada");
        let asks = &asks["sketch"];
        let mark = |x: i64, says: &str| json!({"points": [[0, 0], [x, 50]], "says": says});
        assert_eq!(drawn(asks, &json!([mark(100, "river")])).unwrap().len(), 1);
        for wrong in [
            json!([]),
            json!([mark(101, "river")]),
            json!([mark(1, " ")]),
            json!([mark(1, "a"), mark(1, "b"), mark(1, "c")]),
            json!([{"points": [], "says": "x"}]),
            json!([{"points": [[1.5, 2]], "says": "x"}]),
        ] {
            assert!(drawn(asks, &wrong).is_err(), "{wrong}");
        }
        assert!(drawn(asks, &simplest(asks)).is_ok());
    }

    #[test]
    fn a_private_mark_reaches_only_who_it_is_for() {
        let canvas = json!({"id": "map", "layers": [{"id": "notes", "seen": "own"}]});
        let to = meant_for(layer(&canvas, &json!({"layer": "notes"})), "ada", &[]);
        let kept = json!({"marks": [
            {"id": "1", "by": "ada", "layer": "notes", "to": to, "points": [[1, 1]], "says": "gold"},
            {"id": "2", "by": "ada", "points": [[2, 2]], "says": "river"}]});
        let count = |step: Value, seat| meant(&kept, &step, seat).len();
        assert_eq!(count(json!({}), "ada"), 2);
        assert_eq!(count(json!({}), "bo"), 1);
        assert_eq!(count(json!({"whose": "own"}), "bo"), 0);
        let mut view = json!({"drawings": {"map": kept}});
        hide(view.as_object_mut().unwrap(), "bo");
        assert!(!view.to_string().contains("gold"));
    }
}
