//! The Groups page: which cards can be played or laid down together, and where.
//!
//! An author picks a ready shape, such as a pair, and changes what does not fit.
//! Adding a round or a place makes its piles and its actions, as ordinary entries.
use super::*;

const LIKE: &[(&str, &str)] = &[
    ("same", "The same number"),
    ("run", "Numbers that follow each other"),
    ("any", "Anything"),
];
const SUIT: &[(&str, &str)] = &[
    ("", "Any suits"),
    ("one", "All one suit"),
    ("differ", "All different suits"),
];

/// A shape most card games know: its name, what its cards share, the fewest cards
/// and the most.
const READY: &[(&str, &str, &str, i64, Option<i64>)] = &[
    ("single", "Single card", "same", 1, Some(1)),
    ("pair", "Pair", "same", 2, Some(2)),
    ("three", "Three of a kind", "same", 3, Some(3)),
    ("run", "Run of three or more", "run", 3, None),
];

fn add_shape(
    s: &mut Studio,
    (stem, name, like, least, most): (&str, &str, &str, i64, Option<i64>),
) {
    change(s, |doc| {
        let held: Vec<Value> = rows_of(&doc["groups"]).cloned().collect();
        let (suits, rank) = marks(doc);
        let mut row = json!({"id": fresh(&held, stem), "label": name, "like": like,
            "rank": rank.unwrap_or_default(), "least": least});
        if let Some(most) = most {
            row["most"] = json!(most);
        }
        if like == "run" && !suits.is_empty() {
            row["suits"] = json!(suits);
            row["suit"] = json!("one");
        }
        add_to(doc, "groups", row);
    });
}

/// The piles one kind of play lies in, so that another gets its own.
pub(super) fn used(doc: &Value) -> Vec<String> {
    let lists = ["tricks", "climbs", "layouts"].into_iter();
    lists
        .flat_map(|list| rows_of(&doc[list]))
        .filter_map(|row| row["table"].as_str().map(str::to_string))
        .collect()
}

pub(super) fn add_action(doc: &mut Value, stem: &str, label: &str, steps: Value) {
    let held: Vec<Value> = rows_of(&doc["procedures"]).cloned().collect();
    let id = fresh(&held, stem);
    add_to(
        doc,
        "procedures",
        json!({"id": id, "label": label, "player_action": true, "steps": steps}),
    );
}

/// A player claims that the next player can no longer beat the set they laid.
fn add_claim(s: &mut Studio) {
    change(s, |doc| {
        let laid = pile(doc, "personal", "public", "Laid cards", &[]);
        let shapes: Vec<Value> = rows_of(&doc["groups"])
            .map(|row| row["id"].clone())
            .collect();
        let rank = marks(doc).1.unwrap_or_default();
        let mut steps = vec![
            json!({"op": "prove", "as": "proven", "pile": laid, "size": 3,
            "groups": shapes, "rank": rank}),
        ];
        // Something has to come of it, and the author can change what.
        if let Some(own) = rows_of(&doc["resources"]).next() {
            let won = json!({"op": "adjust", "resource": own["id"], "amount": {"lit": 1}});
            steps.push(json!({"op": "branch", "when": {"ref": "proven"}, "then": [won]}));
        }
        add_action(doc, "claim-the-set", "Claim the set", json!(steps));
    });
}

fn add_place(s: &mut Studio, list: &'static str) {
    change(s, |doc| {
        let hand = pile(doc, "personal", "owner", "Hand", &[]);
        let taken = used(doc);
        let table = pile(doc, "shared", "public", "On the table", &taken);
        let held: Vec<Value> = rows_of(&doc[list]).cloned().collect();
        let shapes: Vec<Value> = rows_of(&doc["groups"])
            .map(|row| row["id"].clone())
            .collect();
        let ask = json!({"op": "select", "as": "cards", "prompt": "Which cards?",
            "from": format!("zone.{hand}")});
        let cards = json!({"picked": "cards"});
        if list == "climbs" {
            let id = fresh(&held, "climb");
            let won = pile(doc, "personal", "public", "Cards won", &[]);
            add_to(
                doc,
                list,
                json!({"id": id, "label": "Climb", "hand": hand, "table": table,
                "taken": won, "groups": shapes}),
            );
            let play = json!({"op": "climb", "of": id, "cards": cards, "as": "winner"});
            add_action(doc, "play-cards", "Play cards", json!([ask, play]));
            let pass = json!({"op": "climb", "of": id, "pass": true, "as": "winner"});
            add_action(doc, "pass-the-climb", "Pass", json!([pass]));
        } else {
            let id = fresh(&held, "layout");
            add_to(
                doc,
                list,
                json!({"id": id, "label": "Groups on the table", "hand": hand,
                "table": table, "groups": shapes}),
            );
            let lay = json!({"op": "lay", "of": id, "cards": cards});
            add_action(doc, "lay-cards", "Lay cards down", json!([ask, lay]));
            let onto = json!({"op": "choice", "as": "onto", "type": "card",
                "prompt": "Which group? Choose any card in it.",
                "options": [{"id": "any", "each": format!("zone.{table}")}]});
            let add = json!({"op": "lay", "of": id, "cards": cards, "onto": {"ref": "onto"}});
            add_action(
                doc,
                "add-to-a-group",
                "Add to a group",
                json!([onto, ask, add]),
            );
        }
    });
}

/// Take out a round or a place with the actions that serve nothing else.
fn remove(s: &mut Studio, list: &'static str, at: usize) {
    let mut rows: Vec<Value> = rows_of(&read(s, list)).cloned().collect();
    if at >= rows.len() {
        return;
    }
    let gone = rows.remove(at);
    change(s, |doc| {
        doc[list] = json!(rows);
        if let Some(doc) = doc.as_object_mut().filter(|_| rows.is_empty()) {
            doc.remove(list);
        }
        let op = match list {
            "climbs" => "climb",
            "layouts" => "lay",
            // A shape that is gone is no longer one a round or a place allows.
            _ => {
                for place in ["climbs", "layouts"] {
                    for row in doc[place].as_array_mut().into_iter().flatten() {
                        if let Some(shapes) = row["groups"].as_array_mut() {
                            shapes.retain(|shape| *shape != gone["id"]);
                        }
                    }
                }
                return;
            }
        };
        let only = |row: &Value| {
            let steps = || rows_of(&row["steps"]);
            let serves = |step: &Value| step["op"] == op && step["of"] == gone["id"];
            steps().any(serves)
                && steps()
                    .all(|step| serves(step) || step["op"] == "select" || step["op"] == "choice")
        };
        if let Some(rows) = doc["procedures"].as_array_mut() {
            rows.retain(|row| !only(row));
        }
    });
}

pub(super) fn words(list: &[(&str, &str)]) -> Vec<(String, String)> {
    let rows = list.iter();
    rows.map(|(id, name)| (id.to_string(), name.to_string()))
        .collect()
}

pub(super) fn flag(k: &Kit, label: &str, path: String, on: bool) -> El {
    pickers::switch(k, label, &key_of(&path), on, move |s| {
        write(s, &path, (!on).then(|| json!(true)))
    })
}

/// Several of a list, each on or off.
pub(super) fn several(
    k: &Kit,
    path: String,
    label: &str,
    list: &[(String, String)],
    now: Vec<String>,
    empty: &str,
) -> El {
    let (to, held) = (path.clone(), now.clone());
    chips(k, &path, label, list, &now, empty, move |s, id| {
        let mut next = held.clone();
        match next.iter().position(|row| row == id) {
            Some(at) => drop(next.remove(at)),
            None => next.push(id.to_string()),
        }
        write(s, &to, Some(json!(next)));
    })
}

fn gone(k: &Kit, name: &str, list: &'static str, at: usize) -> El {
    press(
        k,
        &format!("Remove {name}"),
        format!("{}-remove", key_of(&format!("{list}/{at}"))),
        false,
        move |s| remove(s, list, at),
    )
}

fn shape(s: &Studio, k: &Kit, doc: &Value, row: &Value, at: usize) -> El {
    let path = format!("groups/{at}");
    let to = |key: &str| format!("{path}/{key}");
    let name = row["label"].as_str().unwrap_or("Shape");
    let like = row["like"].as_str().unwrap_or("same");
    let all = icon_options(doc);
    let count = |key: &str, label: &str, now: i64, range: std::ops::RangeInclusive<i64>| {
        let path = to(key);
        pickers::number(k, s, &key_of(&path), label, now, range, move |s, n| {
            write(s, &path, Some(json!(n)))
        })
    };
    let (least, most) = (row["least"].as_i64().unwrap_or(1), row["most"].as_i64());
    let (to_like, was) = (to("like"), row.clone());
    let whole = path.clone();
    let mut body = pickers::card(k, name, &key_of(&path))
        .child(typed(s, k, &to("label"), "Name", name))
        .child(chips(
            k,
            &to_like,
            "The cards have",
            &words(LIKE),
            &[like.to_string()],
            "",
            move |s, id| {
                let mut next = was.clone();
                next["like"] = json!(id);
                if let Some(next) = next.as_object_mut().filter(|_| id != "run") {
                    next.remove("copies");
                }
                write(s, &whole, Some(next));
            },
        ));
    if like != "any" {
        body = body.child(one_of(
            k,
            to("rank"),
            "Their number",
            &all,
            &row["rank"],
            NO_MARKS,
        ));
    }
    body = body.child(count("least", "Fewest cards", least, 1..=60));
    let (to_most, limited) = (to("most"), most.is_some());
    body = body.child(pickers::switch(
        k,
        "No more than a set number of cards",
        &key_of(&to("limited")),
        limited,
        move |s| write(s, &to_most, (!limited).then(|| json!(least.max(1)))),
    ));
    if let Some(most) = most {
        body = body.child(count("most", "Most cards", most, least.max(1)..=60));
    }
    if like == "run" {
        let copies = row["copies"].as_i64().unwrap_or(1);
        body = body.child(count("copies", "How many of each number", copies, 1..=10));
    }
    let suit = row["suit"].as_str().unwrap_or("");
    let (whole, was, found) = (path.clone(), row.clone(), marks(doc).0);
    body = body.child(chips(
        k,
        &to("suit"),
        "Their suits",
        &words(SUIT),
        &[suit.to_string()],
        "",
        move |s, id| {
            let mut next = was.clone();
            if let (true, Some(next)) = (id.is_empty(), next.as_object_mut()) {
                next.remove("suit");
                next.remove("suits");
            } else {
                next["suit"] = json!(id);
                if next["suits"].is_null() {
                    next["suits"] = json!(found);
                }
            }
            write(s, &whole, Some(next));
        },
    ));
    if !suit.is_empty() {
        let now = string_rows(&row["suits"]);
        body = body.child(several(
            k,
            to("suits"),
            "Marks that are suits",
            &all,
            now,
            NO_MARKS,
        ));
    }
    let mut wild = vec![(String::new(), "No wild cards".to_string())];
    wild.extend(all.iter().cloned());
    let to_wild = to("wild");
    let now = row["wild"].as_str().unwrap_or("").to_string();
    body.child(chips(
        k,
        &to("wild"),
        "Cards that stand for any other",
        &wild,
        &[now],
        "",
        move |s, id| write(s, &to_wild, (!id.is_empty()).then(|| json!(id))),
    ))
    .child(flag(
        k,
        "Beats every shape without this",
        to("over"),
        row["over"] == true,
    ))
    .child(gone(k, name, "groups", at))
}

fn place(s: &Studio, k: &Kit, doc: &Value, list: &'static str, row: &Value, at: usize) -> El {
    let path = format!("{list}/{at}");
    let to = |key: &str| format!("{path}/{key}");
    let name = row["label"].as_str().unwrap_or("Groups");
    let climb = list == "climbs";
    let empty = "Add a pile on the Cards tab.";
    let shared = |row: &Value| row["owner"] != "personal" && row["visibility"] == "public";
    let hands = piles(doc, |row| row["owner"] == "personal");
    let mut body = pickers::card(k, name, &key_of(&path))
        .child(typed(s, k, &to("label"), "Name", name))
        .child(several(
            k,
            to("groups"),
            "Shapes that can be played",
            &named(&doc["groups"]),
            string_rows(&row["groups"]),
            "Add a shape above.",
        ))
        .child(one_of(
            k,
            to("hand"),
            "Players play from",
            &hands,
            &row["hand"],
            empty,
        ))
        .child(one_of(
            k,
            to("table"),
            "Cards are played to",
            &piles(doc, shared),
            &row["table"],
            empty,
        ));
    if climb {
        body = body
            .child(one_of(
                k,
                to("taken"),
                "Once everyone else passes the cards go to",
                &piles(doc, |_| true),
                &row["taken"],
                empty,
            ))
            .child(flag(
                k,
                "A lower number beats a higher one",
                to("low"),
                row["low"] == true,
            ))
            .child(flag(
                k,
                "Whoever passes waits until the table is clear",
                to("out"),
                row["out"] == true,
            ));
    } else {
        body = body.child(flag(
            k,
            "Players add only to their own groups",
            to("own"),
            row["own"] == true,
        ));
    }
    body.child(gone(k, name, list, at))
}

pub(crate) fn page(s: &Studio, k: &Kit, doc: &Value) -> El {
    let body = col().w_full().min_w(0.0).gap(12.0);
    if rows_of(&doc["cards"]).next().is_none() {
        return body
            .child(paper::support(k, "A group is cards played together, such as a pair or a run. Make the cards first, or add your own on the Cards tab."))
            .child(maker(s, k));
    }
    let shapes: Vec<&Value> = rows_of(&doc["groups"]).collect();
    let mut body = body.child(paper::support(k, if shapes.is_empty() {
        "A group is cards played together, such as a pair or a run. Start with the shapes your game knows."
    } else {
        "Next say where these are played: in a climb, each play beats the one before it. Groups on the table stay there, and players can add to them."
    }));
    for (at, row) in shapes.iter().enumerate() {
        body = body.child(shape(s, k, doc, row, at));
    }
    let mut line = row().w_full().gap(8.0).flex_wrap();
    for ready in READY {
        line = line.child(press(
            k,
            ready.1,
            format!("play-groups-add-{}", ready.0),
            false,
            move |s| add_shape(s, *ready),
        ));
    }
    body = body
        .child(paper::section_title(k, "Add a shape"))
        .child(line);
    if shapes.is_empty() {
        return body;
    }
    body = body.child(paper::section_title(k, "Where they are played"));
    for list in ["climbs", "layouts"] {
        for (at, row) in rows_of(&doc[list]).enumerate() {
            body = body.child(place(s, k, doc, list, row, at));
        }
    }
    body.child(press(k, "Add a climb", "play-groups-climb", false, |s| {
        add_place(s, "climbs")
    }))
    .child(press(
        k,
        "Add groups on the table",
        "play-groups-layout",
        false,
        |s| add_place(s, "layouts"),
    ))
    .child(press(
        k,
        "Add a claim that nobody can beat a set",
        "play-groups-claim",
        false,
        add_claim,
    ))
}
