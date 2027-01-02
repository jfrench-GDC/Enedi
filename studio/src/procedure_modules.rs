//! Modules, on the Setup and turns page: parts of the game a table can play
//! with or leave in the box, and how they go together.
use super::rounds::{keep_in, toggle};
use super::*;

fn list(s: &Studio, name: &str) -> Vec<Value> {
    rows_of(&read(s, &format!("setup/{name}")))
        .cloned()
        .collect()
}

fn keep(s: &mut Studio, name: &str, rows: Vec<Value>) {
    keep_in(s, "setup", name, (!rows.is_empty()).then(|| json!(rows)));
}

fn add(s: &mut Studio, name: &str, stem: &str, word: &str) {
    let mut rows = list(s, name);
    let label = format!("{word} {}", rows.len() + 1);
    let mut row = json!({"id": fresh(&rows, stem), "label": label});
    if name == "groups" {
        row["least"] = json!(1);
        row["most"] = json!(1);
    }
    rows.push(row);
    keep(s, name, rows);
}

/// Take one away, and every mention of it in the other modules.
fn remove(s: &mut Studio, name: &str, at: usize) {
    let mut rows = list(s, name);
    if at >= rows.len() {
        return;
    }
    let gone = rows.remove(at)["id"].clone();
    keep(s, name, rows);
    let mut modules = list(s, "modules");
    for row in modules.iter_mut().filter_map(Value::as_object_mut) {
        if name == "groups" && row.get("group") == Some(&gone) {
            row.remove("group");
        }
        for part in ["needs", "against"].iter().filter(|_| name == "modules") {
            if let Some(held) = row.get_mut(*part).and_then(Value::as_array_mut) {
                held.retain(|id| *id != gone);
                if held.is_empty() {
                    row.remove(*part);
                }
            }
        }
    }
    keep(s, "modules", modules);
}

fn number(s: &Studio, k: &Kit, name: &str, at: usize, part: &str, label: &str) -> El {
    let path = format!("setup/{name}/{at}/{part}");
    let now = list(s, name)[at][part].as_i64();
    pickers::number_opt(
        k,
        s,
        &key_of(&path),
        label,
        now,
        0..=20,
        true,
        move |s, n| write(s, &path, n.map(|n| json!(n))),
    )
}

fn gone(k: &Kit, name: &'static str, at: usize, label: &str) -> El {
    press(
        k,
        &format!("Remove {label}"),
        format!("play-setup-{name}-{at}-remove"),
        false,
        move |s| remove(s, name, at),
    )
}

fn named_row(s: &Studio, k: &Kit, name: &str, at: usize, label: &str) -> El {
    let path = format!("setup/{name}/{at}");
    pickers::card(k, label, &key_of(&path)).child(typed(
        s,
        k,
        &format!("{path}/label"),
        "Name",
        label,
    ))
}

/// One of a list, or none of them. Pressing the chosen one again clears it.
fn one(k: &Kit, path: String, label: &str, from: &[(String, String)], now: &Value) -> El {
    let chosen: Vec<String> = now.as_str().map(str::to_string).into_iter().collect();
    let held = now.clone();
    chips(k, &path.clone(), label, from, &chosen, "", move |s, id| {
        write(s, &path, (held != id).then(|| json!(id)));
    })
}

fn several(k: &Kit, path: String, label: &str, from: &[(String, String)], now: &Value) -> El {
    let chosen: Vec<String> = rows_of(now)
        .filter_map(|id| id.as_str().map(str::to_string))
        .collect();
    let held = chosen.clone();
    chips(k, &path.clone(), label, from, &chosen, "", move |s, id| {
        write(s, &path, toggle(&held, id));
    })
}

fn module(s: &Studio, k: &Kit, doc: &Value, rows: &[Value], at: usize) -> El {
    let row_ = &rows[at];
    let label = row_["label"].as_str().unwrap_or("");
    let path = |part: &str| format!("setup/modules/{at}/{part}");
    let mut body = named_row(s, k, "modules", at, label);
    let groups = enedi_core::modules::groups(doc);
    if !groups.is_empty() {
        body = body.child(one(k, path("group"), "It is a", &groups, &row_["group"]));
    }
    let mut others = enedi_core::modules::names(doc);
    others.retain(|(id, _)| row_["id"] != *id);
    if !others.is_empty() {
        body = body
            .child(several(
                k,
                path("needs"),
                "It needs",
                &others,
                &row_["needs"],
            ))
            .child(several(
                k,
                path("against"),
                "It cannot be played with",
                &others,
                &row_["against"],
            ));
    }
    body = body
        .child(number(
            s,
            k,
            "modules",
            at,
            "least",
            "Fewest players for it (empty for any)",
        ))
        .child(number(
            s,
            k,
            "modules",
            at,
            "most",
            "Most players for it (empty for any)",
        ));
    let shared = doc["zones"].as_array().into_iter().flatten();
    let shared: Vec<String> = shared
        .filter(|zone| zone["owner"].as_str().unwrap_or("shared") == "shared")
        .filter_map(|zone| zone["id"].as_str().map(str::to_string))
        .collect();
    let mut piles = options(s, doc, From::Piles);
    piles.retain(|(id, _)| shared.contains(id));
    if piles.len() > 1 {
        body = body
            .child(one(
                k,
                path("pile"),
                "Its own cards are in",
                &piles,
                &row_["pile"],
            ))
            .child(one(
                k,
                path("into"),
                "Before the first shuffle they go into",
                &piles,
                &row_["into"],
            ));
    }
    body.child(gone(k, "modules", at, label))
}

pub(super) fn page(s: &Studio, k: &Kit, doc: &Value) -> El {
    let (rows, groups) = (list(s, "modules"), list(s, "groups"));
    let mut body = pickers::card(k, "Modules", "play-modules").child(paper::support(
        k,
        "A part of the game that a table can play with or leave in the box, such as a scenario or an expansion. An opening deal can be for one module, and a rule can read whether it is played.",
    ));
    for at in 0..rows.len() {
        body = body.child(module(s, k, doc, &rows, at));
    }
    body = body.child(press(
        k,
        "Add a module",
        "play-setup-modules-add",
        false,
        |s| add(s, "modules", "module", "Module"),
    ));
    if rows.is_empty() && groups.is_empty() {
        return body;
    }
    body = body.child(paper::label(k, "Groups")).child(paper::support(
        k,
        "A kind of module that a table has to choose from, such as exactly one scenario.",
    ));
    for (at, group) in groups.iter().enumerate() {
        let label = group["label"].as_str().unwrap_or("");
        body = body.child(
            named_row(s, k, "groups", at, label)
                .child(number(
                    s,
                    k,
                    "groups",
                    at,
                    "least",
                    "A table takes at least",
                ))
                .child(number(
                    s,
                    k,
                    "groups",
                    at,
                    "most",
                    "And at most (empty for no limit)",
                ))
                .child(gone(k, "groups", at, label)),
        );
    }
    body.child(press(
        k,
        "Add a group",
        "play-setup-groups-add",
        false,
        |s| add(s, "groups", "group", "Group"),
    ))
}

/// The modules a table or an adventure plays with. What does not fit is said at once.
pub(crate) fn choice(
    k: &Kit,
    doc: &Value,
    key: &str,
    chosen: &[String],
    players: usize,
    on_pick: impl Fn(&mut Studio, Vec<String>) + Clone + 'static,
) -> Option<El> {
    let names = enedi_core::modules::names(doc);
    if names.is_empty() {
        return None;
    }
    let held = chosen.to_vec();
    let picks = pickers::choice_chips(k, "Modules", key, &names, chosen, move |s, id| {
        let mut next = held.clone();
        match next.iter().position(|one| one == id) {
            Some(at) => drop(next.remove(at)),
            None => next.push(id.to_string()),
        }
        on_pick(s, next);
    });
    let mut body = col().w_full().gap(6.0).child(picks);
    if let Some(why) = enedi_core::modules::refuses(doc, players as u64, chosen) {
        body = body.child(paper::support(k, &why).key(format!("{key}-why")));
    }
    Some(body)
}
