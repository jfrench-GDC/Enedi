//! Play rules for scenes: what a player may try that no rule was written for.
use super::*;

const RULED: &[(&str, &str)] = &[
    ("gm", "The GM"),
    ("next", "The next player"),
    ("previous", "The player before"),
    ("player", "Whoever tries it"),
    ("dice", "Chance, once the test is picked"),
];

const TEST: &[Field] = &[
    Text("label", "Name of the test"),
    Within("check", CHECK),
    Input("sets", "The difficulty goes into"),
];
const LEVEL: &[Field] = &[
    Text("label", "How hard it is called"),
    Number("against", "Reach at least", -999, 999),
];
const STAKES: &[Field] = &[
    Text("label", "What the player is told"),
    List("cost", "Costs", "+ Cost", blank_cost, COST),
    Kinds("success", "On a success", true),
    Kinds("failure", "On a failure", true),
];

fn blank_test() -> Value {
    json!({"label": "", "check": blank_check()})
}
fn blank_level() -> Value {
    json!({"label": "", "against": 4})
}

pub(super) const ATTEMPTS: Set = Set {
    at: "attempts",
    topic: "scenes",
    title: "Anything else a player tries",
    note: "The player says what they try. Someone picks a test, a difficulty and the stakes from your lists, and the player hears the terms before they pay or roll.",
    add: "Name it, such as Try something else",
    // Ready to play as it is, so the author changes it instead of filling it in.
    blank: || {
        json!({"ruled": "gm", "tests": [{"id": "option", "label": "A roll", "check": blank_check()}],
            "levels": [{"id": "option", "label": "Easy", "against": 3},
                       {"id": "option-2", "label": "Hard", "against": 5}],
            "stakes": [{"id": "option", "label": "A failure only costs time"}]})
    },
    fields: &[
        Text("label", "Name players see"),
        Choice("ruled", "Who rules on it", RULED),
        Text(
            "asks",
            "What the player is asked (empty asks what they try, and how)",
        ),
        List("tests", "Tests it may become", "+ Test", blank_test, TEST),
        List(
            "levels",
            "How hard it may be",
            "+ Difficulty",
            blank_level,
            LEVEL,
        ),
        List(
            "stakes",
            "What may be at stake",
            "+ Stakes",
            || json!({"label": ""}),
            STAKES,
        ),
        Flag(
            "kept",
            "Remember each ruling, so the same thing can be tried again",
        ),
        One("place", "Where (none is anywhere)", From::Places, true),
        Kinds("needs", "Needs", false),
    ],
    aims: false,
    alone: false,
};

const AGREES: &[(&str, &str)] = &[
    ("others", "Every other player"),
    ("next", "The next player"),
    ("gm", "The GM"),
    ("nobody", "Nobody, it stands at once"),
];

const ADD: &[Field] = &[
    Text("label", "What it is called"),
    Kinds("needs", "Can be added when", false),
    Kinds("gives", "Once it is agreed", true),
];

/// Scenes players tell, one addition at a time.
pub(super) const SCENES: Set = Set {
    at: "scenes",
    topic: "scenes",
    title: "Scenes players tell",
    note: "A player adds something in their own words. Once it is agreed, other rules can count on it.",
    add: "Name a scene, such as Tell of the city",
    blank: || json!({"agrees": "others", "adds": [{"id": "option", "label": "Something happens"}]}),
    fields: &[
        Text("label", "Name players see"),
        Text("asks", "What the player is asked (empty asks what happens)"),
        List(
            "adds",
            "What they may add",
            "+ Addition",
            || json!({"label": ""}),
            ADD,
        ),
        Choice("agrees", "Who has to agree", AGREES),
        Flag("round", "The right to speak goes round the table"),
        Flag("earlier", "It may be set before something already told"),
        List("cost", "Costs", "+ Cost", blank_cost, COST),
        One("place", "Where (none is anywhere)", From::Places, true),
        Kinds("needs", "Needs", false),
    ],
    aims: false,
    alone: false,
};

/// A requirement that something has been told.
pub(super) const SAID: Kind = Kind {
    tag: "said",
    title: "Something told",
    needs: Some(From::Said),
    blank: |id| json!({"is": "said", "said": id}),
    fields: &[
        One("said", "What was agreed to", From::Said, false),
        Flag("not", "Must not be told yet"),
    ],
    rolls: false,
};

/// Everything a scene lets players add, by the name a rule uses for it.
pub(super) fn said(doc: &Value) -> Vec<(String, String)> {
    let scenes = rows_of(&doc["journeys"]["scenes"]);
    let adds = scenes.flat_map(|scene| rows_of(&scene["adds"]).map(move |add| (scene, add)));
    let text = |row: &Value, key: &str| row[key].as_str().unwrap_or("").to_string();
    let named = adds.map(|(scene, add)| {
        let id = format!("{}/{}", text(scene, "id"), text(add, "id"));
        (
            id,
            format!("{}: {}", text(scene, "label"), text(add, "label")),
        )
    });
    named.collect()
}

/// The numbers the check beside this asks for, one of which takes the difficulty.
pub(super) fn input(k: &Kit, doc: &Value, to: String, label: &str, held: &Value) -> El {
    let uses = &held["check"]["uses"];
    let list: Vec<(String, String)> = rows_of(&doc["procedures"])
        .filter(|row| uses.is_string() && row["id"] == *uses)
        .flat_map(|row| rows_of(&row["inputs"]))
        .filter(|row| row["type"] == "number")
        .filter_map(|row| row["name"].as_str())
        .map(|name| (name.to_string(), pretty(name)))
        .collect();
    let now = held["sets"].as_str().unwrap_or("").to_string();
    if list.is_empty() && now.is_empty() {
        return col();
    }
    chips(
        k,
        &to.clone(),
        label,
        &list,
        &[now.clone()],
        "",
        move |s, id| {
            write(s, &to, (id != now).then(|| json!(id)));
        },
    )
}

/// What waits for the GM at the try-out table, answered here by the author.
pub(super) fn ruling(k: &Kit, desk: &Desk) -> Option<El> {
    let (asked, answers) = desk.gm_asked()?;
    let mut card =
        pickers::card(k, "The GM decides", "play-try-gm").child(paper::support(k, &asked));
    let mut line = row().w_full().gap(8.0).flex_wrap();
    for (index, (label, value)) in answers.into_iter().enumerate() {
        let said = label.clone();
        line = line.child(press(
            k,
            &label,
            format!("play-try-gm-{index}"),
            false,
            move |s| tell(s, &format!("The GM: {said}"), "", |desk| desk.rule(&value)),
        ));
    }
    card = card.child(line);
    Some(card)
}
