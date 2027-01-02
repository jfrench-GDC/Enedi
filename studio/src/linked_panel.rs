//! The tables that play the same deal as this one: who sits where, which are still
//! playing, and how they compare once the results are open. The host decides what a
//! desk may read, so nothing is worked out or held back here.
use crate::{Studio, parts, pickers, shell};
use rune::*;
use rune_kit::*;
use serde_json::{Value, json};

/// Where the words wait that the GM has typed and not sent.
const DRAFT: &str = "@linked:";

fn rows<'a>(node: &'a Value, key: &str) -> &'a [Value] {
    node[key].as_array().map_or(&[], Vec::as_slice)
}

fn words<'a>(node: &'a Value, key: &str) -> &'a str {
    node[key].as_str().unwrap_or("")
}

fn points(row: &Value) -> String {
    match (row["points"].as_i64(), row["missing"] == true) {
        (None, _) => "no result".into(),
        (Some(points), true) => format!("counts as {points}, because it never finished"),
        (Some(points), _) => match row["was"].as_i64() {
            Some(was) => format!("{points} (corrected from {was})"),
            None => points.to_string(),
        },
    }
}

/// The ranking, and below it each place with its result at every table.
pub fn lines(compared: &Value) -> Vec<String> {
    let mut out = Vec::new();
    for row in rows(compared, "ranking") {
        let (name, total) = (words(row, "name"), &row["total"]);
        out.push(match row["place"].as_u64() {
            Some(place) if row["level"] == true => format!("{place}. {name}: {total}, level"),
            Some(place) => format!("{place}. {name}: {total}"),
            None => format!("{name}: not compared"),
        });
    }
    out.push(
        match words(compared, "score") {
            "points" => "These are the points of each table, added up.",
            "places" => {
                "In the same place, a better result counts 2 and a level one 1 against each other table."
            }
            _ => "These count how far ahead a result was of the same place at the other tables.",
        }
        .into(),
    );
    for side in rows(compared, "sides") {
        let told: Vec<String> = rows(side, "rows")
            .iter()
            .map(|row| format!("{}: {}", words(row, "table"), points(row)))
            .collect();
        out.push(format!("{}. {}", words(side, "label"), told.join(", ")));
    }
    for change in rows(compared, "changes") {
        out.push(format!(
            "{} at {} was {} and is {}: {}",
            words(change, "side"),
            words(change, "table"),
            change["was"],
            change["points"],
            words(change, "why")
        ));
    }
    out
}

fn send(s: &mut Studio, mut body: Value) {
    body["op"] = json!("linked");
    s.status.clear();
    s.desk_act("/api/gm/act", body);
}

fn button(k: &Kit, label: &str, key: &str, run: impl Fn(&mut Studio) + 'static) -> El {
    Button::new(label.to_owned())
        .variant(ButtonVariant::Outline)
        .disabled(crate::table::busy())
        .on_press(run)
        .build(k)
        .press_on_return()
        .key(key.to_owned())
}

fn act(k: &Kit, label: &str, key: &str, body: Value) -> El {
    button(k, label, key, move |s| send(s, body.clone()))
}

/// One name to type. It is sent when the line is done.
fn name_line(s: &Studio, k: &Kit, table: &str, seat: &Value, held: &str) -> El {
    let id = words(seat, "id").to_string();
    let key = format!("{DRAFT}{table}/{id}");
    let start = TextEdit::new(held);
    let edit = s.drafts.get(&key).unwrap_or(&start);
    let (edit_key, done_key, first) = (key.clone(), key.clone(), held.to_string());
    let table = table.to_string();
    let label = format!("Who plays {}", words(seat, "name"));
    Field::new()
        .label(label.clone())
        .control(
            TextInput::new(edit)
                .label(label)
                .width(None)
                .on_edit(move |s: &mut Studio| {
                    if !s.drafts.contains_key(&edit_key) {
                        s.drafts.insert(edit_key.clone(), TextEdit::new(&first));
                    }
                    s.draft_mut(&edit_key)
                })
                .on_submit(move |s: &mut Studio, _| {
                    let name = s.drafts.get(&done_key).map(|edit| edit.text.clone());
                    let name = name.unwrap_or_default();
                    send(
                        s,
                        json!({"do": "name", "table": table, "seat": id, "name": name}),
                    );
                })
                .build(k)
                .key(key),
        )
        .build(k)
}

/// The names that are typed and not kept yet, one request each.
fn unsent(s: &Studio, linked: &Value) -> Vec<Value> {
    let mut out = Vec::new();
    for table in rows(linked, "tables") {
        let table = words(table, "id");
        for seat in rows(linked, "seats").iter().map(|seat| words(seat, "id")) {
            let held = words(&linked["people"][table], seat);
            let typed = s.drafts.get(&format!("{DRAFT}{table}/{seat}"));
            if let Some(name) = typed
                .map(|edit| edit.text.trim())
                .filter(|name| *name != held)
            {
                out.push(json!({"table": table, "seat": seat, "name": name}));
            }
        }
    }
    out
}

fn seating(s: &Studio, k: &Kit, linked: &Value) -> El {
    let mut body = col().w_full().min_w(0.0).gap(8.0).child(shell::prose(
        k,
        "Names are optional. They show in the results, and nobody can sit twice.",
    ));
    for table in rows(linked, "tables") {
        let id = words(table, "id");
        body = body.child(shell::kicker(k, words(table, "label")));
        for seat in rows(linked, "seats") {
            let held = words(&linked["people"][id], words(seat, "id"));
            body = body.child(name_line(s, k, id, seat, held));
        }
    }
    for (n, clash) in rows(linked, "clashes").iter().enumerate() {
        body = body.child(shell::prose(k, words(clash, "text")).key(format!("linked-clash-{n}")));
    }
    let names = unsent(s, linked);
    body.child(button(k, "Deal to every table", "linked-deal", move |s| {
        send(s, json!({"do": "deal", "names": names.clone()}))
    }))
    .child(act(
        k,
        "Play at this table only",
        "linked-alone",
        json!({"do": "alone"}),
    ))
}

fn correcting(s: &Studio, k: &Kit, linked: &Value) -> El {
    let picked = format!("{DRAFT}correct");
    let all: Vec<(String, String)> = rows(&linked["compared"], "sides")
        .iter()
        .flat_map(|side| {
            let tables = rows(linked, "tables").iter();
            tables.map(move |table| {
                (
                    format!("{}/{}", words(table, "id"), words(side, "id")),
                    format!("{} at {}", words(side, "label"), words(table, "label")),
                )
            })
        })
        .collect();
    let chosen = s.drafts.get(&picked).map_or("", |edit| edit.text.as_str());
    let mut choose = row().w_full().gap(6.0).flex_wrap();
    for (id, label) in &all {
        let (picked, to) = (picked.clone(), id.clone());
        let on = *id == chosen;
        choose = choose.child(
            Button::new(label.clone())
                .variant(if on {
                    ButtonVariant::Submit
                } else {
                    ButtonVariant::Outline
                })
                .on_press(move |s: &mut Studio| {
                    s.drafts.insert(picked.clone(), TextEdit::new(&to));
                })
                .build(k)
                .press_on_return()
                .key(format!("linked-pick-{}", id.replace('/', "-"))),
        );
    }
    let choose = col()
        .w_full()
        .min_w(0.0)
        .gap(6.0)
        .child(shell::kicker(k, "Correct a result"))
        .child(choose);
    let mut body = col().w_full().min_w(0.0).gap(6.0).child(choose);
    let Some((table, side)) = chosen.split_once('/') else {
        return body;
    };
    let (points, why) = (format!("{DRAFT}points"), format!("{DRAFT}why"));
    let read = |key: &str| s.drafts.get(key).map_or("", |edit| edit.text.trim());
    let to_send = read(&points).parse::<i64>().ok().map(|points| {
        json!({"do": "correct", "table": table, "side": side, "points": points, "why": read(&why)})
    });
    body = body
        .child(pickers::text_line(
            k,
            s,
            &points,
            "Points it should have",
            |_, _| {},
        ))
        .child(pickers::text_line(k, s, &why, "Why", |_, _| {}));
    match to_send.filter(|body| !words(body, "why").is_empty()) {
        Some(request) => body.child(button(k, "Correct it", "linked-correct", move |s| {
            s.drafts.retain(|key, _| !key.starts_with(DRAFT));
            send(s, request.clone());
        })),
        None => body.child(shell::prose(k, "Give a whole number and a reason.")),
    }
}

/// Everything this desk may know about the other tables, or nothing for a game that
/// is played at one.
pub fn panel(s: &Studio, k: &Kit, state: &Value, gm: bool) -> Option<El> {
    let linked = state.get("linked").filter(|linked| linked.is_object())?;
    let setting = linked["stage"] == "setting";
    let mut body = col()
        .w_full()
        .min_w(0.0)
        .gap(6.0)
        .key("linked-tables")
        .child(shell::kicker(k, "The same deal at several tables"))
        .child(parts::words(k, parts::Type::Body, words(linked, "says")).key("linked-says"));
    if setting {
        return Some(match gm && linked["may_deal"] == true {
            true => body.child(seating(s, k, linked)),
            false => body,
        });
    }
    for table in rows(linked, "tables") {
        let (id, label) = (words(table, "id"), words(table, "label"));
        let now = match words(table, "state") {
            "done" => "finished",
            "missing" => "will not finish",
            _ => "still playing",
        };
        let here = if linked["table"] == id {
            " (this table)"
        } else {
            ""
        };
        body = body.child(shell::prose(k, &format!("{label}{here}: {now}")));
        if !gm {
            continue;
        }
        for (what, key) in [("Players join at", "invite"), ("GM desk", "gm")] {
            if let Some(link) = table["links"][key].as_str() {
                body = body.child(
                    text(format!("{what}: {link}"))
                        .font(k.ty.small)
                        .w_full()
                        .selectable(true)
                        .key(format!("linked-{key}-{id}")),
                );
            }
        }
        if words(table, "state") == "playing" {
            body = body.child(act(
                k,
                &format!("Stop waiting for {label}"),
                &format!("linked-missing-{id}"),
                json!({"do": "missing", "table": id}),
            ));
        }
    }
    if linked["may_open"] == true {
        body = body.child(act(
            k,
            "Show everybody the results",
            "linked-release",
            json!({"do": "release"}),
        ));
    }
    if linked["compared"].is_object() {
        for (n, line) in lines(&linked["compared"]).iter().enumerate() {
            body = body.child(shell::prose(k, line).key(format!("linked-line-{n}")));
        }
    }
    if linked["may_correct"] == true {
        body = body.child(correcting(s, k, linked));
    }
    Some(body)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_comparison_reads_as_plain_lines() {
        let compared = json!({"score": "margin",
            "ranking": [{"name": "Kim", "total": 2, "place": 1},
                {"name": "Lee", "total": 0, "place": 2, "level": true},
                {"name": "Max", "total": 0, "place": null}],
            "sides": [{"label": "Ada", "rows": [{"table": "Table 1", "points": 5, "was": 3},
                {"table": "Table 2", "points": 3, "missing": true},
                {"table": "Table 3", "points": null, "missing": true}]}],
            "changes": [{"table": "Table 1", "side": "Ada", "was": 3, "points": 5, "why": "Recount"}]});
        let said = lines(&compared);
        assert_eq!(
            said[..3],
            ["1. Kim: 2", "2. Lee: 0, level", "Max: not compared"]
        );
        assert_eq!(
            said[4],
            "Ada. Table 1: 5 (corrected from 3), Table 2: counts as 3, because it never finished, Table 3: no result"
        );
        assert_eq!(said[5], "Ada at Table 1 was 3 and is 5: Recount");
    }
}
