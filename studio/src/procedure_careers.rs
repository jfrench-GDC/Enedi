//! Play rules for careers, what they sell, and getting better by trying.
use super::*;

const LEVELS: &[Field] = &[
    Text("label", "What such an attempt is called"),
    Number(
        "over",
        "Its difficulty is at least this far over the number",
        -999,
        999,
    ),
    Number("marks", "Marks needed", 0, 99),
];

pub(super) const CAREERS: Set = Set {
    at: "careers",
    topic: "careers",
    title: "Careers and life paths",
    note: "A character takes one up, serves in it a term at a time, and leaves it for another. What a term did is never rolled again.",
    add: "Name a career, such as Sailor",
    blank: || json!({"serves": {"label": "Serve a term"}}),
    fields: &[
        Text("label", "Name players see"),
        Part(
            "joins",
            "Taking it up asks something",
            || json!({"label": "Take it up"}),
            PLAIN,
        ),
        Part(
            "serves",
            "It is served in terms",
            || json!({"label": "Serve a term"}),
            PLAIN,
        ),
        Number("most", "The most terms (0 is no limit)", 0, 99),
        Number("least", "Good terms needed before leaving", 0, 99),
        Many(
            "requires",
            "Advances to take before leaving",
            From::Advances,
        ),
        Part(
            "leaves",
            "Leaving it asks or gives something",
            || json!({"label": "Leave"}),
            PLAIN,
        ),
        Many("exits", "It leads to (none is any)", From::Careers),
        Flag("later", "Nobody begins with it"),
    ],
    aims: false,
    alone: false,
};

pub(super) const ADVANCES: Set = Set {
    at: "advances",
    topic: "careers",
    title: "Advances",
    note: "Each is taken once, whichever career offers it, and it stays when the career is left.",
    add: "Name an advance, such as Know the ropes",
    blank: || json!({}),
    fields: deed!(
        CHECK,
        Many("careers", "Offered in (none is always)", From::Careers),
    ),
    aims: false,
    alone: false,
};

pub(super) const STUDIES: Set = Set {
    at: "studies",
    topic: "careers",
    title: "Getting better by trying",
    note: "An action marks an attempt. How hard it was is worked out then and kept, however much better the character gets. With enough marks they take the next step, and the marks are used up.",
    add: "Name the step, such as Climb better",
    blank: || {
        json!({"ability": "", "levels": [
            {"id": "option", "label": "Easy", "over": 0, "marks": 2},
            {"id": "option-2", "label": "Hard", "over": 5, "marks": 1}]})
    },
    fields: deed!(
        CHECK,
        One(
            "ability",
            "Number attempts are measured against",
            From::Resources,
            false
        ),
        List(
            "levels",
            "Kinds of attempt",
            "+ Kind",
            || json!({"label": "", "over": 0, "marks": 1}),
            LEVELS,
        ),
        Flag("repeats", "The same attempt counts more than once"),
    ),
    aims: false,
    alone: false,
};

pub(super) const MARK: Kind = Kind {
    tag: "mark",
    title: "Mark an attempt",
    needs: Some(From::Studies),
    blank: |id| json!({"do": "mark", "study": id}),
    fields: &[
        One("study", "Towards", From::Studies, false),
        Maybe("at", "Difficulty (empty is the check's own)", -999, 999),
    ],
    rolls: false,
};

pub(super) const DISMISS: Kind = Kind {
    tag: "dismiss",
    title: "End a career",
    needs: Some(From::Careers),
    blank: |_| json!({"do": "dismiss"}),
    fields: &[Who],
    rolls: false,
};

pub(super) const SERVED: Kind = Kind {
    tag: "career",
    title: "A career",
    needs: Some(From::Careers),
    blank: |id| json!({"is": "career", "career": id}),
    fields: &[
        One("career", "Career (none is any)", From::Careers, true),
        Number("terms", "Good terms served", 0, 99),
        Flag("past", "One they have left counts too"),
        Flag("not", "Must not be so"),
    ],
    rolls: false,
};

pub(super) const TAKEN: Kind = Kind {
    tag: "advance",
    title: "An advance",
    needs: Some(From::Advances),
    blank: |id| json!({"is": "advance", "advance": id}),
    fields: &[
        One("advance", "Advance", From::Advances, false),
        Flag("not", "Must not have it"),
    ],
    rolls: false,
};
