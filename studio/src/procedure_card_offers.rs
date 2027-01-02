//! The Offers page: cards laid out for players to take from, which change as they go.
//!
//! One press makes the pile, the action that lays the cards out and the one that takes
//! a card. Everything it makes can be changed here or in the action itself.
use super::groups::{add_action, flag};
use super::*;

/// What can be added: its key, its name and what it does.
const OFFERS: &[(&str, &str, &str)] = &[
    (
        "row",
        "A row that moves up",
        "Five cards. When one is taken the others move up and a new one joins at the end.",
    ),
    (
        "places",
        "Places that are filled again",
        "Five places. When a card is taken a new one comes in the same place.",
    ),
    (
        "pyramid",
        "Cards that lie over each other",
        "Three rows, each over the one before. A card can be taken once nothing lies over it.",
    ),
];

/// A pyramid of three rows: every card lies under two of the next row.
fn covers() -> Value {
    json!([
        {"place": 1, "by": [2, 3], "down": true},
        {"place": 2, "by": [4, 5]},
        {"place": 3, "by": [5, 6]},
    ])
}

fn add(s: &mut Studio, kind: &str) {
    change(s, |doc| {
        let held: Vec<Value> = rows_of(&doc["offers"]).cloned().collect();
        let used: Vec<String> = (held.iter())
            .filter_map(|row| row["pile"].as_str().map(str::to_string))
            .collect();
        let deck = deals::deck(doc);
        let table = pile(doc, "shared", "public", "On offer", &used);
        let hand = pile(doc, "personal", "owner", "Hand", &[]);
        let name = pile_name(doc, &table).to_string();
        let id = fresh(&held, "offer");
        let mut row = json!({"id": id, "label": name, "pile": table, "from": deck, "size": 5});
        match kind {
            "row" => row["auto"] = json!(true),
            "places" => {
                row["auto"] = json!(true);
                row["stay"] = json!(true);
            }
            _ => {
                row["size"] = json!(6);
                row["covers"] = covers();
            }
        }
        add_to(doc, "offers", row);
        let (lay, take) = (format!("Lay out {name}"), format!("Take from {name}"));
        let steps = json!([{"op": "refill", "of": id}]);
        add_action(doc, &crate::model::slug(&lay), &lay, steps);
        let steps = json!([
            {"op": "select", "as": "card", "prompt": "Which card do you take?",
                "from": format!("zone.{table}"), "most": {"lit": 1}},
            {"op": "send", "cards": {"picked": "card"}, "from": table, "to": hand},
        ]);
        add_action(doc, &crate::model::slug(&take), &take, steps);
    });
}

fn remove(s: &mut Studio, at: usize) {
    change(s, |doc| {
        let mut rows: Vec<Value> = rows_of(&doc["offers"]).cloned().collect();
        if at >= rows.len() {
            return;
        }
        let gone = rows.remove(at);
        let last = rows.is_empty();
        doc["offers"] = json!(rows);
        if let (true, Some(doc)) = (last, doc.as_object_mut()) {
            doc.remove("offers");
        }
        // Nothing is left for these actions to fill.
        if let Some(rows) = doc["procedures"].as_array_mut() {
            rows.retain(|row| {
                let mut steps = rows_of(&row["steps"]);
                !steps.any(|step| step["op"] == "refill" && step["of"] == gone["id"])
            });
        }
    });
}

fn cover(s: &Studio, k: &Kit, offer: &Value, row: &Value, path: String, rest: Value) -> El {
    let place = row["place"].as_i64().unwrap_or(1);
    let size = offer["size"].as_i64().unwrap_or(1);
    let others: Vec<(String, String)> = (1..=size)
        .filter(|n| *n != place)
        .map(|n| (n.to_string(), n.to_string()))
        .collect();
    let now: Vec<i64> = rows_of(&row["by"]).filter_map(Value::as_i64).collect();
    let shown: Vec<String> = now.iter().map(i64::to_string).collect();
    let (to_place, to_by) = (format!("{path}/place"), format!("{path}/by"));
    let all = path.rsplit_once('/').map_or("", |(all, _)| all).to_string();
    nested()
        .child(pickers::number(
            k,
            s,
            &key_of(&to_place),
            "Place",
            place,
            1..=size.max(1),
            move |s, n| write(s, &to_place, Some(json!(n))),
        ))
        .child(chips(
            k,
            &to_by.clone(),
            "Cards in these places lie over it",
            &others,
            &shown,
            "",
            move |s, id| {
                let Ok(id) = id.parse::<i64>() else {
                    return;
                };
                let mut next = now.clone();
                match next.iter().position(|have| *have == id) {
                    Some(at) => drop(next.remove(at)),
                    None => next.push(id),
                }
                next.sort_unstable();
                write(s, &to_by, Some(json!(next)));
            },
        ))
        .child(flag(
            k,
            "It lies face down till then",
            format!("{path}/down"),
            row["down"] == true,
        ))
        .child(press(
            k,
            &format!("Nothing lies over place {place}"),
            format!("{}-remove", key_of(&path)),
            false,
            move |s| {
                let none = rest.as_array().is_none_or(Vec::is_empty);
                write(s, &all, (!none).then(|| rest.clone()));
            },
        ))
}

fn offer(s: &Studio, k: &Kit, doc: &Value, row: &Value, at: usize) -> El {
    let path = format!("offers/{at}");
    let to = |key: &str| format!("{path}/{key}");
    let name = row["label"].as_str().unwrap_or("Offer");
    let shared = |seen: bool| {
        piles(doc, |row| {
            row["owner"] != "personal" && (!seen || row["visibility"] == "public")
        })
    };
    let size = to("size");
    let covers: Vec<Value> = rows_of(&row["covers"]).cloned().collect();
    let mut body = pickers::card(k, name, &key_of(&path))
        .child(typed(s, k, &to("label"), "Name", name))
        .child(one_of(
            k,
            to("pile"),
            "Its cards lie in",
            &shared(true),
            &row["pile"],
            "Add a pile that everyone shares and can see on the Cards tab.",
        ))
        .child(one_of(
            k,
            to("from"),
            "New cards come from",
            &shared(false),
            &row["from"],
            "Add a pile that everyone shares on the Cards tab.",
        ))
        .child(pickers::number(
            k,
            s,
            &key_of(&size),
            "Places",
            row["size"].as_i64().unwrap_or(1),
            1..=60,
            move |s, n| write(s, &size, Some(json!(n))),
        ))
        .child(flag(
            k,
            "Fill an empty place as soon as its card is taken",
            to("auto"),
            row["auto"] == true,
        ));
    if covers.is_empty() {
        body = body.child(flag(
            k,
            "Cards keep their place when another is taken",
            to("stay"),
            row["stay"] == true,
        ));
    }
    for (n, each) in covers.iter().enumerate() {
        let mut rest = covers.clone();
        rest.remove(n);
        body = body.child(cover(
            s,
            k,
            row,
            each,
            to(&format!("covers/{n}")),
            json!(rest),
        ));
    }
    let next = (1..=row["size"].as_i64().unwrap_or(1))
        .find(|place| !covers.iter().any(|row| row["place"] == *place));
    if let Some(next) = next {
        body = body.child(press(
            k,
            "Add a covered place",
            format!("{}-cover", key_of(&path)),
            false,
            move |s| {
                let row = json!({"place": next, "by": []});
                change(s, |doc| add_to(&mut doc["offers"][at], "covers", row));
            },
        ));
    }
    body.child(press(
        k,
        &format!("Remove {name}"),
        format!("{}-remove", key_of(&path)),
        false,
        move |s| remove(s, at),
    ))
}

pub(crate) fn page(s: &Studio, k: &Kit, doc: &Value) -> El {
    let body = col().w_full().min_w(0.0).gap(12.0);
    if rows_of(&doc["cards"]).next().is_none() {
        return body
            .child(paper::support(
                k,
                "An offer is a row of cards that players take from. Make the cards first, or add your own on the Cards tab.",
            ))
            .child(maker(s, k));
    }
    let mut body = body.child(paper::support(
        k,
        "An offer is a row of cards that players take from. A rule can read the place a picked card had, so a later place can be worth more.",
    ));
    // A line that no supply fills is on the Card parts page.
    let rows = rows_of(&doc["offers"]).enumerate();
    for (at, row) in rows.filter(|(_, row)| !parts::is_line(row)) {
        body = body.child(offer(s, k, doc, row, at));
    }
    for (kind, name, does) in OFFERS {
        body = body.child(
            pickers::card(k, name, &format!("play-offers-{kind}-card"))
                .child(paper::support(k, does))
                .child(press(
                    k,
                    &format!("Add: {name}"),
                    format!("play-offers-{kind}"),
                    false,
                    move |s| add(s, kind),
                )),
        );
    }
    body
}
