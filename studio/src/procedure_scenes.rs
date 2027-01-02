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
