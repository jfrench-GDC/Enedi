//! What a table remembers about its journeys, and the one reading of a
//! requirement that offers and execution share.
use super::{Bonus, Foe, Item, Journeys, Need, Place, Who};
use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};

pub(crate) type State = Map<String, Value>;

/// Read access to a table, from an offer view or from the running executor.
pub(crate) trait Table {
    fn amount(&self, resource: &str, actor: &str) -> i64;
    fn clock(&self, track: &str, actor: &str) -> i64;
    fn knows(&self, fact: &str) -> bool;
    fn afflicted(&self, status: &str, actor: &str) -> bool;
    fn pile(&self, zone: &str, actor: &str) -> Vec<String>;
    fn state(&self) -> &State;
}

/// Where a derived action exists at all. Out of scope it is not offered, and
/// submitting it is refused.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Scope {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub person: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub worn: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stowed: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub charged: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub granted: Option<String>,
    /// A pile, and the card that must be in it. No card means any card.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub pile: Option<(String, String)>,
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub foe: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub limit: Option<(String, i64)>,
    /// An attempt that somebody has already ruled on here.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub ruled: Option<String>,
    /// A scene this character may add to now.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub speaks: Option<String>,
    /// Somebody here has this injury.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub tends: Option<String>,
    /// Somebody here is dying, or dead.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fallen: Option<bool>,
    /// Only for somebody who is dead. Everyone else has to be able to act.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub dead: bool,
    /// A career this character could take up, serve in or leave.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub joins: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub serves: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub leaves: Option<String>,
    /// An advance this character is offered.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub advances: Option<String>,
    /// What this character has to have marked enough attempts for.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub studies: Option<String>,
    /// What this character would do with a power, and which.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub power: Option<(String, String)>,
    /// What this character would do about a conflict: the part, the conflict
    /// and the move.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub conflict: Option<(String, String, String)>,
    /// What they would do about a project or time away, and which.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<(String, String)>,
    /// Nobody can do this while they are in the middle of a conflict.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub walks: bool,
    /// Working out a design, while there is room to keep one.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub works: bool,
    /// Something a bond lets this character ask of somebody.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub claims: Option<String>,
    /// A bond this character could still make with somebody.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub binds: Option<String>,
    /// Somebody in the party holds this bond.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub owes: Option<String>,
    /// A scene this character has added to.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub spoke: Option<String>,
}

/// The `journey` guard on a derived procedure.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub(crate) struct Guard {
    pub scope: Scope,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub needs: Vec<Need>,
    /// Out of reach, and not merely refused, until the needs hold.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub quiet: bool,
    /// An item that has to fit its slot, a market that must have something the
    /// buyer can pay for, and a pile that must have space.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub fits: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub market: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub space: Option<String>,
    /// A pile that must have something to draw, once its reshuffle is counted.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stock: Option<String>,
}

fn str_at<'a>(value: &'a Value, key: &str) -> &'a str {
    value.get(key).and_then(Value::as_str).unwrap_or("")
}

pub(crate) fn cast<'a>(state: &'a State, actor: &str) -> &'a Value {
    state
        .get("cast")
        .and_then(|rows| rows.get(actor))
        .unwrap_or(&Value::Null)
}

/// Everyone seated, in a stable order.
pub(crate) fn party(state: &State) -> Vec<String> {
    let mut ids: Vec<String> = state
        .get("cast")
        .and_then(Value::as_object)
        .into_iter()
        .flatten()
        .filter(|(_, row)| str_at(row, "kind") == "pc")
        .map(|(id, _)| id.clone())
        .collect();
    ids.sort();
    ids
}

/// True when a foe beside someone still able to act has yet to take its turn.
/// The dead cannot answer a foe, so nobody waits on one that only they face.
pub(crate) fn foe_waits(book: &Journeys, state: &State) -> bool {
    party(state)
        .iter()
        .filter(|actor| cast(state, actor).get("alive") != Some(&Value::Bool(false)))
        .filter(|actor| crate::body::stopped(state, actor).is_none())
        .any(|actor| ready_foe(book, state, actor).is_some())
}

/// The story's own location wins when it is a place on the map, so moving the
/// party in the story and travelling at the table cannot disagree.
pub(crate) fn place_of(book: &Journeys, state: &State, actor: &str) -> String {
    let story = str_at(cast(state, actor), "location").to_string();
    let Some(travel) = &book.travel else {
        return story;
    };
    if book.place(&story).is_some() {
        return story;
    }
    let kept = state
        .get("at")
        .and_then(|rows| rows.get(actor))
        .and_then(Value::as_str)
        .unwrap_or("");
    if book.place(kept).is_some() {
        return kept.to_string();
    }
    if str_at(cast(state, actor), "kind") == "pc" {
        return travel.start.clone();
    }
    story
}

/// Who keeps a balance: the character, the place they stand in, or the table.
/// Without a place graph there is one of each, as before.
pub(crate) fn keeper(
    book: Option<&Journeys>,
    state: Option<&State>,
    owner: &str,
    actor: &str,
) -> String {
    match (owner, book, state) {
        ("personal", ..) => actor.into(),
        ("location", Some(book), Some(state)) if book.travel.is_some() => {
            format!("place:{}", place_of(book, state, actor))
        }
        _ => owner.into(),
    }
}

pub(crate) fn here<'a>(book: &'a Journeys, state: &State, actor: &str) -> Option<&'a Place> {
    book.place(&place_of(book, state, actor))
}

/// A climate an effect has set holds until another replaces it: at the place it
/// was set for, or else everywhere.
pub(crate) fn climate_of(book: &Journeys, state: &State, actor: &str) -> String {
    state
        .get("weather")
        .and_then(|rows| rows.get(place_of(book, state, actor)))
        .or_else(|| state.get("climate"))
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
        .map(str::to_string)
        .or_else(|| here(book, state, actor).map(|place| place.climate.clone()))
        .unwrap_or_default()
}

pub(crate) fn copies<'a>(state: &'a State, actor: &'a str) -> impl Iterator<Item = &'a Value> {
    state
        .get("items")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(move |row| str_at(row, "owner") == actor)
}

pub(crate) fn worn(row: &Value) -> bool {
    row.get("worn") == Some(&Value::Bool(true))
}

pub(crate) fn charges(row: &Value) -> i64 {
    row.get("charges").and_then(Value::as_i64).unwrap_or(0)
}

pub(crate) fn tokens(state: &State, actor: &str, token: &str) -> i64 {
    state
        .get("tokens")
        .and_then(|rows| rows.get(actor))
        .and_then(|rows| rows.get(token))
        .and_then(Value::as_i64)
        .unwrap_or(0)
}

pub(crate) fn times(state: &State, actor: &str, deed: &str) -> i64 {
    state
        .get("done")
        .and_then(|rows| rows.get(actor))
        .and_then(|rows| rows.get(deed))
        .and_then(Value::as_i64)
        .unwrap_or(0)
}

pub(crate) fn round(state: &State) -> i64 {
    state.get("round").and_then(Value::as_i64).unwrap_or(0)
}

pub(crate) fn listed(state: &State, key: &str, item: &str) -> bool {
    state
        .get(key)
        .and_then(Value::as_array)
        .is_some_and(|rows| rows.iter().any(|row| row.as_str() == Some(item)))
}

/// The authored foe a story character plays, by its id or the Kit entry it came
/// from. Its display name is never read.
pub(crate) fn foe_of<'a>(book: &'a Journeys, state: &State, actor: &str) -> Option<&'a Foe> {
    let row = cast(state, actor);
    if str_at(row, "kind") == "pc" {
        return None;
    }
    book.foe(actor)
        .or_else(|| book.foe(str_at(row, "template")))
        .or_else(|| {
            let foes = &book.fight.as_ref()?.foes;
            let enemy = str_at(row, "kind") == "enemy";
            foes.iter().find(|foe| enemy && foe.others)
        })
}

/// The whole numbers and the damage dice written on a scenario's character,
/// with those it holds under names of the rulebook's own.
pub(crate) fn card(row: &Value) -> Value {
    let whole = |value: &Value| {
        let text = value.as_str().map(str::trim);
        value.as_i64().or_else(|| text?.parse().ok())
    };
    let own = row.get("numbers").and_then(Value::as_object);
    let numbers: Map<String, Value> = (own.into_iter().chain(row.as_object()))
        .flatten()
        .filter_map(|(name, value)| Some((name.clone(), json!(whole(value)?))))
        .collect();
    json!({"numbers": numbers, "damage": str_at(row, "damage")})
}

/// The dice in `2d6+1`. A bare number is harm with no dice.
pub(crate) fn damage_of(state: &State, actor: &str) -> Option<(i64, i64, i64)> {
    let text = str_at(cast(state, actor), "damage")
        .replace(' ', "")
        .to_lowercase();
    let at = text.rfind(['+', '-']).filter(|at| *at > 0);
    let (dice, plus) = match at {
        Some(at) => (
            &text[..at],
            text[at..].trim_start_matches('+').parse().ok()?,
        ),
        None => (text.as_str(), 0),
    };
    let Some((count, sides)) = dice.split_once('d') else {
        return Some((0, 6, dice.parse::<i64>().ok()?.checked_add(plus)?));
    };
    let count = if count.is_empty() {
        1
    } else {
        count.parse().ok()?
    };
    let sides = sides.parse().ok()?;
    ((1..=100).contains(&count) && (2..=1000).contains(&sides)).then_some((count, sides, plus))
}

pub(crate) fn is_down(state: &State, actor: &str) -> bool {
    listed(state, "down", actor)
}

/// A foe that has fallen or stands down takes no turn and is no target.
pub(crate) fn is_out(state: &State, actor: &str) -> bool {
    is_down(state, actor) || listed(state, "calm", actor)
}

fn seen(state: &State, actor: &str) -> bool {
    let row = cast(state, actor);
    row.get("alive") != Some(&Value::Bool(false)) && row.get("hidden") != Some(&Value::Bool(true))
}

/// How many foes still stand beside this character.
pub(crate) fn foes_near(book: &Journeys, state: &State, actor: &str) -> usize {
    foes_beside(book, state, actor).len()
}

/// Those foes, by id.
pub(crate) fn foes_beside(book: &Journeys, state: &State, actor: &str) -> Vec<String> {
    let place = place_of(book, state, actor);
    let cast = state.get("cast").and_then(Value::as_object);
    (cast.into_iter().flatten())
        .filter(|(id, _)| {
            foe_of(book, state, id).is_some()
                && seen(state, id)
                && !is_out(state, id)
                && place_of(book, state, id) == place
        })
        .map(|(id, _)| id.clone())
        .collect()
}

/// The next foe beside this character that has moves and has not acted.
pub(crate) fn ready_foe(book: &Journeys, state: &State, actor: &str) -> Option<String> {
    if book.fight.as_ref()?.answers() {
        return None;
    }
    let place = place_of(book, state, actor);
    let mut ids: Vec<&String> = state
        .get("cast")
        .and_then(Value::as_object)?
        .keys()
        .collect();
    ids.sort();
    ids.into_iter()
        .find(|id| {
            foe_of(book, state, id).is_some_and(|foe| !foe.moves.is_empty())
                && seen(state, id)
                && !is_out(state, id)
                && place_of(book, state, id) == place
                && state
                    .get("acted")
                    .and_then(|rows| rows.get(id.as_str()))
                    .and_then(Value::as_i64)
                    != Some(round(state))
        })
        .cloned()
}

pub(crate) fn granted(book: &Journeys, state: &State, actor: &str, ability: &str) -> bool {
    let learned = state
        .get("abilities")
        .and_then(|rows| rows.get(actor))
        .and_then(Value::as_array)
        .is_some_and(|rows| rows.iter().any(|row| row.as_str() == Some(ability)));
    learned
        || copies(state, actor).filter(|row| worn(row)).any(|row| {
            book.item(str_at(row, "item"))
                .is_some_and(|item| item.grants.iter().any(|id| id == ability))
        })
}

pub(crate) fn in_scope(book: &Journeys, table: &dyn Table, actor: &str, scope: &Scope) -> bool {
    let state = table.state();
    let holds = |id: &str, test: &dyn Fn(&Value) -> bool| {
        copies(state, actor).any(|row| str_at(row, "item") == id && test(row))
    };
    if let Some(place) = &scope.at {
        if &place_of(book, state, actor) != place {
            return false;
        }
    }
    if let Some(person) = &scope.person {
        let beside = place_of(book, state, person) == place_of(book, state, actor);
        if cast(state, person).is_null()
            || !seen(state, person)
            || is_down(state, person)
            || !beside
        {
            return false;
        }
    }
    if let Some(item) = &scope.worn {
        if !holds(item, &worn) {
            return false;
        }
    }
    if let Some(item) = &scope.stowed {
        if !holds(item, &|row| !worn(row)) {
            return false;
        }
    }
    if let Some(item) = &scope.charged {
        let counted = book.item(item).is_some_and(|row| row.charges > 0);
        if !holds(item, &|row| !counted || charges(row) > 0) {
            return false;
        }
    }
    if let Some(ability) = &scope.granted {
        if !granted(book, state, actor, ability) {
            return false;
        }
    }
    if let Some((zone, card)) = &scope.pile {
        let pile = table.pile(zone, actor);
        if pile.is_empty() || (!card.is_empty() && !pile.contains(card)) {
            return false;
        }
    }
    if scope.foe && ready_foe(book, state, actor).is_none() {
        return false;
    }
    if let Some((deed, most)) = &scope.limit {
        if times(state, actor, deed) >= *most {
            return false;
        }
    }
    if let Some(attempt) = &scope.ruled {
        if crate::scenes::rulings(book, state, actor, attempt).is_empty() {
            return false;
        }
    }
    if let Some(injury) = &scope.tends {
        if crate::body::tended(book, state, actor, injury).is_empty() {
            return false;
        }
    }
    if let Some(dead) = scope.fallen {
        if crate::body::fallen(book, state, actor, dead).is_empty() {
            return false;
        }
    }
    if scope.dead && crate::body::life(state, actor) != crate::body::Life::Dead {
        return false;
    }
    let asks = |id: &Option<String>, test: &dyn Fn(&str) -> bool| id.as_deref().is_none_or(test);
    if !asks(&scope.joins, &|id| {
        crate::careers::opens(book, state, actor, id)
    }) || !asks(&scope.serves, &|id| {
        crate::careers::goes_on(book, state, actor, id)
    }) || !asks(&scope.leaves, &|id| {
        crate::careers::path(state, actor).now == id
    }) || !asks(&scope.advances, &|id| {
        crate::careers::offers(book, state, actor, id)
    }) {
        return false;
    }
    if let Some(asked) = &scope.conflict {
        if !crate::conflicts::offers(book, state, actor, asked) {
            return false;
        }
    }
    if let Some((part, id)) = &scope.project {
        if !crate::projects::offers(book, state, actor, (part, id)) {
            return false;
        }
    }
    if let Some((part, id)) = &scope.power {
        if !crate::powers::offers(book, state, actor, (part, id)) {
            return false;
        }
    }
    if let Some(claim) = &scope.claims {
        if crate::bonds::claimed(book, state, actor, claim).is_empty() {
            return false;
        }
    }
    if let Some(bond) = &scope.binds {
        if crate::bonds::unbound(book, state, actor, bond).is_empty() {
            return false;
        }
    }
    if let Some(bond) = &scope.owes {
        if crate::bonds::ranges(book, state, bond).is_empty() {
            return false;
        }
    }
    if let Some(scene) = &scope.speaks {
        if !crate::telling::may_speak(book, table, actor, scene) {
            return false;
        }
    }
    if let Some(scene) = &scope.spoke {
        if crate::telling::own(book, state, actor, scene).is_empty() {
            return false;
        }
    }
    true
}

/// `target` is empty while an offer has no target yet. A requirement about the
/// target is then left to the submission, which always has one.
pub(crate) fn met(
    book: &Journeys,
    table: &dyn Table,
    actor: &str,
    target: &str,
    need: &Need,
) -> bool {
    let state = table.state();
    let subject = |who: &Who| match who {
        Who::Target => target.to_string(),
        _ => actor.to_string(),
    };
    let (found, not) = match need {
        Need::Resource {
            resource,
            at_least,
            who,
            not,
        } => {
            let who = subject(who);
            if who.is_empty() {
                return true;
            }
            (table.amount(resource, &who) >= *at_least, *not)
        }
        Need::Clock {
            track,
            at_least,
            not,
        } => (table.clock(track, actor) >= *at_least, *not),
        Need::Fact { fact, not } => (table.knows(fact), *not),
        Need::Status { status, who, not } => {
            let who = subject(who);
            if who.is_empty() {
                return true;
            }
            (table.afflicted(status, &who), *not)
        }
        Need::Climate { climate, not } => (&climate_of(book, state, actor) == climate, *not),
        Need::Place { place, not } => (&place_of(book, state, actor) == place, *not),
        Need::Item {
            item,
            worn: held,
            not,
        } => (
            copies(state, actor).any(|row| str_at(row, "item") == item && (!held || worn(row))),
            *not,
        ),
        Need::Tag {
            tag,
            worn: held,
            not,
        } => (
            copies(state, actor).any(|row| {
                (!held || worn(row))
                    && (book.item(str_at(row, "item"))).is_some_and(|item| item.tags.contains(tag))
            }),
            *not,
        ),
        Need::Hurt { injury, spot, not } => (crate::body::has(state, actor, injury, spot), *not),
        Need::Bond {
            bond,
            at_least,
            about,
            who,
            not,
        } => {
            if *who == Who::Target && target.is_empty() {
                return true;
            }
            let held = crate::bonds::amount(book, state, bond, actor, target, about, *who);
            (held >= *at_least, *not)
        }
        Need::Career {
            career,
            terms,
            past,
            not,
        } => {
            let served = crate::careers::served(state, actor, career, *past);
            (served.is_some_and(|served| served >= *terms), *not)
        }
        Need::Conflict { conflict, not } => {
            (crate::conflicts::within(state, actor, conflict), *not)
        }
        Need::Project {
            project,
            finished,
            at_least,
            not,
        } => {
            let asked = (project.as_str(), *finished, *at_least);
            (crate::projects::stands(book, state, actor, asked), *not)
        }
        Need::Away { not } => (crate::projects::away(state).is_some(), *not),
        Need::Power { power, how, not } => {
            (crate::powers::stands(book, state, actor, power, *how), *not)
        }
        Need::Advance { advance, not } => (crate::careers::has(state, actor, advance), *not),
        Need::Said { said, not } => (crate::telling::stands(state, said), *not),
        Need::Reward { reward, not } => (times(state, actor, reward) > 0, *not),
        Need::Token {
            token,
            at_least,
            not,
        } => (tokens(state, actor, token) >= *at_least, *not),
        Need::Foe { not } => (foes_near(book, state, actor) > 0, *not),
    };
    found != not
}

/// Cards on show in a market that this character can pay for.
pub(crate) fn affordable(
    book: &Journeys,
    table: &dyn Table,
    actor: &str,
    market: &str,
    floor: i64,
) -> Vec<String> {
    let Some(row) = book
        .cards
        .iter()
        .flat_map(|cards| &cards.markets)
        .find(|row| row.deed.id == market)
    else {
        return Vec::new();
    };
    let purse = table.amount(&row.pays, actor) - floor;
    let mut out: Vec<String> = Vec::new();
    for card in table.pile(&row.from, actor) {
        let fits = row.prices.get(&card).is_some_and(|price| *price <= purse);
        if fits && !out.contains(&card) {
            out.push(card);
        }
    }
    out
}

/// Why the item cannot be equipped, or nothing when it can.
pub(crate) fn no_room(book: &Journeys, state: &State, actor: &str, item: &str) -> Option<String> {
    let item = book.item(item)?;
    let slot = book.slots.iter().find(|slot| slot.id == item.slot)?;
    let full = slot_used(book, state, actor, &slot.id) + item.size > slot.holds;
    (full && !slot.swaps).then(|| format!("{} is full", slot.label))
}

pub(crate) fn pile_full(book: &Journeys, table: &dyn Table, actor: &str, zone: &str) -> bool {
    book.cards
        .as_ref()
        .and_then(|cards| cards.capacity.get(zone))
        .is_some_and(|most| table.pile(zone, actor).len() as i64 >= *most)
}

/// Why this character may not do a derived action. An empty reason means it is
/// out of reach and should not be shown at all.
pub(crate) fn refusal(
    book: &Journeys,
    table: &dyn Table,
    doc: &Value,
    actor: &str,
    target: &str,
    guard: &Guard,
) -> Option<String> {
    if !in_scope(book, table, actor, &guard.scope) {
        return Some(String::new());
    }
    if !guard.scope.dead {
        if let Some(why) = crate::body::stopped(table.state(), actor) {
            return Some(why.into());
        }
    } else if !book.heirs.is_empty() && crate::body::heirs(book, table, actor).is_empty() {
        return Some("Nobody can follow".into());
    }
    let short = match (&guard.scope.leaves, &guard.scope.studies) {
        (Some(id), _) => crate::careers::kept_in(book, table.state(), actor, id),
        (_, Some(id)) => crate::careers::unready(book, table.state(), actor, id),
        _ => None,
    };
    let short = short.or_else(|| {
        let (part, id) = guard.scope.power.as_ref()?;
        crate::powers::unready(book, table, actor, (part, id))
    });
    let short = short.or_else(|| {
        let asked = guard.scope.conflict.as_ref()?;
        crate::conflicts::unready(book, table.state(), actor, asked)
    });
    let short = short.or_else(|| {
        let (part, id) = guard.scope.project.as_ref()?;
        crate::projects::unready(book, table.state(), actor, (part, id))
    });
    let walks = guard.scope.walks;
    let short =
        short.or_else(|| crate::conflicts::stays(book, table.state(), actor).filter(|_| walks));
    let works = guard.scope.works;
    let short = short.or_else(|| crate::crafts::full(table.state(), actor).filter(|_| works));
    if short.is_some() {
        return short;
    }
    if let Some(need) = guard
        .needs
        .iter()
        .find(|need| !met(book, table, actor, target, need))
    {
        return Some(match guard.quiet {
            true => String::new(),
            false => super::describe(doc, need),
        });
    }
    if let Some(reason) = guard
        .fits
        .as_ref()
        .and_then(|item| no_room(book, table.state(), actor, item))
    {
        return Some(reason);
    }
    if let Some(market) = &guard.market {
        let floor = book
            .cards
            .iter()
            .flat_map(|cards| &cards.markets)
            .find(|row| &row.deed.id == market)
            .and_then(|row| {
                doc.get("resources")?
                    .as_array()?
                    .iter()
                    .find(|resource| resource["id"] == row.pays.as_str())?
                    .get("min")?
                    .as_i64()
            })
            .unwrap_or(0);
        if affordable(book, table, actor, market, floor).is_empty() {
            return Some("There is nothing here you can pay for".into());
        }
    }
    if let Some(zone) = &guard.space {
        if pile_full(book, table, actor, zone) {
            return Some(format!("{} is full", pile_name(doc, zone)));
        }
    }
    if let Some(zone) = &guard.stock {
        let refill = book
            .cards
            .as_ref()
            .and_then(|cards| cards.reshuffle.get(zone));
        let empty = |zone: &str| table.pile(zone, actor).is_empty();
        if empty(zone) && refill.is_none_or(|from| empty(from)) {
            return Some(format!("{} is empty", pile_name(doc, zone)));
        }
    }
    None
}

/// A pile's own name, as the start of a sentence.
fn pile_name(doc: &Value, zone: &str) -> String {
    let name = super::label(doc, "zones", zone);
    let mut letters = name.chars();
    match letters.next() {
        Some(first) => first.to_uppercase().chain(letters).collect(),
        None => name,
    }
}

/// Every raise that applies to this character's roll, with where it came from.
/// `rules` names the action and any authored check it is playing.
pub(crate) fn bonuses(
    book: &Journeys,
    table: &dyn Table,
    actor: &str,
    rules: &[String],
) -> Vec<(String, i64, String)> {
    let state = table.state();
    let mut out = Vec::new();
    let mut add = |label: &str, source: &str, rows: &[Bonus], count: i64| {
        let by: i64 = rows
            .iter()
            .filter(|row| row.to.is_empty() || rules.contains(&row.to))
            .map(|row| row.by.saturating_mul(count))
            .sum();
        if by != 0 {
            out.push((label.to_string(), by, source.to_string()));
        }
    };
    let climate = climate_of(book, state, actor);
    if let Some(row) = book.climates.iter().find(|row| row.id == climate) {
        add(&row.label, &row.id, &row.bonuses, 1);
    }
    for row in &book.statuses {
        if table.afflicted(&row.id, actor) {
            add(&row.id, &row.id, &row.bonuses, 1);
        }
    }
    for (wound, row) in crate::body::hurting(book, state, actor) {
        add(&crate::body::name(book, &wound), &row.id, &row.bonuses, 1);
    }
    for (power, hold) in crate::powers::upon(book, state, actor) {
        add(&power.deed.label, &power.deed.id, &hold.bonuses, 1);
    }
    for held in copies(state, actor).filter(|row| worn(row)) {
        if let Some(item) = book.item(str_at(held, "item")) {
            add(&item.label, &item.id, &item.bonuses, 1);
        }
    }
    for row in &book.tokens {
        let count = tokens(state, actor, &row.id);
        if count > 0 {
            add(&row.label, &row.id, &row.bonuses, count);
        }
    }
    out
}

pub(crate) fn slot_used(book: &Journeys, state: &State, actor: &str, slot: &str) -> i64 {
    copies(state, actor)
        .filter(|row| worn(row))
        .filter_map(|row| book.item(str_at(row, "item")))
        .filter(|item| item.slot == slot)
        .map(|item| item.size)
        .sum()
}

pub(crate) fn nested<'a>(state: &'a mut State, key: &str, actor: &str) -> &'a mut Value {
    let rows = state.entry(key).or_insert_with(|| json!({}));
    if !rows.is_object() {
        *rows = json!({});
    }
    rows.as_object_mut()
        .expect("an object was just stored")
        .entry(actor)
        .or_insert(Value::Null)
}

pub(crate) fn push_unique(state: &mut State, key: &str, item: &str) {
    if listed(state, key, item) {
        return;
    }
    let rows = state.entry(key).or_insert_with(|| json!([]));
    if let Some(rows) = rows.as_array_mut() {
        rows.push(json!(item));
    }
}

/// A new copy of an item, with its own charges.
pub(crate) fn add_copy(state: &mut State, item: &Item, owner: &str, wear: bool) {
    let next = state.get("copies").and_then(Value::as_i64).unwrap_or(0) + 1;
    state.insert("copies".into(), json!(next));
    let mut row =
        json!({"id": format!("copy-{next}"), "item": item.id, "owner": owner, "worn": wear});
    if item.charges > 0 {
        row["charges"] = json!(item.charges);
    }
    let rows = state.entry("items").or_insert_with(|| json!([]));
    if let Some(rows) = rows.as_array_mut() {
        rows.push(row);
    }
}

/// A repeatable draw that depends on the table's seed and what it is for.
pub(super) fn draw(seed: &str, purpose: &str, step: usize, below: usize) -> usize {
    let hash = Sha256::digest(format!("{seed}\u{1f}{purpose}\u{1f}{step}"));
    let mut word = [0u8; 8];
    word.copy_from_slice(&hash[..8]);
    (u64::from_be_bytes(word) % below.max(1) as u64) as usize
}

pub(crate) fn opening_state(seed: &str) -> i64 {
    draw(seed, "play", 0, 0x7fff_fffe) as i64 + 1
}

fn seed_of(state: &State) -> String {
    state
        .get("seed")
        .map(|seed| {
            seed.as_str()
                .map_or_else(|| seed.to_string(), str::to_string)
        })
        .unwrap_or_default()
}

fn str_at_state(state: &State, key: &str) -> String {
    let text = state.get(key).and_then(Value::as_str);
    text.unwrap_or("").to_string()
}

/// The part of a table an opening writes to.
pub(crate) struct Opening<'a> {
    pub state: &'a mut State,
    pub zones: &'a mut Map<String, Value>,
    pub values: &'a mut Map<String, Value>,
}

/// Shuffle, deal, hand out starting items and set each foe's balances, once for
/// the table and once for each character as they are first seen. An offer and
/// the command after it both run this and reach the same cards.
pub(crate) fn open(book: &Journeys, doc: &Value, at: &mut Opening) {
    let seed = seed_of(at.state);
    let personal =
        |zone: &str| crate::piles::zone_meta(doc, zone).is_some_and(crate::piles::personal);
    if !at.state.contains_key("rng") {
        at.state.insert("rng".into(), json!(opening_state(&seed)));
    }
    let cards = book.cards.clone().unwrap_or_default();
    let shuffle = |zones: &mut Map<String, Value>, key: &str| {
        if let Some(pile) = zones.get_mut(key).and_then(Value::as_array_mut) {
            for index in (1..pile.len()).rev() {
                let swap = draw(&seed, key, index, index + 1);
                pile.swap(index, swap);
            }
        }
    };
    let variant = str_at_state(at.state, "variant");
    let players = (at.state.get("cast").and_then(Value::as_object)).map_or(0, |cast| {
        cast.values().filter(|row| row["kind"] == "pc").count()
    });
    let team = |zone: &str| crate::piles::zone_meta(doc, zone).is_some_and(crate::piles::of_team);
    let deal = |zones: &mut Map<String, Value>, actor: &str, whole_table: bool, teams: bool| {
        for row in cards
            .deals
            .iter()
            .filter(|row| row.applies(players, &variant))
        {
            if teams != (team(&row.to) || team(&row.from)) {
                continue;
            }
            if whole_table == personal(&row.to) || (whole_table && personal(&row.from)) {
                continue;
            }
            let from = crate::piles::pile_key(doc, &row.from, actor);
            let to = crate::piles::pile_key(doc, &row.to, actor);
            for _ in 0..row.count {
                let Some(pile) = zones
                    .get_mut(&from)
                    .and_then(Value::as_array_mut)
                    .filter(|pile| !pile.is_empty())
                else {
                    break;
                };
                let card = pile.remove(0);
                if let Some(dest) = zones
                    .entry(to.clone())
                    .or_insert_with(|| json!([]))
                    .as_array_mut()
                {
                    dest.push(card);
                }
            }
        }
    };
    if !listed(at.state, "opened", "") {
        for zone in cards.shuffled.iter().filter(|zone| !personal(zone)) {
            shuffle(at.zones, zone);
        }
        deal(at.zones, "", true, false);
        push_unique(at.state, "opened", "");
    }
    let mut everyone: Vec<String> = at
        .state
        .get("cast")
        .and_then(Value::as_object)
        .map(|rows| rows.keys().cloned().collect())
        .unwrap_or_default();
    everyone.sort();
    for actor in everyone {
        if listed(at.state, "opened", &actor) {
            continue;
        }
        if str_at(cast(at.state, &actor), "kind") == "pc" {
            crate::piles::seed_personal(doc, at.zones, &actor);
            for zone in cards.shuffled.iter().filter(|zone| personal(zone)) {
                shuffle(at.zones, &format!("{actor}/{zone}"));
            }
            deal(at.zones, &actor, false, false);
            // A team's pile is dealt once, as the first of them is seen.
            if let Some(mates) = crate::piles::team_of(doc, &actor) {
                if !listed(at.state, "opened", &mates) {
                    for zone in cards.shuffled.iter().filter(|zone| team(zone)) {
                        shuffle(at.zones, &format!("{mates}/{zone}"));
                    }
                    deal(at.zones, &actor, true, true);
                    push_unique(at.state, "opened", &mates);
                }
                // Each of them then takes what is dealt out of it.
                deal(at.zones, &actor, false, true);
            }
            for item in &book.items {
                for start in &item.starts {
                    if start.who.is_empty() || start.who == actor {
                        for _ in 0..start.count {
                            let room = !item.slot.is_empty()
                                && book
                                    .slots
                                    .iter()
                                    .find(|slot| slot.id == item.slot)
                                    .is_some_and(|slot| {
                                        slot_used(book, at.state, &actor, &slot.id) + item.size
                                            <= slot.holds
                                    });
                            add_copy(at.state, item, &actor, start.worn && room);
                        }
                    }
                }
            }
        } else if let Some(foe) = foe_of(book, at.state, &actor) {
            let numbers = &cast(at.state, &actor)["numbers"];
            let mut starts = foe.starts.clone();
            for (resource, field) in &foe.reads {
                if let Some(own) = numbers.get(field).and_then(Value::as_i64) {
                    starts.insert(resource.clone(), own);
                }
            }
            for (resource, amount) in &starts {
                at.values.insert(
                    crate::offers::py_key(&[json!(actor), json!(resource)]),
                    json!(amount),
                );
            }
            let mut deck: Vec<Value> = Vec::new();
            for row in &foe.moves {
                for _ in 0..row.copies.max(0) {
                    deck.push(json!(row.id));
                }
            }
            for index in (1..deck.len()).rev() {
                deck.swap(
                    index,
                    draw(&seed, &format!("{actor} moves"), index, index + 1),
                );
            }
            *nested(at.state, "decks", &actor) = json!({"next": deck, "spent": []});
        } else {
            continue;
        }
        push_unique(at.state, "opened", &actor);
    }
    // Something picked up in the story is held here from then on.
    let found = at.state.get("found").and_then(Value::as_object).cloned();
    for (id, who) in found.into_iter().flatten() {
        let mark = format!("item:{id}");
        let Some(item) = book
            .item(&id)
            .filter(|_| !listed(at.state, "opened", &mark))
        else {
            continue;
        };
        add_copy(at.state, item, who.as_str().unwrap_or(""), false);
        push_unique(at.state, "opened", &mark);
    }
}
