//! The Changing values page: numbers and permissions that are worked out each
//! time they are read, and what changes them while its source is there.
use super::*;

const KINDS: &[(&str, &str)] = &[("number", "A number"), ("boolean", "Allowed or not")];
const NUMBER: &[(&str, &str)] = &[
    ("add", "Add"),
    ("multiply", "Multiply by"),
    ("divide", "Divide by"),
    ("set", "Make it"),
    ("at_least", "Never below"),
    ("at_most", "Never above"),
];
const PERMISSION: &[(&str, &str)] = &[("allow", "Allow it"), ("forbid", "Forbid it")];
const WINS: &[(&str, &str)] = &[
    ("forbid", "Forbidding wins"),
    ("allow", "Allowing wins"),
    ("last", "The one listed last wins"),
];

fn kept(s: &Studio, list: &str) -> Vec<Value> {
    read(s, list).as_array().cloned().unwrap_or_default()
}

/// Keep this list. The book drops one that is empty.
fn keep(s: &mut Studio, list: &str, rows: Vec<Value>) {
    rewrite(s, list, (!rows.is_empty()).then(|| json!(rows)));
}

fn add(s: &mut Studio, list: &str, stem: &str, label: &str, more: Value) {
    let mut rows = kept(s, list);
    let mut row = json!({"id": fresh(&rows, stem), "label": format!("{label} {}", rows.len() + 1)});
    for (key, value) in more.as_object().into_iter().flatten() {
        row[key] = value.clone();
    }
    rows.push(row);
    keep(s, list, rows);
}

/// Take changes away, and out of whatever switched them off.
fn drop_changes(s: &mut Studio, gone: impl Fn(&Value) -> bool) {
    let rows = kept(s, "modifiers");
    let (out, mut rows): (Vec<Value>, Vec<Value>) = rows.into_iter().partition(gone);
    for row in &mut rows {
        if let Some(of) = row["of"].as_array_mut() {
            of.retain(|id| !out.iter().any(|row| row["id"] == *id));
        }
    }
    keep(s, "modifiers", rows);
}

/// What a change to a value of this kind starts as.
fn plain(on: &Value) -> Value {
    match on["type"] == "boolean" {
        true => json!({"on": on["id"], "do": "allow"}),
        false => json!({"on": on["id"], "do": "add", "by": {"lit": 1}}),
    }
}

/// A number and a permission share nothing but their name, so start again.
fn turn_into(s: &mut Studio, at: usize, kind: &str) {
    let mut values = kept(s, "derived");
    let Some(row) = values.get_mut(at) else {
        return;
    };
    let mut next = json!({"id": row["id"], "label": row["label"]});
    if !row["shown"].is_null() {
        next["shown"] = row["shown"].clone();
    }
    match kind {
        "boolean" => next["type"] = json!(kind),
        _ => next["base"] = json!({"lit": 0}),
    }
    *row = next.clone();
    keep(s, "derived", values);
    let mut changes = kept(s, "modifiers");
    for change in changes.iter_mut().filter(|row| row["on"] == next["id"]) {
        for key in ["by", "group"] {
            change.as_object_mut().map(|row| row.remove(key));
        }
        for (key, value) in plain(&next).as_object().into_iter().flatten() {
            change[key] = value.clone();
        }
    }
    keep(s, "modifiers", changes);
}

/// One of a few things, as buttons.
fn pills(
    k: &Kit,
    path: &str,
    label: &str,
    list: &'static [(&str, &str)],
    now: &str,
    pick: impl Fn(&mut Studio, &str) + Clone + 'static,
) -> El {
    let mut line = row().w_full().gap(6.0).flex_wrap();
    for (id, name) in list {
        let pick = pick.clone();
        let key = format!("{}-{id}", key_of(path));
        line = line.child(press(k, name, key, *id == now, move |s| pick(s, id)));
    }
    let body = col().w_full().gap(6.0).child(paper::label(k, label));
    body.child(line)
}

/// When a change counts: always, or while a rule holds.
fn when(s: &Studio, k: &Kit, path: &str, held: &Value) -> El {
    let (to, on) = (format!("{path}/when"), !held["when"].is_null());
    let body = col().w_full().gap(8.0).child(pickers::switch(
        k,
        "Only while something is true",
        &key_of(&to),
        on,
        move |s| {
            let rule = json!({"lit": true, "type": "boolean"});
            write(s, &to, (!on).then_some(rule));
        },
    ));
    if !on {
        return body;
    }
    body.child(wave3::rule_at(
        s,
        k,
        path,
        ("when", "It counts while"),
        &held["when"],
        "boolean",
    ))
}

/// Earlier, later and remove. The order is the order the changes count in.
fn moves(
    k: &Kit,
    path: &str,
    name: &str,
    id: &Value,
    before: Option<usize>,
    after: Option<usize>,
    at: usize,
) -> El {
    let mut line = row().w_full().gap(8.0).flex_wrap();
    for (words, key, to) in [("Earlier", "up", before), ("Later", "down", after)] {
        if let Some(to) = to {
            let key = format!("{}-{key}", key_of(path));
            line = line.child(press(k, words, key, false, move |s| {
                let mut rows = kept(s, "modifiers");
                if at.max(to) < rows.len() {
                    rows.swap(at, to);
                    keep(s, "modifiers", rows);
                }
            }));
        }
    }
    let (words, key) = (format!("Remove {name}"), format!("{}-remove", key_of(path)));
    let id = id.clone();
    line.child(press(k, &words, key, false, move |s| {
        drop_changes(s, |row| row["id"] == id);
    }))
}

fn change(s: &Studio, k: &Kit, changes: &[Value], at: usize, permission: bool) -> El {
    let (held, path) = (&changes[at], format!("modifiers/{at}"));
    let name = held["label"].as_str().unwrap_or("");
    let same = |row: &Value| row["on"] == held["on"];
    let before = changes[..at].iter().rposition(same);
    let after = (changes[at + 1..].iter().position(same)).map(|next| at + 1 + next);
    let list = if permission { PERMISSION } else { NUMBER };
    let to = format!("{path}/do");
    let mut body = pickers::card(k, name, &key_of(&path))
        .child(typed(s, k, &format!("{path}/label"), "Name", name))
        .child(pills(
            k,
            &to.clone(),
            "What it does",
            list,
            held["do"].as_str().unwrap_or(""),
            move |s, id| write(s, &to, Some(json!(id))),
        ));
    if !permission {
        let by = ("by", "By how much");
        body = body.child(wave3::rule_at(s, k, &path, by, &held["by"], "number"));
    }
    body = body.child(when(s, k, &path, held));
    if !permission {
        let (to, group) = (format!("{path}/group"), held["group"].as_str());
        let on = group.is_some();
        body = body.child(pickers::switch(
            k,
            "Only the greatest of its group counts",
            &format!("{}-on", key_of(&to)),
            on,
            move |s| write(s, &to, (!on).then(|| json!("Group"))),
        ));
        if let Some(group) = group {
            let to = format!("{path}/group");
            body = body.child(typed(s, k, &to, "Group", group));
        }
    }
    body.child(moves(k, &path, name, &held["id"], before, after, at))
}

/// A lowest or highest that the value never passes.
fn limit(s: &Studio, k: &Kit, path: &str, held: &Value, key: &'static str, label: &str) -> El {
    let to = format!("{path}/{key}");
    pickers::number_opt(
        k,
        s,
        &key_of(&to),
        label,
        held[key].as_i64(),
        -9_999..=9_999,
        true,
        move |s, next| write(s, &to, next.map(|next| json!(next))),
    )
}

fn value(s: &Studio, k: &Kit, values: &[Value], at: usize, changes: &[Value]) -> El {
    let (held, path) = (&values[at], format!("derived/{at}"));
    let name = held["label"].as_str().unwrap_or("");
    let permission = held["type"] == "boolean";
    let mut body = pickers::card(k, name, &key_of(&path))
        .child(typed(s, k, &format!("{path}/label"), "Name", name))
        .child(pills(
            k,
            &format!("{path}/type"),
            "What it is",
            KINDS,
            if permission { "boolean" } else { "number" },
            move |s, kind| {
                let now = read(s, &format!("derived/{at}/type")) == "boolean";
                if now != (kind == "boolean") {
                    turn_into(s, at, kind);
                }
            },
        ));
    if permission {
        let (to, on) = (format!("{path}/base"), held["base"]["lit"] == true);
        body = body.child(pickers::switch(
            k,
            "Allowed when nothing changes it",
            &key_of(&to),
            on,
            move |s| {
                let rule = json!({"lit": true, "type": "boolean"});
                write(s, &to, (!on).then_some(rule));
            },
        ));
    } else {
        let base = ("base", "It starts as");
        body = body
            .child(wave3::rule_at(s, k, &path, base, &held["base"], "number"))
            .child(limit(
                s,
                k,
                &path,
                held,
                "min",
                "Lowest it can be (empty for no limit)",
            ))
            .child(limit(
                s,
                k,
                &path,
                held,
                "max",
                "Highest it can be (empty for no limit)",
            ));
    }
    let (to, on) = (format!("{path}/shown"), held["shown"] == true);
    body = body.child(pickers::switch(
        k,
        "Show it to players, with what changed it",
        &key_of(&to),
        on,
        move |s| write(s, &to, (!on).then(|| json!(true))),
    ));
    let own = |does: Option<&str>| {
        let mine = changes.iter().filter(|row| row["on"] == held["id"]);
        mine.filter(|row| does.is_none_or(|does| row["do"] == does))
            .count()
    };
    if permission && own(Some("allow")) > 0 && own(Some("forbid")) > 0 {
        let to = format!("{path}/wins");
        body = body.child(pills(
            k,
            &to.clone(),
            "When one change allows it and another forbids it",
            WINS,
            held["wins"].as_str().unwrap_or(""),
            move |s, id| write(s, &to, Some(json!(id))),
        ));
    }
    body = body.child(paper::label(k, "What changes it"));
    if own(None) > 1 && !permission {
        body = body.child(paper::support(
            k,
            "These count in this order, from the top.",
        ));
    }
    for (at, _) in (changes.iter().enumerate()).filter(|(_, row)| row["on"] == held["id"]) {
        body = body.child(change(s, k, changes, at, permission));
    }
    let (start, id) = (plain(held), held["id"].clone());
    let line = row().w_full().gap(8.0).flex_wrap();
    body.child(
        line.child(press(
            k,
            "Add a change",
            format!("{}-change", key_of(&path)),
            false,
            move |s| add(s, "modifiers", "change", "Change", start.clone()),
        ))
        .child(press(
            k,
            &format!("Remove {name}"),
            format!("{}-remove", key_of(&path)),
            false,
            move |s| {
                drop_changes(s, |row| row["on"] == id);
                let mut rows = kept(s, "derived");
                rows.retain(|row| row["id"] != id);
                keep(s, "derived", rows);
            },
        )),
    )
}

/// A row that switches changes off while its own rule holds.
fn silence(s: &Studio, k: &Kit, changes: &[Value], at: usize) -> El {
    let (held, path) = (&changes[at], format!("modifiers/{at}"));
    let name = held["label"].as_str().unwrap_or("");
    let others: Vec<Value> = (changes.iter())
        .filter(|row| row["id"] != held["id"])
        .cloned()
        .collect();
    let chosen: Vec<String> = rows_of(&held["of"])
        .filter_map(|id| id.as_str().map(str::to_string))
        .collect();
    let (to, now) = (format!("{path}/of"), chosen.clone());
    let pick = move |s: &mut Studio, id: &str| {
        let mut next = now.clone();
        match next.iter().position(|row| row == id) {
            Some(at) => drop(next.remove(at)),
            None => next.push(id.to_string()),
        }
        write(s, &to, Some(json!(next)));
    };
    pickers::card(k, name, &key_of(&path))
        .child(typed(s, k, &format!("{path}/label"), "Name", name))
        .child(chips(
            k,
            &format!("{path}/of"),
            "Switches off",
            &named(&json!(others)),
            &chosen,
            "There is no other change yet.",
            pick,
        ))
        .child(when(s, k, &path, held))
        .child(moves(k, &path, name, &held["id"], None, None, at))
}

pub(super) fn page(s: &Studio, k: &Kit) -> El {
    let (values, changes) = (kept(s, "derived"), kept(s, "modifiers"));
    let mut body = col().w_full().min_w(0.0).gap(12.0).child(paper::support(
        k,
        "A changing value is worked out every time a rule reads it. A change counts while its rule is true, and stops by itself when it is not. To keep what a value was, store it in a step.",
    ));
    for at in 0..values.len() {
        body = body.child(value(s, k, &values, at, &changes));
    }
    body = body.child(press(
        k,
        "Add a changing value",
        "play-derived-add",
        true,
        |s| {
            add(s, "derived", "value", "Value", json!({"base": {"lit": 0}}));
        },
    ));
    if changes.is_empty() {
        return body;
    }
    body = body.child(paper::label(k, "What switches a change off"));
    for (at, _) in (changes.iter().enumerate()).filter(|(_, row)| row["do"] == "suppress") {
        body = body.child(silence(s, k, &changes, at));
    }
    body.child(press(
        k,
        "Switch a change off",
        "play-modifiers-silence",
        false,
        |s| {
            let more = json!({"do": "suppress", "of": []});
            add(s, "modifiers", "change", "Change", more);
        },
    ))
}
