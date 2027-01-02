//! The Tricks page: what players play a card to, and the cards to play it with.
//!
//! Adding a trick makes the piles and the action it needs, as ordinary entries an
//! author can change. Nothing here knows a game's own suits or card names.
use super::*;
use crate::procedure_ui::piles::{icon_options, pile_name};

#[path = "procedure_card_columns.rs"]
pub(super) mod columns;
#[path = "procedure_card_deals.rs"]
pub(super) mod deals;
#[path = "procedure_card_groups.rs"]
pub(super) mod groups;
#[path = "procedure_card_lists.rs"]
pub(super) mod lists;
#[path = "procedure_card_offers.rs"]
pub(super) mod offers;
#[path = "procedure_card_parts.rs"]
pub(super) mod parts;
#[path = "procedure_card_ties.rs"]
pub(super) mod ties;

/// What a list of marks says while the cards have none.
const NO_MARKS: &str = "Cards have no marks yet. Make a set of cards below.";
const FOLLOW: &[(&str, &str)] = &[
    ("suit", "The suit that was led"),
    ("trump", "The suit that was led, or else a trump"),
    ("free", "Anything"),
];
const SUITS: &str = "@engine.tricks.suits";
const LOW: &str = "@engine.tricks.low";
const HIGH: &str = "@engine.tricks.high";
/// The most cards one press makes.
const MOST: usize = 200;

fn change(s: &mut Studio, edit: impl FnOnce(&mut Value)) {
    if !s.book_editable() {
        return;
    }
    let mut doc = Value::Object(document_map(s));
    edit(&mut doc);
    if let Some(map) = doc.as_object_mut() {
        save_document(s, std::mem::take(map));
    }
}

fn add_to(doc: &mut Value, list: &str, row: Value) {
    if !doc[list].is_array() {
        doc[list] = json!([]);
    }
    if let Some(rows) = doc[list].as_array_mut() {
        rows.push(row);
    }
}

/// The book's pile of this name and kind, or a new one with the next free number.
/// Any other pile is the author's own, and a trick would take its cards.
fn pile(doc: &mut Value, owner: &str, seen: &str, name: &str, taken: &[String]) -> String {
    let held: Vec<Value> = rows_of(&doc["zones"]).cloned().collect();
    let label = |count: usize| match count {
        1 => name.to_string(),
        count => format!("{name} {count}"),
    };
    let called = |row: &Value, label: &str| {
        let id = row["id"].as_str().unwrap_or("");
        pile_name(doc, id).eq_ignore_ascii_case(label)
    };
    let mut count = 1;
    while held.iter().any(|row| called(row, &label(count))) {
        let free = held.iter().find(|row| {
            called(row, &label(count))
                && !taken.iter().any(|have| row["id"] == **have)
                && row["owner"] == owner
                && row["visibility"] == seen
        });
        if let Some(row) = free {
            return row["id"].as_str().unwrap_or("").to_string();
        }
        count += 1;
    }
    let (id, label) = (fresh(&held, &crate::model::slug(name)), label(count));
    add_to(
        doc,
        "zones",
        json!({"id": id, "initial": [], "owner": owner, "visibility": seen}),
    );
    doc["presents"]["studio_piles"][&id] = json!(label);
    id
}

/// The marks that could be suits, and the one that ranks cards: the mark that most
/// of them differ by.
fn marks(doc: &Value) -> (Vec<String>, Option<String>) {
    let all: Vec<String> = icon_options(doc).into_iter().map(|(id, _)| id).collect();
    let spread = |id: &String| {
        let counts = rows_of(&doc["cards"]).filter_map(|card| card["icons"][id].as_i64());
        counts.collect::<std::collections::BTreeSet<_>>().len()
    };
    let rank = all
        .iter()
        .filter(|id| spread(id) > 1)
        .max_by_key(|id| spread(id));
    let rank = rank.cloned();
    let suits = all
        .into_iter()
        .filter(|id| Some(id) != rank.as_ref() && spread(id) > 0);
    (suits.collect(), rank)
}

fn add(s: &mut Studio) {
    change(s, |doc| {
        let hand = pile(doc, "personal", "owner", "Hand", &[]);
        // Two tricks can share a hand, but not the cards lying on the table.
        let used: Vec<String> = rows_of(&doc["tricks"])
            .filter_map(|row| row["table"].as_str().map(str::to_string))
            .collect();
        let table = pile(doc, "shared", "public", "On the table", &used);
        let taken = pile(doc, "personal", "public", "Tricks won", &[]);
        let (suits, rank) = marks(doc);
        let held: Vec<Value> = rows_of(&doc["tricks"]).cloned().collect();
        let id = fresh(&held, "trick");
        add_to(
            doc,
            "tricks",
            json!({"id": id, "label": "Trick", "hand": hand, "table": table, "taken": taken,
                "suits": suits, "rank": rank.unwrap_or_default(), "follow": "suit"}),
        );
        let held: Vec<Value> = rows_of(&doc["procedures"]).cloned().collect();
        let action = fresh(&held, "play-a-card");
        add_to(
            doc,
            "procedures",
            json!({"id": action, "label": "Play a card", "player_action": true, "steps": [
                {"op": "choice", "as": "card", "type": "card", "prompt": "Which card?",
                    "options": [{"id": "any", "each": format!("trick.{id}")}]},
                {"op": "trick", "trick": id, "card": {"ref": "card"}, "as": "winner"}]}),
        );
    });
}

/// One card for each suit and number, in the deck.
fn make_cards(s: &mut Studio) {
    let typed = s.drafts.get(SUITS).map(|edit| edit.text.clone());
    let suits: Vec<(String, String)> = typed
        .unwrap_or_default()
        .split(',')
        .map(str::trim)
        .map(|name| (crate::model::slug(name), name.to_string()))
        .filter(|(id, _)| !id.is_empty())
        .collect();
    let (low, high) = (bound(s, LOW), bound(s, HIGH));
    let count = suits.len() * usize::try_from(high - low + 1).unwrap_or(0);
    if count == 0 || count > MOST {
        s.status = format!("Name at least one suit, for 1 to {MOST} cards in all.");
        return;
    }
    change(s, |doc| {
        let deck = pile(doc, "shared", "gm", "Deck", &[]);
        doc["presents"]["studio_icons"]["rank"] = json!("Number");
        let mut made = vec![];
        for (suit, name) in &suits {
            doc["presents"]["studio_icons"][suit] = json!(name);
            for rank in low..=high {
                let id = format!("{suit}-{rank}");
                let label = format!("{name} {rank}");
                let row = json!({"id": id, "label": label, "icons": {suit: 1, "rank": rank}});
                if !rows_of(&doc["cards"]).any(|card| card["id"] == *id) {
                    add_to(doc, "cards", row);
                    made.push(json!(id));
                }
            }
        }
        let piles = doc["zones"].as_array_mut().into_iter().flatten();
        for row in piles.filter(|row| row["id"] == *deck) {
            let mut held = row["initial"].as_array().cloned().unwrap_or_default();
            held.append(&mut made);
            row["initial"] = json!(held);
        }
    });
    s.drafts.remove(SUITS);
}

/// Take out the actions that do nothing but play a card to this trick.
fn drop_actions(doc: &mut Value, trick: &str) {
    let card = json!(format!("trick.{trick}"));
    let only = |row: &Value| {
        let mut steps = rows_of(&row["steps"]).peekable();
        steps.peek().is_some()
            && steps.all(|step| match step["op"].as_str() {
                Some("trick") => step["trick"] == trick,
                Some("turn") => true,
                Some("choice") => rows_of(&step["options"]).all(|row| row["each"] == card),
                _ => false,
            })
    };
    if let Some(rows) = doc["procedures"].as_array_mut() {
        rows.retain(|row| !only(row));
    }
}

/// What a play does to the turn: its winner leads the next trick, and the play ends
/// the turn.
const AFTER: [(&str, &str); 2] = [
    ("first", "The winner goes first in the next trick"),
    ("done", "Playing a card ends the turn"),
];

/// Where an action plays to this trick, and the name it gives the winner.
fn played(row: &Value, trick: &str) -> Option<(usize, String)> {
    let at =
        rows_of(&row["steps"]).position(|step| step["op"] == "trick" && step["trick"] == trick)?;
    Some((at, row["steps"][at]["as"].as_str()?.to_string()))
}

fn turns_it(step: &Value, does: &str, winner: &str) -> bool {
    step["op"] == "turn"
        && step["do"] == does
        && (does == "done" || step["target"]["asked"] == winner)
}

/// Whether every action that plays to this trick does this to the turn.
fn leads(doc: &Value, trick: &str, does: &str) -> bool {
    let mut plays = rows_of(&doc["procedures"])
        .filter_map(|row| Some((row, played(row, trick)?.1)))
        .peekable();
    plays.peek().is_some()
        && plays
            .all(|(row, winner)| rows_of(&row["steps"]).any(|step| turns_it(step, does, &winner)))
}

fn lead(s: &mut Studio, trick: &str, does: &str, on: bool) {
    change(s, |doc| {
        for row in doc["procedures"].as_array_mut().into_iter().flatten() {
            let Some((at, winner)) = played(row, trick) else {
                continue;
            };
            let Some(steps) = row["steps"].as_array_mut() else {
                continue;
            };
            steps.retain(|step| !turns_it(step, does, &winner));
            if on && does == "first" {
                // Taking steps out never moves the play itself: they all come after it.
                let step = json!({"op": "turn", "do": does, "target": {"asked": winner}});
                steps.insert((at + 1).min(steps.len()), step);
            } else if on {
                steps.push(json!({"op": "turn", "do": does}));
            }
        }
    });
}

fn bound(s: &Studio, key: &str) -> i64 {
    let held = s.drafts.get(key).and_then(|edit| edit.text.parse().ok());
    held.unwrap_or(if key == LOW { 1 } else { 9 })
}

fn maker(s: &Studio, k: &Kit) -> El {
    let blank = TextEdit::new("");
    let mut body = pickers::card(k, "Make a set of cards", "play-tricks-cards")
        .child(paper::support(
            k,
            "This makes one card for each suit and number and puts them in the deck. You can change or remove any of them on the Cards tab.",
        ))
        .child(
            rune_kit::Field::new()
                .label("Suits, with a comma between them")
                .control(
                    rune_kit::TextInput::new(s.drafts.get(SUITS).unwrap_or(&blank))
                        .label("Suits, with a comma between them")
                        .width(None)
                        .on_edit(|s: &mut Studio| s.draft_mut(SUITS))
                        .build(k)
                        .key("play-tricks-suits"),
                )
                .build(k),
        );
    for (key, at, label) in [
        (LOW, "play-tricks-low", "Lowest number"),
        (HIGH, "play-tricks-high", "Highest number"),
    ] {
        body = body.child(pickers::number(
            k,
            s,
            at,
            label,
            bound(s, key),
            1..=99,
            move |s, n| remember(s, key, &n.to_string()),
        ));
    }
    body.child(press(
        k,
        "Make the cards",
        "play-tricks-make",
        true,
        make_cards,
    ))
}

fn piles(doc: &Value, fits: impl Fn(&Value) -> bool) -> Vec<(String, String)> {
    rows_of(&doc["zones"])
        .filter(|row| fits(row))
        .filter_map(|row| row["id"].as_str())
        .map(|id| (id.to_string(), pile_name(doc, id).to_string()))
        .collect()
}

fn one_of(
    k: &Kit,
    path: String,
    label: &str,
    list: &[(String, String)],
    now: &Value,
    empty: &str,
) -> El {
    let to = path.clone();
    let now: Vec<String> = now.as_str().map(str::to_string).into_iter().collect();
    chips(k, &path, label, list, &now, empty, move |s, id| {
        write(s, &to, Some(json!(id)))
    })
}

/// Which suit is trump: none, one of them, or whatever the last card in a pile shows.
fn trump(
    k: &Kit,
    row: &Value,
    path: &str,
    suits: &[(String, String)],
    open: &[(String, String)],
) -> El {
    let to = format!("{path}/trump");
    let now = match &row["trump"] {
        Value::String(suit) => format!("suit/{suit}"),
        Value::Object(from) => format!("pile/{}", from["last_in"].as_str().unwrap_or("")),
        _ => "none".into(),
    };
    let mut list = vec![("none".to_string(), "No trump".to_string())];
    list.extend(
        suits
            .iter()
            .map(|(id, name)| (format!("suit/{id}"), name.clone())),
    );
    for (id, name) in open.iter().filter(|(id, _)| row["table"] != **id) {
        list.push((format!("pile/{id}"), format!("The last card in {name}")));
    }
    chips(k, &to.clone(), "Trump", &list, &[now], "", move |s, id| {
        write(
            s,
            &to,
            match id.split_once('/') {
                Some(("suit", suit)) => Some(json!(suit)),
                Some((_, pile)) => Some(json!({"last_in": pile})),
                None => None,
            },
        )
    })
}

fn card(s: &Studio, k: &Kit, doc: &Value, row: &Value, at: usize) -> El {
    let path = format!("tricks/{at}");
    let to = |key: &str| format!("{path}/{key}");
    let name = row["label"].as_str().unwrap_or("Trick");
    let shared = |row: &Value| row["owner"] != "personal" && row["visibility"] == "public";
    let marks = icon_options(doc);
    let suits = string_rows(&row["suits"]);
    let named = |list: &[String]| -> Vec<(String, String)> {
        marks
            .iter()
            .filter(|(id, _)| list.contains(id))
            .cloned()
            .collect()
    };
    let (held, path_suits) = (suits.clone(), to("suits"));
    let low = row["low"] == true;
    let (to_low, no_marks) = (to("low"), NO_MARKS);
    let mut body = pickers::card(k, name, &key_of(&path))
        .child(typed(s, k, &to("label"), "Name", name))
        .child(chips(
            k,
            &to("suits"),
            "Suits",
            &marks,
            &suits,
            no_marks,
            move |s, id| {
                let mut next = held.clone();
                match next.iter().position(|row| row == id) {
                    Some(at) => drop(next.remove(at)),
                    None => next.push(id.to_string()),
                }
                write(s, &path_suits, Some(json!(next)));
            },
        ))
        .child(one_of(
            k,
            to("rank"),
            "What ranks a card",
            &marks,
            &row["rank"],
            no_marks,
        ))
        .child(pickers::switch(
            k,
            "The lowest card wins",
            &key_of(&to("low")),
            low,
            move |s| write(s, &to_low, (!low).then(|| json!(true))),
        ))
        .child(one_of(
            k,
            to("follow"),
            "A player who can must play",
            &FOLLOW
                .iter()
                .map(|(id, name)| (id.to_string(), name.to_string()))
                .collect::<Vec<_>>(),
            &json!(row["follow"].as_str().unwrap_or("suit")),
            "",
        ))
        .child(trump(k, row, &path, &named(&suits), &piles(doc, shared)));
    for (key, label, list) in [
        (
            "hand",
            "Players play from",
            piles(doc, |row| row["owner"] == "personal"),
        ),
        ("table", "Cards are played to", piles(doc, shared)),
        ("taken", "The winner's cards go to", piles(doc, |_| true)),
    ] {
        body = body.child(one_of(
            k,
            to(key),
            label,
            &list,
            &row[key],
            "Add a pile on the Cards tab.",
        ));
    }
    let id = row["id"].as_str().unwrap_or("").to_string();
    if doc["turns"].is_object() {
        for (does, label) in AFTER {
            let (on, trick) = (leads(doc, &id, does), id.clone());
            let at = format!("{}-turn-{does}", key_of(&path));
            body = body.child(pickers::switch(k, label, &at, on, move |s| {
                lead(s, &trick, does, !on)
            }));
        }
    }
    body.child(press(
        k,
        &format!("Remove {name}"),
        format!("{}-remove", key_of(&path)),
        false,
        move |s| {
            let mut rows: Vec<Value> = rows_of(&read(s, "tricks")).cloned().collect();
            if at < rows.len() {
                let gone = rows.remove(at);
                change(s, |doc| {
                    doc["tricks"] = json!(rows);
                    drop_actions(doc, gone["id"].as_str().unwrap_or(""));
                    if let Some(doc) = doc.as_object_mut().filter(|_| rows.is_empty()) {
                        doc.remove("tricks");
                    }
                });
            }
        },
    ))
}

fn string_rows(rows: &Value) -> Vec<String> {
    let rows = rows_of(rows).filter_map(Value::as_str);
    rows.map(str::to_string).collect()
}

pub(super) fn page(s: &Studio, k: &Kit, doc: &Value) -> El {
    let rows: Vec<&Value> = rows_of(&doc["tricks"]).collect();
    let cards = rows_of(&doc["cards"]).next().is_some();
    let mut body = col().w_full().min_w(0.0).gap(12.0).child(paper::support(
        k,
        match (cards, rows.is_empty()) {
            (false, _) => "In a trick each player plays one card and the best one takes them all. Make the cards first, or add your own on the Cards tab.",
            (_, true) => "In a trick each player plays one card and the best one takes them all. Add one to get its piles and a Play a card action, ready to change.",
            _ => "Give players turns on the Turns page, then choose here whether the winner goes first. To score a trick, add a step after Play a card to a trick that changes whoever won it.",
        },
    ));
    for (at, row) in rows.iter().enumerate() {
        body = body.child(card(s, k, doc, row, at));
    }
    if cards {
        body = body.child(press(
            k,
            "Add a trick",
            "play-tricks-add",
            rows.is_empty(),
            add,
        ));
    }
    body.child(maker(s, k))
}
