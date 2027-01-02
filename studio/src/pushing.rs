//! The control a player uses to push a piece along a board.
//!
//! A player draws the push on the picture or sets its three numbers. Both change the
//! same draft, and the table adds the same chance of going astray to either, so
//! nobody needs a pointer or a steady hand. What the picture shows is also written
//! out in words.
use crate::{Studio, paper, pickers, shell};
use enedi_core::skill_tests::{self as skill, Push};
use rune::*;
use rune_kit::*;
use serde_json::{Value, json};

const TALL: f32 = 340.0;

/// The push as it stands: what the player set so far, or one down the middle.
pub fn now(s: &Studio, action: &Value) -> Push {
    let board = &action["launch"];
    let kept = (s.drafts).get(&crate::picking::draft_key(
        action["id"].as_str().unwrap_or(""),
    ));
    kept.and_then(|kept| serde_json::from_str::<Value>(&kept.text).ok())
        .and_then(|kept| Push::read(&kept))
        .unwrap_or_else(|| skill::simplest(board, pieces(board)))
}

fn pieces(board: &Value) -> &[Value] {
    board["pieces"].as_array().map_or(&[], Vec::as_slice)
}

/// Why the table would refuse this push.
pub fn unfinished(s: &Studio, action: &Value) -> Option<String> {
    let board = &action["launch"];
    skill::refused(board, pieces(board), now(s, action)).err()
}

fn keep(s: &mut Studio, key: &str, push: Push) {
    let text = push.to_value().to_string();
    s.drafts.insert(key.to_owned(), TextEdit::new(text));
}

/// Where the board lies in the space it is drawn in, and how large.
#[derive(Clone, Copy)]
struct Frame {
    left: f32,
    top: f32,
    scale: f32,
    length: f32,
}

impl Frame {
    fn of(board: &Value, size: (f32, f32)) -> Self {
        let (wide, long) = (skill::width(board) as f32, skill::length(board) as f32);
        let scale = (size.0 / wide).min(size.1 / long).max(0.001);
        Self {
            left: (size.0 - wide * scale) / 2.0,
            top: (size.1 - long * scale) / 2.0,
            scale,
            length: long,
        }
    }

    /// The near edge of the board is at the bottom.
    fn place(&self, x: f32, y: f32) -> [f32; 2] {
        [
            self.left + x * self.scale,
            self.top + (self.length - y) * self.scale,
        ]
    }

    fn back(&self, x: f32, y: f32) -> (f32, f32) {
        (
            (x - self.left) / self.scale,
            self.length - (y - self.top) / self.scale,
        )
    }
}

fn slide(board: &Value) -> f32 {
    board["slide"]
        .as_i64()
        .map_or(skill::length(board) as f32 * 1.25, |slide| slide as f32)
}

/// Where the piece would stop if nothing were in its way.
fn tip(board: &Value, push: Push) -> (f32, f32) {
    let start = (push.from as f32, skill::size(board) as f32 / 2.0);
    let (dx, dy) = (
        push.at as f32 - start.0,
        skill::length(board) as f32 - start.1,
    );
    let far = (dx * dx + dy * dy).sqrt().max(1.0);
    let goes = slide(board) * push.strength as f32 / 100.0;
    (start.0 + dx / far * goes, start.1 + dy / far * goes)
}

/// The push that a line drawn from `from` to this place on the board stands for.
fn drawn(board: &Value, from: f32, to: (f32, f32)) -> Push {
    let (first, last) = skill::starts(board);
    let from = (from.round() as i64).clamp(first, last);
    let half = skill::size(board) as f32 / 2.0;
    let (dx, dy) = (to.0 - from as f32, (to.1 - half).max(1.0));
    let at = from as f32 + dx * (skill::length(board) as f32 - half) / dy;
    let strength = (dx * dx + dy * dy).sqrt() * 100.0 / slide(board).max(1.0);
    Push {
        from,
        at: (at.round() as i64).clamp(0, skill::width(board)),
        strength: (strength.round() as i64).clamp(1, 100),
    }
}

fn ring(at: [f32; 2], radius: f32) -> Vec<[f32; 2]> {
    (0..40)
        .map(|n| {
            let turn = n as f32 * std::f32::consts::TAU / 40.0;
            [at[0] + radius * turn.cos(), at[1] + radius * turn.sin()]
        })
        .collect()
}

/// The board from above, with the pieces on it and the push being planned.
fn shape(k: &Kit, board: &Value, push: Option<Push>, size: (f32, f32)) -> Shape {
    let frame = Frame::of(board, size);
    let ink = match k.dark {
        true => paper::paper(),
        false => paper::ink(),
    };
    let (wide, long) = (skill::width(board) as f32, skill::length(board) as f32);
    let rect = |left: f32, right: f32, from: f32, to: f32| {
        let (low, high) = (frame.place(left, to), frame.place(right, from));
        [low[0], low[1], high[0] - low[0], high[1] - low[1]]
    };
    let mut shape = Shape::new().rounded_rect(rect(0.0, wide, 0.0, long), 4.0, ink.alpha(0.08));
    let number = |node: &Value, otherwise: f32| node.as_i64().map_or(otherwise, |n| n as f32);
    // The first place in the book counts first, so it is drawn on top.
    let zones = board["zones"].as_array().into_iter().flatten();
    for zone in zones.collect::<Vec<_>>().into_iter().rev() {
        let fill = ink.alpha(0.10);
        shape = match zone["ring"].as_i64() {
            Some(radius) => {
                let at = frame.place(
                    number(&zone["across"], wide / 2.0),
                    number(&zone["from"], long / 2.0),
                );
                let edge = ring(at, radius as f32 * frame.scale);
                let mut line = edge.clone();
                line.push(edge[0]);
                shape.fill(edge, fill).stroke(line, 1.0, ink.alpha(0.5))
            }
            None => {
                let (left, right) = (number(&zone["left"], 0.0), number(&zone["right"], wide));
                let (from, to) = (number(&zone["from"], 0.0), number(&zone["to"], long));
                let (a, b) = (frame.place(left, from), frame.place(right, from));
                shape.rect(rect(left, right, from, to), fill).line(
                    a,
                    b,
                    1.0,
                    LineCap::Round,
                    ink.alpha(0.5),
                )
            }
        };
    }
    if let Some(short) = board["short"].as_i64().filter(|short| *short > 0) {
        let (a, b) = (
            frame.place(0.0, short as f32),
            frame.place(wide, short as f32),
        );
        shape = shape.line(a, b, 2.0, LineCap::Round, shell::brass());
    }
    let radius = skill::size(board) as f32 * frame.scale / 2.0;
    for piece in pieces(board) {
        let at = frame.place(number(&piece["x"], 0.0), number(&piece["y"], 0.0));
        shape = shape.fill(ring(at, radius), ink.alpha(0.75));
    }
    if let Some(push) = push {
        let start = frame.place(push.from as f32, skill::size(board) as f32 / 2.0);
        let end = tip(board, push);
        let end = frame.place(end.0.clamp(0.0, wide), end.1.clamp(0.0, long));
        shape = shape
            .line(start, end, 2.0, LineCap::Round, shell::brass())
            .fill(ring(start, radius), shell::brass());
    }
    shape
}

/// What lies on a board, in words: one line for each piece.
pub fn lines(board: &Value) -> Vec<String> {
    let rows = pieces(board).iter().map(|piece| {
        let who = piece["who"].as_str().unwrap_or("");
        let points = piece["points"].as_i64().unwrap_or(0);
        match piece["zone"].as_str().filter(|zone| !zone.is_empty()) {
            Some(zone) => format!("{who}: {points} in {zone}"),
            None => format!("{who}: nothing yet"),
        }
    });
    rows.collect()
}

/// A board that nobody is playing on right now.
pub fn picture(k: &Kit, board: &Value) -> El {
    let (kit, drawn) = (k.clone(), board.clone());
    el().w_full()
        .h(TALL * 0.7)
        .shape_with(move |size, _| shape(&kit, &drawn, None, (size[0], size[1])))
}

/// The board as it stands between two questions.
pub fn standing(k: &Kit, board: &Value) -> El {
    let id = board["id"].as_str().unwrap_or("");
    let mut panel = col()
        .w_full()
        .gap(4.0)
        .key(format!("board-{id}"))
        .child(shell::kicker(k, board["label"].as_str().unwrap_or("Board")))
        .child(picture(k, board));
    for line in lines(board) {
        panel = panel.child(shell::prose(k, &line));
    }
    panel
}

pub fn panel(s: &Studio, k: &Kit, action: &Value) -> El {
    let board = &action["launch"];
    let id = action["id"].as_str().unwrap_or("");
    let key = crate::picking::draft_key(id);
    let push = now(s, action);
    let (first, last) = skill::starts(board);
    let (kit, drawing) = (k.clone(), board.clone());
    let (table, store) = (board.clone(), key.clone());
    let view = el()
        .w_full()
        .h(TALL)
        .key(format!("{key}/board"))
        .shape_with(move |size, _| shape(&kit, &drawing, Some(push), (size[0], size[1])))
        .on_drag(move |s: &mut Studio, drag: &mut Drag, tx: &mut Tx| {
            if drag.w < 1.0 || drag.cancelled() {
                return;
            }
            let frame = Frame::of(&table, (drag.w, drag.h));
            let (from, _) = frame.back(drag.start_x, drag.start_y);
            let moved = drag.dx.hypot(drag.dy) > 4.0;
            // A press alone moves the start and keeps the rest.
            let next = match moved {
                true => drawn(&table, from, frame.back(drag.x, drag.y)),
                false => Push {
                    from: (from.round() as i64).clamp(first, last),
                    ..push
                },
            };
            keep(s, &store, next);
            tx.instant();
        });
    let number = |part: &str, label: &str, now: i64, range, set: fn(Push, i64) -> Push| {
        let store = key.clone();
        pickers::number(
            k,
            s,
            &format!("{key}/{part}"),
            label,
            now,
            range,
            move |s, n| keep(s, &store, set(push, n)),
        )
    };
    let wide = skill::width(board);
    let mut panel = col()
        .w_full()
        .min_w(0.0)
        .gap(6.0)
        .key(key.clone())
        .child(shell::prose(
            k,
            "Draw the push on the board from its near edge, or set the numbers. Both count the same.",
        ))
        .child(view)
        .child(
            row()
                .w_full()
                .gap(8.0)
                .flex_wrap()
                .child(number("from", "Start, from the left", push.from, first..=last, |push, n| {
                    Push { from: n, ..push }
                }))
                .child(number("at", "Aim at the far edge", push.at, 0..=wide, |push, n| Push {
                    at: n,
                    ..push
                }))
                .child(number("strength", "Strength", push.strength, 1..=100, |push, n| Push {
                    strength: n,
                    ..push
                })),
        );
    if let Some(wobble) = board["wobble"].as_i64().filter(|wobble| *wobble > 0) {
        let line = format!("It can go up to {wobble}% astray, whichever way you set it.");
        panel = panel.child(shell::prose(k, &line));
    }
    let places = board["zones"].as_array().into_iter().flatten();
    let places: Vec<String> = places
        .map(|zone| {
            let label = zone["label"].as_str().unwrap_or("");
            let points = zone["points"].as_i64().unwrap_or(0);
            match zone["ring"].as_i64() {
                Some(_) => format!(
                    "{label} scores {points}, {} from the left and {} along",
                    zone["across"].as_i64().unwrap_or(wide / 2),
                    zone["from"].as_i64().unwrap_or(skill::length(board) / 2)
                ),
                None => format!(
                    "{label} scores {points}, from {} to {} along",
                    zone["from"].as_i64().unwrap_or(0),
                    zone["to"].as_i64().unwrap_or(skill::length(board))
                ),
            }
        })
        .collect();
    panel = panel.child(shell::prose(k, &format!("{}.", places.join(". "))));
    let (x, y) = tip(board, push);
    let stop = format!(
        "With nothing in its way it stops {} from the left and {} along.",
        x.round() as i64,
        y.round() as i64
    );
    panel = panel.child(shell::prose(k, &stop));
    for line in lines(board) {
        panel = panel.child(shell::prose(k, &line));
    }
    panel
}

/// The answer as the table takes it.
pub fn answer(s: &Studio, action: &Value) -> Value {
    json!(now(s, action).to_value())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_drawn_push_and_its_numbers_are_the_same_push() {
        let board = json!({"width": 200, "length": 600, "size": 20, "slide": 600});
        for push in [(100, 100, 50), (30, 120, 80), (180, 60, 35)] {
            let (from, at, strength) = push;
            let push = Push { from, at, strength };
            let end = tip(&board, push);
            let again = drawn(&board, from as f32, end);
            assert!((again.at - at).abs() <= 1, "{again:?} {push:?}");
            assert_eq!((again.from, again.strength), (from, strength));
            let frame = Frame::of(&board, (300.0, 340.0));
            let spot = frame.place(end.0, end.1);
            let back = frame.back(spot[0], spot[1]);
            assert!((back.0 - end.0).abs() < 0.1 && (back.1 - end.1).abs() < 0.1);
        }
    }
}
