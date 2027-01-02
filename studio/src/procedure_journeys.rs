//! Play rules: travel, growth, talk, world, kit, fights and card play.
//!
//! Each kind of entry is a list of typed fields. One editor draws them all, so
//! a cost, a requirement or an effect works the same wherever it appears. The
//! Rust core checks the section and plays it. This page never decides a rule.
use super::*;
use crate::model::{Book, Scenario, Section, Surface, Threat};
use crate::{paper, pickers};
use enedi_core::diagnostic::Diagnostic;
use enedi_core::journeys::{
    self,
    desk::{Desk, Person, Told},
};
use rune::TextEdit;

#[path = "procedure_boards.rs"]
mod boards;
#[path = "procedure_cards.rs"]
mod cards;
#[path = "procedure_changes.rs"]
mod changes;
#[path = "procedure_endings.rs"]
mod endings;
#[path = "procedure_linked.rs"]
mod linked;
#[path = "procedure_rounds.rs"]
mod rounds;
#[path = "procedure_scenes.rs"]
mod scenes;
#[path = "procedure_teams.rs"]
mod teams;

#[path = "procedure_lives.rs"]
mod lives;

#[path = "procedure_bonds.rs"]
mod bonds;

const TOPIC: &str = "@engine.play.topic";
const OPEN_ROW: &str = "@engine.play.open";
const OWN_TOPIC: &str = "@story.play.topic";

/// Where a control's choices come from. Each one names the page that adds more.
#[derive(Clone, Copy, PartialEq)]
enum From {
    PlaceNumbers,
    Tags,
    Resources,
    Tracks,
    Facts,
    Statuses,
    Climates,
    Places,
    Items,
    Rewards,
    /// What a scene lets players add to the story.
    Said,
    Spots,
    Injuries,
    /// Whether characters can die here at all.
    Lives,
    /// What of a character's own can pass to somebody else.
    Handed,
    Bonds,
    Factions,
    /// A person in the story or a faction.
    Abouts,
    Careers,
    Advances,
    Studies,
    Powers,
    /// What can be picked while a power is put together.
    Mixed,
    Tokens,
    Actions,
    Piles,
    Cards,
    Symbols,
    Tables,
    Slots,
    People,
    Party,
    Defences,
    Aims,
    Foes,
    /// Things to find, encounters and people an adventure has written.
    Features,
    Encounters,
    Cast,
    Variants,
    /// Actions that roll, by the id they play under.
    Rolls,
}

enum Field {
    Text(&'static str, &'static str),
    Number(&'static str, &'static str, i64, i64),
    /// Left empty until the author sets it.
    Maybe(&'static str, &'static str, i64, i64),
    Flag(&'static str, &'static str),
    One(&'static str, &'static str, From, bool),
    Many(&'static str, &'static str, From),
    Who,
    /// A number for each choice, such as a price for each card.
    Amounts(&'static str, &'static str, From),
    /// One choice for each choice, such as the pile that refills a pile.
    Pairs(&'static str, &'static str, From),
    /// One of a fixed list for each choice, such as the number an enemy's card
    /// gives a balance.
    Named(
        &'static str,
        &'static str,
        From,
        &'static [(&'static str, &'static str)],
    ),
    /// One of a fixed list. Choosing the first takes the setting out.
    Choice(
        &'static str,
        &'static str,
        &'static [(&'static str, &'static str)],
    ),
    /// An answer for each question the check beside this asks.
    Settled(&'static str, &'static str),
    /// A result of one type that the check beside this ends with, such as `critical`.
    Outcome(&'static str, &'static str, &'static str),
    /// A number the check beside this asks for.
    Input(&'static str, &'static str),
    /// A part that is always there.
    Within(&'static str, &'static [Field]),
    /// A part the author switches on.
    Part(&'static str, &'static str, fn() -> Value, &'static [Field]),
    List(
        &'static str,
        &'static str,
        &'static str,
        fn() -> Value,
        &'static [Field],
    ),
    /// A list of effects or requirements. Each entry carries its kind.
    Kinds(&'static str, &'static str, bool),
}
use Field::*;

struct Kind {
    tag: &'static str,
    title: &'static str,
    needs: Option<From>,
    blank: fn(String) -> Value,
    fields: &'static [Field],
    /// Asks a player to roll, so it cannot happen on its own.
    rolls: bool,
}

const DICE: &[Field] = &[
    Number("count", "Dice", 1, 100),
    Number("sides", "Sides", 2, 1000),
];
fn blank_dice() -> Value {
    json!({"count": 1, "sides": 6})
}

const EFFECTS: &[Kind] = &[
    lives::INJURE,
    lives::DIE,
    bonds::CHANGE,
    careers::MARK,
    careers::DISMISS,
    powers::TEACH,
    powers::BREAK,
    Kind {
        tag: "change",
        title: "Change a number",
        needs: Some(From::Resources),
        blank: |id| json!({"do": "change", "resource": id, "by": 1}),
        fields: &[
            One("resource", "Number", From::Resources, false),
            Number("by", "Add (below zero takes away)", -999, 999),
            Part("dice", "Roll for it", blank_dice, DICE),
            Who,
        ],
        rolls: false,
    },
    Kind {
        tag: "clock",
        title: "Move a clock",
        needs: Some(From::Tracks),
        blank: |id| json!({"do": "clock", "track": id, "by": 1}),
        fields: &[
            One("track", "Clock", From::Tracks, false),
            Number("by", "Segments", -99, 99),
        ],
        rolls: false,
    },
    Kind {
        tag: "learn",
        title: "Teach a fact",
        needs: Some(From::Facts),
        blank: |id| json!({"do": "learn", "fact": id}),
        fields: &[One("fact", "Fact", From::Facts, false)],
        rolls: false,
    },
    Kind {
        tag: "status",
        title: "Set a status",
        needs: Some(From::Statuses),
        blank: |id| json!({"do": "status", "status": id}),
        fields: &[
            One("status", "Status", From::Statuses, false),
            Maybe("turns", "Turns (empty lasts)", 1, 99),
            Flag("remove", "Take it away instead"),
            Who,
        ],
        rolls: false,
    },
    Kind {
        tag: "go",
        title: "Go to a place",
        needs: Some(From::Places),
        blank: |id| json!({"do": "go", "place": id}),
        fields: &[One("place", "Place", From::Places, false)],
        rolls: false,
    },
    Kind {
        tag: "climate",
        title: "Change the climate",
        needs: Some(From::Climates),
        blank: |id| json!({"do": "climate", "climate": id}),
        fields: &[
            One("climate", "Climate", From::Climates, false),
            One("place", "Where (none is everywhere)", From::Places, true),
        ],
        rolls: false,
    },
    Kind {
        tag: "gain",
        title: "Give an item",
        needs: Some(From::Items),
        blank: |id| json!({"do": "gain", "item": id}),
        fields: &[One("item", "Item", From::Items, false), Who],
        rolls: false,
    },
    Kind {
        tag: "lose",
        title: "Take an item",
        needs: Some(From::Items),
        blank: |id| json!({"do": "lose", "item": id}),
        fields: &[One("item", "Item", From::Items, false), Who],
        rolls: false,
    },
    Kind {
        tag: "grant",
        title: "Grant an action",
        needs: Some(From::Actions),
        blank: |id| json!({"do": "grant", "ability": id}),
        fields: &[
            One("ability", "Action", From::Actions, false),
            Flag("remove", "Take it away instead"),
        ],
        rolls: false,
    },
    Kind {
        tag: "token",
        title: "Move tokens",
        needs: Some(From::Tokens),
        blank: |id| json!({"do": "token", "token": id, "by": 1}),
        fields: &[
            One("token", "Token", From::Tokens, false),
            Number("by", "Tokens", -99, 99),
            Who,
        ],
        rolls: false,
    },
    Kind {
        tag: "draw",
        title: "Draw cards",
        needs: Some(From::Piles),
        blank: |id| json!({"do": "draw", "from": id, "to": "", "count": 1}),
        fields: &[
            One("from", "From", From::Piles, false),
            One("to", "To", From::Piles, false),
            Number("count", "Cards", 1, 20),
        ],
        rolls: false,
    },
    Kind {
        tag: "table",
        title: "Roll on a table",
        needs: Some(From::Tables),
        blank: |id| json!({"do": "table", "table": id}),
        fields: &[One("table", "Table", From::Tables, false)],
        rolls: true,
    },
    Kind {
        tag: "aim",
        title: "Set an aim",
        needs: Some(From::Aims),
        blank: |id| json!({"do": "aim", "aim": id, "status": "complete"}),
        fields: &[
            One("aim", "Aim", From::Aims, false),
            Choice("status", "It becomes", AIM_STATUSES),
        ],
        rolls: false,
    },
    Kind {
        tag: "find",
        title: "Find or open something",
        needs: Some(From::Features),
        blank: |id| json!({"do": "find", "feature": id}),
        fields: &[One("feature", "Thing at a place", From::Features, false)],
        rolls: false,
    },
    Kind {
        tag: "bring",
        title: "Begin an encounter",
        needs: Some(From::Encounters),
        blank: |id| json!({"do": "bring", "fight": id}),
        fields: &[
            One("fight", "Encounter", From::Encounters, false),
            One(
                "place",
                "At (none is where this happens)",
                From::Places,
                true,
            ),
        ],
        rolls: false,
    },
    Kind {
        tag: "send",
        title: "Send someone away",
        needs: Some(From::Cast),
        blank: |id| json!({"do": "send", "person": id}),
        fields: &[
            One("person", "Who", From::Cast, false),
            One("place", "To (none leaves the story)", From::Places, true),
        ],
        rolls: false,
    },
    Kind {
        tag: "calm",
        title: "Make a foe stand down",
        needs: None,
        blank: |_| json!({"do": "calm"}),
        fields: &[One(
            "foe",
            "Foe (none is the one this is said or done to)",
            From::Foes,
            true,
        )],
        rolls: false,
    },
    Kind {
        tag: "end",
        title: "End the game",
        needs: None,
        blank: |_| json!({"do": "end", "outcome": "won"}),
        fields: &[Choice("outcome", "The players have", ENDINGS)],
        rolls: false,
    },
];

const AIM_STATUSES: &[(&str, &str)] = &[
    ("complete", "Complete"),
    ("in_progress", "In progress"),
    ("failed", "Failed"),
    ("abandoned", "Abandoned"),
    ("open", "Open again"),
];
const ENDINGS: &[(&str, &str)] = &[("won", "Won"), ("lost", "Lost")];
const ANSWERED: &[(&str, &str)] = &[
    ("never", "No, it waits for its own turn"),
    ("hit", "When the blow lands"),
    ("always", "Hit or miss"),
];

const NEEDS: &[Kind] = &[
    scenes::SAID,
    lives::INJURED,
    bonds::HELD,
    careers::SERVED,
    careers::TAKEN,
    powers::STANDS,
    Kind {
        tag: "resource",
        title: "A number",
        needs: Some(From::Resources),
        blank: |id| json!({"is": "resource", "resource": id, "at_least": 1}),
        fields: &[
            One("resource", "Number", From::Resources, false),
            Number("at_least", "At least", -999, 999),
            Who,
            Flag("not", "Must be below that"),
        ],
        rolls: false,
    },
    Kind {
        tag: "clock",
        title: "A clock",
        needs: Some(From::Tracks),
        blank: |id| json!({"is": "clock", "track": id, "at_least": 1}),
        fields: &[
            One("track", "Clock", From::Tracks, false),
            Number("at_least", "At least", 0, 999),
            Flag("not", "Must be below that"),
        ],
        rolls: false,
    },
    Kind {
        tag: "fact",
        title: "A fact",
        needs: Some(From::Facts),
        blank: |id| json!({"is": "fact", "fact": id}),
        fields: &[
            One("fact", "Fact", From::Facts, false),
            Flag("not", "Must not know it"),
        ],
        rolls: false,
    },
    Kind {
        tag: "status",
        title: "A status",
        needs: Some(From::Statuses),
        blank: |id| json!({"is": "status", "status": id}),
        fields: &[
            One("status", "Status", From::Statuses, false),
            Who,
            Flag("not", "Must not have it"),
        ],
        rolls: false,
    },
    Kind {
        tag: "climate",
        title: "A climate",
        needs: Some(From::Climates),
        blank: |id| json!({"is": "climate", "climate": id}),
        fields: &[
            One("climate", "Climate", From::Climates, false),
            Flag("not", "Anywhere else"),
        ],
        rolls: false,
    },
    Kind {
        tag: "place",
        title: "A place",
        needs: Some(From::Places),
        blank: |id| json!({"is": "place", "place": id}),
        fields: &[
            One("place", "Place", From::Places, false),
            Flag("not", "Anywhere else"),
        ],
        rolls: false,
    },
    Kind {
        tag: "item",
        title: "An item",
        needs: Some(From::Items),
        blank: |id| json!({"is": "item", "item": id}),
        fields: &[
            One("item", "Item", From::Items, false),
            Flag("worn", "Must be equipped"),
            Flag("not", "Must not have it"),
        ],
        rolls: false,
    },
    Kind {
        tag: "tag",
        title: "Something tagged",
        needs: Some(From::Tags),
        blank: |id| json!({"is": "tag", "tag": id}),
        fields: &[
            One("tag", "Tag", From::Tags, false),
            Flag("worn", "Must be equipped"),
            Flag("not", "Must not have it"),
        ],
        rolls: false,
    },
    Kind {
        tag: "reward",
        title: "A reward",
        needs: Some(From::Rewards),
        blank: |id| json!({"is": "reward", "reward": id}),
        fields: &[
            One("reward", "Reward", From::Rewards, false),
            Flag("not", "Must not have taken it"),
        ],
        rolls: false,
    },
    Kind {
        tag: "token",
        title: "Tokens",
        needs: Some(From::Tokens),
        blank: |id| json!({"is": "token", "token": id, "at_least": 1}),
        fields: &[
            One("token", "Token", From::Tokens, false),
            Number("at_least", "At least", 1, 99),
            Flag("not", "Must have fewer"),
        ],
        rolls: false,
    },
    Kind {
        tag: "foe",
        title: "A foe here",
        needs: None,
        blank: |_| json!({"is": "foe", "not": true}),
        fields: &[Flag("not", "Must be clear of foes")],
        rolls: false,
    },
];

const COST: &[Field] = &[
    One("resource", "Number", From::Resources, false),
    Number("amount", "Amount", 1, 999),
    Flag("refund", "Give it back when the check fails"),
    Kinds("when", "Only while", false),
];
fn blank_cost() -> Value {
    json!({"resource": "", "amount": 1})
}
const BOOST: &[Field] = &[
    One("resource", "Number", From::Resources, false),
    Number("max", "Spend up to", 1, 20),
    Number("adds", "Each point adds", -20, 20),
];
fn blank_boost() -> Value {
    json!({"resource": "", "max": 1, "adds": 1})
}
const CHECK: &[Field] = &[
    One(
        "uses",
        "Use a check from the Engine page",
        From::Actions,
        true,
    ),
    Settled("settled", "What the check asks, settled here"),
    Part("dice", "Roll these dice", blank_dice, DICE),
    Many("plus", "Add these numbers", From::Resources),
    Number("against", "Reach at least", -999, 999),
];
const AIMED_CHECK: &[Field] = &[
    One(
        "uses",
        "Use a check from the Engine page",
        From::Actions,
        true,
    ),
    Settled("settled", "What the check asks, settled here"),
    Part("dice", "Roll these dice", blank_dice, DICE),
    Many("plus", "Add these numbers", From::Resources),
    Number("against", "Reach at least", -999, 999),
    One("opposed", "Raised by the target's", From::Resources, true),
];
/// The foe rolls this with its own numbers, against the character it strikes.
const FOE_CHECK: &[Field] = &[
    One(
        "uses",
        "Use a check from the Engine page",
        From::Actions,
        true,
    ),
    Settled("settled", "What the check asks, settled here"),
    Part("dice", "Roll these dice", blank_dice, DICE),
    Many("plus", "Add the foe's", From::Resources),
    Number("against", "Reach at least", -999, 999),
    One(
        "opposed",
        "Raised by the character's",
        From::Resources,
        true,
    ),
];
fn blank_check() -> Value {
    json!({"dice": {"count": 1, "sides": 6}, "against": 4})
}
const PICK: &[Field] = &[
    Text("label", "Option name"),
    Kinds("gives", "What it gives", true),
];
fn blank_pick() -> Value {
    json!({"label": ""})
}
const BONUS: &[Field] = &[
    One("to", "Which roll (none is every roll)", From::Rolls, true),
    Number("by", "Raise by (below zero lowers)", -99, 99),
];
fn blank_bonus() -> Value {
    json!({"by": 1})
}
const SHARPER: &[(&str, &str)] = &[
    ("all", "All of the harm"),
    ("dice", "Only the dice"),
    ("most", "The dice, at their highest"),
];
const HARM: &[Field] = &[
    One("resource", "Number it harms", From::Resources, false),
    Number("amount", "Harm", 0, 999),
    Part("dice", "Roll for it", blank_dice, DICE),
    Flag("own", "Add the damage dice written on whoever strikes"),
    Outcome("from", "Add a number the check gives", "number"),
    Outcome("twice", "Doubled when the check gives", "boolean"),
    Outcome("times", "Multiplied by a number the check gives", "number"),
    Choice("sharper", "A harder blow makes more of", SHARPER),
    One(
        "less",
        "Less this number of whoever is struck, such as armour",
        From::Resources,
        true,
    ),
];
fn blank_harm() -> Value {
    json!({"resource": "", "amount": 1})
}

/// The fields every player deed shares.
macro_rules! deed {
    ($check:expr, $($extra:expr),* $(,)?) => {
        &[
            Text("label", "Name players see"),
            $($extra,)*
            Kinds("needs", "Needs", false),
            List("cost", "Costs", "+ Cost", blank_cost, COST),
            Part("check", "Roll a check", blank_check, $check),
            Part("boost", "Let the player spend to raise the roll", blank_boost, BOOST),
            Kinds("gives", "Always happens", true),
            Kinds("success", "On a success", true),
            Kinds("failure", "On a failure", true),
            List("choose", "The player picks one", "+ Option", blank_pick, PICK),
            Text("says", "Words shown at the table"),
            Flag("quiet", "Keep it out of sight until its needs are met"),
            Number("limit", "Times each character may do this (0 is no limit)", 0, 99),
        ]
    };
}

// It makes its own rows with the list above, so it comes after it.
#[path = "procedure_careers.rs"]
mod careers;
#[path = "procedure_powers.rs"]
mod powers;

const WAY: &[Field] = deed!(
    CHECK,
    One("to", "Leads to", From::Places, false),
    Flag("directed", "One way only"),
);
fn blank_way() -> Value {
    json!({"to": ""})
}
const PLACE: &[Field] = &[
    Text("name", "Name"),
    One("climate", "Climate", From::Climates, true),
    List("connections", "Ways out", "+ Way", blank_way, WAY),
    Kinds("enter", "On arrival", true),
    Amounts("holds", "This place opens with", From::PlaceNumbers),
];
const PLAIN: &[Field] = deed!(CHECK,);
const USED: &[Field] = deed!(AIMED_CHECK,);
fn blank_used() -> Value {
    json!({"label": "Use"})
}
const START: &[Field] = &[
    One(
        "who",
        "Who starts with it (none is everyone)",
        From::Party,
        true,
    ),
    Number("count", "How many", 1, 20),
    Flag("worn", "Equipped"),
];
fn blank_start() -> Value {
    json!({"count": 1})
}
const PART: &[Field] = &[
    Text("label", "Name"),
    Number("harm", "Extra harm here", -99, 99),
    Kinds("needs", "Can be aimed at when", false),
    Kinds("gives", "A blow here also", true),
];
fn blank_part() -> Value {
    json!({"label": "", "harm": 1})
}
/// The numbers a scenario writes on an enemy.
const ENEMY_NUMBERS: &[(&str, &str)] =
    &[("hp", "Hit points"), ("ac", "Armour"), ("to_hit", "To hit")];
/// The numbers a book reads from an enemy besides the usual three, each with
/// its name and the number used when the enemy has none.
pub(crate) fn enemy_numbers(doc: &Value) -> Vec<(String, String, i64)> {
    let mut found: Vec<(String, String, i64)> = Vec::new();
    for foe in rows_of(&doc["journeys"]["fight"]["foes"]) {
        for (resource, name) in foe["reads"].as_object().into_iter().flatten() {
            let Some(name) = name.as_str() else { continue };
            if ENEMY_NUMBERS.iter().any(|(id, _)| *id == name)
                || found.iter().any(|(id, _, _)| id == name)
            {
                continue;
            }
            let label = rows_of(&doc["resources"])
                .find(|row| row["id"] == json!(resource))
                .and_then(|row| row["label"].as_str())
                .map_or_else(|| pretty(name), str::to_string);
            let usual = foe["starts"][resource].as_i64().unwrap_or(0);
            found.push((name.to_string(), label, usual));
        }
    }
    found
}
const MOVE: &[Field] = &[
    Text("label", "Name"),
    Number("copies", "Copies in its deck", 1, 20),
    Part("check", "It must roll to land", blank_check, FOE_CHECK),
    Part("harm", "Harms someone", blank_harm, HARM),
    Kinds("gives", "What follows", true),
    Many("answers", "Only these defences answer it", From::Defences),
    Flag("answered", "Whoever is struck must choose a defence"),
];
fn blank_move() -> Value {
    json!({"label": "", "copies": 1})
}
const ROW: &[Field] = &[
    Number("from", "From", 0, 9999),
    Number("to", "To", 0, 9999),
    Text("label", "What it says"),
    Kinds("gives", "What it does", true),
];
fn blank_row() -> Value {
    json!({"from": 1, "to": 1, "label": ""})
}
const DEAL: &[Field] = &[
    One("from", "From", From::Piles, false),
    One("to", "To", From::Piles, false),
    Number("count", "Cards", 1, 20),
    Maybe("least", "Only with this many players or more", 1, 20),
    Maybe("most", "Only with this many players or fewer", 1, 20),
    One("variant", "Only in this variant", From::Variants, true),
];
fn blank_deal() -> Value {
    json!({"from": "", "to": "", "count": 1})
}

/// One list of the section.
struct Set {
    /// Its path under `journeys`.
    at: &'static str,
    topic: &'static str,
    title: &'static str,
    note: &'static str,
    add: &'static str,
    blank: fn() -> Value,
    fields: &'static [Field],
    /// Its effects and requirements may name a target.
    aims: bool,
    /// It happens without a player, so nothing in it rolls.
    alone: bool,
}

const SETS: &[Set] = &[
    scenes::ATTEMPTS,
    scenes::SCENES,
    lives::SPOTS,
    lives::INJURIES,
    lives::HEIRS,
    bonds::FACTIONS,
    bonds::BONDS,
    bonds::CLAIMS,
    bonds::DUES,
    careers::CAREERS,
    careers::ADVANCES,
    careers::STUDIES,
    powers::POWERS,
    powers::CRAFTS,
    Set {
        at: "rewards",
        topic: "growth",
        title: "Levels and rewards",
        note: "Say what must be reached, what it costs and what it gives. A limit of one makes it a level; a cost makes it a budget to spend.",
        add: "Name a level or reward",
        blank: || json!({"limit": 1}),
        fields: deed!(CHECK,),
        aims: false,
        alone: false,
    },
    Set {
        at: "topics",
        topic: "talk",
        title: "Topics",
        note: "A topic is offered while its person is there to hear it. It can cost something, ask for a roll and teach a fact.",
        add: "Name a topic",
        blank: || json!({}),
        fields: deed!(
            AIMED_CHECK,
            One("person", "Who it is said to", From::People, false)
        ),
        aims: true,
        alone: false,
    },
    Set {
        at: "doings",
        topic: "world",
        title: "Things to do",
        note: "Something that can be done at a place, or anywhere when you choose none. It can cost something, ask for a roll and change the story.",
        add: "Name something to do",
        blank: || json!({}),
        fields: deed!(CHECK, One("place", "Where", From::Places, true)),
        aims: false,
        alone: false,
    },
    Set {
        at: "climates",
        topic: "world",
        title: "Climates",
        note: "A climate can raise or lower rolls, and act on everyone in it as each turn ends.",
        add: "Name a climate",
        blank: || json!({}),
        fields: &[
            Text("label", "Name"),
            List("bonuses", "Rolls it changes", "+ Roll", blank_bonus, BONUS),
            Kinds("each_turn", "As each turn ends", true),
        ],
        aims: false,
        alone: true,
    },
    Set {
        at: "statuses",
        topic: "world",
        title: "Statuses",
        note: "A status sits on one character until its turns run out or something takes it away.",
        add: "Name a status",
        blank: || json!({}),
        fields: &[
            List("bonuses", "Rolls it changes", "+ Roll", blank_bonus, BONUS),
            Kinds("each_turn", "As each turn ends", true),
        ],
        aims: false,
        alone: true,
    },
    Set {
        at: "tokens",
        topic: "world",
        title: "Tokens",
        note: "Tokens count. Each one held changes rolls and acts as the turn ends.",
        add: "Name a token",
        blank: || json!({}),
        fields: &[
            Text("label", "Name"),
            List(
                "bonuses",
                "Rolls each one changes",
                "+ Roll",
                blank_bonus,
                BONUS,
            ),
            Kinds("each_turn", "Each one, as the turn ends", true),
            Number("fades", "Leave after each turn", 0, 99),
        ],
        aims: false,
        alone: true,
    },
    Set {
        at: "alarms",
        topic: "world",
        title: "When a clock fills",
        note: "Choose a clock and what happens when it reaches a segment.",
        add: "Name what happens",
        blank: || json!({"track": "", "at": 1}),
        fields: &[
            Text("label", "Name"),
            One("track", "Clock", From::Tracks, false),
            Number("at", "At segment", 1, 999),
            Kinds("gives", "What happens", true),
            Text("says", "Words shown at the table"),
            Flag("resets", "Empty the clock afterwards"),
        ],
        aims: false,
        alone: true,
    },
    Set {
        at: "beats",
        topic: "world",
        title: "Schedule",
        note: "Something that happens as turns pass, without a player choosing it.",
        add: "Name an event",
        blank: || json!({"turns": 1}),
        fields: &[
            Text("label", "Name"),
            Number("turns", "Every this many turns", 1, 999),
            Flag("once", "Only once, from that turn on"),
            Kinds("needs", "Only while", false),
            Kinds("gives", "What happens", true),
            Text("says", "Words shown at the table"),
        ],
        aims: false,
        alone: true,
    },
    Set {
        at: "tables",
        topic: "world",
        title: "Roll tables",
        note: "Give every result of the dice a row. An effect elsewhere rolls on the table.",
        add: "Name a table",
        blank: || json!({"dice": {"count": 1, "sides": 6}, "rows": [{"from": 1, "to": 6, "label": ""}]}),
        fields: &[
            Text("label", "Name"),
            Part("dice", "Dice", blank_dice, DICE),
            List("rows", "Rows", "+ Row", blank_row, ROW),
        ],
        aims: false,
        alone: true,
    },
    Set {
        at: "slots",
        topic: "kit",
        title: "Places to wear things",
        note: "Hands, head, belt. An item fills as much of a place as its size.",
        add: "Name a place to wear things",
        blank: || json!({"holds": 1}),
        fields: &[
            Text("label", "Name"),
            Number("holds", "Holds", 1, 20),
            Flag("swaps", "Equipping puts away what was there"),
        ],
        aims: false,
        alone: false,
    },
    Set {
        at: "items",
        topic: "kit",
        title: "Items",
        note: "Say where an item is worn, what it grants while worn and what using it does. Its name and art stay in the Kit.",
        add: "Name an item",
        blank: || json!({"size": 1}),
        fields: &[
            Text("label", "Name"),
            One("slot", "Worn on (none is only carried)", From::Slots, true),
            Number("size", "Room it takes", 1, 20),
            Many("tags", "Tags a requirement can ask for", From::Tags),
            Many("grants", "Actions its wearer may take", From::Actions),
            List(
                "bonuses",
                "Rolls it changes while worn",
                "+ Roll",
                blank_bonus,
                BONUS,
            ),
            Number("charges", "Uses in each one (0 never runs out)", 0, 99),
            Part("used", "It can be used", blank_used, USED),
            List(
                "starts",
                "Who starts with it",
                "+ Start",
                blank_start,
                START,
            ),
            Flag("gift", "Can be handed to another character"),
        ],
        aims: true,
        alone: false,
    },
    Set {
        at: "fight/attacks",
        topic: "fight",
        title: "Attacks",
        note: "An attack is offered against a foe who is here. With a weapon, only its wearer may make it.",
        add: "Name an attack",
        blank: || json!({"harm": {"resource": "", "amount": 1}}),
        fields: deed!(
            AIMED_CHECK,
            One("weapon", "Weapon (none is bare hands)", From::Items, true),
            Part("harm", "Harm", blank_harm, HARM),
            Flag("aims", "The attacker may choose a part"),
            Choice("answered", "The foe struck moves at once", ANSWERED),
        ),
        aims: true,
        alone: false,
    },
    Set {
        at: "fight/defences",
        topic: "fight",
        title: "Defences",
        note: "When a foe strikes, its target may answer with one of these or take the blow.",
        add: "Name a defence",
        blank: || json!({"lessens": 1}),
        fields: deed!(
            AIMED_CHECK,
            Number("lessens", "Harm it takes off", 0, 999),
            Flag("avoids", "Stops the blow and all that follows it"),
            Part("harm", "Harm back to whoever struck", blank_harm, HARM),
        ),
        aims: true,
        alone: false,
    },
    Set {
        at: "fight/foes",
        topic: "fight",
        title: "Foes",
        note: "Give a foe its numbers and a deck of moves. It plays one move each turn before the turn can end.",
        add: "Name a foe",
        blank: || json!({"starts": {}, "health": ""}),
        fields: &[
            Text("label", "Name"),
            Flag(
                "others",
                "Stands for every enemy without an entry of its own",
            ),
            One("health", "Down when this runs out", From::Resources, false),
            Amounts("starts", "Starts with", From::Resources),
            Named(
                "reads",
                "Opens at the enemy's own",
                From::Resources,
                ENEMY_NUMBERS,
            ),
            List("moves", "Moves", "+ Move", blank_move, MOVE),
            List("parts", "Parts to aim at", "+ Part", blank_part, PART),
            Kinds("falls", "When it falls", true),
        ],
        aims: true,
        alone: false,
    },
    Set {
        at: "cards/draws",
        topic: "cards",
        title: "Draw",
        note: "Move cards from the top of one pile to another.",
        add: "Name a draw",
        blank: || json!({"from": "", "to": "", "count": 1}),
        fields: deed!(
            CHECK,
            One("from", "From", From::Piles, false),
            One("to", "To", From::Piles, false),
            Number("count", "Cards", 1, 20),
        ),
        aims: false,
        alone: false,
    },
    Set {
        at: "cards/plays",
        topic: "cards",
        title: "Play a card",
        note: "What one card does when its owner plays it.",
        add: "Name a card action",
        blank: || json!({"card": "", "from": "", "to": ""}),
        fields: deed!(
            CHECK,
            One("card", "Card", From::Cards, false),
            One("from", "From", From::Piles, false),
            One("to", "Then goes to", From::Piles, false),
        ),
        aims: false,
        alone: false,
    },
    Set {
        at: "cards/markets",
        topic: "cards",
        title: "Market",
        note: "Cards on show, each with a price. A card with no price cannot be bought.",
        add: "Name a market",
        blank: || json!({"from": "", "to": "", "pays": "", "prices": {}}),
        fields: deed!(
            CHECK,
            One("from", "Cards on show", From::Piles, false),
            One("to", "A bought card goes to", From::Piles, false),
            One("pays", "Paid with", From::Resources, false),
            Amounts("prices", "Prices", From::Cards),
            One("refill", "Refilled from", From::Piles, true),
        ),
        aims: false,
        alone: false,
    },
    Set {
        at: "cards/commits",
        topic: "cards",
        title: "Commit cards",
        note: "The player puts cards behind a test. Their symbols are its strength, and an opponent's pile can answer.",
        add: "Name a test",
        blank: || json!({"from": "", "to": "", "icon": "", "most": 1, "against": 1}),
        fields: deed!(
            CHECK,
            One("from", "Cards come from", From::Piles, false),
            One("to", "Then go to", From::Piles, false),
            One("icon", "Symbol that counts", From::Symbols, false),
            Number("most", "Up to this many cards", 1, 20),
            Number("against", "Strength to beat", 0, 999),
            One(
                "opposes",
                "Raised by the target's cards in",
                From::Piles,
                true
            ),
            Flag("tie_wins", "Equal strength succeeds"),
        ),
        aims: true,
        alone: false,
    },
    Set {
        at: "cards/passes",
        topic: "cards",
        title: "Hand over a card",
        note: "One player gives another a card of their choice.",
        add: "Name a hand-over",
        blank: || json!({"from": "", "to": ""}),
        fields: deed!(
            CHECK,
            One("from", "From", From::Piles, false),
            One("to", "To", From::Piles, false),
        ),
        aims: true,
        alone: false,
    },
    Set {
        at: "cards/triggers",
        topic: "cards",
        title: "When a card arrives",
        note: "Something that happens as a card enters a pile, however it got there.",
        add: "Name what happens",
        blank: || json!({"enters": ""}),
        fields: &[
            Text("label", "Name"),
            One("card", "Card (none is any card)", From::Cards, true),
            One("enters", "Enters", From::Piles, false),
            Kinds("gives", "What happens", true),
        ],
        aims: false,
        alone: true,
    },
];

const CARD_TABLE: &[Field] = &[
    Many("shuffled", "Shuffled before play", From::Piles),
    Many("face_down", "Face down, even to its owner", From::Piles),
    List("deals", "Opening deal", "+ Deal", blank_deal, DEAL),
    Amounts("capacity", "Most cards a pile holds", From::Piles),
    Pairs("reshuffle", "When empty, reshuffle from", From::Piles),
];

const DEFEAT: &[Field] = &[Part(
    "defeat",
    "The game is lost when a number runs out for every character",
    blank_defeat,
    &[
        One("resource", "Number", From::Resources, false),
        Text("says", "Words shown at the table"),
    ],
)];
fn blank_defeat() -> Value {
    json!({"resource": ""})
}

const TOPICS: &[(&str, &str)] = &[
    ("turns", "Setup and turns"),
    ("boards", "Boards"),
    ("teams", "Teams and roles"),
    ("scoring", "Scoring"),
    ("changes", "Changing values"),
    ("travel", "Travel"),
    ("growth", "Growth"),
    ("talk", "Talk"),
    ("scenes", "Scenes"),
    ("world", "World"),
    ("kit", "Kit"),
    ("fight", "Fight"),
    ("lives", "Injuries"),
    ("bonds", "Bonds"),
    ("careers", "Careers"),
    ("powers", "Powers"),
    ("cards", "Card play"),
    ("tricks", "Tricks"),
    ("groups", "Groups"),
    ("deals", "Deals"),
    ("try", "Try it"),
];

fn topic(s: &Studio) -> String {
    let picked = focus(s, TOPIC);
    if TOPICS.iter().any(|(id, _)| *id == picked) {
        picked
    } else {
        "travel".into()
    }
}

fn focus(s: &Studio, key: &str) -> String {
    s.drafts
        .get(key)
        .map(|d| d.text.clone())
        .unwrap_or_default()
}

/// The adventure whose own rules are open, instead of a rulebook's.
fn story(s: &Studio) -> Option<&Scenario> {
    (s.surface == Surface::Board && s.section == Section::Rules)
        .then(|| s.open_scenario())
        .flatten()
}

fn rulebook(s: &Studio) -> Option<&Book> {
    match story(s) {
        Some(scene) => s.books.iter().find(|book| book.id == scene.ruleset),
        None => s.open_book_doc(),
    }
}

fn editable(s: &Studio) -> bool {
    if story(s).is_some() {
        s.scenario_editable()
    } else {
        s.book_editable()
    }
}

/// What the rules read of an adventure, with the edits not saved yet.
fn telling(scene: &Scenario) -> Value {
    let enemies = |threat: &Threat| {
        serde_json::from_str::<Value>(&threat.enemies).unwrap_or_else(|_| json!([]))
    };
    let rows = |list: Vec<Value>| Value::Array(list);
    json!({
        "play": if scene.play.is_null() { json!({}) } else { scene.play.clone() },
        "facts": rows(scene.facts.iter().map(|row| json!({"id": row.id, "text": row.text})).collect()),
        "objectives": rows(scene.aims.iter().map(|row| json!({"name": row.name})).collect()),
        "locations": rows(scene.places.iter().map(|row| json!({"id": row.id, "name": row.name,
            "features": row.features.iter().map(|row| json!({"id": row.id, "name": row.name})).collect::<Vec<_>>()})).collect()),
        "items": rows(scene.items.iter().map(|row| json!({"id": row.id, "name": row.name})).collect()),
        "encounters": rows(scene.threats.iter().map(|row| json!({"id": row.id, "name": row.name, "enemies": enemies(row)})).collect()),
        "npcs": rows(scene.people.iter().map(|row| json!({"id": row.id, "name": row.name})).collect()),
    })
}

/// The document as it is saved, with the World and Kit pages read in. An
/// adventure's own rules are joined to its rulebook's, as they are at a table.
fn document(s: &Studio) -> Value {
    if let Some(scene) = story(s) {
        let mut doc = json!({"version": 1, "procedures": []});
        if let Some(book) = rulebook(s) {
            if let Some(held) = book.mechanics.get("procedures") {
                let kit =
                    json!({"items": book.kit.table("items"), "enemies": book.kit.table("enemies")});
                doc = journeys::gather(held, &book.world, &kit).unwrap_or_else(|_| held.clone());
            }
        }
        return journeys::bring(&doc, &telling(scene)).unwrap_or(doc);
    }
    let doc = Value::Object(document_map(s));
    let Some(book) = s.open_book_doc() else {
        return doc;
    };
    let kit = json!({"items": book.kit.table("items"), "enemies": book.kit.table("enemies")});
    journeys::gather(&doc, &s.world_view(), &kit).unwrap_or(doc)
}

/// The value at a path. `world/places/…` is the World page's own record.
fn read(s: &Studio, path: &str) -> Value {
    if path.starts_with("world/") {
        let world = json!({"world": s.world_view()});
        return world
            .pointer(&format!("/{path}"))
            .cloned()
            .unwrap_or_default();
    }
    if let Some(scene) = story(s) {
        return scene
            .play
            .pointer(&format!("/{}", own_path(path)))
            .cloned()
            .unwrap_or_default();
    }
    Value::Object(document_map(s))
        .pointer(&format!("/{path}"))
        .cloned()
        .unwrap_or_default()
}

/// An adventure keeps its lists without the `journeys` a rulebook puts them in.
fn own_path(path: &str) -> &str {
    path.strip_prefix("journeys/").unwrap_or(path)
}

/// Put a value at a path, making what holds it. `None` takes it out.
fn put(node: &mut Value, path: &[&str], value: Option<Value>) {
    let Some((first, rest)) = path.split_first() else {
        *node = value.unwrap_or_default();
        return;
    };
    if let Some(rows) = node.as_array_mut() {
        let Ok(index) = first.parse::<usize>() else {
            return;
        };
        if rest.is_empty() {
            match value {
                Some(value) if index < rows.len() => rows[index] = value,
                Some(value) => rows.push(value),
                None if index < rows.len() => {
                    rows.remove(index);
                }
                None => {}
            }
        } else if let Some(row) = rows.get_mut(index) {
            put(row, rest, value);
        }
        return;
    }
    if !node.is_object() {
        *node = json!({});
    }
    let Some(map) = node.as_object_mut() else {
        return;
    };
    if rest.is_empty() {
        match value {
            Some(value) => {
                map.insert((*first).into(), value);
            }
            None => {
                map.remove(*first);
            }
        }
        return;
    }
    let child = map.entry(*first).or_insert_with(|| {
        // The next step says whether this holds a list or named parts.
        if rest[0].parse::<usize>().is_ok() {
            json!([])
        } else {
            json!({})
        }
    });
    put(child, rest, value);
}

fn write(s: &mut Studio, path: &str, value: Option<Value>) {
    if !editable(s) {
        return;
    }
    // Answers belong to the check they settle, and none settled is no record.
    let asked = path
        .rsplit_once('/')
        .filter(|(all, _)| all.ends_with("/settled"));
    let value = value.filter(|value| asked.is_none() || *value != json!(""));
    if let Some(check) = path.strip_suffix("/uses") {
        let held = read(s, check);
        if !held["settled"].is_null() && Some(&held["uses"]) != value.as_ref() {
            write(s, &format!("{check}/settled"), None);
        }
    } else if let (None, Some((all, name))) = (&value, asked) {
        let held = read(s, all);
        if held
            .as_object()
            .is_none_or(|row| row.keys().all(|key| key == name))
        {
            if !held.is_null() {
                write(s, all, None);
            }
            return;
        }
    }
    if story(s).is_some() {
        if let Some(scene) = s.open_scenario_mut() {
            let steps: Vec<&str> = own_path(path).split('/').collect();
            put(&mut scene.play, &steps, value);
            s.dirty = true;
        }
        return;
    }
    let steps: Vec<&str> = path.split('/').collect();
    if let ["world", "places", id, field, rest @ ..] = steps.as_slice() {
        let mut held = read(s, &format!("world/places/{id}/{field}"));
        if !rest.is_empty() && held.is_null() && rest[0].parse::<usize>().is_ok() {
            held = json!([]);
        }
        put(&mut held, rest, value);
        s.world_row_set("places", id, field, held);
        return;
    }
    let mut doc = Value::Object(document_map(s));
    put(&mut doc, &steps, value);
    if !matches!(
        steps[0],
        "turns"
            | "boards"
            | "scoring"
            | "linked"
            | "setup"
            | "table"
            | "tricks"
            | "groups"
            | "climbs"
            | "layouts"
    ) {
        doc["journeys"]["version"] = json!(journeys::VERSION);
    }
    if let Some(map) = doc.as_object_mut() {
        // Places come from the World page each time, so none are kept here.
        if let Some(section) = map.get_mut("journeys").and_then(Value::as_object_mut) {
            section.remove("places");
        }
        map.entry("procedures").or_insert_with(|| json!([]));
        save_document(s, std::mem::take(map));
    }
}

/// A list grew, shrank or moved, so what was being typed belongs elsewhere.
fn rewrite(s: &mut Studio, path: &str, value: Option<Value>) {
    write(s, path, value);
    s.drafts.retain(|key, _| !key.starts_with("@play-text:"));
}

fn named(rows: &Value) -> Vec<(String, String)> {
    let label = |row: &Value, id: &str| {
        row["label"]
            .as_str()
            .or_else(|| row["name"].as_str())
            .filter(|text| !text.is_empty())
            .unwrap_or(id)
            .to_string()
    };
    match rows {
        Value::Array(rows) => rows
            .iter()
            .filter_map(|row| {
                row["id"]
                    .as_str()
                    .map(|id| (id.to_string(), label(row, id)))
            })
            .collect(),
        Value::Object(rows) => rows
            .iter()
            .map(|(id, row)| (id.clone(), label(row, id)))
            .collect(),
        _ => Vec::new(),
    }
}

fn more(list: &mut Vec<(String, String)>, rows: Vec<(String, String)>) {
    for row in rows {
        if !list.iter().any(|(id, _)| *id == row.0) {
            list.push(row);
        }
    }
}

fn options(s: &Studio, doc: &Value, from: From) -> Vec<(String, String)> {
    let play = &doc["journeys"];
    match from {
        From::Resources => named(&doc["resources"]),
        From::Tags => {
            let mut list = Vec::new();
            for tag in rows_of(&play["items"]).flat_map(|row| rows_of(&row["tags"])) {
                let tag = tag.as_str().unwrap_or("").to_string();
                more(&mut list, vec![(tag.clone(), tag)]);
            }
            list
        }
        From::PlaceNumbers => named(&json!(
            rows_of(&doc["resources"])
                .filter(|row| row["owner"] == "location")
                .collect::<Vec<_>>()
        )),
        From::Tracks => named(&doc["tracks"]),
        From::Facts => named(&doc["facts"]),
        From::Variants => enedi_core::setup::variants(doc),
        From::Statuses => named(&doc["conditions"]),
        From::Climates if story(s).is_some() => named(&play["climates"]),
        From::Climates => {
            let mut list = named(&s.world_view()["climates"]);
            more(&mut list, named(&play["climates"]));
            list
        }
        From::Places if story(s).is_some() => named(&play["places"]),
        From::Places => named(&s.world_view()["places"]),
        From::Aims => rows_of(&play["aims"])
            .filter_map(|row| row.as_str())
            .map(|name| (name.to_string(), name.to_string()))
            .collect(),
        From::Foes => named(&play["fight"]["foes"]),
        From::Features => named(&play["features"]),
        From::Encounters => named(&play["encounters"]),
        From::Cast => named(&play["people"]),
        From::Items => named(&play["items"]),
        From::Said => scenes::said(doc),
        From::Spots => named(&play["spots"]),
        From::Injuries => named(&play["injuries"]),
        From::Lives if play["body"].is_object() => vec![("body".into(), "Dying".into())],
        From::Lives => Vec::new(),
        From::Handed => lives::handed(doc),
        From::Bonds => named(&play["bonds"]),
        From::Careers => named(&play["careers"]),
        From::Advances => named(&play["advances"]),
        From::Studies => named(&play["studies"]),
        From::Powers => named(&play["powers"]),
        From::Mixed => powers::mixed(play),
        From::Factions => named(&play["factions"]),
        From::Abouts => bonds::abouts(play),
        From::Rewards => named(&play["rewards"]),
        From::Tokens => named(&play["tokens"]),
        From::Actions => named(&doc["procedures"]),
        From::Tables => named(&play["tables"]),
        From::Slots => named(&play["slots"]),
        From::Defences => named(&play["fight"]["defences"]),
        From::Cards => piles::card_options(doc),
        From::Symbols => piles::icon_options(doc),
        From::Piles => rows_of(&doc["zones"])
            .map(|row| {
                let id = row["id"].as_str().unwrap_or("");
                (id.to_string(), piles::pile_name(doc, id).to_string())
            })
            .collect(),
        From::People => {
            let mut list: Vec<(String, String)> = Vec::new();
            if let Some(scene) = story(s) {
                let people = scene.people.iter();
                list.extend(people.map(|row| (row.id.clone(), row.name.clone())));
                for foe in rows_of(&telling(scene)["encounters"])
                    .flat_map(|fight| rows_of(&fight["enemies"]).collect::<Vec<_>>())
                {
                    more(&mut list, named(&json!([foe])));
                }
                return list;
            }
            for story in &s.scenarios {
                if Some(&story.ruleset) == s.book.as_ref() {
                    let people = story.people.iter();
                    more(
                        &mut list,
                        people
                            .map(|row| (row.id.clone(), row.name.clone()))
                            .collect(),
                    );
                }
            }
            more(
                &mut list,
                rows_of(&play["topics"])
                    .filter_map(|row| row["person"].as_str())
                    .filter(|id| !id.is_empty())
                    .map(|id| (id.to_string(), pretty(id)))
                    .collect(),
            );
            list
        }
        From::Rolls => rolls(doc),
        From::Party if story(s).is_some() => story(s)
            .into_iter()
            .flat_map(|scene| &scene.sheets)
            .map(|row| (row.id.clone(), row.name.clone()))
            .collect(),
        From::Party => s
            .open_book_doc()
            .map(|book| named(&Value::Array(book.characters.clone())))
            .unwrap_or_default(),
    }
}

fn rows_of(value: &Value) -> impl Iterator<Item = &Value> {
    value.as_array().into_iter().flatten()
}

/// Where an author goes to make the first one.
fn home(from: From) -> &'static str {
    match from {
        From::Resources => "No numbers yet. Add one on the Tracks tab.",
        From::Tags => "No tags yet. Name one here.",
        From::PlaceNumbers => {
            "No number is kept by each place. Set one's scope to Each place on the Tracks tab."
        }
        From::Tracks => "No clocks yet. Add a track on the Tracks tab.",
        From::Facts => "No facts yet. Add one on the Tracks tab.",
        From::Statuses => "No statuses yet. Name one under World.",
        From::Variants => "No variants yet. Add one under Setup and turns.",
        From::Climates => "No climates yet. Name one under World.",
        From::Places => "No places yet. Name one under Travel.",
        From::Items => "No items yet. Name one under Kit.",
        From::Spots => "No places on the body yet. Name one under Injuries.",
        From::Injuries => "No injuries yet. Name one under Injuries.",
        From::Lives => "Nobody can die yet. Switch it on under Injuries.",
        From::Handed => "Characters have nothing of their own yet.",
        From::Careers => "No careers yet. Name one under Careers.",
        From::Advances => "No advances yet. Name one under Careers.",
        From::Studies => "Nothing to get better at yet. Name it under Careers.",
        From::Powers => "No powers yet. Name one under Powers.",
        From::Mixed => "No options yet. Add one to a part.",
        From::Bonds => "No bonds yet. Name one under Bonds.",
        From::Factions => "No factions yet. Name one under Bonds.",
        From::Abouts => {
            "No factions yet. Name one under Bonds, or write this in an adventure with people."
        }
        From::Said => "No scenes yet. Name one under Scenes.",
        From::Rewards => "No rewards yet. Name one under Growth.",
        From::Tokens => "No tokens yet. Name one under World.",
        From::Actions => "No actions yet. Add one on the Engine page.",
        From::Piles => "No piles yet. Add one on the Piles tab.",
        From::Cards => "No cards yet. Add one on the Cards tab.",
        From::Symbols => "No symbols yet. Put one on a card on the Cards tab.",
        From::Tables => "No roll tables yet. Name one under World.",
        From::Slots => "No places to wear things yet. Name one above.",
        From::People => "Name who it is said to.",
        From::Party => "Characters are added on the Characters page.",
        From::Rolls => "Nothing rolls yet. This raises every roll.",
        From::Defences => "No defences yet. Name one above.",
        From::Aims => "An adventure names its aims on its Flow tab.",
        From::Foes => "No foes yet. Name one under Fight.",
        From::Features => "Add something to a place on the adventure's Places tab.",
        From::Encounters => "Add an encounter to the adventure first.",
        From::Cast => "Add someone to the adventure first.",
    }
}

#[derive(Clone, Copy)]
struct Site {
    aims: bool,
    alone: bool,
}

/// Control keys follow the path, so each control can be named and found.
fn key_of(path: &str) -> String {
    format!("play-{}", path.replace('/', "-"))
}

fn typed(s: &Studio, k: &Kit, path: &str, label: &str, value: &str) -> El {
    let draft = format!("@play-text:{}:{path}", s.book.as_deref().unwrap_or(""));
    let start = TextEdit::new(value);
    let edit = s.drafts.get(&draft).unwrap_or(&start);
    let (edit_key, commit_key, first) = (draft.clone(), draft, value.to_string());
    let at = path.to_string();
    rune_kit::Field::new()
        .label(label)
        .control(
            rune_kit::TextInput::new(edit)
                .label(label)
                .width(None)
                .on_edit(move |s: &mut Studio| {
                    if !s.drafts.contains_key(&edit_key) {
                        s.drafts.insert(edit_key.clone(), TextEdit::new(&first));
                    }
                    s.draft_mut(&edit_key)
                })
                .on_change(move |s: &mut Studio, _| {
                    let text = focus(s, &commit_key);
                    write(s, &at, Some(json!(text)));
                })
                .build(k)
                .key(key_of(path)),
        )
        .build(k)
}

fn chips(
    k: &Kit,
    path: &str,
    label: &str,
    list: &[(String, String)],
    chosen: &[String],
    empty: &str,
    pick: impl Fn(&mut Studio, &str) + Clone + 'static,
) -> El {
    // A choice whose record was removed stays in view, so it can be changed.
    let mut list = list.to_vec();
    for id in chosen {
        if !id.is_empty() && !list.iter().any(|(have, _)| have == id) {
            list.push((id.clone(), format!("{} (removed)", pretty(id))));
        }
    }
    if list.is_empty() {
        return col()
            .w_full()
            .gap(4.0)
            .child(paper::label(k, label))
            .child(paper::support(k, empty));
    }
    pickers::choice_chips(k, label, &key_of(path), &list, chosen, pick)
}

fn field(
    s: &Studio,
    k: &Kit,
    doc: &Value,
    path: &str,
    held: &Value,
    spec: &Field,
    site: Site,
) -> El {
    let at = |key: &str| format!("{path}/{key}");
    match spec {
        Text(key, label) => typed(s, k, &at(key), label, held[key].as_str().unwrap_or("")),
        Number(key, label, low, high) | Maybe(key, label, low, high) => {
            let empty = matches!(spec, Maybe(..));
            // What the rules use when nothing is saved.
            let unset = match *key {
                "count" | "copies" | "size" | "holds" | "adds" => 1,
                _ => 0,
            };
            let value = held[key].as_i64().or((!empty).then_some(unset));
            let to = at(key);
            pickers::number_opt(
                k,
                s,
                &key_of(&at(key)),
                label,
                value,
                *low..=*high,
                empty,
                move |s, value| write(s, &to, value.map(|value| json!(value))),
            )
        }
        Flag(key, label) => {
            let (to, on) = (at(key), held[key] == true);
            pickers::switch(k, label, &key_of(&at(key)), on, move |s| {
                write(s, &to, (!on).then_some(json!(true)));
            })
        }
        One(key, label, from, optional) => {
            let to = at(key);
            let now = held[key].as_str().unwrap_or("").to_string();
            let mut list = options(s, doc, *from);
            if *key == "uses" {
                // Only an action that decides something can settle a check.
                list.retain(|(id, _)| {
                    rows_of(&doc["procedures"])
                        .filter(|row| row["id"] == **id)
                        .any(|row| rows_of(&row["outputs"]).any(|out| out["name"] == "success"))
                });
            }
            let optional = *optional;
            let chosen = vec![now.clone()];
            let pick = {
                let to = to.clone();
                move |s: &mut Studio, id: &str| {
                    if id != now {
                        write(s, &to, Some(json!(id)));
                    } else if optional {
                        write(s, &to, None);
                    }
                }
            };
            let line = chips(k, &to, label, &list, &chosen, home(*from), pick);
            if *from != From::People {
                return line;
            }
            let add = format!("{}-new", key_of(&to));
            col().w_full().gap(8.0).child(line).child(pickers::add_row(
                k,
                s,
                &add,
                "Name someone from your story",
                move |s, name| write(s, &to, Some(json!(crate::model::slug(&name)))),
            ))
        }
        Many(key, label, from) => {
            let to = at(key);
            let now: Vec<String> = rows_of(&held[key])
                .filter_map(|row| row.as_str().map(str::to_string))
                .collect();
            let (have, more) = (now.clone(), now.clone());
            let again = to.clone();
            let line = chips(
                k,
                &at(key),
                label,
                &options(s, doc, *from),
                &now,
                home(*from),
                {
                    move |s, id| {
                        let mut next = have.clone();
                        if let Some(at) = next.iter().position(|one| one == id) {
                            next.remove(at);
                        } else {
                            next.push(id.into());
                        }
                        write(s, &to, Some(json!(next)));
                    }
                },
            );
            if *from != From::Tags {
                return line;
            }
            let add = format!("{}-new", key_of(&again));
            col().w_full().gap(8.0).child(line).child(pickers::add_row(
                k,
                s,
                &add,
                "Name a tag",
                move |s, name| {
                    let mut next = more.clone();
                    if !next.contains(&name) {
                        next.push(name);
                    }
                    write(s, &again, Some(json!(next)));
                },
            ))
        }
        Who => {
            let mut list = vec![
                ("self".to_string(), "This character".to_string()),
                ("party".to_string(), "Everyone".to_string()),
            ];
            if site.aims {
                list.push(("target".into(), "The target".into()));
            }
            let to = at("who");
            let now = vec![held["who"].as_str().unwrap_or("self").to_string()];
            chips(k, &at("who"), "Who", &list, &now, "", move |s, id| {
                write(s, &to, Some(json!(id)));
            })
        }
        Amounts(key, label, from) => {
            let mut body = col().w_full().gap(8.0).child(paper::label(k, label));
            let list = options(s, doc, *from);
            if list.is_empty() {
                return body.child(paper::support(k, home(*from)));
            }
            let mut line = row().w_full().gap(12.0).flex_wrap();
            for (id, name) in list {
                let to = format!("{}/{id}", at(key));
                line = line.child(pickers::number_opt(
                    k,
                    s,
                    &key_of(&to),
                    &name,
                    held[key][&id].as_i64(),
                    0..=999,
                    true,
                    {
                        let to = to.clone();
                        move |s, value| write(s, &to, value.map(|value| json!(value)))
                    },
                ));
            }
            body = body.child(line);
            body
        }
        Pairs(key, label, from) | Named(key, label, from, _) => {
            let list = options(s, doc, *from);
            let mut body = col().w_full().gap(8.0);
            for (id, name) in &list {
                let to = format!("{}/{id}", at(key));
                let now = held[key][id].as_str().unwrap_or("").to_string();
                let others: Vec<(String, String)> = match spec {
                    // A number of the book's own is written on the enemy under the name it has here.
                    Named(_, _, _, fixed) => fixed
                        .iter()
                        .filter(|(one, _)| one != id)
                        .map(|(one, name)| (one.to_string(), name.to_string()))
                        .chain([(id.clone(), format!("Own number: {name}"))])
                        .collect(),
                    _ => list.iter().filter(|(one, _)| one != id).cloned().collect(),
                };
                let chosen = vec![now.clone()];
                let title = format!("{name}: {}", label.to_lowercase());
                body = body.child(chips(k, &to.clone(), &title, &others, &chosen, "", {
                    move |s, id| write(s, &to, (id != now).then(|| json!(id)))
                }));
            }
            body
        }
        Choice(key, label, fixed) => {
            let to = at(key);
            let list: Vec<(String, String)> = fixed
                .iter()
                .map(|(id, name)| (id.to_string(), name.to_string()))
                .collect();
            let usual = fixed[0].0;
            let now = held[key].as_str().unwrap_or(usual).to_string();
            chips(k, &at(key), label, &list, &[now], "", move |s, id| {
                write(s, &to, Some(json!(id)));
            })
        }
        Settled(key, label) => {
            let asked = questions(doc, &held["uses"]);
            if asked.is_empty() {
                return col();
            }
            let mut body = col().w_full().gap(8.0).child(paper::label(k, label));
            for (name, prompt, answers) in asked {
                let to = format!("{}/{name}", at(key));
                let now = held[key][&name].as_str().unwrap_or("").to_string();
                let Some(mut answers) = answers else {
                    // Answers read from a character are named as the sheet names them.
                    let label = format!("{prompt} (empty lets the player choose)");
                    body = body.child(typed(s, k, &to, &label, &now));
                    continue;
                };
                answers.insert(0, (String::new(), "The player chooses".into()));
                body = body.child(chips(
                    k,
                    &to.clone(),
                    &prompt,
                    &answers,
                    &[now],
                    "",
                    move |s, id| write(s, &to, (!id.is_empty()).then(|| json!(id))),
                ));
            }
            body
        }
        Outcome(key, label, kind) => {
            let to = at(key);
            let now = held[key].as_str().unwrap_or("").to_string();
            // The check is a neighbour of the harm it settles.
            let beside = path.rsplit_once('/').map_or("", |(beside, _)| beside);
            let uses = read(s, &format!("{beside}/check/uses"));
            let list: Vec<(String, String)> = rows_of(&doc["procedures"])
                .filter(|row| uses.is_string() && row["id"] == uses)
                .flat_map(|row| rows_of(&row["outputs"]))
                .filter(|row| row["type"] == *kind && row["name"] != "success")
                .filter_map(|row| row["name"].as_str())
                .map(|name| (name.to_string(), pretty(name)))
                .collect();
            if list.is_empty() && now.is_empty() {
                return col();
            }
            chips(
                k,
                &at(key),
                label,
                &list,
                &[now.clone()],
                "",
                move |s, id| {
                    write(s, &to, (id != now).then(|| json!(id)));
                },
            )
        }
        Input(key, label) => scenes::input(k, doc, at(key), label, held),
        Within(key, fields) => within(s, k, doc, &at(key), &held[key], fields, site),
        Part(key, label, blank, fields) => {
            let (to, on, blank) = (at(key), !held[key].is_null(), *blank);
            let mut body = col().w_full().gap(8.0).child(pickers::switch(
                k,
                label,
                &key_of(&at(key)),
                on,
                move |s| {
                    rewrite(s, &to, (!on).then(blank));
                },
            ));
            if on {
                body = body.child(within(s, k, doc, &at(key), &held[key], fields, site));
            }
            body
        }
        List(key, label, add, blank, fields) => {
            let mut body = col().w_full().gap(8.0).child(paper::label(k, label));
            let count = rows_of(&held[key]).count();
            for (index, held) in rows_of(&held[key]).enumerate() {
                let here = format!("{}/{index}", at(key));
                let title = held["label"]
                    .as_str()
                    .filter(|text| !text.is_empty())
                    .map(str::to_string)
                    .unwrap_or_else(|| format!("{} {}", add.trim_start_matches("+ "), index + 1));
                let mut card = pickers::card(k, &title, &format!("{}-card", key_of(&here)));
                for spec in *fields {
                    card = card.child(field(s, k, doc, &here, held, spec, site));
                }
                body = body.child(card.child(remove(k, &here, &title)));
            }
            let (list, blank) = (at(key), *blank);
            body.child(press(
                k,
                add,
                format!("{}-add", key_of(&at(key))),
                false,
                move |s| {
                    let mut entry = blank();
                    let named = [
                        "/choose", "/parts", "/moves", "/tests", "/levels", "/stakes", "/adds",
                        "/answers",
                    ];
                    if named.iter().any(|end| list.ends_with(end)) {
                        let taken: Vec<Value> =
                            read(s, &list).as_array().cloned().unwrap_or_default();
                        entry["id"] = json!(fresh(&taken, "option"));
                    }
                    if list.ends_with("/options") {
                        // They are named across parts, so no two are alike.
                        let taken = powers::taken(&document(s)["journeys"]);
                        entry["id"] = json!(fresh(&taken, "option"));
                    }
                    if let Some(first) = only_resource(s) {
                        if entry["resource"] == "" {
                            entry["resource"] = json!(first);
                        }
                    }
                    rewrite(s, &format!("{list}/{count}"), Some(entry));
                },
            ))
        }
        Kinds(key, label, effects) => kinds(s, k, doc, &at(key), label, &held[key], *effects, site),
    }
}

/// Every rule that rolls and can be raised, by the id it plays under.
/// What a check asks the player, by the name of the answer. The answers are
/// `None` where they come from the character's own sheet.
type Question = (String, String, Option<Vec<(String, String)>>);

fn questions(doc: &Value, uses: &Value) -> Vec<Question> {
    fn look(steps: &Value, out: &mut Vec<Question>) {
        for step in rows_of(steps) {
            let name = step["as"].as_str().unwrap_or("");
            if step["op"] == "choice" && !name.is_empty() && !out.iter().any(|row| row.0 == name) {
                let own = rows_of(&step["options"]).any(|row| !row["each"].is_null());
                let prompt = step["prompt"].as_str().unwrap_or(name).to_string();
                let answers = (!own).then(|| named(&step["options"]));
                if own || answers.as_ref().is_some_and(|rows| !rows.is_empty()) {
                    out.push((name.into(), prompt, answers));
                }
            }
            for key in ["then", "else", "steps"] {
                look(&step[key], out);
            }
        }
    }
    let mut out = Vec::new();
    for row in rows_of(&doc["procedures"]).filter(|row| uses.is_string() && row["id"] == *uses) {
        look(&row["steps"], &mut out);
    }
    out
}

fn rolls(doc: &Value) -> Vec<(String, String)> {
    let Ok(expanded) = journeys::expand(doc) else {
        return Vec::new();
    };
    rows_of(&expanded["procedures"])
        .filter(|row| row["player_action"] == true)
        .filter(|row| row["steps"].to_string().contains("\"roll\""))
        .filter_map(|row| Some((row["id"].as_str()?.into(), row["label"].as_str()?.into())))
        .collect()
}

/// With a single number to choose from, a new cost already names it.
fn only_resource(s: &Studio) -> Option<String> {
    let rows = named(&document(s)["resources"]);
    (rows.len() == 1).then(|| rows[0].0.clone())
}

fn fresh(taken: &[Value], stem: &str) -> String {
    let mut id = stem.to_string();
    let mut next = 2;
    while taken.iter().any(|row| row["id"] == *id) {
        id = format!("{stem}-{next}");
        next += 1;
    }
    id
}

/// The fields of a part, under the entry it belongs to.
fn within(
    s: &Studio,
    k: &Kit,
    doc: &Value,
    path: &str,
    held: &Value,
    fields: &'static [Field],
    site: Site,
) -> El {
    // A check from the Engine page brings its own dice and numbers.
    let borrowed = held["uses"].is_string();
    let shown = fields
        .iter()
        .filter(|spec| !borrowed || matches!(spec, One("uses", ..) | Settled(..)));
    shown.fold(nested(), |inner, spec| {
        inner.child(field(s, k, doc, path, held, spec, site))
    })
}

fn nested() -> El {
    col()
        .w_full()
        .min_w(0.0)
        .gap(8.0)
        .pl(12.0)
        .border_sides([0.0, 0.0, 0.0, 2.0], shell::brass())
}

fn remove(k: &Kit, path: &str, title: &str) -> El {
    let at = path.to_string();
    press(
        k,
        &format!("Remove {title}"),
        format!("{}-delete", key_of(path)),
        false,
        move |s| rewrite(s, &at, None),
    )
}

/// Effects and requirements. Each button adds one that already names a record.
#[allow(clippy::too_many_arguments)]
fn kinds(
    s: &Studio,
    k: &Kit,
    doc: &Value,
    path: &str,
    label: &str,
    held: &Value,
    effects: bool,
    site: Site,
) -> El {
    let (tag, known) = if effects {
        ("do", EFFECTS)
    } else {
        ("is", NEEDS)
    };
    // A condition on a cost is one requirement, not a list of them.
    let single = path.ends_with("/when");
    let rows: Vec<&Value> = if single {
        (!held.is_null()).then_some(held).into_iter().collect()
    } else {
        rows_of(held).collect()
    };
    let count = rows.len();
    let mut body = col().w_full().gap(8.0).child(paper::label(k, label));
    for (index, held) in rows.into_iter().enumerate() {
        let here = if single {
            path.to_string()
        } else {
            format!("{path}/{index}")
        };
        let Some(kind) = known.iter().find(|kind| held[tag] == kind.tag) else {
            continue;
        };
        let mut card = pickers::card(k, kind.title, &format!("{}-card", key_of(&here)));
        for spec in kind.fields {
            if site.alone && matches!(spec, Part("dice", ..)) {
                continue;
            }
            card = card.child(field(s, k, doc, &here, held, spec, site));
        }
        body = body.child(card.child(remove(k, &here, &kind.title.to_lowercase())));
    }
    if single && count > 0 {
        return body;
    }
    let mut line = row().w_full().gap(6.0).flex_wrap();
    let mut any = false;
    for kind in known {
        let first = match kind.needs {
            None => String::new(),
            Some(from) => match options(s, doc, from).into_iter().next() {
                Some((first, _)) => first,
                None => continue,
            },
        };
        if site.alone && kind.rolls {
            continue;
        }
        any = true;
        let to = if single {
            path.to_string()
        } else {
            format!("{path}/{count}")
        };
        let blank = kind.blank;
        line = line.child(press(
            k,
            &format!("+ {}", kind.title),
            format!("{}-add-{}", key_of(path), kind.tag),
            false,
            move |s| rewrite(s, &to, Some(blank(first.clone()))),
        ));
    }
    if any {
        body.child(line)
    } else {
        body.child(paper::support(
            k,
            "Add a number, clock or fact on the Tracks tab first.",
        ))
    }
}

fn problems(s: &Studio) -> Vec<Diagnostic> {
    let doc = document(s);
    if doc["journeys"].is_null() {
        return Vec::new();
    }
    journeys::diagnose(&doc)
}

/// What the compiler page says about this section: its faults, or its actions.
pub(crate) fn compiled(s: &Studio) -> Result<Vec<(String, String)>, Vec<Diagnostic>> {
    let found = problems(s);
    if !found.is_empty() {
        return Err(found);
    }
    let expanded = journeys::expand(&document(s)).unwrap_or_default();
    Ok(rows_of(&expanded["procedures"])
        .filter(|row| row.get("journey").is_some() && row["player_action"] == true)
        .filter_map(|row| Some((row["id"].as_str()?.into(), row["label"].as_str()?.into())))
        .collect())
}

/// The topic and open row a problem belongs to.
fn owner(doc: &Value, problem: &str) -> Option<(&'static str, String)> {
    let steps: Vec<&str> = problem.split('.').collect();
    let rest = steps.strip_prefix(&["journeys"])?;
    match rest {
        ["places", index, ..] => {
            let id = doc["journeys"]["places"][index.parse::<usize>().ok()?]["id"].as_str()?;
            Some(("travel", format!("world/places/{id}")))
        }
        ["travel", ..] => Some(("travel", String::new())),
        _ => {
            let path = rest.join("/");
            let set = SETS
                .iter()
                .find(|set| path == set.at || path.starts_with(&format!("{}/", set.at)));
            match set {
                Some(set) => {
                    let index = path[set.at.len()..]
                        .trim_start_matches('/')
                        .split('/')
                        .next()?;
                    Some((set.topic, format!("journeys/{}/{index}", set.at)))
                }
                None if rest[0] == "cards" => Some(("cards", String::new())),
                None if rest[0] == "fight" => Some(("fight", String::new())),
                None => None,
            }
        }
    }
}

/// Where a joined entry was written. An adventure holds only its own.
fn own_row(s: &Studio, doc: &Value, path: String) -> Option<String> {
    if story(s).is_none() {
        return Some(path);
    }
    let (list, _) = path.rsplit_once('/')?;
    let id = &doc.pointer(&format!("/{path}"))?["id"];
    let at = rows_of(&read(s, list)).position(|row| row["id"] == *id)?;
    Some(format!("{list}/{at}"))
}

fn problem_list(s: &Studio, k: &Kit) -> El {
    let doc = document(s);
    let found = problems(s);
    if found.is_empty() {
        return col();
    }
    let mut body = col()
        .key("play-problems")
        .w_full()
        .gap(8.0)
        .child(paper::label(
            k,
            &format!(
                "{} to fix before this can be played",
                if found.len() == 1 {
                    "One thing".to_string()
                } else {
                    format!("{} things", found.len())
                }
            ),
        ));
    for (index, problem) in found.iter().enumerate().take(8) {
        let place = owner(&doc, &problem.path)
            .and_then(|(topic, path)| Some((topic, own_row(s, &doc, path)?)));
        let name = place
            .as_ref()
            .map(|(_, path)| title_at(s, path))
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| match story(s) {
                Some(_) => "Rulebook".into(),
                None => "Play".into(),
            });
        body = body.child(paper::entry(
            k,
            format!("play-problem-{index}"),
            "!",
            &format!("{name}: {}", problem.message),
            &problem.repair.to_string(),
            "Show",
            false,
            move |s| {
                if let Some((topic, path)) = &place {
                    remember(s, TOPIC, topic);
                    remember(s, OPEN_ROW, path);
                }
            },
        ));
    }
    body
}

fn title_at(s: &Studio, path: &str) -> String {
    if path.is_empty() {
        return String::new();
    }
    let row = read(s, path);
    let named = row["label"]
        .as_str()
        .or_else(|| row["name"].as_str())
        .filter(|text| !text.is_empty());
    match named {
        Some(name) => name.into(),
        None => {
            let id = row["id"].as_str().unwrap_or("");
            let doc = document(s);
            named_in(&doc["conditions"], id).unwrap_or_else(|| pretty(id))
        }
    }
}

fn named_in(rows: &Value, id: &str) -> Option<String> {
    named(rows)
        .into_iter()
        .find(|(have, _)| have == id)
        .map(|(_, name)| name)
}

fn open_row(
    s: &Studio,
    k: &Kit,
    doc: &Value,
    path: &str,
    fields: &'static [Field],
    site: Site,
) -> El {
    let held = read(s, path);
    let mut form = col()
        .w_full()
        .min_w(0.0)
        .gap(14.0)
        .padding(14.0)
        .key(format!("{}-form", key_of(path)));
    for spec in fields {
        form = form.child(field(s, k, doc, path, &held, spec, site));
    }
    let title = title_at(s, path);
    if path.starts_with("world/") {
        return form.child(remove_place(k, path, &title));
    }
    let at = path.to_string();
    form.child(press(
        k,
        &format!("Remove {title}"),
        format!("{}-delete", key_of(path)),
        false,
        move |s| {
            let status = at
                .starts_with("journeys/statuses/")
                .then(|| read(s, &at)["id"].as_str().map(str::to_string))
                .flatten();
            rewrite(s, &at, None);
            if let Some(id) = status {
                let rows = read(s, "conditions");
                let rest: Vec<&Value> = rows_of(&rows).filter(|row| row["id"] != *id).collect();
                write(s, "conditions", Some(json!(rest)));
            }
            remember(s, OPEN_ROW, "");
        },
    ))
}

fn remove_place(k: &Kit, path: &str, title: &str) -> El {
    let id = path.rsplit('/').next().unwrap_or("").to_string();
    press(
        k,
        &format!("Remove {title}"),
        format!("{}-delete", key_of(path)),
        false,
        move |s| {
            s.world_place_remove(&id);
            remember(s, OPEN_ROW, "");
        },
    )
}

/// What a closed entry says about itself.
fn line_of(doc: &Value, row: &Value) -> String {
    let mut parts = Vec::new();
    let number = |id: &Value| {
        let id = id.as_str().unwrap_or("");
        named_in(&doc["resources"], id).unwrap_or_else(|| pretty(id))
    };
    for cost in rows_of(&row["cost"]) {
        parts.push(format!(
            "Costs {} {}",
            cost["amount"],
            number(&cost["resource"])
        ));
    }
    for (key, one, many) in [
        ("needs", "requirement", "requirements"),
        ("connections", "way out", "ways out"),
        ("adds", "addition", "additions"),
        ("rows", "row", "rows"),
        ("moves", "move", "moves"),
        ("choose", "option", "options"),
        ("answers", "answer", "answers"),
    ] {
        match rows_of(&row[key]).count() {
            0 => {}
            1 => parts.push(format!("1 {one}")),
            count => parts.push(format!("{count} {many}")),
        }
    }
    if !row["check"].is_null() {
        parts.push("Rolls a check".into());
    }
    if parts.is_empty() {
        "Open to edit".into()
    } else {
        parts.join(" · ")
    }
}

fn toggle_row(path: String) -> impl Fn(&mut Studio) + 'static {
    move |s| {
        let next = if focus(s, OPEN_ROW) == path {
            ""
        } else {
            &path
        };
        remember(s, OPEN_ROW, next);
    }
}

fn set_section(s: &Studio, k: &Kit, doc: &Value, set: &'static Set) -> El {
    let base = format!("journeys/{}", set.at);
    let mut body = col()
        .w_full()
        .min_w(0.0)
        .gap(8.0)
        .key(format!("{}-set", key_of(&base)))
        .child(paper::section_title(k, set.title))
        .child(paper::support(k, set.note));
    if set.at == "fight/foes" && story(s).is_some() {
        body = body.child(paper::support(
            k,
            "Leave out whatever the rulebook already gives every enemy.",
        ));
    }
    let site = Site {
        aims: set.aims,
        alone: set.alone,
    };
    let rows = read(s, &base);
    for (index, held) in rows_of(&rows).enumerate() {
        let path = format!("{base}/{index}");
        let open = focus(s, OPEN_ROW) == path;
        body = body.child(paper::entry(
            k,
            key_of(&path),
            &(index + 1).to_string(),
            &title_at(s, &path),
            &line_of(doc, held),
            if open { "Close" } else { "Edit" },
            open,
            toggle_row(path.clone()),
        ));
        if open {
            body = body.child(open_row(s, k, doc, &path, set.fields, site));
        }
    }
    if !editable(s) {
        return body;
    }
    // Records that already exist on another page are offered by name.
    let found: Vec<(String, String)> = match set.at {
        "climates" => named(&s.world_view()["climates"]),
        "items" if story(s).is_some() => story(s)
            .into_iter()
            .flat_map(|scene| &scene.items)
            .map(|row| (row.id.clone(), row.name.clone()))
            .collect(),
        "fight/foes" if story(s).is_some() => story(s)
            .into_iter()
            .flat_map(|scene| &scene.threats)
            .filter_map(|threat| serde_json::from_str::<Value>(&threat.enemies).ok())
            .flat_map(|rows| named(&rows))
            .collect(),
        "items" => kit_names(s, "items"),
        "fight/foes" => kit_names(s, "enemies"),
        "statuses" => named(&doc["conditions"]),
        _ => Vec::new(),
    }
    .into_iter()
    .filter(|(id, _)| !rows_of(&rows).any(|row| row["id"] == **id))
    .collect();
    if !found.is_empty() {
        let mut line = row().w_full().gap(6.0).flex_wrap();
        for (id, name) in found {
            line = line.child(press(
                k,
                &format!("+ {name}"),
                format!("{}-bind-{id}", key_of(&base)),
                false,
                move |s| add_entry(s, set, &name, Some(&id)),
            ));
        }
        body = body.child(line);
    }
    body.child(pickers::add_row(
        k,
        s,
        &format!("{}-new", key_of(&base)),
        set.add,
        move |s, name| add_entry(s, set, &name, None),
    ))
}

fn kit_names(s: &Studio, kind: &str) -> Vec<(String, String)> {
    s.open_book_doc()
        .into_iter()
        .flat_map(|book| book.kit.table(kind))
        .map(|(id, row)| (id.clone(), row["name"].as_str().unwrap_or(&id).to_string()))
        .collect()
}

fn add_entry(s: &mut Studio, set: &'static Set, name: &str, bound: Option<&str>) {
    let base = format!("journeys/{}", set.at);
    let rows = read(s, &base).as_array().cloned().unwrap_or_default();
    let stem = bound.map_or_else(|| crate::model::slug(name), str::to_string);
    if stem.is_empty() {
        s.status = "Give this a name with at least one letter or number.".into();
        return;
    }
    let id = fresh(&rows, &stem);
    let mut entry = (set.blank)();
    entry["id"] = json!(id);
    if set.at == "statuses" {
        // A status is a condition with rules on it.
        let known = read(s, "conditions");
        if !rows_of(&known).any(|row| row["id"] == *id) {
            let at = format!("conditions/{}", rows_of(&known).count());
            write(s, &at, Some(json!({"id": id, "label": name.trim()})));
        }
    } else {
        entry["label"] = json!(name.trim());
    }
    let path = format!("{base}/{}", rows.len());
    rewrite(s, &path, Some(entry));
    remember(s, OPEN_ROW, &path);
}

fn travel(s: &Studio, k: &Kit, doc: &Value) -> El {
    let world = s.world_view();
    let places = named(&world["places"]);
    let on = !doc["journeys"]["travel"].is_null();
    let first = places.first().map(|(id, _)| id.clone());
    let mut body = col()
        .w_full()
        .min_w(0.0)
        .gap(10.0)
        .child(paper::section_title(k, "Places"))
        .child(paper::support(
            k,
            "Name the places, then the ways between them. A way can ask for something, cost something and roll.",
        ));
    if s.book_editable() && (on || first.is_some()) {
        body = body.child(pickers::switch(
            k,
            "Players travel between these places",
            "play-travel-on",
            on,
            move |s| {
                let next = (!on).then(|| json!({"start": first.clone().unwrap_or_default()}));
                rewrite(s, "journeys/travel", next);
            },
        ));
    }
    if on {
        let now = doc["journeys"]["travel"]["start"]
            .as_str()
            .unwrap_or("")
            .to_string();
        body = body.child(chips(
            k,
            "journeys/travel/start",
            "Everyone starts at",
            &places,
            &[now],
            "",
            |s, id| write(s, "journeys/travel/start", Some(json!(id))),
        ));
    }
    for (index, (id, name)) in places.iter().enumerate() {
        let path = format!("world/places/{id}");
        let open = focus(s, OPEN_ROW) == path;
        body = body.child(paper::entry(
            k,
            key_of(&path),
            &(index + 1).to_string(),
            name,
            &line_of(doc, &world["places"][id]),
            if open { "Close" } else { "Edit" },
            open,
            toggle_row(path.clone()),
        ));
        if open {
            let site = Site {
                aims: false,
                alone: false,
            };
            body = body.child(open_row(s, k, doc, &path, PLACE, site));
        }
    }
    if s.book_editable() {
        body = body.child(pickers::add_row(
            k,
            s,
            "play-place-new",
            "Name a place",
            |s, name| {
                if let Some(id) = s.world_place_add(&name) {
                    if read(s, "journeys/travel").is_null() {
                        write(s, "journeys/travel", Some(json!({"start": id})));
                    }
                    remember(s, OPEN_ROW, &format!("world/places/{id}"));
                }
            },
        ));
    }
    body
}

/// The kinds of rule an adventure can add to its rulebook's.
const OWN_TOPICS: &[&str] = &[
    "talk", "scenes", "kit", "fight", "lives", "bonds", "careers", "powers", "world", "growth",
];

fn own_topic(s: &Studio) -> String {
    let picked = focus(s, OWN_TOPIC);
    if OWN_TOPICS.contains(&picked.as_str()) {
        picked
    } else {
        OWN_TOPICS[0].into()
    }
}

/// An adventure's own talk, usable items, foes and events, on its board.
pub(crate) fn adventure(s: &Studio) -> El {
    let Some(scene) = story(s) else {
        return col();
    };
    let k = &shell::paper_kit();
    let doc = document(s);
    let open = own_topic(s);
    let name = |id: &str| {
        let found = TOPICS.iter().find(|(one, _)| *one == id);
        found.map_or("", |(_, name)| *name).to_string()
    };
    let book = rulebook(s).map_or(scene.ruleset.as_str(), |book| book.name.as_str());
    let mut body = col()
        .w_full()
        .min_w(0.0)
        .gap(16.0)
        .child(paper::support(
            k,
            &format!("These rules belong to this adventure and join those of {book} when it is played. An entry with the same name as the rulebook's takes its place."),
        ))
        .child(paper::option_pills(
            k,
            "play-topic",
            OWN_TOPICS
                .iter()
                .map(|id| (id.to_string(), name(id), *id == open))
                .collect(),
            |s, id| {
                remember(s, OWN_TOPIC, id);
                remember(s, OPEN_ROW, "");
            },
        ))
        .child(problem_list(s, k));
    let sets = SETS.iter().filter(|set| set.topic == open);
    // Attacks and defences are how the rulebook fights.
    for set in sets.filter(|set| !matches!(set.at, "fight/attacks" | "fight/defences")) {
        body = body.child(set_section(s, k, &doc, set).pt(12.0));
    }
    paper::page(
        k,
        "story-rules-scroll",
        "Adventure / Rules",
        &scene.title,
        body,
    )
}

pub(super) fn page(s: &Studio, k: &Kit) -> El {
    let doc = document(s);
    let open = topic(s);
    let mut body = col()
        .w_full()
        .min_w(0.0)
        .gap(16.0)
        .child(author::value_tabs(s, k))
        .child(paper::option_pills(
            k,
            "play-topic",
            TOPICS
                .iter()
                .map(|(id, name)| (id.to_string(), name.to_string(), *id == open))
                .collect(),
            |s, id| {
                remember(s, TOPIC, id);
                remember(s, OPEN_ROW, "");
            },
        ))
        .child(problem_list(s, k));
    if !s.book_editable() {
        body = body.child(paper::support(k, "Make a copy to edit these rules."));
    }
    if open == "try" {
        body = body.child(try_it(s, k, &doc));
    } else if open == "turns" {
        body = body.child(rounds::page(s, k, &doc));
    } else if open == "boards" {
        body = body.child(boards::page(s, k, &doc));
    } else if open == "scoring" {
        body = body
            .child(endings::page(s, k, &doc))
            .child(linked::section(s, k, &doc));
    } else if open == "teams" {
        body = body.child(teams::page(s, k));
    } else if open == "changes" {
        body = body.child(changes::page(s, k));
    } else if open == "tricks" {
        body = body.child(cards::page(s, k, &doc));
    } else if open == "groups" {
        body = body.child(cards::groups::page(s, k, &doc));
    } else if open == "deals" {
        body = body.child(cards::deals::page(s, k, &doc));
    } else if open == "travel" {
        body = body.child(travel(s, k, &doc));
    } else {
        if open == "cards" {
            let site = Site {
                aims: false,
                alone: true,
            };
            let held = read(s, "journeys/cards");
            body = body.child(paper::section_title(k, "The table"));
            for spec in CARD_TABLE {
                body = body.child(field(s, k, &doc, "journeys/cards", &held, spec, site));
            }
        }
        if open == "lives" {
            let site = Site {
                aims: false,
                alone: true,
            };
            let held = read(s, "journeys");
            body = body.child(field(s, k, &doc, "journeys", &held, &lives::DYING, site));
        }
        for set in SETS.iter().filter(|set| set.topic == open) {
            body = body.child(set_section(s, k, &doc, set).pt(12.0));
        }
        if open == "fight" {
            let site = Site {
                aims: false,
                alone: true,
            };
            let held = read(s, "journeys/fight");
            for spec in DEFEAT {
                body = body.child(field(s, k, &doc, "journeys/fight", &held, spec, site));
            }
        }
    }
    let title = TOPICS
        .iter()
        .find(|(id, _)| *id == open)
        .map_or("Play", |(_, name)| name);
    paper::page(k, "engine-play-scroll", "Engine values / Play", title, body)
}

pub(super) fn inspector(s: &Studio, k: &Kit) -> El {
    let doc = document(s);
    let mut side = col()
        .w_full()
        .min_w(0.0)
        .padding(16.0)
        .gap(10.0)
        .child(shell::kicker(k, "Play"))
        .child(paper::side_title(k, "What players can do"));
    let expanded = journeys::expand(&doc).unwrap_or_default();
    let mut any = false;
    for row in rows_of(&expanded["procedures"]) {
        if row.get("journey").is_none() {
            continue;
        }
        any = true;
        side = side.child(shell::prose(k, row["label"].as_str().unwrap_or("")));
    }
    if !any {
        side = side.child(shell::prose(
            k,
            "Nothing yet. Each entry you add here becomes an action at the table.",
        ));
    }
    shell::scrolling(side.child(follow(k, "play-open-try".into(), "Try it", |s| {
        remember(s, TOPIC, "try")
    })))
}

// --- Try it: the same executor, offers and deal as a live table ---

const TRY_SEED: &str = "@engine.play.seed";
const TRY_VARIANT: &str = "@engine.play.variant";
const TRY_SEAT: &str = "@engine.play.seat";
const TRY_TOLD: &str = "@engine.play.told";

fn try_key(s: &Studio) -> String {
    format!("@play-table:{}", s.book.as_deref().unwrap_or(""))
}

/// The open table, and whether the rules changed since it opened.
fn table(s: &Studio, doc: &Value) -> Option<(Desk, bool)> {
    let held: Value = serde_json::from_str(&focus(s, &try_key(s))).ok()?;
    let desk = serde_json::from_value(held["desk"].clone()).ok()?;
    Some((desk, held["rules"] != doc.to_string()))
}

fn keep_table(s: &mut Studio, rules: &str, desk: &Desk) {
    let key = try_key(s);
    remember(s, &key, &json!({"rules": rules, "desk": desk}).to_string());
}

fn cast(s: &Studio, doc: &Value) -> Vec<Person> {
    let person = |id: String, name: String, kind: &str, template: String| Person {
        numbers: Default::default(),
        damage: "1d6".into(),
        location: if kind == "pc" {
            // Every player starts where the Travel page says.
            String::new()
        } else {
            try_place(s, doc, &id)
        },
        id,
        name,
        kind: kind.into(),
        template,
    };
    let mut party = options(s, doc, From::Party);
    for (id, name) in [("player-one", "Player one"), ("player-two", "Player two")] {
        if party.len() < 2 {
            party.push((id.into(), name.into()));
        }
    }
    let mut out: Vec<Person> = party
        .into_iter()
        .map(|(id, name)| person(id, name, "pc", String::new()))
        .collect();
    for id in rows_of(&doc["journeys"]["topics"]).filter_map(|row| row["person"].as_str()) {
        if !id.is_empty() && !out.iter().any(|have| have.id == id) {
            let name = named_in(&json!(null), id).unwrap_or_else(|| pretty(id));
            out.push(person(id.into(), name, "npc", String::new()));
        }
    }
    for (id, name) in named(&doc["journeys"]["fight"]["foes"]) {
        out.push(person(format!("foe-{id}"), name, "enemy", id));
    }
    out
}

/// Where someone who is not a player stands in this trial. A story decides it in play.
fn try_place(s: &Studio, doc: &Value, id: &str) -> String {
    let start = &doc["journeys"]["travel"]["start"];
    let picked = focus(s, &format!("@engine.play.place.{id}"));
    if picked.is_empty() || start.is_null() || s.world_view()["places"][&picked].is_null() {
        start.as_str().unwrap_or("").into()
    } else {
        picked
    }
}

/// Piles as the table opens them, for a page that tries one written action.
/// Whoever acts there holds the hand of the character chosen to act.
pub(crate) fn dealt(s: &Studio, mut doc: Value) -> Value {
    let mut table = document(s);
    if let Some(table) = table.as_object_mut() {
        // Only the opening piles are read here, so another action that has no
        // number source yet does not matter.
        table.remove("binding_version");
    }
    let people = cast(s, &table);
    let picked = focus(s, "@try.actor");
    let actor = people
        .iter()
        .find(|row| row.kind == "pc" && (picked.is_empty() || row.id == picked))
        .map(|row| row.id.clone());
    if !table["journeys"]["cards"].is_null() {
        let opened = Desk::new(&table, people, "1").and_then(|desk| desk.dealt());
        if let Ok(opened) = opened {
            doc["zones"] = opened["zones"].clone();
        }
    }
    let Some(actor) = actor else {
        return doc;
    };
    for zone in doc["zones"].as_array_mut().into_iter().flatten() {
        let Some(starts) = zone.get_mut("starts").and_then(Value::as_object_mut) else {
            continue;
        };
        if let Some(hand) = starts.get(&actor).cloned() {
            for stand_in in ["actor", "table"] {
                starts.insert(stand_in.into(), hand.clone());
            }
        }
    }
    doc
}

fn start_table(s: &mut Studio) {
    let doc = document(s);
    let seed = focus(s, TRY_SEED);
    let seed = if seed.is_empty() { "1" } else { &seed };
    let picked = focus(s, TRY_VARIANT);
    // A variant taken out since is no longer one to play.
    let variant = enedi_core::setup::variants(&doc)
        .into_iter()
        .find(|(id, _)| *id == picked)
        .map_or(String::new(), |(id, _)| id);
    let opened = Desk::new(&doc, cast(s, &doc), seed).and_then(|desk| desk.set_up(&variant));
    match opened {
        Ok(desk) => {
            keep_table(s, &doc.to_string(), &desk);
            remember(s, TRY_TOLD, "");
        }
        Err(problem) => remember(s, TRY_TOLD, &problem),
    }
}

fn press_offer(s: &mut Studio, seat: &str, label: &str, action: &str, target: Option<&str>) {
    let written = format!("@engine.play.words.{action}");
    let words = s.drafts.get(&written).map(|line| line.text.clone());
    let words = words.unwrap_or_default();
    tell(s, label, &written, |desk| {
        desk.answer(seat, action, target, words.trim())
    });
}

/// Do something at the try-out table and say what came of it.
fn tell(
    s: &mut Studio,
    label: &str,
    written: &str,
    act: impl FnOnce(&mut Desk) -> Result<Told, String>,
) {
    let doc = document(s);
    let Some((mut desk, _)) = table(s, &doc) else {
        return;
    };
    let asked = desk.asking().is_some();
    let told = match act(&mut desk) {
        Ok(told) => {
            let mut lines = vec![label.to_string()];
            for faces in &told.rolls {
                let faces: Vec<String> = rows_of(faces)
                    .map(|face| {
                        face.as_str()
                            .map_or_else(|| face.to_string(), str::to_string)
                    })
                    .collect();
                lines.push(format!("Rolled {}", faces.join(", ")));
            }
            if let Some(success) = told.success {
                lines.push(if success { "Success" } else { "Failure" }.into());
            }
            lines.extend(told.says);
            if !told.waiting.is_empty() {
                lines.push("Choose how to go on.".into());
            }
            keep_table(s, &doc.to_string(), &desk);
            s.drafts.remove(written);
            lines.join("\n")
        }
        // The rules called it off after an answer, so its question is gone too.
        Err(reason) if asked && desk.asking().is_none() => {
            keep_table(s, &doc.to_string(), &desk);
            s.drafts.remove(written);
            format!("{label}\n{reason}.")
        }
        Err(reason) => format!("{label}\nRefused: {reason}. Nothing changed."),
    };
    remember(s, TRY_TOLD, &told);
}

fn try_it(s: &Studio, k: &Kit, doc: &Value) -> El {
    let mut body = col().w_full().min_w(0.0).gap(12.0).child(paper::support(
        k,
        "This table uses the rules, the deal and the refusals players get. Two tables with the same deal number and the same characters open on the same hands.",
    ));
    if !problems(s).is_empty() {
        return body.child(paper::lead(
            k,
            "Fix what is listed above, then open the table.",
        ));
    }
    let seed = focus(s, TRY_SEED).parse().unwrap_or(1);
    let open = table(s, doc);
    body = body.child(
        row()
            .w_full()
            .gap(12.0)
            .flex_wrap()
            .items_end()
            .child(pickers::number(
                k,
                s,
                "play-try-seed",
                "Deal number",
                seed,
                0..=999_999_999,
                |s, value| remember(s, TRY_SEED, &value.to_string()),
            ))
            .child(press(
                k,
                if open.is_some() {
                    "Start over"
                } else {
                    "Open the table"
                },
                "play-try-start",
                true,
                start_table,
            )),
    );
    let variants = enedi_core::setup::variants(doc);
    if !variants.is_empty() {
        let mut list = vec![(String::new(), "The plain game".to_string())];
        list.extend(variants);
        body = body.child(pickers::choice_chips(
            k,
            "Variant",
            "play-try-variant",
            &list,
            &[focus(s, TRY_VARIANT)],
            |s, id| {
                remember(s, TRY_VARIANT, id);
                if !focus(s, &try_key(s)).is_empty() {
                    start_table(s);
                }
            },
        ));
    }
    if !doc["journeys"]["travel"].is_null() {
        let places = named(&s.world_view()["places"]);
        for who in cast(s, doc).iter().filter(|who| who.kind != "pc") {
            let to = format!("@engine.play.place.{}", who.id);
            body = body.child(pickers::choice_chips(
                k,
                &format!("{} is at", who.name),
                &format!("play-try-place-{}", who.id),
                &places,
                std::slice::from_ref(&who.location),
                move |s, place| {
                    remember(s, &to, place);
                    if !focus(s, &try_key(s)).is_empty() {
                        start_table(s);
                    }
                },
            ));
        }
    }
    let told = focus(s, TRY_TOLD);
    let Some((desk, stale)) = open else {
        return if told.is_empty() {
            body
        } else {
            body.child(paper::lead(k, &told))
        };
    };
    if stale {
        return body.child(paper::lead(
            k,
            "The rules changed since this table opened. Start over to play them.",
        ));
    }
    let seats: Vec<&Person> = desk
        .people()
        .iter()
        .filter(|row| row.kind == "pc")
        .collect();
    let chosen = focus(s, TRY_SEAT);
    let asked = desk.asking().filter(|_| !desk.waits_for(&chosen));
    let picked = asked.map_or(chosen.clone(), str::to_string);
    let Some(seat) = seats
        .iter()
        .find(|row| row.id == picked)
        .or_else(|| seats.first())
    else {
        return body;
    };
    body = body.child(paper::option_pills(
        k,
        "play-try-seat",
        seats
            .iter()
            .map(|row| (row.id.clone(), row.name.clone(), row.id == seat.id))
            .collect(),
        |s, id| remember(s, TRY_SEAT, id),
    ));
    let panel = match desk.panel(&seat.id) {
        Ok(panel) => panel,
        Err(problem) => return body.child(paper::lead(k, &problem)),
    };
    if !told.is_empty() {
        let mut card = pickers::card(k, "What happened", "play-try-told");
        for line in told.lines() {
            card = card.child(paper::support(k, line));
        }
        body = body.child(card);
    }
    if let Some(card) = scenes::ruling(k, &desk) {
        body = body.child(card);
    }
    body = body.child(screen(k, &panel));
    for board in rows_of(&panel["boards"]) {
        let seat = seat.id.clone();
        let pick = move |s: &mut Studio, action: &str, label: &str| {
            press_offer(s, &seat, label, action, None)
        };
        body = body.child(crate::table_board::table(s, k, board, &panel, false, pick));
    }
    body = body.child(paper::section_title(k, &format!("{} can", seat.name)));
    for offer in rows_of(&panel["actions"]) {
        body = body.child(offer_row(s, k, &seat.id, offer));
    }
    body
}

fn offer_row(s: &Studio, k: &Kit, seat: &str, offer: &Value) -> El {
    let id = offer["id"].as_str().unwrap_or("").to_string();
    let label = offer["label"].as_str().unwrap_or("").to_string();
    let blocked = offer["blocked"].as_str().unwrap_or("");
    if offer["write"].is_i64() {
        let (seat, action, said) = (seat.to_string(), id.clone(), label.clone());
        let written = format!("@engine.play.words.{id}");
        return col()
            .w_full()
            .gap(6.0)
            .child(pickers::text_line(k, s, &written, &label, |_, _| {}))
            .child(press(
                k,
                "Send",
                format!("play-offer-{id}"),
                false,
                move |s| press_offer(s, &seat, &said, &action, None),
            ));
    }
    if offer["launch"].is_object() {
        let (seat, action, said) = (seat.to_string(), id.clone(), label.clone());
        let why = crate::pushing::unfinished(s, offer);
        let push = crate::pushing::answer(s, offer).to_string();
        let body = col()
            .w_full()
            .gap(6.0)
            .child(paper::lead(k, &label))
            .child(crate::pushing::panel(s, k, offer));
        if let Some(why) = why {
            return body.child(paper::support(k, &why));
        }
        return body.child(press(
            k,
            "Push",
            format!("play-offer-{id}"),
            false,
            move |s| {
                let written = format!("@engine.play.words.{action}");
                s.drafts.insert(written, rune::TextEdit::new(push.clone()));
                press_offer(s, &seat, &said, &action, None);
                s.drafts.remove(&crate::picking::draft_key(&action));
            },
        ));
    }
    if offer["sketch"].is_object() {
        let (seat, action, said) = (seat.to_string(), id.clone(), label.clone());
        let why = crate::drawing::unfinished(s, offer);
        let drawn = crate::drawing::answer(s, offer).to_string();
        let body = col()
            .w_full()
            .gap(6.0)
            .child(paper::lead(k, &label))
            .child(crate::drawing::panel(s, k, offer));
        if let Some(why) = why {
            return body.child(paper::support(k, &why));
        }
        return body.child(press(
            k,
            "Done drawing",
            format!("play-offer-{id}"),
            false,
            move |s| {
                let written = format!("@engine.play.words.{action}");
                s.drafts.insert(written, rune::TextEdit::new(drawn.clone()));
                press_offer(s, &seat, &said, &action, None);
                crate::drawing::clear(s, &action);
            },
        ));
    }
    if offer["pick"].is_object() {
        let (seat, action, said) = (seat.to_string(), id.clone(), label.clone());
        let why = crate::picking::unfinished(s, offer);
        let picked = Value::Array(crate::picking::picked(s, offer)).to_string();
        let mut body = col()
            .w_full()
            .gap(6.0)
            .child(paper::lead(k, &label))
            .child(crate::picking::panel(s, k, offer));
        if let Some(why) = why {
            return body.child(paper::support(k, &why));
        }
        body = body.child(press(
            k,
            "Done",
            format!("play-offer-{id}"),
            false,
            move |s| {
                // The table takes an answer as words. These say what was picked.
                let written = format!("@engine.play.words.{action}");
                s.drafts
                    .insert(written, rune::TextEdit::new(picked.clone()));
                press_offer(s, &seat, &said, &action, None);
                s.drafts.remove(&crate::picking::draft_key(&action));
            },
        ));
        return body;
    }
    let mut line = row().w_full().gap(8.0).flex_wrap().items_center();
    let aimed = offer["target"] == "other";
    if !blocked.is_empty() || !aimed {
        let (seat, action, said) = (seat.to_string(), id.clone(), label.clone());
        line = line.child(press(
            k,
            &label,
            format!("play-offer-{id}"),
            false,
            move |s| press_offer(s, &seat, &said, &action, None),
        ));
    } else {
        for target in rows_of(&offer["targets"]) {
            let to = target["id"].as_str().unwrap_or("").to_string();
            let name = format!("{label}: {}", target["name"].as_str().unwrap_or(""));
            let (seat, action, said) = (seat.to_string(), id.clone(), name.clone());
            line = line.child(press(
                k,
                &name,
                format!("play-offer-{id}-{to}"),
                false,
                move |s| press_offer(s, &seat, &said, &action, Some(&to)),
            ));
        }
    }
    if blocked.is_empty() {
        line
    } else {
        col()
            .w_full()
            .gap(2.0)
            .child(line)
            .child(paper::support(k, blocked))
    }
}

fn screen(k: &Kit, panel: &Value) -> El {
    let mut lines: Vec<String> = Vec::new();
    lines.extend(panel["turn"]["says"].as_str().map(str::to_string));
    lines.extend(rows_of(&panel["signals"]).filter_map(|row| row.as_str().map(str::to_string)));
    lines.extend(crate::score_sheet::lines(&panel["score"]));
    lines.extend(crate::written_down::lines(&panel["written_down"]));
    lines.extend(rows_of(&panel["table"]).map(|row| crate::desk::place_line(row, &pretty)));
    let journey = &panel["journey"];
    if let Some(place) = journey["place"]["name"].as_str() {
        let climate = journey["climate"]["label"].as_str();
        lines.push(climate.map_or_else(|| place.into(), |climate| format!("{place}. {climate}.")));
    }
    let count = |row: &Value| format!("{} {}", row["label"].as_str().unwrap_or(""), row["current"]);
    lines.extend(rows_of(&panel["things"]).filter_map(|row| row.as_str().map(str::to_string)));
    for canvas in rows_of(&panel["drawings"]) {
        let label = canvas["label"].as_str().unwrap_or("Drawing");
        lines.push(format!(
            "{label}. {}",
            crate::drawing::lines(canvas).join(". ")
        ));
    }
    for board in rows_of(&panel["pushed"]) {
        let label = board["label"].as_str().unwrap_or("Board");
        lines.push(format!(
            "{label}. {}",
            crate::pushing::lines(board).join(", ")
        ));
    }
    for key in ["resources", "tracks"] {
        let row: Vec<String> = rows_of(&panel[key]).map(count).collect();
        if !row.is_empty() {
            lines.push(row.join(" · "));
        }
    }
    let list = |rows: &Value, show: &dyn Fn(&Value) -> String| -> Vec<String> {
        rows_of(rows).map(show).collect()
    };
    let items = list(&journey["items"], &|row| {
        let mut text = row["label"].as_str().unwrap_or("").to_string();
        if row["worn"] == true {
            text += " (equipped)";
        }
        text
    });
    let statuses = list(&journey["statuses"], &|row| {
        row.as_str().unwrap_or("").into()
    });
    let tokens = list(&journey["tokens"], &|row| {
        format!("{} {}", row["count"], row["label"].as_str().unwrap_or(""))
    });
    let foes = list(&journey["foes"], &|row| {
        let name = row["name"].as_str().unwrap_or("");
        if row["down"] == true {
            format!("{name} is down")
        } else {
            let health = &row["health"];
            // The author keeps this number from the table unless it is public.
            if health.is_null() {
                return name.to_string();
            }
            format!(
                "{name}: {} {}",
                health["current"],
                health["label"].as_str().unwrap_or("")
            )
        }
    });
    for (title, row) in [
        ("Carrying", items),
        ("Statuses", statuses),
        ("Tokens", tokens),
        ("Foes", foes),
    ] {
        if !row.is_empty() {
            lines.push(format!("{title}: {}", row.join(", ")));
        }
    }
    for (title, rows) in crate::story_lines::lines(journey) {
        if !rows.is_empty() {
            lines.push(title.to_string());
            lines.extend(rows);
        }
    }
    for pile in rows_of(&panel["zones"]) {
        let id = pile["id"].as_str().unwrap_or("");
        let name = pile["label"]
            .as_str()
            .map_or_else(|| pretty(id), str::to_string);
        let cards = list(&pile["cards"], &|card| {
            let name = card["label"].as_str().unwrap_or("");
            let by = card["by"].as_str();
            by.map_or_else(|| name.into(), |by| format!("{name} ({by})"))
        });
        let mut line = if cards.is_empty() {
            format!("{name}: {} cards", pile["count"])
        } else {
            format!(
                "{name}: {}",
                enedi_core::card_layouts::line(&pile["cards"], &cards)
            )
        };
        if let Some(says) = pile["says"].as_str() {
            line.push_str(&format!(" · {says}"));
        }
        lines.push(line);
    }
    let mut card = pickers::card(k, "What this seat sees", "play-try-screen");
    for line in lines {
        card = card.child(paper::support(k, &line));
    }
    card
}
