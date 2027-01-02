//! Travel, growth, talk, world, kit, fight and card play an author writes as
//! definitions instead of steps. [`expand`] turns each one into an ordinary
//! player procedure, so offers, costs, refusals, receipts, retries, reload and
//! replay are the ones every procedure already uses. Nothing here reads a
//! rule from a label, a name or a family.

mod bring;
pub(crate) mod chains;
mod check;
pub mod desk;
mod expand;
mod gather;
pub(crate) mod offer;
pub(crate) mod state;
mod words;

pub(crate) use bring::carries;
pub use bring::{bring, misshapen};
pub use check::diagnose;
pub(crate) use check::each_effect;
pub use expand::{expand, granted_procedures};
pub use gather::gather;
pub(crate) use state::card;
pub(crate) use words::{describe, effect, guard, label};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::cell::RefCell;
use std::collections::BTreeMap;
use std::rc::Rc;

pub const VERSION: i64 = 1;

fn one() -> i64 {
    1
}
fn is_false(value: &bool) -> bool {
    !*value
}
fn is_zero(value: &i64) -> bool {
    *value == 0
}

/// Who an effect lands on. In a clock, a schedule or an arrival nobody chose,
/// `self` is every seated character.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Who {
    #[default]
    #[serde(rename = "self")]
    Actor,
    Target,
    Party,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Dice {
    pub count: i64,
    pub sides: i64,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case", deny_unknown_fields)]
pub enum Effect {
    /// Add to a balance. Dice are rolled by the table and carry the sign of `by`.
    Change {
        resource: String,
        by: i64,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        dice: Option<Dice>,
        #[serde(default)]
        who: Who,
    },
    Clock {
        track: String,
        by: i64,
    },
    Learn {
        fact: String,
    },
    /// Hurts somebody. Without a place it is an injury of the whole body.
    Injure {
        injury: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        spot: String,
        #[serde(default)]
        who: Who,
    },
    /// Changes what somebody holds over somebody else, or ends it. Without a
    /// name it is between whoever acts and the target.
    Bond {
        bond: String,
        #[serde(default, skip_serializing_if = "is_zero")]
        by: i64,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        about: String,
        #[serde(default, skip_serializing_if = "is_false")]
        ends: bool,
        /// Who holds it.
        #[serde(default)]
        who: Who,
    },
    /// Counts what was just tried towards getting better at something. The
    /// difficulty is the check's own unless `at` says it.
    Mark {
        study: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        at: Option<i64>,
    },
    /// Somebody can use a power from now on, or can no longer.
    Teach {
        power: String,
        #[serde(default, skip_serializing_if = "is_false")]
        remove: bool,
        #[serde(default)]
        who: Who,
    },
    /// Begins a conflict, or moves one that they are in nearer either end.
    Conflict {
        conflict: String,
        #[serde(default, skip_serializing_if = "is_false")]
        begin: bool,
        #[serde(default, skip_serializing_if = "is_zero")]
        wins: i64,
        #[serde(default, skip_serializing_if = "is_zero")]
        loses: i64,
    },
    /// Moves a project on or back, stops it, or lets it go on.
    Project {
        project: String,
        #[serde(default, skip_serializing_if = "is_zero")]
        by: i64,
        #[serde(default, skip_serializing_if = "is_false")]
        halt: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        resume: bool,
    },
    /// The party gets time away, or comes back from it.
    Away {
        #[serde(default, skip_serializing_if = "is_false")]
        ends: bool,
    },
    /// Ends what somebody holds or gathers. `upon` ends what is held on them
    /// instead. Without a name it is every power.
    Break {
        #[serde(default, skip_serializing_if = "String::is_empty")]
        power: String,
        #[serde(default, skip_serializing_if = "is_false")]
        upon: bool,
        #[serde(default)]
        who: Who,
    },
    /// A career is over, without what leaving it gives.
    Dismiss {
        #[serde(default)]
        who: Who,
    },
    /// Somebody's life ends, whatever health they had.
    Die {
        #[serde(default)]
        who: Who,
    },
    Status {
        status: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        turns: Option<i64>,
        #[serde(default, skip_serializing_if = "is_false")]
        remove: bool,
        #[serde(default)]
        who: Who,
    },
    Go {
        place: String,
    },
    /// Everywhere, or only at one place.
    Climate {
        climate: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        place: String,
    },
    Gain {
        item: String,
        #[serde(default)]
        who: Who,
    },
    Lose {
        item: String,
        #[serde(default)]
        who: Who,
    },
    Grant {
        ability: String,
        /// Take away what an earlier grant gave.
        #[serde(default, skip_serializing_if = "is_false")]
        remove: bool,
    },
    Token {
        token: String,
        by: i64,
        #[serde(default)]
        who: Who,
    },
    Draw {
        from: String,
        to: String,
        #[serde(default = "one")]
        count: i64,
    },
    /// Roll on a table and apply the row the roll lands on.
    Table {
        table: String,
    },
    /// Set one of the adventure's aims, such as complete or failed.
    Aim {
        aim: String,
        status: String,
    },
    /// The foe stops fighting without falling. Without a name it is the one
    /// this is said or done to.
    Calm {
        #[serde(default, skip_serializing_if = "String::is_empty")]
        foe: String,
    },
    /// Something at a place is found or opened, with whatever lay behind it.
    Find {
        feature: String,
    },
    /// An encounter begins. Its foes stand at a place, or where this happens.
    Bring {
        fight: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        place: String,
    },
    /// Someone in the story goes to a place, or leaves it when none is named.
    Send {
        person: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        place: String,
    },
    /// The game is over, and this is how.
    End {
        outcome: String,
    },
}

/// What an aim can be set to.
pub const AIM_STATUSES: &[&str] = &["open", "in_progress", "complete", "failed", "abandoned"];

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "is", rename_all = "snake_case", deny_unknown_fields)]
pub enum Need {
    Resource {
        resource: String,
        at_least: i64,
        #[serde(default)]
        who: Who,
        #[serde(default, skip_serializing_if = "is_false")]
        not: bool,
    },
    Clock {
        track: String,
        at_least: i64,
        #[serde(default, skip_serializing_if = "is_false")]
        not: bool,
    },
    Fact {
        fact: String,
        #[serde(default, skip_serializing_if = "is_false")]
        not: bool,
    },
    Status {
        status: String,
        #[serde(default)]
        who: Who,
        #[serde(default, skip_serializing_if = "is_false")]
        not: bool,
    },
    Climate {
        climate: String,
        #[serde(default, skip_serializing_if = "is_false")]
        not: bool,
    },
    Place {
        place: String,
        #[serde(default, skip_serializing_if = "is_false")]
        not: bool,
    },
    Item {
        item: String,
        #[serde(default, skip_serializing_if = "is_false")]
        worn: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        not: bool,
    },
    /// Any item the author marked with this word.
    Tag {
        tag: String,
        #[serde(default, skip_serializing_if = "is_false")]
        worn: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        not: bool,
    },
    Reward {
        reward: String,
        #[serde(default, skip_serializing_if = "is_false")]
        not: bool,
    },
    Token {
        token: String,
        at_least: i64,
        #[serde(default, skip_serializing_if = "is_false")]
        not: bool,
    },
    /// Something a player added to the story has been agreed to. It is named by
    /// its scene and what was added, as `scene/addition`.
    Said {
        said: String,
        #[serde(default, skip_serializing_if = "is_false")]
        not: bool,
    },
    /// The character has this injury, or any, there or anywhere.
    Hurt {
        #[serde(default, skip_serializing_if = "String::is_empty")]
        injury: String,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        spot: String,
        #[serde(default, skip_serializing_if = "is_false")]
        not: bool,
    },
    /// Somebody holds this much over somebody else. Without a name it is the
    /// target, or anyone. The party's is all of theirs together.
    Bond {
        bond: String,
        at_least: i64,
        #[serde(default, skip_serializing_if = "String::is_empty")]
        about: String,
        #[serde(default)]
        who: Who,
        #[serde(default, skip_serializing_if = "is_false")]
        not: bool,
    },
    /// Somebody is in a career, or any, and has served so many good terms.
    Career {
        #[serde(default, skip_serializing_if = "String::is_empty")]
        career: String,
        #[serde(default, skip_serializing_if = "is_zero")]
        terms: i64,
        /// One they have left counts too.
        #[serde(default, skip_serializing_if = "is_false")]
        past: bool,
        #[serde(default, skip_serializing_if = "is_false")]
        not: bool,
    },
    /// Being in a conflict. Without a name any will do.
    Conflict {
        #[serde(default, skip_serializing_if = "String::is_empty")]
        conflict: String,
        #[serde(default, skip_serializing_if = "is_false")]
        not: bool,
    },
    Project {
        project: String,
        #[serde(default, skip_serializing_if = "is_false")]
        finished: bool,
        #[serde(default, skip_serializing_if = "is_zero")]
        at_least: i64,
        #[serde(default, skip_serializing_if = "is_false")]
        not: bool,
    },
    Away {
        #[serde(default, skip_serializing_if = "is_false")]
        not: bool,
    },
    /// How somebody stands with a power.
    Power {
        power: String,
        #[serde(default)]
        how: crate::powers::Stand,
        #[serde(default, skip_serializing_if = "is_false")]
        not: bool,
    },
    Advance {
        advance: String,
        #[serde(default, skip_serializing_if = "is_false")]
        not: bool,
    },
    /// A foe still stands beside whoever acts.
    Foe {
        #[serde(default, skip_serializing_if = "is_false")]
        not: bool,
    },
}

/// The number of foes still standing beside whoever acts, so a rule can tell a
/// fight from a quiet moment.
pub const FOES_NEAR: &str = "fight.foes";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Cost {
    pub resource: String,
    pub amount: i64,
    /// Paid only while this holds.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub when: Option<Need>,
    /// Given back when the check fails.
    #[serde(default, skip_serializing_if = "is_false")]
    pub refund: bool,
}

/// A spend the player sizes: nothing, up to `max`, never more than they hold.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Boost {
    pub resource: String,
    pub max: i64,
    /// Added to the check for each point spent.
    #[serde(default = "one")]
    pub adds: i64,
}

/// `uses` plays a check authored on the Engine page, so its dice, pools, kept
/// faces and symbols all apply. Without it, the dice here are summed.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Check {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub uses: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dice: Option<Dice>,
    /// Balances of the acting character added to the roll.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub plus: Vec<String>,
    pub against: i64,
    /// Questions of the check in `uses` that are settled here, by the name of
    /// the answer. The player is asked the rest.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub settled: BTreeMap<String, String>,
    /// A balance of the chosen target added to the number to reach.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub opposed: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Pick {
    pub id: String,
    pub label: String,
    pub gives: Vec<Effect>,
}

/// One thing a player can do: what it needs and costs, and what follows.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Deed {
    pub id: String,
    pub label: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub needs: Vec<Need>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub cost: Vec<Cost>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub boost: Option<Boost>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub check: Option<Check>,
    /// Happens whether or not a check succeeds.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub gives: Vec<Effect>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub success: Vec<Effect>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub failure: Vec<Effect>,
    /// The player picks one.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub choose: Vec<Pick>,
    /// Words the author wrote for the table to show.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub says: String,
    /// Not shown until its requirements hold, so it gives nothing away.
    #[serde(default, skip_serializing_if = "is_false")]
    pub quiet: bool,
    /// Times each character may do this. Zero is no limit.
    #[serde(skip_serializing_if = "is_zero")]
    pub limit: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Way {
    #[serde(flatten)]
    pub deed: Deed,
    pub to: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Place {
    pub id: String,
    pub name: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub climate: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub ways: Vec<Way>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub enter: Vec<Effect>,
    /// What a number each place keeps opens at here, when it is not the usual start.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub holds: BTreeMap<String, i64>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Travel {
    pub start: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Topic {
    #[serde(flatten)]
    pub deed: Deed,
    /// The story character this is said to. Never matched by name.
    pub person: String,
}

/// Something that can be done at a place, or anywhere when it names none.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Doing {
    #[serde(flatten)]
    pub deed: Deed,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub place: String,
}

/// Something an adventure has written, by its id and the name it shows.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Named {
    pub id: String,
    pub name: String,
}

/// Raises an authored number on every roll, or on one named rule.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Bonus {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub to: String,
    pub by: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Climate {
    pub id: String,
    pub label: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub bonuses: Vec<Bonus>,
    /// Applied to everyone here as each turn ends.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub each_turn: Vec<Effect>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Status {
    pub id: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub bonuses: Vec<Bonus>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub each_turn: Vec<Effect>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Token {
    pub id: String,
    pub label: String,
    /// Counted once for every token held.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub bonuses: Vec<Bonus>,
    /// Applied once for every token held as each turn ends.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub each_turn: Vec<Effect>,
    /// Tokens that leave after that.
    #[serde(skip_serializing_if = "is_zero")]
    pub fades: i64,
}

/// What happens when a clock fills.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Alarm {
    pub id: String,
    /// What the author calls it. Only Studio shows this.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub label: String,
    pub track: String,
    pub at: i64,
    pub gives: Vec<Effect>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub says: String,
    /// Empty the clock and let it fill again.
    #[serde(skip_serializing_if = "is_false")]
    pub resets: bool,
}

/// Something that happens as turns end, without a player choosing it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Beat {
    pub id: String,
    pub label: String,
    /// Every this many turns. With `once`, a single time, as soon as this many
    /// have passed and its needs hold.
    pub turns: i64,
    #[serde(skip_serializing_if = "is_false")]
    pub once: bool,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub needs: Vec<Need>,
    pub gives: Vec<Effect>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub says: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Row {
    pub from: i64,
    pub to: i64,
    pub label: String,
    pub gives: Vec<Effect>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Table {
    pub id: String,
    pub label: String,
    pub dice: Dice,
    pub rows: Vec<Row>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Slot {
    pub id: String,
    pub label: String,
    #[serde(default = "one")]
    pub holds: i64,
    /// Equipping into a full slot stows what is there.
    #[serde(skip_serializing_if = "is_false")]
    pub swaps: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Start {
    /// A character, or empty for every seated character.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub who: String,
    #[serde(default = "one")]
    pub count: i64,
    #[serde(skip_serializing_if = "is_false")]
    pub worn: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Item {
    pub id: String,
    pub label: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub slot: String,
    #[serde(default = "one")]
    pub size: i64,
    /// Words a requirement can ask for, whatever the item is.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tags: Vec<String>,
    /// Actions its wearer may take, and nobody else.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub grants: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub bonuses: Vec<Bonus>,
    /// Each copy counts its own.
    #[serde(skip_serializing_if = "is_zero")]
    pub charges: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub used: Option<Deed>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub starts: Vec<Start>,
    #[serde(skip_serializing_if = "is_false")]
    pub gift: bool,
}

/// Damage or any other harm, before a defence lessens it.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Harm {
    pub resource: String,
    pub amount: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub dice: Option<Dice>,
    /// Adds the damage dice written on whoever strikes, such as `1d6+2`.
    #[serde(skip_serializing_if = "is_false")]
    pub own: bool,
    /// Adds a number the check ends with, such as `effort`, so the check can
    /// work the harm out itself.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub from: String,
    /// Doubles the harm when the check ends with this result true, such as
    /// `critical`.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub twice: String,
    /// Multiplies the harm by a number the check ends with.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub times: String,
    /// What a harder blow makes more of.
    #[serde(skip_serializing_if = "Sharper::is_all")]
    pub sharper: Sharper,
    /// A balance of whoever is struck that is taken off, such as armour.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub less: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Sharper {
    #[default]
    All,
    /// Only what the dice show. What is added to them stays as it is.
    Dice,
    /// Every die counts as its highest face.
    Most,
}

impl Sharper {
    fn is_all(&self) -> bool {
        *self == Self::All
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Attack {
    #[serde(flatten)]
    pub deed: Deed,
    /// Offered only while this is equipped. Empty needs nothing in hand.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub weapon: String,
    pub harm: Harm,
    /// The attacker may pick one of the target's parts.
    #[serde(skip_serializing_if = "is_false")]
    pub aims: bool,
    /// Whether the foe struck makes a move at once. Foes that answer take no
    /// turn of their own.
    #[serde(skip_serializing_if = "Answer::is_never")]
    pub answered: Answer,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Answer {
    #[default]
    Never,
    /// Only a blow that lands is answered.
    Hit,
    Always,
}

impl Answer {
    fn is_never(&self) -> bool {
        *self == Self::Never
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Part {
    pub id: String,
    pub label: String,
    /// Added to the harm of a blow that lands here.
    pub harm: i64,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub needs: Vec<Need>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub gives: Vec<Effect>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Move {
    pub id: String,
    pub label: String,
    #[serde(default = "one")]
    pub copies: i64,
    /// The foe rolls this first, with its own numbers. A miss ends the move.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub check: Option<Check>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub harm: Option<Harm>,
    /// Follows when the blow is not avoided.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub gives: Vec<Effect>,
    /// Which defences answer it. Empty lets any defence answer.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub answers: Vec<String>,
    /// Whoever is struck answers it, and may not just take it.
    #[serde(skip_serializing_if = "is_false")]
    pub answered: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Foe {
    pub id: String,
    pub label: String,
    /// Stands for every enemy in a scenario that has no entry of its own.
    #[serde(skip_serializing_if = "is_false")]
    pub others: bool,
    pub starts: BTreeMap<String, i64>,
    /// Balances that open at a number written on the enemy itself, by the name
    /// it has there. `starts` is used when the enemy has no such number.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub reads: BTreeMap<String, String>,
    /// At this balance's minimum the foe is down.
    pub health: String,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<Part>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub moves: Vec<Move>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub falls: Vec<Effect>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Defence {
    #[serde(flatten)]
    pub deed: Deed,
    /// Taken off the harm.
    #[serde(skip_serializing_if = "is_zero")]
    pub lessens: i64,
    /// Stops the harm and everything that would follow it.
    #[serde(skip_serializing_if = "is_false")]
    pub avoids: bool,
    /// What whoever struck takes when the defence works.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub harm: Option<Harm>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Fight {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub attacks: Vec<Attack>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub defences: Vec<Defence>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub foes: Vec<Foe>,
    /// Shown on the action that lets a foe take its turn.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub turn_label: String,
    /// How the whole party loses. Empty lets play go on.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub defeat: Option<Defeat>,
}

/// The game ends when this balance has run out for every character.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Defeat {
    pub resource: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub says: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct DrawCards {
    #[serde(flatten)]
    pub deed: Deed,
    pub from: String,
    pub to: String,
    #[serde(default = "one")]
    pub count: i64,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct PlayCard {
    #[serde(flatten)]
    pub deed: Deed,
    pub card: String,
    pub from: String,
    pub to: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Market {
    #[serde(flatten)]
    pub deed: Deed,
    /// The pile on show, and where a bought card goes.
    pub from: String,
    pub to: String,
    pub pays: String,
    pub prices: BTreeMap<String, i64>,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub refill: String,
}

/// Cards put behind a test. Their icons are the strength.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Commit {
    #[serde(flatten)]
    pub deed: Deed,
    pub from: String,
    pub to: String,
    pub icon: String,
    pub most: i64,
    /// The strength to beat.
    pub against: i64,
    /// The chosen opponent's icons in this pile are added to it.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub opposes: String,
    /// Equal strength succeeds.
    #[serde(skip_serializing_if = "is_false")]
    pub tie_wins: bool,
}

/// Give a card to another seated character.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Pass {
    #[serde(flatten)]
    pub deed: Deed,
    pub from: String,
    pub to: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Trigger {
    pub id: String,
    /// What the author calls it. Only Studio shows this.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub label: String,
    /// A card, or empty for any card.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub card: String,
    /// The pile it has just entered.
    pub enters: String,
    pub gives: Vec<Effect>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Deal {
    pub from: String,
    pub to: String,
    #[serde(default = "one")]
    pub count: i64,
    /// Only with this many players or more, or this many or fewer.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub least: Option<i64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub most: Option<i64>,
    /// Only in this variant of the game.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub variant: String,
}

impl Deal {
    /// Whether a table with this many players, in this variant, makes the deal.
    pub(crate) fn applies(&self, players: usize, variant: &str) -> bool {
        let players = players as i64;
        self.least.is_none_or(|least| players >= least)
            && self.most.is_none_or(|most| players <= most)
            && (self.variant.is_empty() || self.variant == variant)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Cards {
    /// Piles put in a random order before the first deal.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub shuffled: Vec<String>,
    /// Cards each character opens with.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub deals: Vec<Deal>,
    /// The most cards a pile may hold.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub capacity: BTreeMap<String, i64>,
    /// When the first pile runs out, the second is shuffled into it.
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    pub reshuffle: BTreeMap<String, String>,
    /// Piles whose owner sees how many cards are there and not which.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub face_down: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub draws: Vec<DrawCards>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub plays: Vec<PlayCard>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub markets: Vec<Market>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub commits: Vec<Commit>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub passes: Vec<Pass>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub triggers: Vec<Trigger>,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Journeys {
    pub version: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub travel: Option<Travel>,
    /// Filled from the World page by [`gather`], so there is one place graph.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub places: Vec<Place>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub rewards: Vec<Deed>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub topics: Vec<Topic>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub doings: Vec<Doing>,
    /// What a player may try that nobody wrote a rule for.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub attempts: Vec<crate::scenes::Attempt>,
    /// What players may add to the story.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub scenes: Vec<crate::telling::Scene>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub climates: Vec<Climate>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub statuses: Vec<Status>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tokens: Vec<Token>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub alarms: Vec<Alarm>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub beats: Vec<Beat>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub tables: Vec<Table>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub slots: Vec<Slot>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub items: Vec<Item>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fight: Option<Fight>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cards: Option<Cards>,
    /// Where blows land, what they leave, and what happens as health runs out.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub spots: Vec<crate::body::Spot>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub injuries: Vec<crate::body::Injury>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub body: Option<crate::body::Body>,
    /// Who a player can go on as once their character is dead.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub heirs: Vec<crate::body::Heir>,
    /// What characters hold over one another, what it can be used for, and the
    /// rolls that call it in.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub bonds: Vec<crate::bonds::Bond>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub claims: Vec<crate::bonds::Claim>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub dues: Vec<crate::bonds::Due>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub factions: Vec<crate::bonds::Faction>,
    /// Life paths, what is bought in them, and what is learned by trying.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub careers: Vec<crate::careers::Career>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub advances: Vec<crate::careers::Advance>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub studies: Vec<crate::careers::Study>,
    /// Powers that are learned, made ready and held, and those that players
    /// put together.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub powers: Vec<crate::powers::Power>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub crafts: Vec<crate::crafts::Craft>,
    /// Conflicts that run over several turns.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub conflicts: Vec<crate::conflicts::Conflict>,
    /// Work that takes more than one sitting, and the time it is done in.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub projects: Vec<crate::projects::Project>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub time_away: Option<crate::projects::TimeAway>,
    /// The adventure's aims by name, filled by [`bring`] for its own rules.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub aims: Vec<String>,
    /// Its things to find and its encounters, filled the same way.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub features: Vec<Named>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub encounters: Vec<Named>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub people: Vec<Named>,
}

impl Fight {
    /// Whether foes strike back as they are struck, with no turn of their own.
    pub(crate) fn answers(&self) -> bool {
        self.attacks.iter().any(|row| !row.answered.is_never())
    }
}

impl Journeys {
    /// The section of a procedure document, or `None` for one that has none.
    pub fn of(doc: &Value) -> Result<Option<Self>, String> {
        match doc.get("journeys") {
            None | Some(Value::Null) => Ok(None),
            Some(section) => serde_json::from_value(section.clone())
                .map(Some)
                .map_err(|err| format!("journeys: {err}")),
        }
    }

    /// The same section, read once for all the questions asked about one table.
    /// A desk asks for every action it shows, and reading a whole adventure
    /// each time made one press take a third of a second.
    pub fn shared(doc: &Value) -> Result<Option<Rc<Self>>, String> {
        thread_local! {
            static LAST: RefCell<Option<(Value, Rc<Journeys>)>> = const { RefCell::new(None) };
        }
        let Some(section) = doc.get("journeys").filter(|section| !section.is_null()) else {
            return Ok(None);
        };
        LAST.with_borrow_mut(|last| {
            if let Some((read, book)) = last {
                if read == section {
                    return Ok(Some(book.clone()));
                }
            }
            let book = Self::of(doc)?.map(Rc::new);
            *last = book.clone().map(|book| (section.clone(), book));
            Ok(book)
        })
    }

    pub fn place(&self, id: &str) -> Option<&Place> {
        self.places.iter().find(|row| row.id == id)
    }
    pub fn item(&self, id: &str) -> Option<&Item> {
        self.items.iter().find(|row| row.id == id)
    }
    pub fn table(&self, id: &str) -> Option<&Table> {
        self.tables.iter().find(|row| row.id == id)
    }
    pub fn foe(&self, id: &str) -> Option<&Foe> {
        self.fight
            .iter()
            .flat_map(|fight| &fight.foes)
            .find(|row| row.id == id)
    }
}

pub fn blank() -> Value {
    json!({"version": VERSION})
}
