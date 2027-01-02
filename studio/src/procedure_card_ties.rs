//! The In play page: the piles where cards are in play, how cards can lie under each
//! other there, and cards with more than one side.
//!
//! Adding a pile in play also makes the actions to play a card and to discard it.
//! Everything it makes can be changed here, on the Cards tab or in the action itself.
use super::columns::maybe;
use super::groups::{add_action, flag, several};
use super::lists::finder;
use super::*;

const CARD: &str = "@engine.in_play.card";
const NO_PILES: &str = "Add a pile that everyone can see on the Cards tab.";
/// The ways to put cards together that one press adds.
const WAYS: &[(&str, &str, bool)] = &[
    ("Put a card under another", "tucked", false),
    ("Put a card on top of another", "covered", true),
];

fn select(name: &str, ask: &str, from: &str) -> Value {
    json!({"op": "select", "as": name, "prompt": ask, "from": from, "most": {"lit": 1}})
}

fn add(s: &mut Studio) {
    change(s, |doc| {
        let held: Vec<Value> = rows_of(&doc["in_play"]).cloned().collect();
        let used: Vec<String> = held
            .iter()
            .flat_map(|row| string_rows(&row["piles"]))
            .collect();
        let hand = pile(doc, "personal", "owner", "Hand", &[]);
        let table = pile(doc, "personal", "public", "Cards in play", &used);
        let gone = pile(doc, "personal", "public", "Discarded", &used);
        let id = fresh(&held, "in-play");
        let label = pile_name(doc, &table).to_string();
        let row = json!({"id": id, "label": label, "piles": [table]});
        add_to(doc, "in_play", row);
        let send = |from: &str, to: &str| json!({"op": "send", "cards": {"picked": "card"}, "from": from, "to": to});
        let steps = json!([
            select("card", "Which card do you play?", &format!("zone.{hand}")),
            send(&hand, &table),
        ]);
        add_action(doc, "put-a-card-in-play", "Put a card in play", steps);
        let mut away = send(&table, &gone);
        away["seat"] = json!("owner");
        let steps = json!([
            select("card", "Which card leaves play?", &format!("zone.{table}")),
            away,
        ]);
        add_action(doc, "discard-from-play", "Discard from play", steps);
    });
}

fn all_joins(doc: &Value) -> Vec<Value> {
    let rows = rows_of(&doc["in_play"]);
    rows.flat_map(|row| rows_of(&row["joins"]))
        .cloned()
        .collect()
}

/// A way to put cards together, with the action that does it.
fn add_join(s: &mut Studio, at: usize, way: usize) {
    let (name, stem, over) = WAYS[way];
    change(s, |doc| {
        let id = fresh(&all_joins(doc), stem);
        let table = string_rows(&doc["in_play"][at]["piles"]);
        let Some(table) = table.first().cloned() else {
            return;
        };
        let hand = pile(doc, "personal", "owner", "Hand", &[]);
        let mut join = json!({"id": id, "label": name});
        if over {
            join["over"] = json!(true);
            join["same"] = json!(true);
            join["shows"] = json!([]);
        }
        add_to(&mut doc["in_play"][at], "joins", join);
        let steps = json!([
            select("card", "Which card from your hand?", &format!("zone.{hand}")),
            select("with", "Together with which card?", &format!("zone.{table}")),
            {"op": "attach", "cards": {"picked": "card"}, "from": hand, "to": table,
                "onto": {"picked": "with"}, "how": id},
        ]);
        add_action(doc, &crate::model::slug(name), name, steps);
    });
}

/// Take out the actions that do nothing without this.
pub(super) fn drop_actions(doc: &mut Value, gone: impl Fn(&Value) -> bool) {
    if let Some(rows) = doc["procedures"].as_array_mut() {
        rows.retain(|row| !rows_of(&row["steps"]).any(&gone));
    }
}

fn remove_join(s: &mut Studio, at: usize, n: usize) {
    change(s, |doc| {
        let Some(rows) = doc["in_play"][at]["joins"].as_array_mut() else {
            return;
        };
        if n < rows.len() {
            let gone = rows.remove(n);
            drop_actions(doc, |step| {
                step["op"] == "attach" && step["how"] == gone["id"]
            });
        }
    });
}

fn remove(s: &mut Studio, at: usize) {
    change(s, |doc| {
        let mut rows: Vec<Value> = rows_of(&doc["in_play"]).cloned().collect();
        if at >= rows.len() {
            return;
        }
        let gone = rows.remove(at);
        let piles = string_rows(&gone["piles"]);
        let last = rows.is_empty();
        doc["in_play"] = json!(rows);
        if let (true, Some(doc)) = (last, doc.as_object_mut()) {
            doc.remove("in_play");
        }
        drop_actions(doc, |step| {
            let under = |pile: &String| step["from"] == format!("under.{pile}");
            let whole = step["op"] == "attach" && piles.iter().any(|pile| step["to"] == **pile);
            whole || piles.iter().any(under) || (last && step["seat"] == "owner")
        });
    });
}

fn join(s: &Studio, k: &Kit, doc: &Value, row: &Value, (at, n): (usize, usize)) -> El {
    let path = format!("in_play/{at}/joins/{n}");
    let to = |key: &str| format!("{path}/{key}");
    let name = row["label"].as_str().unwrap_or("Together");
    let marks = icon_options(doc);
    let mut any = vec![(String::new(), "Any card".to_string())];
    any.extend(marks.iter().cloned());
    let of = |key: &'static str, label: &str| {
        let (to, now) = (to(key), row[key].as_str().unwrap_or("").to_string());
        chips(k, &to.clone(), label, &any, &[now], "", move |s, id| {
            write(s, &to, (!id.is_empty()).then(|| json!(id)))
        })
    };
    let over = row["over"] == true;
    let (shows, some) = (to("shows"), !row["shows"].is_null());
    let mut body = nested()
        .child(typed(s, k, &to("label"), "Name", name))
        .child(flag(k, "The new card goes on top", to("over"), over))
        .child(of("host", "The card in play has the mark"))
        .child(of("card", "The new card has the mark"))
        .child(maybe(
            s,
            k,
            &to("most"),
            ("Limit how many cards lie there", "Most cards"),
            row["most"].as_i64(),
            1,
        ));
    if over {
        body = body.child(flag(
            k,
            "It is still the same card, as it was",
            to("same"),
            row["same"] == true,
        ));
    }
    body = body.child(pickers::switch(
        k,
        "Only some marks of the card underneath still count",
        &key_of(&to("some")),
        some,
        move |s| write(s, &shows, (!some).then(|| json!([]))),
    ));
    if some {
        body = body.child(several(
            k,
            to("shows"),
            "These still count (none chosen means none)",
            &marks,
            string_rows(&row["shows"]),
            NO_MARKS,
        ));
    }
    body.child(press(
        k,
        &format!("Remove: {name}"),
        format!("{}-remove", key_of(&path)),
        false,
        move |s| remove_join(s, at, n),
    ))
}

fn area(s: &Studio, k: &Kit, doc: &Value, row: &Value, at: usize) -> El {
    let path = format!("in_play/{at}");
    let to = |key: &str| format!("{path}/{key}");
    let name = row["label"].as_str().unwrap_or("In play");
    let now = string_rows(&row["piles"]);
    let others: Vec<String> = rows_of(&doc["in_play"])
        .flat_map(|row| string_rows(&row["piles"]))
        .filter(|id| !now.contains(id))
        .collect();
    let open = piles(doc, |row| {
        let id = row["id"].as_str().unwrap_or("");
        row["visibility"] == "public" && !others.iter().any(|other| other == id)
    });
    let mut body = pickers::card(k, name, &key_of(&path))
        .child(typed(s, k, &to("label"), "Name", name))
        .child(several(
            k,
            to("piles"),
            "Cards in these piles are in play",
            &open,
            now,
            NO_PILES,
        ));
    for (n, way) in rows_of(&row["joins"]).enumerate() {
        body = body.child(join(s, k, doc, way, (at, n)));
    }
    for (way, (name, stem, _)) in WAYS.iter().enumerate() {
        body = body.child(press(
            k,
            &format!("Add: {name}"),
            format!("{}-{stem}", key_of(&path)),
            false,
            move |s| add_join(s, at, way),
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

/// Cards of which only one side shows at a time, or with `parts` cards whose sides each
/// do something.
pub(super) fn sides(s: &Studio, k: &Kit, doc: &Value, parts: bool) -> El {
    let body = pickers::card(k, "Cards with sides", "play-in_play-sides").child(paper::support(
        k,
        match parts {
            true => "Give a card its sides, and say what using each of them does.",
            false => "When a card has sides, a step that puts it under another can say which one shows. Only the marks of that side count.",
        },
    ));
    let chosen = s.drafts.get(CARD).map(|edit| edit.text.clone());
    let chosen = chosen.unwrap_or_default();
    let at = rows_of(&doc["cards"]).position(|card| card["id"] == *chosen);
    let Some(at) = at else {
        let all = lists::cards(doc);
        return body.child(finder(
            s,
            k,
            "play-in_play-card",
            "Choose a card",
            &all,
            |s, id| remember(s, CARD, id),
        ));
    };
    let card = &doc["cards"][at];
    let name = card["label"].as_str().unwrap_or(&chosen);
    let mut body = body.child(paper::label(k, name)).child(press(
        k,
        "Choose another card",
        "play-in_play-card-other",
        false,
        |s| remember(s, CARD, ""),
    ));
    let marks = icon_options(doc);
    for (n, side) in rows_of(&card["sides"]).enumerate() {
        let path = format!("cards/{at}/sides/{n}");
        let label = side["label"].as_str().unwrap_or("Side");
        let has = |id: &String| side["icons"][id].as_i64().is_some();
        let now: Vec<String> = marks
            .iter()
            .map(|(id, _)| id)
            .filter(|id| has(id))
            .cloned()
            .collect();
        let (to, on) = (format!("{path}/icons"), now.clone());
        let mut form = nested()
            .child(typed(
                s,
                k,
                &format!("{path}/label"),
                "Name of this side",
                label,
            ))
            .child(chips(
                k,
                &to.clone(),
                "Its marks",
                &marks,
                &now,
                NO_MARKS,
                move |s, id| {
                    let was = on.iter().any(|have| have == id);
                    write(s, &format!("{to}/{id}"), (!was).then(|| json!(1)))
                },
            ));
        for id in &now {
            let to = format!("{path}/icons/{id}");
            let name = marks.iter().find(|(have, _)| have == id);
            form = form.child(pickers::number(
                k,
                s,
                &format!("{}-count", key_of(&to)),
                &format!("How many: {}", name.map_or(id, |(_, name)| name)),
                side["icons"][id].as_i64().unwrap_or(1),
                1..=99,
                move |s, n| write(s, &to, Some(json!(n))),
            ));
        }
        if parts {
            form = form.child(super::parts::does(k, doc, side, &path));
        }
        form = form.child(press(
            k,
            &format!("Remove {label}"),
            format!("{}-remove", key_of(&path)),
            false,
            move |s| {
                change(s, |doc| {
                    let card = &mut doc["cards"][at];
                    if let Some(rows) = card["sides"].as_array_mut() {
                        rows.remove(n);
                    }
                    let none = rows_of(&card["sides"]).next().is_none();
                    if let (true, Some(card)) = (none, card.as_object_mut()) {
                        card.remove("sides");
                    }
                })
            },
        ));
        body = body.child(form);
    }
    body.child(press(
        k,
        "Add a side",
        "play-in_play-side",
        false,
        move |s| {
            change(s, |doc| {
                let held: Vec<Value> = rows_of(&doc["cards"][at]["sides"]).cloned().collect();
                let id = fresh(&held, "side");
                let side =
                    json!({"id": id, "label": format!("Side {}", held.len() + 1), "icons": {}});
                add_to(&mut doc["cards"][at], "sides", side);
            })
        },
    ))
}

pub(crate) fn page(s: &Studio, k: &Kit, doc: &Value) -> El {
    let body = col().w_full().min_w(0.0).gap(12.0);
    if rows_of(&doc["cards"]).next().is_none() {
        return body
            .child(paper::support(
                k,
                "Cards in play lie in front of a player. Make the cards first, or add your own on the Cards tab.",
            ))
            .child(maker(s, k));
    }
    let rows: Vec<&Value> = rows_of(&doc["in_play"]).collect();
    if rows.is_empty() {
        return body
            .child(paper::support(
                k,
                "A card in play remembers whose it is, can lie under other cards, and counts as a new card each time it comes in. This adds a pile for them and the actions to play and discard a card.",
            ))
            .child(press(k, "Add a pile in play", "play-in_play-add", true, add));
    }
    let mut body = body.child(paper::support(
        k,
        "When a card leaves play, the cards under it go along, each by itself. Copies made for play are gone.",
    ));
    for (at, row) in rows.into_iter().enumerate() {
        body = body.child(area(s, k, doc, row, at));
    }
    body.child(sides(s, k, doc, false))
}
