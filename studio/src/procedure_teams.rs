//! The Teams and roles page: who plays with whom, what each player secretly is,
//! and who may play for somebody else.
use super::*;

const TEAMS: &[(&str, &str)] = &[
    ("", "A rule puts them in one"),
    ("order", "In turn, round the table"),
    ("random", "By chance"),
];
const ROLES: &[(&str, &str)] = &[
    ("", "A rule gives one"),
    ("order", "In this order, round the table"),
    ("random", "By chance"),
];
const AWAY: &[(&str, &str)] = &[
    ("", "The table waits for them"),
    ("team", "Somebody in their team"),
    ("anyone", "Any other player"),
];

fn set(s: &mut Studio, part: &str, value: Option<Value>) {
    rounds::keep_in(s, "table", part, value);
    // With no teams or roles left, there is none to put anybody in.
    for (list, by) in [("teams", "team_by"), ("roles", "role_by")] {
        let held = read(s, "table");
        if !some(&held, list) && !held[by].is_null() {
            rounds::keep_in(s, "table", by, None);
        }
    }
}

/// One of a few ways, with the first kept as nothing.
fn way(k: &Kit, label: &str, part: &'static str, rows: &[(&str, &str)], held: &Value) -> El {
    let now = held[part].as_str().unwrap_or("").to_string();
    let list: Vec<(String, String)> = (rows.iter())
        .map(|(id, name)| (id.to_string(), name.to_string()))
        .collect();
    let key = format!("play-table-{}", part.replace('_', "-"));
    pickers::choice_chips(k, label, &key, &list, &[now], move |s, id| {
        set(s, part, (!id.is_empty()).then(|| json!(id)));
    })
}

/// The teams or the roles, with a button that adds one.
fn list(s: &Studio, k: &Kit, held: &Value, part: &'static str, one: &'static str) -> El {
    let rows: Vec<Value> = held[part].as_array().cloned().unwrap_or_default();
    let mut body = col().w_full().gap(10.0);
    for (at, item) in rows.iter().enumerate() {
        let name = item["label"].as_str().unwrap_or("");
        let key = format!("play-table-{part}-{at}");
        let mut line = col().w_full().gap(6.0).child(typed(
            s,
            k,
            &format!("table/{part}/{at}/label"),
            "Name",
            name,
        ));
        if part == "roles" {
            let (count, secret) = (format!("{part}/{at}/count"), format!("{part}/{at}/secret"));
            let on = item["secret"] == true;
            line = line
                .child(pickers::number(
                    k,
                    s,
                    &format!("{key}-count"),
                    "How many players have it",
                    item["count"].as_i64().unwrap_or(1),
                    1..=20,
                    move |s, n| set(s, &count, (n > 1).then(|| json!(n))),
                ))
                .child(pickers::switch(
                    k,
                    "Secret until it is shown",
                    &format!("{key}-secret"),
                    on,
                    move |s| set(s, &secret, (!on).then(|| json!(true))),
                ));
        }
        let path = format!("{part}/{at}");
        body = body.child(line.child(press(
            k,
            &format!("Remove {name}"),
            format!("{key}-remove"),
            false,
            move |s| set(s, &path, None),
        )));
    }
    body.child(press(
        k,
        &format!("Add a {one}"),
        format!("play-table-{part}-add"),
        rows.is_empty(),
        move |s| {
            let mut rows = rows.clone();
            let id = fresh(&rows, one);
            let label = format!("{} {}", capital(one), rows.len() + 1);
            rows.push(json!({"id": id, "label": label}));
            set(s, part, Some(json!(rows)));
        },
    ))
}

fn capital(word: &str) -> String {
    let mut letters = word.chars();
    let first = letters.next().map(|letter| letter.to_ascii_uppercase());
    first.into_iter().chain(letters).collect()
}

fn some(held: &Value, part: &str) -> bool {
    held[part].as_array().is_some_and(|rows| !rows.is_empty())
}

pub(super) fn page(s: &Studio, k: &Kit) -> El {
    let held = read(s, "table");
    let mut teams = pickers::card(k, "Teams", "play-teams").child(paper::support(
        k,
        "A pile can belong to each team, a question can go to a team or its rivals, and a rule can ask who is on whose side.",
    ));
    teams = teams.child(list(s, k, &held, "teams", "team"));
    if some(&held, "teams") {
        teams = teams.child(way(k, "Who is in which team", "team_by", TEAMS, &held));
    }
    let mut roles = pickers::card(k, "Roles", "play-roles").child(paper::support(
        k,
        "An action can be for one role only. Once the other roles are given out, the last one on this list goes to everybody left.",
    ));
    roles = roles.child(list(s, k, &held, "roles", "role"));
    if some(&held, "roles") {
        roles = roles.child(way(k, "Who gets which role", "role_by", ROLES, &held));
    }
    let hands = pickers::card(k, "Characters and players", "play-hands")
        .child(pickers::number(
            k,
            s,
            "play-table-each",
            "Characters for each player",
            held["each"].as_i64().unwrap_or(1),
            1..=8,
            |s, n| set(s, "each", (n > 1).then(|| json!(n))),
        ))
        .child(way(
            k,
            "Who plays for a player who is away",
            "stand_in",
            AWAY,
            &held,
        ))
        .child(paper::support(
            k,
            "A lost connection never takes anyone out of the game. Whoever stands in can also answer a question that is waiting, until that player is back.",
        ));
    col()
        .w_full()
        .min_w(0.0)
        .gap(12.0)
        .child(teams)
        .child(roles)
        .child(hands)
}
