//! What hides and shelters on a board: ground, walls and pieces. And pieces that
//! face one way.
use super::*;

const SEES: &[(&str, &str)] = &[
    ("when_open", "Seen through while it is open"),
    ("always", "Always seen through"),
    ("never", "Never seen through"),
];

fn flag(k: &Kit, path: &str, held: &Value, field: &str, words: &str) -> El {
    let (to, on) = (format!("{path}/{field}"), held[field] == true);
    pickers::switch(k, words, &key_for(&to), on, move |s| {
        put(s, &to, if on { Value::Null } else { json!(true) })
    })
}

fn shelter(
    s: &Studio,
    k: &Kit,
    key: &str,
    words: &str,
    held: &Value,
    keep: impl Fn(&mut Studio, Value) + Clone + 'static,
) -> El {
    let now = held["cover"].as_i64().unwrap_or(0);
    pickers::number(k, s, key, words, now, 0..=20, move |s, n| {
        keep(s, if n == 0 { Value::Null } else { json!(n) })
    })
}

/// How a place hides or shelters what is behind it.
pub(super) fn place(
    s: &Studio,
    k: &Kit,
    held: &Value,
    set: impl Fn(&mut Studio, &str, Value) + Clone + 'static,
) -> El {
    let (hides, cover) = (set.clone(), set);
    let on = held["opaque"] == true;
    col()
        .w_full()
        .gap(6.0)
        .child(pickers::switch(
            k,
            "Nobody sees past it",
            "play-board-place-opaque",
            on,
            move |s| hides(s, "opaque", if on { Value::Null } else { json!(true) }),
        ))
        .child(shelter(
            s,
            k,
            "play-board-place-cover",
            "Cover it gives",
            held,
            move |s, value| cover(s, "cover", value),
        ))
}

/// Whether a wall is seen through, and the cover it gives.
pub(super) fn crossing(s: &Studio, k: &Kit, held: &Value, path: &str) -> El {
    let (sees, cover) = (format!("{path}/sees"), format!("{path}/cover"));
    let now = held["sees"].as_str().unwrap_or(SEES[0].0);
    let mut row = row().w_full().gap(6.0).flex_wrap();
    for (id, words) in SEES {
        let to = sees.clone();
        let key = format!("{}-{id}", key_for(&sees));
        row = row.child(press(k, words, key, *id == now, move |s| {
            put(
                s,
                &to,
                if *id == SEES[0].0 {
                    Value::Null
                } else {
                    json!(id)
                },
            )
        }));
    }
    col().w_full().gap(6.0).child(row).child(shelter(
        s,
        k,
        &key_for(&cover.clone()),
        "Cover it gives across it",
        held,
        move |s, value| put(s, &cover, value),
    ))
}

/// Whether a piece hides, shelters and looks one way.
pub(super) fn piece(s: &Studio, k: &Kit, board: &Value, held: &Value, path: &str) -> El {
    let cover = format!("{path}/cover");
    let mut body = col()
        .w_full()
        .gap(6.0)
        .child(flag(
            k,
            path,
            held,
            "hidden",
            "Only its own player sees it, until a rule shows it",
        ))
        .child(flag(k, path, held, "blocks_sight", "Nobody sees past it"))
        .child(shelter(
            s,
            k,
            &key_for(&cover.clone()),
            "Cover it gives to what is behind it",
            held,
            move |s, value| put(s, &cover, value),
        ));
    let mut layouts = rows_of(&board["layouts"]);
    let kinds: Vec<&str> = layouts
        .by_ref()
        .filter_map(|row| row["shape"]["kind"].as_str())
        .collect();
    // Only a cell has sides to face.
    if !kinds
        .iter()
        .any(|kind| matches!(*kind, "squares" | "hexes"))
    {
        return body;
    }
    let words = "It faces one way, so it has a front and a back";
    body = body.child(flag(k, path, held, "faces", words));
    if held["faces"] == true {
        let to = format!("{path}/facing");
        let now = held["facing"].as_u64().unwrap_or(0);
        let sides = match kinds.contains(&"squares") {
            true => shapes::SIDES,
            false => shapes::HEX_SIDES,
        };
        let mut row = row().w_full().gap(6.0).flex_wrap();
        for (side, name) in sides.iter().enumerate() {
            let to = to.clone();
            let key = format!("{}-{side}", key_for(&to));
            row = row.child(press(k, name, key, side as u64 == now, move |s| {
                put(s, &to, if side == 0 { Value::Null } else { json!(side) })
            }));
        }
        body = body
            .child(paper::label(k, "At the start it faces"))
            .child(row);
    }
    body
}

/// What players can't see of a whole board.
pub(super) fn board(s: &Studio, k: &Kit, held: &Value, path: &str) -> El {
    let mut body = col().w_full().gap(6.0);
    if held["each"] == true {
        body = body.child(flag(
            k,
            path,
            held,
            "secret",
            "Nobody sees another player's",
        ));
    }
    let (to, on) = (format!("{path}/sight"), held["sight"].is_object());
    body = body.child(pickers::switch(
        k,
        "Players see only what their own pieces see",
        &key_for(&to),
        on,
        {
            let to = to.clone();
            move |s| put(s, &to, if on { Value::Null } else { json!({"range": 0}) })
        },
    ));
    if !on {
        return body;
    }
    let (range, sight) = (format!("{to}/range"), &held["sight"]);
    body.child(pickers::number(
        k,
        s,
        &key_for(&range),
        "How many places away. 0 is as far as nothing is in the way",
        sight["range"].as_i64().unwrap_or(0),
        0..=WIDEST,
        {
            let range = range.clone();
            move |s, n| write(s, &range, Some(json!(n)))
        },
    ))
    .child(flag(
        k,
        &to,
        sight,
        "ground",
        "Ground stays unknown until a player has seen it",
    ))
}
