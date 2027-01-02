//! Card rules for the seated procedure document. Kit retains presentation assets;
//! the procedure document owns initial pile membership, symbols and warrant facts.
use super::wave3::Earlier;
use super::*;
use crate::{paper, pickers};

const SELECTED: &str = "@engine.piles.selection";
const NAME: &str = "@engine.piles.name";
const TEXT: &str = "@engine.piles.text";
const FILTER: &str = "@engine.piles.filter";
const ICON: &str = "@engine.piles.icon";

fn draft<'a>(s: &'a Studio, key: &str) -> &'a str {
    s.drafts.get(key).map(|d| d.text.as_str()).unwrap_or("")
}

fn rows<'a>(doc: &'a Value, kind: &str) -> impl Iterator<Item = &'a Value> {
    doc[kind].as_array().into_iter().flatten()
}

pub(super) fn pile_name<'a>(doc: &'a Value, id: &'a str) -> &'a str {
    doc["presents"]["studio_piles"][id].as_str().unwrap_or(id)
}

fn card_name<'a>(doc: &'a Value, id: &'a str) -> &'a str {
    rows(doc, "cards")
        .find(|row| card_id(row) == id)
        .and_then(|row| row["label"].as_str())
        .unwrap_or(id)
}

fn card_id(row: &Value) -> &str {
    row.as_str().or_else(|| row["id"].as_str()).unwrap_or("")
}

fn document(s: &Studio) -> Value {
    Value::Object(document_map(s))
}

fn change(s: &mut Studio, edit: impl FnOnce(&mut Value)) {
    if s.book_editable() {
        let mut doc = document(s);
        edit(&mut doc);
        save_document(
            s,
            doc.as_object_mut().map(std::mem::take).unwrap_or_default(),
        );
    }
}

fn list<'a>(doc: &'a mut Value, key: &str) -> Option<&'a mut Vec<Value>> {
    if doc[key].is_null() {
        doc[key] = json!([]);
    }
    doc[key].as_array_mut()
}

fn row_edit(s: &mut Studio, kind: &str, id: &str, edit: impl FnOnce(&mut Value)) {
    change(s, |doc| {
        if let Some(row) =
            list(doc, kind).and_then(|rows| rows.iter_mut().find(|row| card_id(row) == id))
        {
            if row.is_string() {
                *row = json!({"id": id, "label": id});
            }
            edit(row);
        }
    });
}

pub(super) fn select(s: &mut Studio, kind: &str, id: &str) {
    let doc = document(s);
    remember(s, SELECTED, &format!("{kind}/{id}"));
    // The Cards tab opens on this card, or on the first one after a pile.
    remember(s, author::VALUE, id);
    let name = if kind == "zones" {
        pile_name(&doc, id)
    } else {
        card_name(&doc, id)
    };
    remember(s, NAME, name);
    let words = rows(&doc, "cards")
        .find(|row| card_id(row) == id)
        .and_then(|row| row["text"].as_str());
    remember(s, TEXT, words.unwrap_or(""));
    s.inspector.set_open(true);
}

fn create(s: &mut Studio, kind: &str, name: &str, kit: Option<&str>) {
    let doc = document(s);
    let mut id = kit
        .map(str::to_owned)
        .unwrap_or_else(|| crate::model::slug(name));
    if id.is_empty() {
        s.status = "Give this definition a name with at least one letter or number.".into();
        return;
    }
    if kit.is_none() {
        let stem = id.clone();
        let mut suffix = 2;
        while rows(&doc, kind).any(|row| card_id(row) == id) {
            id = format!("{stem}-{suffix}");
            suffix += 1;
        }
    }
    change(s, |doc| {
        if let Some(rows) = list(doc, kind) {
            if kind == "zones" {
                rows.push(
                    json!({"id": id, "initial": [], "owner": "shared", "visibility": "public"}),
                );
                doc["presents"]["studio_piles"][&id] = json!(name);
            } else if !rows.iter().any(|row| card_id(row) == id) {
                rows.push(json!({"id": id, "label": name}));
            }
        }
    });
    select(s, kind, &id);
}

pub(super) fn page(s: &Studio, k: &Kit) -> El {
    let doc = document(s);
    let filter = draft(s, FILTER).to_lowercase();
    let mut body = col()
        .w_full().min_w(0.0).gap(10.0)
        .child(author::value_tabs(s, k))
        .child(paper::lead(k, "Define the card piles this Book runs. Select a pile to set ownership, who may see it, and which cards start there.").key("engine-piles-lead"))
        .child(pickers::text_line(k, s, FILTER, "Find a pile or card", |_, _| {}));
    if s.book_editable() {
        body = body
            .child(press(k, "+ Pile", "value-create-pile", true, |s| {
                author::create_pile(s);
            }))
            .child(pickers::add_row(
                k,
                s,
                "@engine.piles.add-zone",
                "New pile name",
                |s, name| create(s, "zones", &name, None),
            ))
            .child(pickers::add_row(
                k,
                s,
                "@engine.piles.add-card",
                "New card name",
                |s, name| create(s, "cards", &name, None),
            ));
    }
    for (kind, title) in [("zones", "Piles"), ("cards", "Cards")] {
        body = body.child(paper::section_title(k, title));
        if rows(&doc, kind).next().is_none() {
            body = body.child(paper::lead(
                k,
                if kind == "zones" {
                    "No piles yet. Create one, then choose its starting cards."
                } else {
                    "No procedure cards yet. Name one here or use a card from Kit."
                },
            ));
        }
        for item in rows(&doc, kind) {
            let id = card_id(item).to_owned();
            let name = if kind == "zones" {
                pile_name(&doc, &id)
            } else {
                card_name(&doc, &id)
            };
            if !name.to_lowercase().contains(&filter) {
                continue;
            }
            let note = if kind == "zones" {
                format!("{} · {}", owner_label(item), visibility_label(item))
            } else {
                "Symbols, warrant text and citations".into()
            };
            let selected = draft(s, SELECTED) == format!("{kind}/{id}");
            let pick = id.clone();
            body = body.child(paper::entry(
                k,
                if kind == "zones" {
                    format!("definition-zones-{id}")
                } else {
                    format!("pile-select-cards-{id}")
                },
                if kind == "zones" { "P" } else { "C" },
                name,
                &note,
                if selected { "Selected" } else { "Edit" },
                selected,
                move |s| select(s, kind, &pick),
            ));
            if selected && kind == "zones" && s.book_editable() {
                body = body.child(author::pile_form(s, k, &id));
            }
        }
    }
    if s.book_editable() {
        let kit_cards = s.open_book_doc().map(|b| b.kit.table("cards"));
        let candidates = kit_cards.into_iter().flatten().filter_map(|(id, row)| {
            let name = row["name"].as_str().unwrap_or(id);
            (!rows(&doc, "cards").any(|row| card_id(row) == id)
                && name.to_lowercase().contains(&filter))
            .then(|| (id.clone(), name.to_owned()))
        });
        for (id, name) in candidates {
            body = body.child(paper::entry(
                k,
                format!("pile-bind-kit-{id}"),
                "K",
                &name,
                "Kit card · keeps its artwork",
                "Use in piles",
                false,
                {
                    let name = name.clone();
                    move |s| create(s, "cards", &name, Some(&id))
                },
            ));
        }
    }
    paper::page(
        k,
        "engine-piles-scroll",
        "Engine values / Cards",
        "Card piles",
        body,
    )
}

fn owner_label(row: &Value) -> &str {
    match row["owner"].as_str() {
        Some("personal") => "Each character",
        Some(id) if id != "shared" => "One character",
        _ => "Shared by the table",
    }
}

fn visibility_label(row: &Value) -> &str {
    match row["visibility"].as_str() {
        Some("owner") => "Owner only",
        Some("gm") => "GM only",
        _ => "Everyone",
    }
}

fn choices(
    k: &Kit,
    key: &str,
    label: &str,
    options: &[(String, String)],
    current: &str,
    pick: impl Fn(&mut Studio, &str) + Clone + 'static,
) -> El {
    let selected = vec![current.to_string()];
    pickers::choice_chips(k, label, key, options, &selected, pick)
}

fn pair_list(options: &[(&str, &str)]) -> Vec<(String, String)> {
    options
        .iter()
        .map(|(id, label)| (id.to_string(), label.to_string()))
        .collect()
}

fn toggle(list: &mut Value, id: &str) {
    if !list.is_array() {
        *list = json!([]);
    }
    if let Some(rows) = list.as_array_mut() {
        if let Some(at) = rows.iter().position(|row| card_id(row) == id) {
            rows.remove(at);
        } else {
            rows.push(json!(id));
        }
    }
}

pub(super) fn card_options(doc: &Value) -> Vec<(String, String)> {
    rows(doc, "cards")
        .map(|r| {
            (
                card_id(r).to_string(),
                card_name(doc, card_id(r)).to_string(),
            )
        })
        .collect()
}

fn citations(doc: &Value, card: &str) -> Vec<(String, String)> {
    let mut options = card_options(doc);
    for fact in rows(doc, "facts") {
        let id = card_id(fact);
        if !options.iter().any(|(have, _)| have == id) {
            options.push((id.into(), fact["label"].as_str().unwrap_or(id).to_string()));
        }
    }
    options.retain(|(id, _)| id != card);
    options
}

fn string_list(value: &Value) -> Vec<String> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .map(card_id)
        .filter(|id| !id.is_empty())
        .map(str::to_owned)
        .collect()
}

pub(super) fn icon_options(doc: &Value) -> Vec<(String, String)> {
    let mut icons = std::collections::BTreeMap::new();
    if let Some(declared) = doc["presents"]["studio_icons"].as_object() {
        for (id, label) in declared {
            icons.insert(id.clone(), label.as_str().unwrap_or(id).to_string());
        }
    }
    for card in rows(doc, "cards") {
        if let Some(known) = card["icons"].as_object() {
            for id in known.keys() {
                icons.entry(id.clone()).or_insert_with(|| pretty(id));
            }
        }
        for side in rows(card, "sides") {
            for (id, _) in side["icons"].as_object().into_iter().flatten() {
                icons.entry(id.clone()).or_insert_with(|| pretty(id));
            }
        }
    }
    icons.into_iter().collect()
}

pub(super) fn inspector(s: &Studio, k: &Kit) -> El {
    let doc = document(s);
    let Some((kind, id)) = draft(s, SELECTED).split_once('/') else {
        return shell::scrolling(
            col()
                .w_full()
                .padding(16.0)
                .gap(8.0)
                .child(shell::stack_title(k, "Card piles"))
                .child(shell::prose(k, "Select a pile or card to view its rules.")),
        );
    };
    let Some(item) = rows(&doc, kind).find(|row| card_id(row) == id) else {
        return shell::scrolling(col().w_full().padding(16.0).child(shell::prose(
            k,
            "This definition was removed. Select another pile or card.",
        )));
    };
    let title = if kind == "zones" {
        pile_name(&doc, id)
    } else {
        card_name(&doc, id)
    };
    let mut side = col()
        .w_full()
        .min_w(0.0)
        .padding(16.0)
        .gap(10.0)
        .child(shell::kicker(
            k,
            if kind == "zones" {
                "Card pile"
            } else {
                "Procedure card"
            },
        ))
        .child(paper::side_title(k, title));
    if !s.book_editable() {
        return shell::scrolling(
            side.child(shell::prose(k, "Make a copy to edit this definition.")),
        );
    }
    let id = id.to_owned();
    let rename = id.clone();
    let pile = kind == "zones";
    side = side.child(pickers::text_line(k, s, NAME, "Name", move |s, value| {
        if value.trim().is_empty() {
            return;
        }
        if pile {
            change(s, |doc| {
                doc["presents"]["studio_piles"][&rename] = json!(value.trim())
            });
        } else {
            row_edit(s, "cards", &rename, |row| {
                row["label"] = json!(value.trim())
            });
        }
    }));
    side = if pile {
        zone_editor(s, k, &doc, &id, item, side)
    } else {
        card_editor(s, k, &doc, &id, item, side)
    };
    let readers = rows(&doc, "procedures").filter(|p| uses_binding(p, kind, &id));
    for reader in readers {
        let procedure = pid(reader);
        side = side.child(follow(
            k,
            format!("pile-reader-{procedure}"),
            &format!("Used by {}", label_of(reader)),
            move |s| s.open_named_procedure(&procedure),
        ));
    }
    let kind = if pile { "zones" } else { "cards" };
    side = side.child(follow(
        k,
        "pile-remove-definition".into(),
        if pile { "Remove pile" } else { "Remove card" },
        move |s| remove(s, kind, &id),
    ));
    shell::scrolling(side)
}

/// The Cards tab edits a card's name and icons. Its warrant, citations and
/// artwork stay with the piles, so this side names the card and opens them.
pub(super) fn card_inspector(s: &Studio, k: &Kit, id: &str) -> El {
    let doc = document(s);
    let mut side = col()
        .w_full()
        .min_w(0.0)
        .padding(16.0)
        .gap(10.0)
        .child(shell::kicker(k, "Procedure card"));
    if !rows(&doc, "cards").any(|row| card_id(row) == id) {
        return shell::scrolling(side.child(shell::prose(k, "Add a card to view its rules.")));
    }
    let card = id.to_owned();
    side = side
        .child(paper::side_title(k, card_name(&doc, id)))
        .child(follow(
            k,
            "card-open-warrant".into(),
            "Edit warrant, citations and artwork",
            move |s| {
                open(s);
                select(s, "cards", &card);
            },
        ));
    shell::scrolling(side)
}

fn uses_binding(value: &Value, kind: &str, id: &str) -> bool {
    match value {
        Value::Array(values) => values.iter().any(|v| uses_binding(v, kind, id)),
        Value::Object(map) => {
            let fields: &[&str] = if kind == "zones" {
                &["from", "to", "zone", "into", "reshuffle_from"]
            } else {
                &["card"]
            };
            let refer = format!("{}.{id}", if kind == "zones" { "zone" } else { "card" });
            map.get("ref").and_then(Value::as_str) == Some(&refer)
                || (map.contains_key("op")
                    && fields
                        .iter()
                        .any(|key| map.get(*key).and_then(Value::as_str) == Some(id)))
                || (kind == "cards" && string_list(&value["cites"]).iter().any(|c| c == id))
                || map.values().any(|v| uses_binding(v, kind, id))
        }
        _ => false,
    }
}

fn remove(s: &mut Studio, kind: &str, id: &str) {
    let doc = document(s);
    let used = rows(&doc, "procedures").any(|p| uses_binding(p, kind, id))
        || (kind == "cards"
            && (rows(&doc, "zones").any(|p| string_list(&p["initial"]).iter().any(|c| c == id))
                || rows(&doc, "cards").any(|p| card_id(p) != id && uses_binding(p, kind, id))));
    if used {
        s.status = "This definition is still used. Remove its starting placement or change the procedure or citation first.".into();
        return;
    }
    change(s, |doc| {
        if let Some(rows) = list(doc, kind) {
            rows.retain(|row| card_id(row) != id);
        }
        if kind == "zones" {
            if let Some(names) = doc["presents"]["studio_piles"].as_object_mut() {
                names.remove(id);
            }
        }
    });
    remember(s, SELECTED, "");
}

fn zone_editor(s: &Studio, k: &Kit, doc: &Value, id: &str, item: &Value, mut side: El) -> El {
    let owned = id.to_owned();
    let visible = id.to_owned();
    let mut owners = pair_list(&[
        ("shared", "Shared by the table"),
        ("personal", "Each character"),
    ]);
    let named = |rows: &Value| rows.as_array().is_some_and(|rows| !rows.is_empty());
    if named(&doc["table"]["teams"]) || item["owner"] == "team" {
        owners.push(("team".into(), "Each team".into()));
    }
    if let Some(book) = s.open_book_doc() {
        owners.extend(book.characters.iter().filter_map(|row| {
            let key = row["id"].as_str()?;
            if matches!(key, "shared" | "personal" | "team") {
                return None;
            }
            Some((key.into(), row["name"].as_str().unwrap_or(key).into()))
        }));
    }
    let mut visibility = pair_list(&[("public", "Everyone"), ("gm", "GM only")]);
    let current_owner = item["owner"].as_str().unwrap_or("shared");
    if current_owner != "shared" {
        visibility.insert(1, ("owner".into(), "Owner only".into()));
    }
    side = side
        .child(choices(k, "pile-owner", "Who owns the pile?", &owners, current_owner, move |s, owner| {
            row_edit(s, "zones", &owned, |row| {
                row["owner"] = json!(owner);
                if owner != "personal" {
                    // Starting hands and opposed icons need a pile per character.
                    if let Some(map) = row.as_object_mut() {
                        map.remove("opposed_icons");
                        map.remove("starts");
                    }
                }
                if owner == "shared" && row["visibility"] == "owner" {
                    row["visibility"] = json!("gm");
                }
            });
        }))
        .child(choices(k, "pile-visibility", "Who can see it?", &visibility,
            item["visibility"].as_str().unwrap_or("public"), move |s, chosen| {
                row_edit(s, "zones", &visible, |row| row["visibility"] = json!(chosen));
            }))
        .child(shell::prose(k, "A personal pile starts separately for every character. Owner-only piles are shown to their owner and the GM."));
    let initial = string_list(&item["initial"]);
    for (at, card) in initial.iter().enumerate() {
        let up = id.to_string();
        let down = id.to_string();
        let name = card_name(doc, card);
        let mut line = row()
            .w_full()
            .flex_wrap()
            .gap(6.0)
            .child(shell::prose(k, &format!("{}. {name}", at + 1)));
        if at > 0 {
            line = line.child(press(
                k,
                "Move up",
                format!("pile-initial-up-{at}"),
                false,
                move |s| {
                    row_edit(s, "zones", &up, |r| {
                        if let Some(cards) = r["initial"].as_array_mut() {
                            cards.swap(at, at - 1);
                        }
                    })
                },
            ));
        }
        if at + 1 < initial.len() {
            line = line.child(press(
                k,
                "Move down",
                format!("pile-initial-down-{at}"),
                false,
                move |s| {
                    row_edit(s, "zones", &down, |r| {
                        if let Some(cards) = r["initial"].as_array_mut() {
                            cards.swap(at, at + 1);
                        }
                    })
                },
            ));
        }
        side = side.child(line);
    }
    side
}

fn card_editor(s: &Studio, k: &Kit, doc: &Value, id: &str, item: &Value, mut side: El) -> El {
    let text_id = id.to_owned();
    let gap = id.to_owned();
    let cites = id.to_owned();
    side = side
        .child(pickers::text_line(
            k,
            s,
            TEXT,
            "Warrant text",
            move |s, value| {
                row_edit(s, "cards", &text_id, |row| row["text"] = json!(value));
            },
        ))
        .child(pickers::switch(
            k,
            "Mark as a gap",
            "pile-card-gap",
            item["gap"] == true,
            move |s| {
                row_edit(s, "cards", &gap, |row| {
                    row["gap"] = json!(row["gap"] != true)
                });
            },
        ))
        .child(pickers::choice_chips(
            k,
            "Cited cards or facts",
            "pile-card-cite",
            &citations(doc, id),
            &string_list(&item["cites"]),
            move |s, cite| {
                row_edit(s, "cards", &cites, |row| toggle(&mut row["cites"], cite));
            },
        ))
        .child(pickers::add_row(
            k,
            s,
            ICON,
            "New symbol name",
            |s, name| {
                let id = crate::model::slug(&name);
                if !id.is_empty() {
                    change(s, |doc| doc["presents"]["studio_icons"][&id] = json!(name));
                }
            },
        ));
    for (icon, label) in icon_options(doc) {
        let card = id.to_owned();
        let value = item["icons"][&icon].as_i64().unwrap_or(0);
        side = side.child(pickers::number(
            k,
            s,
            &format!("pile-icon-{id}-{icon}"),
            &label,
            value,
            0..=9999,
            move |s, next| {
                row_edit(s, "cards", &card, |row| row["icons"][&icon] = json!(next));
            },
        ));
    }
    if let Some(kit) = s
        .open_book_doc()
        .and_then(|book| book.kit.table("cards").get(id))
    {
        let art = kit["art"].as_str().filter(|v| !v.is_empty());
        let label = if art.is_some() {
            "Change artwork in Kit"
        } else {
            "Choose artwork in Kit"
        };
        let linked = id.to_owned();
        side = side.child(follow(k, "pile-card-art".into(), label, move |s| {
            s.show_kit();
            s.open_kit_kind("cards");
            s.select_kit_entry("cards", &linked);
        }));
    } else {
        side = side.child(shell::prose(
            k,
            "Artwork belongs to Kit cards. Use a Kit card in a pile to keep its artwork.",
        ));
    }
    side
}

fn zone_options(doc: &Value) -> Vec<(String, String)> {
    rows(doc, "zones")
        .map(|r| (pid(r), pile_name(doc, &pid(r)).to_string()))
        .collect()
}

fn action_label(op: &str) -> &'static str {
    match op {
        "draw" => "Draw cards",
        "move" => "Move a card",
        "shuffle" => "Shuffle a pile",
        "search" => "Find a card",
        "place" => "Place a card",
        "amend" => "Amend a warrant",
        "reveal" => "Reveal a card",
        _ => "Read a pile or card",
    }
}

pub(super) fn operations(s: &Studio, k: &Kit) -> El {
    let doc = document(s);
    let zones = zone_options(&doc);
    let cards = card_options(&doc);
    let mut bar = col().w_full().gap(6.0);
    if zones.is_empty() && cards.is_empty() {
        return bar.child(press(
            k,
            "Define card piles",
            "procedure-open-piles",
            false,
            open,
        ));
    }
    let mut buttons = row().w_full().flex_wrap().gap(6.0);
    for op in [
        "draw", "shuffle", "move", "search", "place", "reveal", "amend", "set",
    ] {
        let Some(step) = new_step(op, &zones, &cards) else {
            continue;
        };
        buttons = buttons.child(press(
            k,
            action_label(op),
            format!("procedure-pile-add-{op}"),
            false,
            move |s| add_step(s, step.clone()),
        ));
    }
    bar = bar.child(press(
        k,
        "Edit cards and piles",
        "procedure-open-piles",
        false,
        open,
    ));
    bar.child(buttons)
}

fn open(s: &mut Studio) {
    s.show_engine_values();
    remember(s, "@engine.value_section", "piles");
}

fn new_step(op: &str, zones: &[(String, String)], cards: &[(String, String)]) -> Option<Value> {
    let zone = || zones.first().map(|z| &z.0);
    let card = || cards.first().map(|c| &c.0);
    Some(match op {
        "draw" => json!({"op":"draw", "from":zone()?, "to":zones.get(1)?.0, "count":1}),
        "shuffle" => json!({"op":"shuffle", "zone":zone()?, "into":zone()?}),
        "move" => json!({"op":"move", "card":card()?, "from":zone()?, "to":zones.get(1)?.0}),
        "search" | "place" | "reveal" => json!({"op":op, "zone":zone()?, "card":card()?}),
        "amend" => json!({"op":op, "card":card()?, "cites":[]}),
        "set" => {
            json!({"op":"set", "type":"number", "value":{"ref":format!("zone.{}",zone()?), "reading":"count"}})
        }
        _ => return None,
    })
}

pub(super) fn name_pile_read(s: &Studio, step: &mut Value) {
    if step["op"] != "set" || step.get("name").is_some() {
        return;
    }
    let current = procedures(s).into_iter().find(|p| pid(p) == open_id(s));
    let mut n = 1;
    while current
        .as_ref()
        .is_some_and(|p| captures(p, &format!("pile_read_{n}")))
    {
        n += 1;
    }
    step["name"] = json!(format!("pile_read_{n}"));
}

fn captures(value: &Value, name: &str) -> bool {
    match value {
        Value::Object(row) => {
            value["name"] == name || value["as"] == name || row.values().any(|v| captures(v, name))
        }
        Value::Array(rows) => rows.iter().any(|v| captures(v, name)),
        _ => false,
    }
}

/// What a chooser calls something an earlier step left, apart from the book's own ids.
const EARLIER: &str = "earlier:";
/// A card made when the step runs, with no id of its own yet.
const NEW: &str = "new:";

/// The chosen id: one of the book's, or an earlier step's answer.
fn chosen(value: &Value) -> String {
    match value["ref"].as_str() {
        Some(name) => format!("{EARLIER}{name}"),
        None => card_id(value).to_string(),
    }
}

/// What to save for a chosen id. Nothing chosen saves nothing.
fn saved(id: &str) -> Value {
    match id.strip_prefix(EARLIER) {
        Some(name) => json!({"ref": name}),
        None if id.is_empty() => Value::Null,
        None => json!(id),
    }
}

/// What earlier steps left of one kind, ready to add to a list of choices.
fn left_earlier(earlier: &[Earlier], kind: &str) -> Vec<(String, String)> {
    (earlier.iter())
        .filter(|(_, _, of)| *of == kind)
        .map(|(id, label, _)| {
            (
                format!("{EARLIER}{id}"),
                format!("Earlier answer · {label}"),
            )
        })
        .collect()
}

type StepEdit = std::rc::Rc<dyn Fn(&mut Studio, &str, Value)>;

pub(super) fn step_controls(
    s: &Studio,
    k: &Kit,
    key: &str,
    step: &Value,
    earlier: &[Earlier],
    edit: impl Fn(&mut Studio, &str, Value) + 'static,
) -> El {
    let op = step["op"].as_str().unwrap_or("");
    let doc = document(s);
    let mut panel = col().w_full().min_w(0.0).gap(6.0);
    let edit: StepEdit = std::rc::Rc::new(edit);
    let fields: &[(&str, &str)] = match op {
        "draw" => &[
            ("from", "Draw from"),
            ("to", "Put cards in"),
            ("reshuffle_from", "Refill from"),
        ],
        "shuffle" => &[("zone", "Shuffle from"), ("into", "Put cards in")],
        "move" => &[("from", "Move from"), ("to", "Move to")],
        "place" | "search" | "reveal" => &[("zone", "Pile")],
        _ => &[],
    };
    let zones = zone_options(&doc);
    for &(field, label) in fields {
        let set = edit.clone();
        let mut choices_list = zones.clone();
        if field == "reshuffle_from" {
            choices_list.insert(0, ("".into(), "Do not refill".into()));
        }
        if op == "move" && field == "from" {
            choices_list.insert(0, ("".into(), "Wherever it is".into()));
        }
        panel = panel.child(choices(
            k,
            &format!("{key}-{field}"),
            label,
            &choices_list,
            step[field].as_str().unwrap_or(""),
            move |s, id| {
                set(
                    s,
                    field,
                    if id.is_empty() {
                        Value::Null
                    } else {
                        json!(id)
                    },
                );
            },
        ));
    }
    if op == "draw" {
        let set = edit.clone();
        if let Some(count) = step["count"]
            .as_i64()
            .or_else(|| step["count"]["lit"].as_i64())
            .or_else(|| step.get("count").is_none().then_some(1))
        {
            panel = panel.child(pickers::number(
                k,
                s,
                &format!("{key}-count"),
                "Cards to draw",
                count,
                1..=9999,
                move |s, n| set(s, "count", json!(n)),
            ));
        }
    }
    if matches!(op, "move" | "place" | "amend" | "search" | "reveal") {
        let set = edit.clone();
        let mut cards = left_earlier(earlier, "card");
        cards.extend(card_options(&doc));
        if matches!(op, "search" | "reveal") {
            cards.insert(0, ("".into(), "Use the pile’s next card".into()));
        }
        if op == "place" {
            cards.insert(0, (NEW.into(), "A new card each time".into()));
        }
        let made = op == "place" && step["new"] == true;
        let now = if made {
            NEW.to_string()
        } else {
            chosen(&step["card"])
        };
        panel = panel.child(choices(
            k,
            &format!("{key}-card"),
            "Card",
            &cards,
            &now,
            move |s, id| {
                let new = id == NEW;
                if new != made {
                    set(s, "new", if new { json!(true) } else { Value::Null });
                }
                set(s, "card", if new { Value::Null } else { saved(id) });
            },
        ));
    }
    if matches!(op, "place" | "amend") {
        panel = panel.child(cite_controls(s, k, key, &doc, step, earlier, edit.clone()));
    }
    let sources: &[(&str, &str)] = match op {
        "set" if step["type"] != "boolean" => &[("value", "Read from a pile or card")],
        "compare" => &[
            ("left", "Read for the left side"),
            ("right", "Read for the right side"),
        ],
        "adjust" if step.get("set").is_some() => &[("set", "Set from a pile or card")],
        "adjust" | "advance" => &[("amount", "Read the amount from a pile or card")],
        _ => &[],
    };
    for &(field, label) in sources {
        if zones.is_empty() && card_options(&doc).is_empty() {
            continue;
        }
        let ui_key = format!("{key}-pile-read-{field}");
        let bound = step[field]["ref"]
            .as_str()
            .is_some_and(|r| r.starts_with("zone.") || r.starts_with("card."));
        let on = bound || draft(s, &ui_key) == "open";
        let toggle_key = ui_key.clone();
        panel = panel.child(press(k, label, &ui_key, on, move |s| {
            let value = if draft(s, &toggle_key) == "open" {
                ""
            } else {
                "open"
            };
            remember(s, &toggle_key, value);
        }));
        if on {
            let set = edit.clone();
            panel = panel.child(read_controls(s, k, &ui_key, &step[field], move |s, v| {
                set(s, field, v)
            }));
        }
    }
    panel
}

/// Where a card's words come from: typed here, or written by a player earlier.
fn words_from(
    k: &Kit,
    key: &str,
    label: &str,
    now: &Value,
    earlier: &[Earlier],
    set: impl Fn(&mut Studio, Value) + Clone + 'static,
) -> Option<El> {
    let mut written = left_earlier(earlier, "text");
    if written.is_empty() && !now["ref"].is_string() {
        return None;
    }
    written.insert(0, ("".into(), "Typed here".into()));
    let now = if now["ref"].is_string() {
        chosen(now)
    } else {
        String::new()
    };
    Some(choices(k, key, label, &written, &now, move |s, id| {
        set(s, saved(id))
    }))
}

#[allow(clippy::too_many_arguments)]
fn cite_controls(
    s: &Studio,
    k: &Kit,
    key: &str,
    doc: &Value,
    step: &Value,
    earlier: &[Earlier],
    edit: StepEdit,
) -> El {
    let mut options = left_earlier(earlier, "card");
    options.extend(citations(doc, step["card"].as_str().unwrap_or("")));
    let cites = step["cites"].clone();
    let replace = edit.clone();
    let gap = step["gap"].as_bool();
    let set_gap = edit.clone();
    let text_key = format!("@{key}-warrant-text");
    let begin = text_key.clone();
    let text = step["text"].as_str().map(str::to_owned);
    let added = text_key.clone();
    let open = draft(s, &text_key).is_empty() && !s.drafts.contains_key(&text_key);
    let set_text = edit.clone();
    let mut panel = col()
        .w_full()
        .gap(6.0)
        .child(pickers::switch(
            k,
            "Replace citations",
            &format!("{key}-replace-cites"),
            cites.is_array(),
            move |s| {
                replace(
                    s,
                    "cites",
                    if cites.is_array() {
                        Value::Null
                    } else {
                        json!([])
                    },
                );
            },
        ))
        .child(choices(
            k,
            &format!("{key}-gap"),
            "Gap status",
            &pair_list(&[
                ("", "Keep status"),
                ("yes", "Mark as gap"),
                ("no", "Not a gap"),
            ]),
            gap.map_or("", |v| if v { "yes" } else { "no" }),
            move |s, choice| {
                set_gap(
                    s,
                    "gap",
                    match choice {
                        "yes" => json!(true),
                        "no" => json!(false),
                        _ => Value::Null,
                    },
                );
            },
        ));
    if step["cites"].is_array() {
        let current = step["cites"].clone();
        let pick = edit.clone();
        panel = panel.child(pickers::choice_chips(
            k,
            "Cited cards or facts",
            &format!("{key}-cite"),
            &options,
            &(current.as_array().into_iter().flatten())
                .map(chosen)
                .collect::<Vec<_>>(),
            move |s, id| {
                let mut list = current.as_array().cloned().unwrap_or_default();
                match list.iter().position(|row| chosen(row) == id) {
                    Some(at) => {
                        list.remove(at);
                    }
                    None => list.push(saved(id)),
                }
                pick(s, "cites", json!(list));
            },
        ));
        let keep = edit.clone();
        let on = step["keep_cites"] == true;
        panel = panel.child(pickers::switch(
            k,
            "Add to what it already cites",
            &format!("{key}-keep-cites"),
            on,
            move |s| keep(s, "keep_cites", if on { Value::Null } else { json!(true) }),
        ));
    }
    for (field, label) in [
        ("label", "Card name comes from"),
        ("text", "Warrant text comes from"),
    ] {
        let set = edit.clone();
        let from = format!("{key}-{field}-from");
        let pick = words_from(k, &from, label, &step[field], earlier, move |s, value| {
            set(s, field, value)
        });
        if let Some(pick) = pick {
            panel = panel.child(pick);
        }
    }
    if step["text"]["ref"].is_string() {
        return panel;
    }
    if open {
        panel.child(press(
            k,
            "Change warrant text",
            format!("{key}-change-text"),
            false,
            move |s| {
                remember(s, &begin, text.as_deref().unwrap_or(""));
            },
        ))
    } else {
        panel
            .child(pickers::text_line(
                k,
                s,
                &text_key,
                "Warrant text",
                move |s, text| set_text(s, "text", json!(text)),
            ))
            .child(press(
                k,
                "Keep existing text",
                format!("{key}-keep-text"),
                false,
                move |s| {
                    s.drafts.remove(&added);
                    edit(s, "text", Value::Null);
                },
            ))
    }
}

pub(super) fn read_controls(
    s: &Studio,
    k: &Kit,
    key: &str,
    source: &Value,
    write: impl Fn(&mut Studio, Value) + Clone + 'static,
) -> El {
    let doc = document(s);
    let icons = icon_options(&doc);
    let mut options: Vec<_> = zone_options(&doc)
        .into_iter()
        .filter(|(id, _)| {
            rows(&doc, "zones").any(|row| {
                row["id"] == id.as_str()
                    && row["visibility"] != "gm"
                    && (row["visibility"] != "owner" || row["owner"] == "personal")
            })
        })
        .map(|(id, label)| (format!("zone.{id}"), label))
        .collect();
    if !icons.is_empty() {
        options.extend(
            card_options(&doc)
                .into_iter()
                .map(|(id, label)| (format!("card.{id}"), label)),
        );
    }
    let refer = source["ref"].as_str().unwrap_or("");
    let mut panel = col().w_full().gap(6.0);
    if options.is_empty() {
        return panel.child(shell::prose(
            k,
            "Define a readable pile or a card with a symbol in Engine values.",
        ));
    }
    let set = write.clone();
    let first_icon = icons.first().map(|(id, _)| id.clone());
    panel = panel.child(choices(
        k,
        &format!("{key}-source"),
        "Source",
        &options,
        refer,
        move |s, refer| {
            if refer.starts_with("zone.") {
                set(s, json!({"ref":refer,"reading":"count"}));
            } else if let Some(icon) = &first_icon {
                set(s, json!({"ref":refer,"reading":"icons","at":icon}));
            }
        },
    ));
    let reading = source["reading"].as_str().unwrap_or("");
    if refer.starts_with("zone.") {
        let mut readings = pair_list(&[
            ("count", "Card count"),
            ("ungrounded", "Uncited warrants"),
            ("digest", "Frame signature"),
        ]);
        if !icons.is_empty() {
            readings.insert(1, ("icons".into(), "Symbol total".into()));
            readings.insert(2, ("top".into(), "Symbol on the last card".into()));
            readings.insert(3, ("joined".into(), "Cards joined by a symbol".into()));
        }
        let id = refer.to_string();
        let set = write.clone();
        let icon = icons.first().map(|(id, _)| id.clone());
        panel = panel.child(choices(
            k,
            &format!("{key}-reading"),
            "Read",
            &readings,
            reading,
            move |s, reading| {
                let mut node = json!({"ref":id, "reading":reading});
                if matches!(reading, "icons" | "joined" | "top") {
                    node["at"] = json!(icon);
                }
                set(s, node);
            },
        ));
    }
    let read = reading.to_string();
    if matches!(reading, "icons" | "joined" | "top")
        && (refer.starts_with("zone.") || refer.starts_with("card."))
    {
        let id = refer.to_string();
        panel = panel.child(choices(
            k,
            &format!("{key}-icon"),
            "Symbol",
            &icons,
            source["at"].as_str().unwrap_or(""),
            move |s, icon| {
                write(s, json!({"ref":id, "reading":read, "at":icon}));
            },
        ));
    }
    panel
}
