//! Play rules for what characters hold over one another.
use super::*;

const WITH: &[(&str, &str)] = &[
    ("players", "Another player's character"),
    ("people", "Somebody in the story"),
    ("factions", "A faction"),
];
const SEEN: &[(&str, &str)] = &[
    ("everyone", "Everyone"),
    ("both", "The two it is between"),
    ("holder", "Only whoever holds it"),
];

pub(super) const FACTIONS: Set = Set {
    at: "factions",
    topic: "bonds",
    title: "Factions",
    note: "People who stand together, so a character can have a standing with all of them at once.",
    add: "Name a faction, such as The guild",
    blank: || json!({}),
    fields: &[Text("label", "Name players see")],
    aims: false,
    alone: true,
};

/// What can hold between two, one way.
pub(super) const BONDS: Set = Set {
    at: "bonds",
    topic: "bonds",
    title: "Bonds",
    note: "A bond runs one way. What Ada holds over Ben says nothing of what Ben holds over Ada, so each is kept on its own.",
    add: "Name a bond, such as A favour",
    blank: || json!({"made": {"label": "Make this bond"}}),
    fields: &[
        Text("label", "Name players see"),
        Choice("with", "It is with", WITH),
        Part(
            "made",
            "A player can make one",
            || json!({"label": "Make this bond"}),
            PLAIN,
        ),
        Flag("agreed", "The other has to agree first"),
        Text(
            "asks",
            "What its maker writes about it (empty asks nothing)",
        ),
        Number("starts", "What it is worth from the start", 0, 999),
        Number("most", "The most it can be worth (0 is no limit)", 0, 999),
        Number("lasts", "Turns it lasts (0 is until it is ended)", 0, 999),
        Choice("seen", "Who can read it", SEEN),
        Flag(
            "passes",
            "If the other dies, it goes on with whoever follows them",
        ),
    ],
    aims: true,
    alone: false,
};

/// What a bond can be used for.
pub(super) const CLAIMS: Set = Set {
    at: "claims",
    topic: "bonds",
    title: "What a bond lets its holder do",
    note: "The target is whoever the bond is with. With answers, they choose one before anything follows.",
    add: "Name it, such as Call in a favour",
    blank: || json!({"bond": "", "spends": 1}),
    fields: &[
        Text("label", "Name players see"),
        One("bond", "Which bond", From::Bonds, false),
        Number("spends", "How much of it is used up", 0, 999),
        Flag("ends", "The bond is over afterwards"),
        Text("asks", "What its holder writes (empty asks nothing)"),
        List(
            "answers",
            "What the other can answer",
            "+ Answer",
            blank_pick,
            PICK,
        ),
        Flag(
            "falls",
            "If the bond ends while they think, nothing follows",
        ),
        Flag("here", "Both have to be in the same place"),
        Flag("strongest", "Only with whoever this bond is strongest with"),
        Flag("adds", "What the bond is worth is added to the check"),
        Kinds("needs", "Needs", false),
        List("cost", "Costs", "+ Cost", blank_cost, COST),
        Part("check", "Roll a check", blank_check, AIMED_CHECK),
        Kinds("gives", "Happens before they answer", true),
        Kinds("success", "Happens after, or on a success", true),
        Kinds("failure", "On a failure", true),
        Text("says", "Words shown at the table"),
        Number(
            "limit",
            "Times each character may do this (0 is no limit)",
            0,
            99,
        ),
    ],
    aims: true,
    alone: false,
};

pub(super) const DUES: Set = Set {
    at: "dues",
    topic: "bonds",
    title: "Rolls that call a bond in",
    note: "Each character has as many numbers on the die as their bonds are worth, one after another. The one whose number comes up is the target.",
    add: "Name it, such as The debt is called in",
    blank: || json!({"bond": "", "sides": 100}),
    fields: &[
        Text("label", "Name players see"),
        One("bond", "Which bond", From::Bonds, false),
        Number("sides", "Sides of the die", 2, 1000),
        Kinds("success", "When somebody's number comes up", true),
        Kinds("failure", "When nobody's does", true),
        Kinds("needs", "Can be rolled when", false),
        List("cost", "Costs", "+ Cost", blank_cost, COST),
        Number(
            "limit",
            "Times each character may roll (0 is no limit)",
            0,
            99,
        ),
    ],
    aims: true,
    alone: false,
};

pub(super) const CHANGE: Kind = Kind {
    tag: "bond",
    title: "Change a bond",
    needs: Some(From::Bonds),
    blank: |id| json!({"do": "bond", "bond": id, "by": 1}),
    fields: &[
        One("bond", "Bond", From::Bonds, false),
        Number("by", "Add (below zero takes away)", -999, 999),
        Flag("ends", "End it instead"),
        One("about", "With (none is the target)", From::Abouts, true),
        Who,
    ],
    rolls: false,
};

pub(super) const HELD: Kind = Kind {
    tag: "bond",
    title: "A bond",
    needs: Some(From::Bonds),
    blank: |id| json!({"is": "bond", "bond": id, "at_least": 1}),
    fields: &[
        One("bond", "Bond", From::Bonds, false),
        Number("at_least", "Worth at least", 1, 999),
        One(
            "about",
            "With (none is the target, or anyone)",
            From::Abouts,
            true,
        ),
        Who,
        Flag("not", "Must be worth less"),
    ],
    rolls: false,
};

/// Everybody a rule can name as the other end of a bond.
pub(super) fn abouts(play: &Value) -> Vec<(String, String)> {
    let mut out = named(&play["factions"]);
    more(&mut out, named(&play["people"]));
    out
}
