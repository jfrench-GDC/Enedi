//! The Lists page: decks and other lists of cards that players build, and what such a
//! list can hold.
//!
//! Adding a list makes a collection to choose from, the piles the list is made of and
//! the actions that fill, empty and register it, all of them ordinary entries.
use super::columns::maybe;
use super::groups::{add_action, flag, several};
use super::*;

const COPIES: &str = "@engine.lists.copies";
const SHARED: &str = "@engine.lists.shared";
const CARD: &str = "@engine.lists.card";
/// The most cards a search shows at once.
const SHOWN: usize = 12;
const NO_PILES: &str = "Add a pile that each player has on the Cards tab.";

fn copies(s: &Studio) -> i64 {
    let held = s.drafts.get(COPIES).and_then(|edit| edit.text.parse().ok());
    held.unwrap_or(2)
}

fn shared(s: &Studio) -> bool {
    s.drafts.get(SHARED).is_some_and(|edit| edit.text == "yes")
}

/// Every pile a list is made of or kept in.
fn taken(doc: &Value) -> Vec<String> {
    let rows = rows_of(&doc["lists"]);
    rows.flat_map(|row| {
        let parts = rows_of(&row["parts"]).map(|part| &part["pile"]);
        parts.chain([&row["keep"]])
    })
    .filter_map(|pile| pile.as_str().map(str::to_string))
    .collect()
}

/// A pile for one part, with the actions that fill it from the collection and empty it.
fn make_part(doc: &mut Value, collection: &str, name: &str) -> Value {
    let used = taken(doc);
    let part = pile(doc, "personal", "owner", name, &used);
    let label = pile_name(doc, &part).to_string();
    let moves = |from: &str, to: &str, ask: String| {
        let source = format!("zone.{from}");
        json!([
            {"op": "select", "as": "cards", "prompt": ask, "from": source, "least": {"lit": 1},
                "most": {"ref": source, "reading": "count"}},
            {"op": "send", "cards": {"picked": "cards"}, "from": from, "to": to},
        ])
    };
    let (add, out) = (
        format!("Put cards in {label}"),
        format!("Take cards out of {label}"),
    );
    let steps = moves(collection, &part, "Which cards do you put in?".into());
    add_action(doc, &crate::model::slug(&add), &add, steps);
    let steps = moves(&part, collection, "Which cards do you take out?".into());
    add_action(doc, &crate::model::slug(&out), &out, steps);
    json!({"pile": part, "label": label})
}

fn collection(s: &Studio, doc: &mut Value) -> String {
    let (owner, seen) = match shared(s) {
        true => ("shared", "public"),
        false => ("personal", "owner"),
    };
    let count = usize::try_from(copies(s)).unwrap_or(1);
    let cards = rows_of(&doc["cards"]).map(|card| card["id"].clone());
    let cards: Vec<Value> = cards
        .flat_map(|id| std::iter::repeat_n(id, count))
        .collect();
    let held: Vec<Value> = rows_of(&doc["zones"]).cloned().collect();
    // A pile of this name that holds other cards is the author's own.
    let other = held.iter().filter(|row| row["initial"] != json!(cards));
    let other: Vec<String> = other
        .filter_map(|row| row["id"].as_str().map(str::to_string))
        .collect();
    let id = pile(doc, owner, seen, "Collection", &other);
    let piles = doc["zones"].as_array_mut().into_iter().flatten();
    for row in piles.filter(|row| row["id"] == *id) {
        row["initial"] = json!(cards);
    }
    id
}

fn add(s: &mut Studio) {
    let mut made = Value::Object(document_map(s));
    let from = collection(s, &mut made);
    change(s, |doc| {
        *doc = made;
        let mut part = make_part(doc, &from, "Deck list");
        part["least"] = json!(10);
        part["most"] = json!(20);
        let mut used = taken(doc);
        used.extend(part["pile"].as_str().map(str::to_string));
        let keep = pile(doc, "personal", "owner", "Registered list", &used);
        let held: Vec<Value> = rows_of(&doc["lists"]).cloned().collect();
        let id = fresh(&held, "list");
        let label = part["label"].clone();
        let row = json!({"id": id, "label": label, "parts": [part], "copies": 2, "keep": keep});
        add_to(doc, "lists", row);
        let steps = json!([{"op": "register", "of": id}]);
        add_action(doc, "register-the-list", "Register the list", steps);
    });
}

/// The pile that the cards of a list come from, as its own actions say.
fn source(doc: &Value, row: &Value) -> Option<String> {
    let part = &row["parts"][0]["pile"];
    let steps = rows_of(&doc["procedures"]).flat_map(|row| rows_of(&row["steps"]));
    let mut fills = steps.filter(|step| step["op"] == "send" && step["to"] == *part);
    fills.find_map(|step| step["from"].as_str().map(str::to_string))
}

fn add_part(s: &mut Studio, at: usize) {
    change(s, |doc| {
        let Some(from) = source(doc, &doc["lists"][at]) else {
            // Nothing fills this list yet, so there is only the pile to add.
            let used = taken(doc);
            let part = pile(doc, "personal", "owner", "Reserves", &used);
            add_to(
                &mut doc["lists"][at],
                "parts",
                json!({"pile": part, "most": 5}),
            );
            return;
        };
        let mut part = make_part(doc, &from, "Reserves");
        part["most"] = json!(5);
        add_to(&mut doc["lists"][at], "parts", part);
    });
}

/// Take a row out of a list inside one of the book's lists.
fn drop_row(s: &mut Studio, list: usize, key: &'static str, at: usize) {
    change(s, |doc| {
        let rows = doc["lists"][list][key].as_array_mut();
        if let Some(rows) = rows.filter(|rows| at < rows.len()) {
            rows.remove(at);
        }
    });
}

fn remove(s: &mut Studio, at: usize) {
    change(s, |doc| {
        let mut rows: Vec<Value> = rows_of(&doc["lists"]).cloned().collect();
        if at >= rows.len() {
            return;
        }
        let gone = rows.remove(at);
        doc["lists"] = json!(rows);
        if let (true, Some(doc)) = (rows.is_empty(), doc.as_object_mut()) {
            doc.remove("lists");
        }
        // Nothing is left for these actions to check.
        if let Some(rows) = doc["procedures"].as_array_mut() {
            rows.retain(|row| {
                let mut steps = rows_of(&row["steps"]);
                !steps.any(|step| step["op"] == "register" && step["of"] == gone["id"])
            });
        }
    });
}

/// The cards an author can name, each told apart where two share a label.
pub(super) fn cards(doc: &Value) -> Vec<(String, String)> {
    let all = named(&doc["cards"]);
    let twice = |name: &str| all.iter().filter(|(_, other)| other == name).count() > 1;
    all.iter()
        .map(|(id, name)| match twice(name) {
            true => (id.clone(), format!("{name} ({id})")),
            false => (id.clone(), name.clone()),
        })
        .collect()
}

/// Find a card by its name and press it. A book can have hundreds of them.
pub(super) fn finder(
    s: &Studio,
    k: &Kit,
    key: &str,
    label: &str,
    list: &[(String, String)],
    pick: impl Fn(&mut Studio, &str) + Clone + 'static,
) -> El {
    let (draft, blank) = (format!("@find:{key}"), TextEdit::new(""));
    let edit = s.drafts.get(&draft).unwrap_or(&blank);
    let sought = edit.text.trim().to_lowercase();
    let found: Vec<(String, String)> = (list.iter())
        .filter(|(_, name)| name.to_lowercase().contains(&sought))
        .cloned()
        .collect();
    let mut body = col().w_full().gap(8.0);
    if list.len() > SHOWN {
        let to = draft.clone();
        body = body.child(
            rune_kit::Field::new()
                .label("Find a card by its name")
                .control(
                    rune_kit::TextInput::new(edit)
                        .label("Find a card by its name")
                        .width(None)
                        .on_edit(move |s: &mut Studio| s.draft_mut(&to))
                        .build(k)
                        .key(format!("{key}-find")),
                )
                .build(k),
        );
    }
    let shown = &found[..found.len().min(SHOWN)];
    if shown.is_empty() {
        return body.child(paper::support(k, "No card fits."));
    }
    body = body.child(pickers::choice_chips(
        k,
        label,
        key,
        shown,
        &[],
        move |s, id| {
            s.drafts.remove(&draft);
            pick(s, id);
        },
    ));
    match found.len() - shown.len() {
        0 => body,
        more => body.child(paper::support(
            k,
            &format!("{more} more cards. Type part of a name to find one."),
        )),
    }
}

/// A count an author may leave open.
fn bound_of(s: &Studio, k: &Kit, path: &str, label: &str, now: &Value) -> El {
    let to = path.to_string();
    pickers::number_opt(
        k,
        s,
        &key_of(path),
        label,
        now.as_i64(),
        0..=999,
        true,
        move |s, value| write(s, &to, value.map(|value| json!(value))),
    )
}

fn parts(s: &Studio, k: &Kit, doc: &Value, row: &Value, list: usize) -> El {
    let own = piles(doc, |row| row["owner"] == "personal");
    let mut body = col().w_full().gap(12.0);
    let many = rows_of(&row["parts"]).count() > 1;
    for (at, part) in rows_of(&row["parts"]).enumerate() {
        let path = format!("lists/{list}/parts/{at}");
        let to = |key: &str| format!("{path}/{key}");
        let now = part["pile"].as_str().unwrap_or("");
        let name = part["label"].as_str().unwrap_or(pile_name(doc, now));
        let mut form = nested()
            .child(typed(s, k, &to("label"), "Part of the list", name))
            .child(one_of(
                k,
                to("pile"),
                "Its cards lie in",
                &own,
                &part["pile"],
                NO_PILES,
            ))
            .child(bound_of(s, k, &to("least"), "Fewest cards", &part["least"]))
            .child(bound_of(s, k, &to("most"), "Most cards", &part["most"]));
        if many {
            form = form.child(press(
                k,
                &format!("Remove {name}"),
                format!("{}-remove", key_of(&path)),
                false,
                move |s| drop_row(s, list, "parts", at),
            ));
        }
        body = body.child(form);
    }
    body.child(press(
        k,
        "Add a part",
        format!("play-lists-{list}-part"),
        false,
        move |s| add_part(s, list),
    ))
}

fn limits(s: &Studio, k: &Kit, doc: &Value, row: &Value, list: usize) -> El {
    let marks = icon_options(doc);
    let mut body = col().w_full().gap(12.0);
    for (at, limit) in rows_of(&row["limits"]).enumerate() {
        let path = format!("lists/{list}/limits/{at}");
        let to = |key: &str| format!("{path}/{key}");
        let mark = limit["mark"].as_str().unwrap_or("");
        let name = limit["label"].as_str().unwrap_or(mark);
        let mut places = vec![(String::new(), "The whole list".to_string())];
        let held = rows_of(&row["parts"]).filter_map(|part| part["pile"].as_str());
        places.extend(held.map(|id| (id.to_string(), pile_name(doc, id).to_string())));
        let (place, now) = (to("pile"), limit["pile"].as_str().unwrap_or(""));
        body = body.child(
            nested()
                .child(typed(s, k, &to("label"), "What players read", name))
                .child(one_of(
                    k,
                    to("mark"),
                    "Cards with this mark",
                    &marks,
                    &limit["mark"],
                    NO_MARKS,
                ))
                .child(flag(
                    k,
                    "Add up the numbers on the cards, not the cards",
                    to("points"),
                    limit["points"] == true,
                ))
                .child(chips(
                    k,
                    &to("pile"),
                    "Counted in",
                    &places,
                    &[now.to_string()],
                    "",
                    move |s, id| write(s, &place, (!id.is_empty()).then(|| json!(id))),
                ))
                .child(bound_of(s, k, &to("least"), "At least", &limit["least"]))
                .child(bound_of(s, k, &to("most"), "At most", &limit["most"]))
                .child(press(
                    k,
                    &format!("Remove the limit on {name}"),
                    format!("{}-remove", key_of(&path)),
                    false,
                    move |s| drop_row(s, list, "limits", at),
                )),
        );
    }
    let Some((mark, name)) = marks.first().cloned() else {
        return body;
    };
    body.child(press(
        k,
        "Add a limit",
        format!("play-lists-{list}-limit"),
        false,
        move |s| {
            let row = json!({"mark": mark, "label": name, "most": 1});
            change(s, |doc| add_to(&mut doc["lists"][list], "limits", row));
        },
    ))
}

/// Cards that cannot be used, and cards with a limit of their own.
fn named_cards(s: &Studio, k: &Kit, doc: &Value, row: &Value, list: usize) -> El {
    let all = cards(doc);
    let first: Vec<(String, String)> = all
        .iter()
        .filter(|(id, _)| {
            rows_of(&doc["cards"]).any(|card| card["id"] == **id && card["of"].is_null())
        })
        .cloned()
        .collect();
    let name = |id: &str| {
        let row = all.iter().find(|(have, _)| have == id);
        row.map_or_else(|| id.to_string(), |(_, name)| name.clone())
    };
    let banned = string_rows(&row["banned"]);
    let key = format!("play-lists-{list}");
    let mut body = col()
        .w_full()
        .gap(12.0)
        .child(paper::label(k, "Cards that cannot be used"));
    if !banned.is_empty() {
        let names: Vec<String> = banned.iter().map(|id| name(id)).collect();
        let at = format!("{key}-banned");
        body = body.child(pickers::removable_chips(k, &at, &names, move |s, at| {
            drop_row(s, list, "banned", at)
        }));
    }
    let free: Vec<_> = first
        .iter()
        .filter(|(id, _)| !banned.contains(id))
        .cloned()
        .collect();
    body = body
        .child(finder(
            s,
            k,
            &format!("{key}-ban"),
            "Ban a card, and every printing of it",
            &free,
            move |s, id| {
                let id = json!(id);
                change(s, |doc| add_to(&mut doc["lists"][list], "banned", id));
            },
        ))
        .child(paper::label(k, "Cards with a limit of their own"));
    for (id, most) in row["limited"].as_object().into_iter().flatten() {
        let path = format!("lists/{list}/limited/{id}");
        let (to, out) = (path.clone(), path.clone());
        body = body.child(
            nested()
                .child(pickers::number(
                    k,
                    s,
                    &key_of(&path),
                    &format!("Most copies of {}", name(id)),
                    most.as_i64().unwrap_or(1),
                    0..=99,
                    move |s, n| write(s, &to, Some(json!(n))),
                ))
                .child(press(
                    k,
                    &format!("Remove the limit on {}", name(id)),
                    format!("{}-remove", key_of(&path)),
                    false,
                    move |s| write(s, &out, None),
                )),
        );
    }
    let free: Vec<_> = first
        .into_iter()
        .filter(|(id, _)| row["limited"][id].is_null() && !banned.contains(id))
        .collect();
    body.child(finder(
        s,
        k,
        &format!("{key}-limited"),
        "Limit one card",
        &free,
        move |s, id| write(s, &format!("lists/{list}/limited/{id}"), Some(json!(1))),
    ))
}

/// The card that leads a list, and what that says about the others.
fn lead(s: &Studio, k: &Kit, doc: &Value, row: &Value, list: usize) -> El {
    let path = format!("lists/{list}");
    let to = |key: &str| format!("{path}/{key}");
    let marks = icon_options(doc);
    let mut led = vec![(String::new(), "No card leads it".to_string())];
    led.extend(marks.iter().cloned());
    let (at, was) = (path.clone(), row.clone());
    let now = row["lead"].as_str().unwrap_or("").to_string();
    let any = !now.is_empty();
    let others: Vec<String> = marks.iter().map(|(id, _)| id.clone()).collect();
    let body = col().w_full().gap(12.0).child(chips(
        k,
        &to("lead"),
        "The card that leads a list has the mark",
        &led,
        &[now],
        "",
        move |s, id| {
            let mut next = was.clone();
            if let (true, Some(next)) = (id.is_empty(), next.as_object_mut()) {
                for key in ["lead", "sides", "outside"] {
                    next.remove(key);
                }
            } else {
                next["lead"] = json!(id);
                if next["sides"].is_null() {
                    let sides: Vec<&String> = others.iter().filter(|mark| *mark != id).collect();
                    next["sides"] = json!(sides);
                }
            }
            write(s, &at, Some(next));
        },
    ));
    if !any {
        return body;
    }
    let mut costs = vec![(String::new(), "Cannot be used".to_string())];
    let priced = marks.iter();
    costs.extend(priced.map(|(id, name)| (id.clone(), format!("Costs its {name}"))));
    let (out, was) = (to("outside"), row["outside"]["most"].as_i64().unwrap_or(5));
    let cost = row["outside"]["mark"].as_str().unwrap_or("").to_string();
    let paid = !cost.is_empty();
    let body = body
        .child(several(
            k,
            to("sides"),
            "Marks that are sides",
            &marks,
            string_rows(&row["sides"]),
            NO_MARKS,
        ))
        .child(chips(
            k,
            &to("outside"),
            "A card of a side the lead is not on",
            &costs,
            &[cost],
            "",
            move |s, id| {
                let cost = json!({"mark": id, "most": was});
                write(s, &out, (!id.is_empty()).then_some(cost))
            },
        ));
    if !paid {
        return body;
    }
    let most = to("outside/most");
    body.child(pickers::number(
        k,
        s,
        &key_of(&most.clone()),
        "Points to spend on them",
        was,
        0..=999,
        move |s, n| write(s, &most, Some(json!(n))),
    ))
}

fn list(s: &Studio, k: &Kit, doc: &Value, row: &Value, at: usize) -> El {
    let path = format!("lists/{at}");
    let to = |key: &str| format!("{path}/{key}");
    let name = row["label"].as_str().unwrap_or("List");
    let marks = icon_options(doc);
    let sets = string_rows(&row["sets"]);
    let any = !sets.is_empty();
    let parts_now: Vec<&Value> = rows_of(&row["parts"]).map(|part| &part["pile"]).collect();
    let mut kept = vec![(String::new(), "Nowhere".to_string())];
    kept.extend(piles(doc, |row| {
        row["owner"] == "personal"
            && row["visibility"] == "owner"
            && !parts_now.contains(&&row["id"])
    }));
    let keep = to("keep");
    let mut body = pickers::card(k, name, &key_of(&path))
        .child(typed(s, k, &to("label"), "Name", name))
        .child(parts(s, k, doc, row, at))
        .child(maybe(
            s,
            k,
            &to("copies"),
            (
                "Limit the copies of a card",
                "Most copies in the whole list",
            ),
            row["copies"].as_i64(),
            2,
        ))
        .child(several(
            k,
            to("sets"),
            "Only cards with one of these marks (none means any card)",
            &marks,
            sets,
            NO_MARKS,
        ));
    if any {
        body = body.child(flag(
            k,
            "An older printing is fine when a newer one has the mark",
            to("reprints"),
            row["reprints"] == true,
        ));
    }
    body.child(paper::label(k, "Limits on marks"))
        .child(limits(s, k, doc, row, at))
        .child(named_cards(s, k, doc, row, at))
        .child(lead(s, k, doc, row, at))
        .child(chips(
            k,
            &to("keep"),
            "A copy of the registered list is kept in",
            &kept,
            &[row["keep"].as_str().unwrap_or("").to_string()],
            "",
            move |s, id| write(s, &keep, (!id.is_empty()).then(|| json!(id))),
        ))
        .child(press(
            k,
            &format!("Remove {name}"),
            format!("{}-remove", key_of(&path)),
            false,
            move |s| remove(s, at),
        ))
}

/// Which cards are printings of one card, and which a card cannot do without.
fn printings(s: &Studio, k: &Kit, doc: &Value) -> El {
    let all = cards(doc);
    let body = pickers::card(k, "Printings and companions", "play-lists-printings").child(
        paper::support(
            k,
            "Two cards with the same name still count as different cards. Say here when one is another printing of the other, or when a card needs another one in the same list.",
        ),
    );
    let chosen = s.drafts.get(CARD).map(|edit| edit.text.clone());
    let chosen = chosen.unwrap_or_default();
    let at = rows_of(&doc["cards"]).position(|card| card["id"] == *chosen);
    let Some(at) = at else {
        return body.child(finder(
            s,
            k,
            "play-lists-card",
            "Choose a card",
            &all,
            |s, id| remember(s, CARD, id),
        ));
    };
    let card = &doc["cards"][at];
    let name = |id: &str| {
        let row = all.iter().find(|(have, _)| have == id);
        row.map_or_else(|| id.to_string(), |(_, name)| name.clone())
    };
    let called = name(&chosen);
    let mut body = body.child(paper::label(k, &called)).child(press(
        k,
        "Choose another card",
        "play-lists-card-other",
        false,
        |s| remember(s, CARD, ""),
    ));
    let (of, needs) = (format!("cards/{at}/of"), format!("cards/{at}/needs"));
    let has = rows_of(&doc["cards"]).any(|row| row["of"] == *chosen);
    if let Some(first) = card["of"].as_str() {
        body = body.child(paper::support(
            k,
            &format!("This is another printing of {}.", name(first)),
        ));
        body = body.child(press(
            k,
            "Make it a card of its own",
            "play-lists-card-own",
            false,
            move |s| write(s, &of, None),
        ));
    } else if has {
        body = body.child(paper::support(k, "Other cards are printings of this one."));
    } else {
        let free = rows_of(&doc["cards"]).filter(|row| row["of"].is_null() && row["id"] != *chosen);
        let free: Vec<&str> = free.filter_map(|row| row["id"].as_str()).collect();
        let free: Vec<_> = (all.iter())
            .filter(|(id, _)| free.contains(&id.as_str()))
            .cloned()
            .collect();
        // Limits are on the card itself, so this one's own go with it.
        let printing = chosen.clone();
        body = body.child(finder(
            s,
            k,
            "play-lists-card-of",
            "It is another printing of",
            &free,
            move |s, id| {
                let (printing, id) = (printing.clone(), json!(id));
                change(s, |doc| {
                    doc["cards"][at]["of"] = id;
                    for row in doc["lists"].as_array_mut().into_iter().flatten() {
                        if let Some(banned) = row["banned"].as_array_mut() {
                            banned.retain(|id| *id != *printing);
                        }
                        if let Some(limited) = row["limited"].as_object_mut() {
                            limited.remove(&printing);
                        }
                    }
                });
            },
        ));
    }
    let held = string_rows(&card["needs"]);
    if !held.is_empty() {
        let names: Vec<String> = held.iter().map(|id| name(id)).collect();
        let (to, now) = (needs.clone(), held.clone());
        body = body
            .child(paper::label(k, "It needs"))
            .child(pickers::removable_chips(
                k,
                "play-lists-card-needed",
                &names,
                move |s, at| {
                    let mut next = now.clone();
                    next.remove(at);
                    write(s, &to, (!next.is_empty()).then(|| json!(next)));
                },
            ));
    }
    let free: Vec<_> = (all.iter())
        .filter(|(id, _)| *id != chosen && !held.contains(id))
        .cloned()
        .collect();
    body.child(finder(
        s,
        k,
        "play-lists-card-needs",
        "It can only be used with",
        &free,
        move |s, id| {
            let mut next = held.clone();
            next.push(id.to_string());
            write(s, &needs, Some(json!(next)));
        },
    ))
}

pub(crate) fn page(s: &Studio, k: &Kit, doc: &Value) -> El {
    let body = col().w_full().min_w(0.0).gap(12.0);
    if rows_of(&doc["cards"]).next().is_none() {
        return body
            .child(paper::support(
                k,
                "A list is a deck or another set of cards that a player builds. Make the cards first, or add your own on the Cards tab.",
            ))
            .child(maker(s, k));
    }
    let rows: Vec<&Value> = rows_of(&doc["lists"]).collect();
    if rows.is_empty() {
        let who = [
            (String::new(), "Each player has their own".to_string()),
            ("yes".to_string(), "All players share one".to_string()),
        ];
        let now = if shared(s) { "yes" } else { "" };
        return body
            .child(paper::support(
                k,
                "A list is a deck or another set of cards that a player builds. This adds a collection to choose from, a pile for the list and the actions to fill, empty and register it. You can change every part of it.",
            ))
            .child(chips(
                k,
                "lists/collection",
                "The collection",
                &who,
                &[now.to_string()],
                "",
                |s, id| remember(s, SHARED, id),
            ))
            .child(pickers::number(
                k,
                s,
                "play-lists-copies",
                "Copies of each card in it",
                copies(s),
                1..=10,
                |s, n| remember(s, COPIES, &n.to_string()),
            ))
            .child(press(k, "Add a list", "play-lists-add", true, add));
    }
    let mut body = body.child(paper::support(
        k,
        "While a player builds a list, they alone read what is still wrong with it. It can be registered once nothing is.",
    ));
    for (at, row) in rows.into_iter().enumerate() {
        body = body.child(list(s, k, doc, row, at));
    }
    body.child(printings(s, k, doc))
}
