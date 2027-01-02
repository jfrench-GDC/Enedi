//! The control a player uses to draw on a drawing that the table keeps.
//!
//! A line follows the pointer. The same marks can be made with two numbers and a
//! press, spot by spot, and every mark that is there is also written out in words, so
//! nobody needs a pointer or has to see the picture to draw or to read it.
use crate::{Studio, paper, pickers, shell};
use enedi_core::sketches;
use rune::*;
use rune_kit::*;
use serde_json::{Value, json};

const TALL: f32 = 300.0;

fn key_of(action: &Value) -> String {
    crate::picking::draft_key(action["id"].as_str().unwrap_or(""))
}

fn rows(node: &Value) -> &[Value] {
    node.as_array().map_or(&[], Vec::as_slice)
}

/// The marks of a half-made answer, and where the next spot goes.
fn kept(s: &Studio, key: &str) -> Value {
    (s.drafts.get(key))
        .and_then(|kept| serde_json::from_str::<Value>(&kept.text).ok())
        .filter(Value::is_object)
        .unwrap_or_else(|| json!({"marks": [], "made": 0}))
}

fn keep(s: &mut Studio, key: &str, now: &Value) {
    s.drafts
        .insert(key.to_owned(), TextEdit::new(now.to_string()));
}

fn says_key(key: &str, mark: &Value) -> String {
    format!("{key}/says-{}", mark["n"])
}

/// The answer as the table takes it.
pub fn answer(s: &Studio, action: &Value) -> Value {
    let key = key_of(action);
    let marks = kept(s, &key);
    let marks = rows(&marks["marks"]).iter().map(|mark| {
        let says = s.drafts.get(&says_key(&key, mark));
        json!({"points": mark["points"], "says": says.map_or("", |said| said.text.trim())})
    });
    json!({"marks": marks.collect::<Vec<_>>()})
}

/// Why the table would not take this yet, in the rules' own words.
pub fn unfinished(s: &Studio, action: &Value) -> Option<String> {
    sketches::drawn(&action["sketch"], &answer(s, action)["marks"]).err()
}

/// Forget a half-made answer once it is sent.
pub fn clear(s: &mut Studio, action: &str) {
    let key = crate::picking::draft_key(action);
    s.drafts.retain(|name, _| !name.starts_with(&key));
}

/// Where the drawing lies in the space it is drawn in, and how large.
#[derive(Clone, Copy)]
struct Frame {
    left: f32,
    top: f32,
    scale: f32,
    wide: f32,
    high: f32,
}

impl Frame {
    fn of(canvas: &Value, size: (f32, f32)) -> Self {
        let (wide, high) = (
            sketches::width(canvas) as f32,
            sketches::height(canvas) as f32,
        );
        let scale = (size.0 / wide).min(size.1 / high).max(0.001);
        Self {
            left: (size.0 - wide * scale) / 2.0,
            top: (size.1 - high * scale) / 2.0,
            scale,
            wide,
            high,
        }
    }

    fn place(&self, point: &Value) -> [f32; 2] {
        let at = |side: usize| point[side].as_i64().unwrap_or(0) as f32;
        [
            self.left + at(0) * self.scale,
            self.top + (self.high - at(1)) * self.scale,
        ]
    }

    /// The nearest point of the drawing, counted from its lower left corner.
    fn back(&self, x: f32, y: f32) -> Value {
        let across = ((x - self.left) / self.scale).clamp(0.0, self.wide);
        let up = (self.high - (y - self.top) / self.scale).clamp(0.0, self.high);
        json!([across.round() as i64, up.round() as i64])
    }
}

fn shape(k: &Kit, canvas: &Value, mine: &[Value], size: (f32, f32)) -> Shape {
    let frame = Frame::of(canvas, size);
    let ink = match k.dark {
        true => paper::paper(),
        false => paper::ink(),
    };
    let sheet = [
        frame.left,
        frame.top,
        frame.wide * frame.scale,
        frame.high * frame.scale,
    ];
    let mut shape = Shape::new().rounded_rect(sheet, 4.0, ink.alpha(0.08));
    let old = rows(&canvas["marks"])
        .iter()
        .map(|mark| (mark, ink.alpha(0.8)));
    for (mark, colour) in old.chain(mine.iter().map(|mark| (mark, shell::brass()))) {
        let points: Vec<[f32; 2]> = rows(&mark["points"])
            .iter()
            .map(|point| frame.place(point))
            .collect();
        shape = match points.as_slice() {
            [] => shape,
            [spot] => shape.rounded_rect([spot[0] - 4.0, spot[1] - 4.0, 8.0, 8.0], 4.0, colour),
            _ => shape.stroke(points, 2.5, colour),
        };
    }
    shape
}

/// What is on a drawing in words: one line for each mark.
pub fn lines(canvas: &Value) -> Vec<String> {
    let marks = rows(&canvas["marks"]).iter();
    marks
        .map(|mark| {
            let on = mark["on"].as_str().map(|on| format!(", on {on}"));
            format!(
                "{}: {}, {}{}",
                mark["who"].as_str().unwrap_or(""),
                sketches::says(mark),
                sketches::place(mark),
                on.unwrap_or_default()
            )
        })
        .collect()
}

/// A drawing as it stands between two questions.
pub fn standing(k: &Kit, canvas: &Value) -> El {
    let id = canvas["id"].as_str().unwrap_or("");
    let (kit, drawn) = (k.clone(), canvas.clone());
    let mut panel = col()
        .w_full()
        .gap(4.0)
        .key(format!("drawing-{id}"))
        .child(shell::kicker(
            k,
            canvas["label"].as_str().unwrap_or("Drawing"),
        ))
        .child(
            el().w_full()
                .h(TALL * 0.8)
                .shape_with(move |size, _| shape(&kit, &drawn, &[], (size[0], size[1]))),
        );
    for line in lines(canvas) {
        panel = panel.child(shell::prose(k, &line));
    }
    panel
}

/// Begin a new mark here. Where one more is too many, the last one makes room.
fn begin(now: &mut Value, most: i64, points: Value) {
    let made = now["made"].as_i64().unwrap_or(0) + 1;
    now["made"] = json!(made);
    if let Some(marks) = now["marks"].as_array_mut() {
        // One mark is simply drawn again, and keeps what it is called.
        let n = match (marks.len() as i64 >= most, marks.pop()) {
            (true, Some(last)) => last["n"].clone(),
            (false, last) => {
                marks.extend(last);
                json!(made)
            }
            (true, None) => json!(made),
        };
        marks.push(json!({"n": n, "points": points}));
    }
}

/// Carry the last mark on to this point.
fn carry_on(now: &mut Value, point: Value, far: i64) {
    let Some(mark) = now["marks"]
        .as_array_mut()
        .and_then(|marks| marks.last_mut())
    else {
        return;
    };
    let Some(points) = mark["points"].as_array_mut() else {
        return;
    };
    let side = |at: &Value, side: usize| at[side].as_i64().unwrap_or(0);
    let near = points.last().is_some_and(|last| {
        (side(last, 0) - side(&point, 0))
            .abs()
            .max((side(last, 1) - side(&point, 1)).abs())
            < far
    });
    if near {
        return;
    }
    if points.len() >= sketches::MOST_POINTS {
        // Leave out every other point, so that a long line keeps its whole way.
        let mut at = 0;
        points.retain(|_| {
            at += 1;
            at % 2 == 1
        });
    }
    points.push(point);
}

pub fn panel(s: &Studio, k: &Kit, action: &Value) -> El {
    let canvas = &action["sketch"];
    let key = key_of(action);
    let now = kept(s, &key);
    let mine = rows(&now["marks"]).to_vec();
    let most = canvas["most"].as_i64().unwrap_or(1);
    let (wide, high) = (sketches::width(canvas), sketches::height(canvas));
    let fine = (wide.max(high) / 100).max(1);
    let (kit, drawing, fresh) = (k.clone(), canvas.clone(), mine.clone());
    let (table, store) = (canvas.clone(), key.clone());
    let sheet = el()
        .w_full()
        .h(TALL)
        .key(format!("{key}/sheet"))
        .shape_with(move |size, _| shape(&kit, &drawing, &fresh, (size[0], size[1])))
        .on_drag(move |s: &mut Studio, drag: &mut Drag, tx: &mut Tx| {
            if drag.w < 1.0 || drag.cancelled() {
                return;
            }
            let frame = Frame::of(&table, (drag.w, drag.h));
            let point = frame.back(drag.x, drag.y);
            let mut now = kept(s, &store);
            match drag.phase {
                Phase::Down => begin(&mut now, most, json!([point])),
                _ => carry_on(&mut now, point, fine),
            }
            keep(s, &store, &now);
            tx.instant();
        });
    let spot = [
        now["across"].as_i64().unwrap_or(wide / 2).clamp(0, wide),
        now["up"].as_i64().unwrap_or(high / 2).clamp(0, high),
    ];
    let number = |part: &'static str, label: &str, value: i64, most: i64| {
        let store = key.clone();
        pickers::number(
            k,
            s,
            &format!("{key}/{part}"),
            label,
            value,
            0..=most,
            move |s, n| {
                let mut now = kept(s, &store);
                now[part] = json!(n);
                keep(s, &store, &now);
            },
        )
    };
    let press = |label: &str, part: &str, run: fn(&mut Value, i64, Value)| {
        let store = key.clone();
        Button::new(label.to_owned())
            .variant(ButtonVariant::Outline)
            .on_press(move |s: &mut Studio| {
                let mut now = kept(s, &store);
                run(&mut now, most, json!(spot));
                keep(s, &store, &now);
            })
            .build(k)
            .press_on_return()
            .key(format!("{key}/{part}"))
    };
    let mut panel = col()
        .w_full()
        .min_w(0.0)
        .gap(6.0)
        .key(key.clone())
        .child(shell::prose(
            k,
            match most {
                1 => "Draw one mark with the pointer, or set its points by number.",
                _ => "Draw with the pointer, or set the points of each mark by number.",
            },
        ));
    let only = match canvas["seen"].as_str() {
        Some("own") => "Only you and the GM will see this.",
        Some("team") => "Only your team and the GM will see this.",
        _ => "",
    };
    if !only.is_empty() {
        panel = panel.child(shell::prose(k, only));
    }
    let mut tools = row()
        .w_full()
        .gap(8.0)
        .flex_wrap()
        .items_end()
        .child(number("across", "Across", spot[0], wide))
        .child(number("up", "Up", spot[1], high))
        .child(press("Start a mark here", "spot", |now, most, point| {
            begin(now, most, json!([point]));
        }));
    if !mine.is_empty() {
        tools = tools.child(press("Draw on to here", "on", |now, _, point| {
            carry_on(now, point, 1);
        }));
    }
    panel = panel.child(sheet).child(tools);
    for (at, mark) in mine.iter().enumerate() {
        let mut line = col()
            .w_full()
            .gap(4.0)
            .child(shell::prose(k, &format!("Your mark {}", at + 1)));
        if canvas["quiet"] != true {
            line = line.child(pickers::text_line(
                k,
                s,
                &says_key(&key, mark),
                "What it is",
                |_, _| {},
            ));
        }
        let (store, n) = (key.clone(), mark["n"].clone());
        line = line.child(
            Button::new("Take it off")
                .variant(ButtonVariant::Outline)
                .on_press(move |s: &mut Studio| {
                    let mut now = kept(s, &store);
                    if let Some(marks) = now["marks"].as_array_mut() {
                        marks.retain(|mark| mark["n"] != n);
                    }
                    keep(s, &store, &now);
                    s.drafts.remove(&format!("{store}/says-{n}"));
                })
                .build(k)
                .press_on_return()
                .key(format!("{key}/off-{}", mark["n"])),
        );
        panel = panel.child(line);
    }
    let there = rows(&canvas["marks"]);
    if !there.is_empty() {
        panel = panel.child(shell::kicker(k, "Already there"));
        for (at, mark) in there.iter().enumerate() {
            let line = format!("{}, {}", sketches::says(mark), sketches::place(mark));
            panel = panel.child(shell::prose(k, &line).key(format!("{key}/there-{at}")));
        }
    }
    panel
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_long_line_keeps_its_ends_and_fits_one_mark() {
        let mut now = json!({"marks": [], "made": 0});
        begin(&mut now, 2, json!([[0, 0]]));
        for x in 1..=400 {
            carry_on(&mut now, json!([x, x]), 1);
        }
        let points = rows(&now["marks"][0]["points"]);
        assert!(points.len() <= sketches::MOST_POINTS, "{}", points.len());
        assert_eq!(
            (&points[0], points.last().unwrap()),
            (&json!([0, 0]), &json!([400, 400]))
        );
        // Another mark beside it, and then the second one drawn anew.
        begin(&mut now, 2, json!([[1, 1]]));
        begin(&mut now, 2, json!([[2, 2]]));
        let marks = rows(&now["marks"]);
        assert_eq!(marks.len(), 2);
        assert_eq!(
            (&marks[1]["n"], &marks[1]["points"]),
            (&json!(2), &json!([[2, 2]]))
        );
    }
}
