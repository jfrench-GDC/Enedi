//! Play rules for conflicts that run over several turns.
use super::*;

const GAUGE: &[Field] = &[
    Text("label", "What it counts, such as Ahead by"),
    Number("from", "It begins at", -999, 999),
    Number("to", "It ends at", -999, 999),
];
const BOTH: &[(&str, &str)] = &[
    ("lost", "It is lost"),
    ("won", "It is won"),
    ("ahead", "Whichever was nearer its end"),
];
const MOVES: &[Field] = deed!(
    CHECK,
    Number("wins", "Steps nearer winning", 0, 999),
    One(
        "adds",
        "A number of theirs adds to those steps",
        From::Resources,
        true
    ),
    Number("loses", "Steps nearer losing, when a check fails", 0, 999),
    Flag("lead", "Only whoever leads can make it"),
    Flag("takes_lead", "Whoever makes it leads from then on"),
);

pub(super) const CONFLICTS: Set = Set {
    at: "conflicts",
    topic: "conflicts",
    title: "Conflicts",
    note: "A chase, an argument or a battle that takes several turns. Reaching the end of one count wins it, and the end of the other loses it. Give everyone a way out.",
    add: "Name a conflict, such as The chase",
    blank: || {
        json!({
            "begins": {"label": "Begin"},
            "win": {"label": "Ahead by", "from": 0, "to": 5},
            "lose": {"label": "Behind by", "from": 0, "to": 5},
            "moves": [{"id": "option", "label": "Press on", "wins": 1, "loses": 1}],
            "leaves": {"label": "Get out"}
        })
    },
    fields: &[
        Text("label", "Name players see"),
        Part(
            "begins",
            "A player can begin it",
            || json!({"label": "Begin"}),
            PLAIN,
        ),
        Flag("together", "Everyone who is there is in it"),
        Part(
            "joins",
            "Others can come into it",
            || json!({"label": "Join in"}),
            PLAIN,
        ),
        Within("win", GAUGE),
        Part(
            "lose",
            "It can be lost",
            || json!({"label": "Behind by", "from": 0, "to": 5}),
            GAUGE,
        ),
        Choice("both", "When one move ends both counts", BOTH),
        List(
            "moves",
            "Moves",
            "+ Move",
            || json!({"label": "", "wins": 1}),
            MOVES,
        ),
        Flag("once", "Each of them makes one move a turn"),
        Number("presses", "Steps nearer losing as each turn ends", 0, 999),
        Kinds("each_turn", "As each turn ends", true),
        Number("turns", "Turns it can last (0 is no limit)", 0, 99),
        Choice("late", "When the turns run out", BOTH),
        Part(
            "leaves",
            "One of them can get out",
            || json!({"label": "Get out"}),
            PLAIN,
        ),
        Part(
            "yields",
            "Whoever leads can give up for everyone",
            || json!({"label": "Give up"}),
            PLAIN,
        ),
        Kinds("won", "When it is won", true),
        Kinds("lost", "When it is lost", true),
        Kinds("left", "When it is given up", true),
        Flag("returns", "Everyone goes back to where they came from"),
    ],
    aims: false,
    alone: false,
};

pub(super) const MOVE_ON: Kind = Kind {
    tag: "conflict",
    title: "Begin or move a conflict",
    needs: Some(From::Conflicts),
    blank: |id| json!({"do": "conflict", "conflict": id, "begin": true}),
    fields: &[
        One("conflict", "Conflict", From::Conflicts, false),
        Flag("begin", "It begins, unless they are in one"),
        Number("wins", "Steps nearer winning", -999, 999),
        Number("loses", "Steps nearer losing", -999, 999),
    ],
    rolls: false,
};

pub(super) const WITHIN: Kind = Kind {
    tag: "conflict",
    title: "Being in a conflict",
    needs: Some(From::Conflicts),
    blank: |id| json!({"is": "conflict", "conflict": id}),
    fields: &[
        One("conflict", "Conflict (none is any)", From::Conflicts, true),
        Flag("not", "Must not be in it"),
    ],
    rolls: false,
};
