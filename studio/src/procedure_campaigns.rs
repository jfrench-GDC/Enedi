//! Campaigns: what a book takes along to the next scenario, and where an
//! adventure leads once it is over.
use super::endings::{choose, needs};
use super::*;

const WHO: &[(&str, &str)] = &[("", "Any one player"), ("everyone", "Every player")];
const WHOLE: &[(&str, &str, &str)] = &[
    (
        "people",
        "The same characters go on",
        "Their sheets go along as they are. Otherwise each scenario brings its own characters.",
    ),
    (
        "abilities",
        "What they unlocked",
        "An ability that an action unlocked stays unlocked.",
    ),
    (
        "kit",
        "What they carry",
        "Items from the book go along. An item that only one adventure has stays there.",
    ),
    (
        "retired",
        "Whoever is out stays out",
        "A character that a rule took out of the game does not come back in the next scenario.",
    ),
];

/// The rows of a list, by id and the name an author reads.
fn listed(doc: &Value, list: &str) -> Vec<(String, String)> {
    named(&doc[list])
}

fn held(s: &Studio, path: &str) -> Vec<String> {
    let rows = read(s, path);
    let rows = rows_of(&rows).filter_map(Value::as_str);
    rows.map(str::to_string).collect()
}

/// Put a name in a list, or take it out. An empty list is not kept.
fn toggle(s: &mut Studio, path: &str, id: &str) {
    let mut rows = held(s, path);
    match rows.iter().position(|one| one == id) {
        Some(at) => drop(rows.remove(at)),
        None => rows.push(id.to_string()),
    }
    rewrite(s, path, (!rows.is_empty()).then(|| json!(rows)));
}

/// A book where nothing stays keeps no record of it.
fn tidy(s: &mut Studio, root: &str) {
    if read(s, root)
        .as_object()
        .is_some_and(|rows| rows.is_empty())
    {
        rewrite(s, root, None);
    }
}

/// A pile that lasts, and the piles whose cards go back into it.
fn pile(k: &Kit, doc: &Value, root: &str, rows: &[Value], at: usize) -> El {
    let id = rows[at]["pile"].as_str().unwrap_or("");
    let all = listed(doc, "zones");
    let title = all
        .iter()
        .find(|(one, _)| one == id)
        .map_or(id, |(_, name)| name);
    let owner = |id: &str| {
        let row = rows_of(&doc["zones"]).find(|row| row["id"] == id);
        row.is_some_and(enedi_core::piles::personal)
    };
    let used = |one: &str| {
        rows.iter().enumerate().any(|(slot, row)| {
            row["pile"] == one || (slot != at && rows_of(&row["from"]).any(|held| held == one))
        })
    };
    let free: Vec<(String, String)> = all
        .iter()
        .filter(|(one, _)| !used(one) && (owner(one) || !owner(id)))
        .cloned()
        .collect();
    let from: Vec<String> = rows_of(&rows[at]["from"])
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect();
    let list = format!("{root}/piles");
    let top = root.to_string();
    let path = format!("{list}/{at}/from");
    let (to, rows) = (path.clone(), rows.to_vec());
    let mut body = pickers::card(k, title, &key_of(&format!("{list}/{at}")));
    if !free.is_empty() {
        body = body.child(chips(
            k,
            &path,
            "Cards that go back into it first",
            &free,
            &from,
            "",
            move |s, id| toggle(s, &to, id),
        ));
    }
    body.child(paper::support(
        k,
        if from.is_empty() {
            "It stays in the order it is in."
        } else {
            "It is shuffled when cards go back into it. Cards in any other pile are not kept with it."
        },
    ))
    .child(row().w_full().child(press(
        k,
        &format!("Leave {title} behind"),
        format!("{}-remove", key_of(&format!("{list}/{at}"))),
        false,
        move |s| {
            let mut rows = rows.clone();
            rows.remove(at);
            rewrite(s, &list, (!rows.is_empty()).then(|| json!(rows)));
            tidy(s, &top);
        },
    )))
}

fn faults(k: &Kit, doc: &Value) -> El {
    let found = enedi_core::campaign_path::faults(doc);
    let mut body = col().w_full().gap(4.0);
    for (slot, (_, text)) in found.iter().enumerate().take(8) {
        let line = paper::support(k, &format!("What lasts: {text}."));
        body = body.child(line.key(format!("play-lasting-problem-{slot}")));
    }
    body
}

/// What goes on to the next scenario.
pub(super) fn lasting(s: &Studio, k: &Kit, doc: &Value) -> El {
    let about = "A campaign goes from one scenario to the next. Choose what goes along. Everything else begins again. People always remember the facts they learned.";
    col()
        .w_full()
        .gap(12.0)
        .child(faults(k, doc))
        .child(paper::support(k, about))
        .child(stays(s, k, doc, "lasting"))
}

/// Choose the numbers, conditions, things and cards that stay when the rest
/// begins again. `root` is where the book keeps the choice.
pub(super) fn stays(s: &Studio, k: &Kit, doc: &Value, root: &str) -> El {
    let kept = read(s, root);
    let scenarios = root == "lasting";
    let choose = |list: &str, label: &str, from: &[(String, String)], empty: &str| {
        let (path, top) = (format!("{root}/{list}"), root.to_string());
        let now = held(s, &path);
        chips(k, &path.clone(), label, from, &now, empty, move |s, id| {
            toggle(s, &path, id);
            tidy(s, &top);
        })
    };
    let mut body = col().w_full().gap(12.0);
    let mut numbers = listed(doc, "resources");
    numbers.extend(listed(doc, "tracks"));
    let empty = "There are no numbers yet. Add one on the Tracks tab.";
    body = body.child(choose("numbers", "Numbers that last", &numbers, empty));
    let conditions = listed(doc, "conditions");
    if !conditions.is_empty() {
        body = body.child(choose(
            "conditions",
            "Conditions that last",
            &conditions,
            "",
        ));
    }
    for (id, label, help) in WHOLE {
        let items = rows_of(&doc["journeys"]["items"]).next().is_some();
        if (*id == "kit" && !items) || (matches!(*id, "people" | "retired") && !scenarios) {
            continue;
        }
        let (path, top) = (format!("{root}/{id}"), root.to_string());
        let on = kept[*id] == true;
        let help = match *id {
            "kit" if !scenarios => "Items from the book stay with whoever has them.",
            _ => help,
        };
        body = body.child(
            col()
                .w_full()
                .gap(4.0)
                .child(pickers::switch(k, label, &key_of(&path), on, move |s| {
                    write(s, &path, (!on).then(|| json!(true)));
                    tidy(s, &top);
                }))
                .child(paper::support(k, help)),
        );
    }
    let piles = listed(doc, "zones");
    if piles.is_empty() {
        return body;
    }
    if scenarios {
        body = body.child(paper::section_title(k, "Cards").pt(12.0));
    }
    let rows: Vec<Value> = rows_of(&kept["piles"]).cloned().collect();
    for at in 0..rows.len() {
        body = body.child(pile(k, doc, root, &rows, at));
    }
    let taken = |id: &str| {
        rows.iter()
            .any(|row| row["pile"] == id || rows_of(&row["from"]).any(|one| one == id))
    };
    let free: Vec<(String, String)> = piles.into_iter().filter(|(id, _)| !taken(id)).collect();
    if free.is_empty() {
        return body;
    }
    let (at, list) = (rows.len(), format!("{root}/piles"));
    body.child(chips(
        k,
        &list.clone(),
        if scenarios {
            "Take a pile along"
        } else {
            "Piles that stay as they are"
        },
        &free,
        &[],
        "",
        move |s, id| write(s, &format!("{list}/{at}"), Some(json!({"pile": id}))),
    ))
}

/// One way on from an adventure.
fn way(
    s: &Studio,
    k: &Kit,
    doc: &Value,
    others: &[(String, String)],
    rows: &[Value],
    at: usize,
) -> El {
    let (held, path) = (&rows[at], format!("next/{at}"));
    let label = held["label"].as_str().unwrap_or("");
    let to = format!("{path}/to");
    let now = held["to"].as_str().unwrap_or("").to_string();
    let mut results: Vec<(String, String)> = [
        ("won", "The game is won"),
        ("lost", "The game is lost"),
        ("ended", "It ends without either"),
    ]
    .map(|(id, name)| (id.to_string(), name.to_string()))
    .into();
    results.extend(listed(&doc["scoring"], "endings"));
    let after = format!("{path}/after");
    let gone = !others.iter().any(|(id, _)| *id == now);
    let mut body = pickers::card(k, &format!("{}. {label}", at + 1), &key_of(&path))
        .child(typed(
            s,
            k,
            &format!("{path}/label"),
            "What the button says",
            label,
        ))
        .child(chips(
            k,
            &to.clone(),
            "It goes to",
            others,
            &[now],
            "",
            move |s, id| write(s, &to, Some(json!(id))),
        ));
    if gone {
        let line = "That scenario is not in your library, or plays by other rules. Choose another.";
        body = body.child(paper::support(k, line).key(format!("play-{}-gone", key_of(&path))));
    }
    let picked: Vec<String> = rows_of(&held["after"])
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect();
    body = body
        .child(chips(
            k,
            &after.clone(),
            "Open after",
            &results,
            &picked,
            "",
            move |s, id| toggle(s, &after, id),
        ))
        .child(paper::support(
            k,
            if picked.is_empty() {
                "Open however the game ends."
            } else {
                "Any one of these opens it."
            },
        ))
        .child(needs(s, k, doc, &path, held, "Only when"));
    if rows_of(&held["needs"]).next().is_some() {
        body = body.child(choose(
            k,
            &format!("{path}/who"),
            "Who has to meet it",
            &held["who"],
            WHO,
        ));
    }
    let rows = rows.to_vec();
    body.child(row().w_full().child(press(
        k,
        &format!("Remove {label}"),
        format!("{}-remove", key_of(&path)),
        false,
        move |s| {
            let mut rows = rows.clone();
            rows.remove(at);
            rewrite(s, "next", (!rows.is_empty()).then(|| json!(rows)));
        },
    )))
}

/// Where an adventure leads once it is over.
pub(super) fn next(s: &Studio, k: &Kit, doc: &Value) -> El {
    let Some(scene) = story(s) else {
        return col();
    };
    let others: Vec<(String, String)> = s
        .scenarios
        .iter()
        .filter(|other| other.ruleset == scene.ruleset && other.id != scene.id)
        .map(|other| (other.id.clone(), other.title.clone()))
        .collect();
    let rows = read(s, "next");
    let rows: Vec<Value> = rows_of(&rows).cloned().collect();
    let mut body = col()
        .w_full()
        .gap(12.0)
        .child(paper::section_title(k, "Where it leads"))
        .child(paper::support(
            k,
            "When this adventure is over, whoever runs the table sees a button for each way that is open. The rulebook says what goes along, under Play, What lasts.",
        ));
    for at in 0..rows.len() {
        body = body.child(way(s, k, doc, &others, &rows, at));
    }
    let Some((to, title)) = others.first().cloned() else {
        let line =
            "Make a second scenario for these rules first. Then you can lead to it from here.";
        return body.child(paper::support(k, line).key("play-next-none"));
    };
    body.child(press(
        k,
        if rows.is_empty() {
            "Add a next scenario"
        } else {
            "Add another way"
        },
        "play-next-add",
        rows.is_empty(),
        move |s| {
            let rows = read(s, "next");
            let rows: Vec<Value> = rows_of(&rows).cloned().collect();
            let way = json!({"id": fresh(&rows, "way"), "to": to,
                "label": format!("Go on to {title}")});
            write(s, &format!("next/{}", rows.len()), Some(way));
        },
    ))
}
