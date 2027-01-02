//! The Columns page: piles side by side, as in games of patience, and the rules for
//! moving cards between them.
//!
//! One press lays out a whole game with ordinary piles and actions. Everything it
//! makes can be changed here, on the Cards tab or in the action itself.
use super::groups::{add_action, flag, several, used, words};
use super::*;

const LIFT: &[(&str, &str)] = &[
    ("one", "The top card"),
    ("run", "Cards that follow each other"),
    ("any", "Any card, with all that lie on it"),
];
const SUIT: &[(&str, &str)] = &[
    ("", "Any suit"),
    ("one", "The same suit"),
    ("differ", "Another suit"),
];
const COUNT: &str = "@engine.columns.count";
const EMPTY: &str = "Add a pile on the Cards tab.";

fn count(s: &Studio) -> i64 {
    let held = s.drafts.get(COUNT).and_then(|edit| edit.text.parse().ok());
    held.unwrap_or(7)
}

fn send(cards: i64, from: &str, to: &str) -> Value {
    json!({"op": "send", "cards": {"first": {"lit": cards}}, "from": from, "to": to})
}

/// Columns of one card, two cards and so on, a pile for each suit, a stock and the
/// cards turned up from it.
fn lay_out(s: &mut Studio) {
    let columns = count(s);
    change(s, |doc| {
        let (suits, rank) = marks(doc);
        let rank = rank.unwrap_or_default();
        let deck = deals::deck(doc);
        let shared = |doc: &mut Value, name: &str| {
            let taken = used(doc);
            let taken: Vec<String> = taken.into_iter().chain(lie_in(doc)).collect();
            pile(doc, "shared", "public", name, &taken)
        };
        let places: Vec<String> = (1..=columns)
            .map(|n| shared(doc, &format!("Column {n}")))
            .collect();
        let built: Vec<String> = (1..=suits.len())
            .map(|n| shared(doc, &format!("Suit pile {n}")))
            .collect();
        let waste = shared(doc, "Turned up");
        let held: Vec<Value> = rows_of(&doc["columns"]).cloned().collect();
        let mut rows = held.clone();
        let mut row = |stem: &str, more: Value| {
            let mut row = json!({"id": fresh(&rows, stem)});
            for (key, value) in more.as_object().into_iter().flatten() {
                row[key] = value.clone();
            }
            rows.push(row);
        };
        row(
            "columns",
            json!({"label": "Columns", "piles": places, "rank": rank, "suits": suits,
                "suit": "differ", "lift": "run", "uncover": true}),
        );
        row(
            "suit-piles",
            json!({"label": "Suit piles", "piles": built, "rank": rank, "up": true,
                "suits": suits, "suit": "one", "first": 1}),
        );
        row(
            "turned-up",
            json!({"label": "Turned up", "piles": [waste], "closed": true}),
        );
        doc["columns"] = json!(rows);

        let mut deal = vec![];
        for (at, place) in places.iter().enumerate() {
            if at > 0 {
                let mut hidden = send(at as i64, &deck, place);
                hidden["down"] = json!(true);
                deal.push(hidden);
            }
            deal.push(send(1, &deck, place));
        }
        add_action(doc, "lay-out-the-cards", "Lay out the cards", json!(deal));
        let turn = json!([send(1, &deck, &waste)]);
        add_action(doc, "turn-up-a-card", "Turn up a card", turn);
        let again = json!([{"op": "send", "cards": {"all": true}, "from": waste, "to": deck}]);
        add_action(doc, "start-the-deck-again", "Start the deck again", again);
        add_move(doc);
    });
}

fn add_move(doc: &mut Value) {
    let steps = json!([
        {"op": "choice", "as": "card", "type": "card", "prompt": "Move which card?",
            "options": [{"id": "any", "each": "lift.any"}]},
        {"op": "choice", "as": "place", "type": "entity", "prompt": "Where to?",
            "options": [{"id": "any", "each": "onto.card"}]},
        {"op": "shift", "card": {"ref": "card"}, "to": {"ref": "place"}},
    ]);
    add_action(doc, "move-a-card", "Move a card", steps);
}

/// Every pile that is a column already.
fn lie_in(doc: &Value) -> Vec<String> {
    rows_of(&doc["columns"])
        .flat_map(|row| string_rows(&row["piles"]))
        .collect()
}

fn add_kind(s: &mut Studio) {
    change(s, |doc| {
        let held: Vec<Value> = rows_of(&doc["columns"]).cloned().collect();
        let id = fresh(&held, "columns");
        let row = json!({"id": id, "label": "Another kind of pile", "piles": [], "most": 1});
        add_to(doc, "columns", row);
    });
}

fn remove(s: &mut Studio, at: usize) {
    change(s, |doc| {
        let mut rows: Vec<Value> = rows_of(&doc["columns"]).cloned().collect();
        if at < rows.len() {
            rows.remove(at);
        }
        if !rows.is_empty() {
            doc["columns"] = json!(rows);
            return;
        }
        if let Some(doc) = doc.as_object_mut() {
            doc.remove("columns");
        }
        // With no columns left nothing can move between them.
        if let Some(rows) = doc["procedures"].as_array_mut() {
            rows.retain(|row| {
                let mut steps = rows_of(&row["steps"]);
                !steps.any(|step| step["op"] == "shift")
            });
        }
    });
}

/// A number an author may leave out, behind a switch.
pub(super) fn maybe(
    s: &Studio,
    k: &Kit,
    path: &str,
    (switch, label): (&str, &str),
    now: Option<i64>,
    start: i64,
) -> El {
    let (to, on) = (path.to_string(), now.is_some());
    let body = col().w_full().gap(8.0).child(pickers::switch(
        k,
        switch,
        &key_of(&format!("{path}-set")),
        on,
        move |s| write(s, &to, (!on).then(|| json!(start))),
    ));
    let Some(now) = now else {
        return body;
    };
    let to = path.to_string();
    body.child(pickers::number(
        k,
        s,
        &key_of(path),
        label,
        now,
        1..=200,
        move |s, n| write(s, &to, Some(json!(n))),
    ))
}

fn kind(s: &Studio, k: &Kit, doc: &Value, row: &Value, at: usize) -> El {
    let path = format!("columns/{at}");
    let to = |key: &str| format!("{path}/{key}");
    let on = |key: &str| row[key] == true;
    let name = row["label"].as_str().unwrap_or("Piles");
    let all = icon_options(doc);
    let seen = piles(doc, |row| row["visibility"] != "gm");
    let now = string_rows(&row["piles"]);
    let others: Vec<String> = lie_in(doc)
        .into_iter()
        .filter(|id| !now.contains(id))
        .collect();
    let free: Vec<(String, String)> = (seen.iter())
        .filter(|(id, _)| !others.contains(id))
        .cloned()
        .collect();
    let choose = |key: &'static str, label: &str, list: &[(&str, &str)], unset: &str| {
        let (to, now) = (to(key), row[key].as_str().unwrap_or(unset).to_string());
        let path = to.clone();
        let unset = unset.to_string();
        chips(k, &path, label, &words(list), &[now], "", move |s, id| {
            write(s, &to, (id != unset).then(|| json!(id)))
        })
    };
    let mut body = pickers::card(k, name, &key_of(&path))
        .child(typed(s, k, &to("label"), "Name", name))
        .child(several(k, to("piles"), "These piles", &free, now, EMPTY))
        .child(flag(
            k,
            "No card can be moved here",
            to("closed"),
            on("closed"),
        ));
    if !on("closed") {
        let mut ranks = vec![(String::new(), "Any card fits".to_string())];
        ranks.extend(all.iter().cloned());
        let to_rank = to("rank");
        let rank = row["rank"].as_str().unwrap_or("").to_string();
        let ranked = !rank.is_empty();
        body = body.child(chips(
            k,
            &to("rank"),
            "A card goes on the one next to it by",
            &ranks,
            &[rank],
            "",
            move |s, id| write(s, &to_rank, (!id.is_empty()).then(|| json!(id))),
        ));
        if ranked {
            body = body
                .child(flag(k, "Numbers go up, not down", to("up"), on("up")))
                .child(choose("suit", "Onto a card of", SUIT, ""))
                .child(maybe(
                    s,
                    k,
                    &to("first"),
                    ("An empty pile takes one number only", "That number"),
                    row["first"].as_i64(),
                    1,
                ));
        }
        body = body.child(maybe(
            s,
            k,
            &to("most"),
            (
                "A pile holds no more than a set number of cards",
                "Most cards",
            ),
            row["most"].as_i64(),
            1,
        ));
    }
    body = body.child(flag(
        k,
        "Cards here stay where they are",
        to("fixed"),
        on("fixed"),
    ));
    if !on("fixed") {
        body = body.child(choose("lift", "A player can lift", LIFT, "one"));
        if row["lift"] == "run" {
            body = body.child(choose("together", "Lifted cards are of", SUIT, ""));
        }
    }
    if !row["suit"].is_null() || !row["together"].is_null() {
        body = body.child(several(
            k,
            to("suits"),
            "Marks that are suits",
            &all,
            string_rows(&row["suits"]),
            NO_MARKS,
        ));
    }
    if row["lift"] == "run" || row["lift"] == "any" {
        body = body.child(several(
            k,
            to("spare"),
            "Cards move one at a time by way of these piles",
            &seen,
            string_rows(&row["spare"]),
            EMPTY,
        ));
    }
    body = body.child(flag(
        k,
        "Turn up the top card once nothing lies on it",
        to("uncover"),
        on("uncover"),
    ));
    let shapes = named(&doc["groups"]);
    if !shapes.is_empty() || !row["whole"].is_null() {
        let mut list = vec![(String::new(), "Nothing is cleared away".to_string())];
        list.extend(shapes);
        let (whole, was, whole_path) = (
            row["whole"].as_str().unwrap_or(""),
            row.clone(),
            path.clone(),
        );
        let first = seen.iter().find(|(id, _)| !lie_in(doc).contains(id));
        let first = first.map(|(id, _)| id.clone()).unwrap_or_default();
        body = body.child(chips(
            k,
            &to("whole"),
            "Clear away this shape once it lies on top",
            &list,
            &[whole.to_string()],
            "",
            move |s, id| {
                let mut next = was.clone();
                if let (true, Some(next)) = (id.is_empty(), next.as_object_mut()) {
                    next.remove("whole");
                    next.remove("to");
                } else {
                    next["whole"] = json!(id);
                    if next["to"].is_null() {
                        next["to"] = json!(first);
                    }
                }
                write(s, &whole_path, Some(next));
            },
        ));
        if !whole.is_empty() {
            let away = piles(doc, |_| true);
            body = body.child(one_of(k, to("to"), "It goes to", &away, &row["to"], EMPTY));
        }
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
                "Columns are piles side by side, as in a game of patience. Make the cards first, or add your own on the Cards tab.",
            ))
            .child(maker(s, k));
    }
    let rows: Vec<&Value> = rows_of(&doc["columns"]).collect();
    if rows.is_empty() {
        return body
            .child(paper::support(
                k,
                "Columns are piles side by side, as in a game of patience. This lays out a whole game: columns with their lower cards face down, a pile for each suit, and a deck to turn cards up from. You can change every part of it.",
            ))
            .child(pickers::number(
                k,
                s,
                "play-columns-count",
                "How many columns",
                count(s),
                1..=12,
                |s, n| remember(s, COUNT, &n.to_string()),
            ))
            .child(press(k, "Lay out columns", "play-columns-add", true, lay_out));
    }
    let mut body = body.child(paper::support(
        k,
        "Each kind of pile says what can be put on it and what can be lifted off it. Players are only offered moves these rules allow.",
    ));
    for (at, row) in rows.into_iter().enumerate() {
        body = body.child(kind(s, k, doc, row, at));
    }
    body.child(press(
        k,
        "Add a kind of pile",
        "play-columns-kind",
        false,
        add_kind,
    ))
}
