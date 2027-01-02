//! Play rules for injuries, death and whoever comes after.
use super::*;

const HURT: &[Field] = &[
    Number("at_least", "A blow of at least", 1, 999),
    One("injury", "Leaves", From::Injuries, false),
];

/// Where a blow can land.
pub(super) const SPOTS: Set = Set {
    at: "spots",
    topic: "lives",
    title: "Where blows land",
    note: "Each blow lands on one of these by chance. What it does there is separate from the health it takes.",
    add: "Name a place on the body, such as Left arm",
    blank: || json!({"weight": 1}),
    fields: &[
        Text("label", "Name players see"),
        Number("weight", "Chances beside the others", 1, 99),
        List(
            "hurts",
            "What it does there",
            "+ Injury",
            || json!({"at_least": 1, "injury": ""}),
            HURT,
        ),
    ],
    aims: false,
    alone: true,
};

pub(super) const INJURIES: Set = Set {
    at: "injuries",
    topic: "lives",
    title: "Injuries",
    note: "A character can have several, each in its own place, and one can be tended while the rest stay.",
    add: "Name an injury, such as Broken",
    blank: || json!({}),
    fields: &[
        Text("label", "Name players see"),
        List("bonuses", "Rolls it changes", "+ Roll", blank_bonus, BONUS),
        Kinds("each_turn", "As each turn ends", true),
        Part(
            "care",
            "Somebody here can tend it",
            || json!({"label": "Tend it"}),
            PLAIN,
        ),
        One(
            "leaves",
            "Once tended it leaves (none is nothing)",
            From::Injuries,
            true,
        ),
    ],
    aims: false,
    alone: true,
};

pub(super) const HEIRS: Set = Set {
    at: "heirs",
    topic: "lives",
    title: "Who can follow",
    note: "When a character is dead, their player goes on as one of these. Each follows once.",
    add: "Name who follows, such as Their child",
    blank: || json!({}),
    fields: &[
        Text("label", "Name players see"),
        Kinds("needs", "Needs", false),
        Kinds("gives", "What they begin with", true),
    ],
    aims: false,
    alone: true,
};

/// What happens as health runs out.
pub(super) const DYING: Field = Part(
    "body",
    "Characters can be hurt and die",
    || json!({"health": "", "turns": 3, "rises": 1, "help": {"label": "Stop the bleeding"}}),
    &[
        One("health", "Their health", From::Resources, false),
        Number("turns", "Turns from dying to dead (0 is at once)", 0, 99),
        Part(
            "help",
            "Somebody here can help the dying",
            || json!({"label": "Stop the bleeding"}),
            PLAIN,
        ),
        Part(
            "revive",
            "The dead can be brought back",
            || json!({"label": "Bring them back"}),
            PLAIN,
        ),
        Number("rises", "Health they come back with", 0, 999),
        Text("says", "Words shown when somebody dies"),
        Many("keeps", "Handed on to whoever follows", From::Handed),
    ],
);

pub(super) const INJURE: Kind = Kind {
    tag: "injure",
    title: "Injure",
    needs: Some(From::Injuries),
    blank: |id| json!({"do": "injure", "injury": id}),
    fields: &[
        One("injury", "Injury", From::Injuries, false),
        One("spot", "Where (none is the whole body)", From::Spots, true),
        Who,
    ],
    rolls: false,
};

pub(super) const DIE: Kind = Kind {
    tag: "die",
    title: "End a life",
    needs: Some(From::Lives),
    blank: |_| json!({"do": "die"}),
    fields: &[Who],
    rolls: false,
};

pub(super) const INJURED: Kind = Kind {
    tag: "hurt",
    title: "An injury",
    needs: Some(From::Injuries),
    blank: |id| json!({"is": "hurt", "injury": id}),
    fields: &[
        One("injury", "Injury (none is any)", From::Injuries, true),
        One("spot", "Where (none is anywhere)", From::Spots, true),
        Flag("not", "Must not have it"),
    ],
    rolls: false,
};

/// Everything of a character's own that can pass to somebody else.
pub(super) fn handed(doc: &Value) -> Vec<(String, String)> {
    let own = |list: &str, otherwise: &str| {
        let rows = rows_of(&doc[list])
            .filter(|row| row["owner"].as_str().unwrap_or(otherwise) == "personal");
        named(&rows.cloned().collect())
    };
    let mut out = own("resources", "personal");
    more(&mut out, own("tracks", "shared"));
    more(&mut out, named(&doc["journeys"]["tokens"]));
    more(&mut out, named(&doc["journeys"]["items"]));
    more(&mut out, named(&doc["journeys"]["bonds"]));
    out
}
