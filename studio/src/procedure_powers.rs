//! Play rules for powers, and for what players put together from parts.
use super::*;

const ONTO: &[(&str, &str)] = &[
    ("myself", "Whoever uses it"),
    ("party", "Anyone in the party who is here"),
    ("foe", "A foe"),
];
const HOW: &[(&str, &str)] = &[
    ("known", "They can use it"),
    ("ready", "They have a use ready"),
    ("held", "They are holding it"),
    ("under", "It is held on them"),
];
const UPKEEP: &[Field] = &[
    One("resource", "Number", From::Resources, false),
    Number("amount", "Amount", 1, 999),
];
const HOLD: &[Field] = &[
    Number("turns", "Turns it lasts (0 is until they let go)", 0, 99),
    List(
        "upkeep",
        "Paid as each turn ends, or it ends",
        "+ Cost",
        blank_cost,
        UPKEEP,
    ),
    Kinds("needs", "Ends unless its holder has", false),
    List(
        "bonuses",
        "Rolls it changes for whoever it is on",
        "+ Roll",
        blank_bonus,
        BONUS,
    ),
    Kinds("each_turn", "As each turn ends", true),
    Kinds("falls", "When it ends", true),
];

pub(super) const POWERS: Set = Set {
    at: "powers",
    topic: "powers",
    title: "Powers",
    note: "A power can ask to be learned and made ready, take turns to gather, and be held for a while. Each one somebody holds ends by itself and leaves the others.",
    add: "Name a power, such as Ward",
    blank: || json!({}),
    fields: deed!(
        AIMED_CHECK,
        Choice("onto", "On whom", ONTO),
        Flag(
            "taught",
            "Nobody has it until they learn it or are given it"
        ),
        Part(
            "learns",
            "It can be learned",
            || json!({"label": "Learn it"}),
            PLAIN
        ),
        Part(
            "prepares",
            "Each use is made ready first",
            || json!({"label": "Make one ready"}),
            PLAIN
        ),
        One(
            "room",
            "Most uses ready at once (none is no limit)",
            From::Resources,
            true
        ),
        Number("charge", "Turns it gathers before it happens", 0, 99),
        Kinds("broken", "If it is broken while it gathers", true),
        Part(
            "holds",
            "It goes on once it has happened",
            || json!({}),
            HOLD
        ),
        Flag(
            "focus",
            "It takes a whole mind: one at a time, and harm breaks it"
        ),
        Number("rests", "Turns before it can be used again", 0, 99),
    ),
    aims: true,
    alone: false,
};

const OPTIONS: &[Field] = &[
    Text("label", "Name"),
    Kinds("gives", "What it does", true),
    Number("price", "Adds to the price", 0, 999),
    Number("harder", "Makes the check harder by", -99, 99),
    One(
        "adds",
        "A number that helps the check",
        From::Resources,
        true,
    ),
    Number("times", "Everything is this many times as much", 1, 99),
    Number("turns", "Conditions last this many turns", 0, 99),
    Many("never_with", "Does not go with", From::Mixed),
    Kinds("needs", "Needs", false),
    Flag("asks", "The GM has to agree each time"),
];
const PARTS: &[Field] = &[
    Text("label", "What it asks"),
    List(
        "options",
        "Options",
        "+ Option",
        || json!({"label": "", "times": 1}),
        OPTIONS,
    ),
];

pub(super) const CRAFTS: Set = Set {
    at: "crafts",
    topic: "powers",
    title: "Powers put together from parts",
    note: "The player picks one option of each part, hears the price and the difficulty, and only then decides. Nothing is paid if they walk away. Costs and the check here are the least that one asks for.",
    add: "Name it, such as Work a spell",
    blank: || json!({"parts": []}),
    fields: deed!(
        AIMED_CHECK,
        Choice("onto", "On whom", ONTO),
        List(
            "parts",
            "Parts to pick from",
            "+ Part",
            || json!({"label": "", "options": []}),
            PARTS
        ),
        One("pays", "The price is paid from", From::Resources, true),
        One(
            "covers",
            "As much of the price as this is free",
            From::Resources,
            true
        ),
        Part(
            "works_out",
            "One can be worked out, named and kept",
            || json!({"label": "Work one out"}),
            PLAIN
        ),
        Number("easier", "A kept one is easier by", 0, 99),
    ),
    aims: true,
    alone: false,
};

pub(super) fn taken(play: &Value) -> Vec<Value> {
    let parts = rows_of(&play["crafts"]).flat_map(|row| rows_of(&row["parts"]));
    parts
        .flat_map(|part| rows_of(&part["options"]))
        .cloned()
        .collect()
}

pub(super) fn mixed(play: &Value) -> Vec<(String, String)> {
    named(&json!(taken(play)))
}

pub(super) const TEACH: Kind = Kind {
    tag: "teach",
    title: "Give or take a power",
    needs: Some(From::Powers),
    blank: |id| json!({"do": "teach", "power": id}),
    fields: &[
        One("power", "Power", From::Powers, false),
        Flag("remove", "Take it away"),
        Who,
    ],
    rolls: false,
};

pub(super) const BREAK: Kind = Kind {
    tag: "break",
    title: "Break a power",
    needs: Some(From::Powers),
    blank: |_| json!({"do": "break"}),
    fields: &[
        One("power", "Power (none is every one)", From::Powers, true),
        Flag("upon", "What is held on them, and not what they hold"),
        Who,
    ],
    rolls: false,
};

pub(super) const STANDS: Kind = Kind {
    tag: "power",
    title: "A power",
    needs: Some(From::Powers),
    blank: |id| json!({"is": "power", "power": id}),
    fields: &[
        One("power", "Power", From::Powers, false),
        Choice("how", "How", HOW),
        Flag("not", "Must not be so"),
    ],
    rolls: false,
};
