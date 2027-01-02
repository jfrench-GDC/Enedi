//! Play rules for projects, and for the time away they are done in.
use super::*;

const STAGE: &[Field] = &[
    Number("at", "After this many steps", 1, 999),
    Text("label", "What it is then"),
    Kinds("gives", "What happens", true),
];

pub(super) const PROJECTS: Set = Set {
    at: "projects",
    topic: "projects",
    title: "Projects",
    note: "Work that takes more than one sitting. It keeps how far it has come, also when something interrupts it.",
    add: "Name a project, such as Mend the boat",
    blank: || json!({"length": 4, "adds": 1, "helped": 1, "work": {"label": "Work on it"}}),
    fields: &[
        Text("label", "Name players see"),
        Flag("common", "The whole party has one between them"),
        Part(
            "begins",
            "Somebody has to begin it",
            || json!({"label": "Begin it"}),
            PLAIN,
        ),
        Number("length", "Steps it takes", 1, 999),
        Within("work", PLAIN),
        Number("adds", "Steps each piece of work adds", 0, 999),
        Number("slips", "Steps lost when the check fails", 0, 999),
        Part(
            "helps",
            "Others can help with the next piece",
            || json!({"label": "Help"}),
            PLAIN,
        ),
        Number("helped", "Steps each helper adds", 0, 999),
        Number("most", "Most helpers at once (0 is no limit)", 0, 99),
        Part(
            "resumes",
            "It can go on after an interruption",
            || json!({"label": "Go on with it"}),
            PLAIN,
        ),
        List(
            "stages",
            "On the way",
            "+ Stage",
            || json!({"at": 1, "label": ""}),
            STAGE,
        ),
        Kinds("finished", "When it is finished", true),
        Flag("again", "It can be begun again afterwards"),
    ],
    aims: false,
    alone: false,
};

/// The party has one, so it is switched on and not named.
pub(super) const TIME_AWAY: Field = Part(
    "time_away",
    "The party can take time away from the story",
    || json!({"label": "Week", "each": 1, "parts": 2, "begins": {"label": "Take some time"}}),
    &[
        Text("label", "What one part of it is called, such as Week"),
        Part(
            "begins",
            "A player can call it",
            || json!({"label": "Take some time"}),
            PLAIN,
        ),
        Number(
            "parts",
            "How many parts it has (0 is until somebody goes back)",
            0,
            99,
        ),
        Number("each", "Things each character can do in one part", 1, 99),
        List(
            "pastimes",
            "What they can do besides projects",
            "+ Pastime",
            || json!({"label": ""}),
            PLAIN,
        ),
        Kinds("each_part", "As each part ends", true),
        Part(
            "returns",
            "A player can end it early",
            || json!({"label": "Go back"}),
            PLAIN,
        ),
        Kinds("back", "When it is over", true),
    ],
);

pub(super) const MOVE_ON: Kind = Kind {
    tag: "project",
    title: "Move or interrupt a project",
    needs: Some(From::Projects),
    blank: |id| json!({"do": "project", "project": id, "by": 1}),
    fields: &[
        One("project", "Project", From::Projects, false),
        Number("by", "Steps (below zero takes some away)", -999, 999),
        Flag("halt", "It is interrupted"),
        Flag("resume", "It goes on"),
    ],
    rolls: false,
};

pub(super) const TIME: Kind = Kind {
    tag: "away",
    title: "Time away",
    needs: Some(From::TimeAway),
    blank: |_| json!({"do": "away"}),
    fields: &[Flag("ends", "It is over")],
    rolls: false,
};

pub(super) const STANDS: Kind = Kind {
    tag: "project",
    title: "A project",
    needs: Some(From::Projects),
    blank: |id| json!({"is": "project", "project": id, "finished": true}),
    fields: &[
        One("project", "Project", From::Projects, false),
        Flag("finished", "It is finished"),
        Number("at_least", "Steps it has come", 0, 999),
        Flag("not", "Must not be so"),
    ],
    rolls: false,
};

pub(super) const IN_TIME: Kind = Kind {
    tag: "away",
    title: "Being in time away",
    needs: Some(From::TimeAway),
    blank: |_| json!({"is": "away"}),
    fields: &[Flag("not", "Must not be so")],
    rolls: false,
};
