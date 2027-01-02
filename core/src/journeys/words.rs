//! Plain sentences for requirements, used by offers and by the Studio.
use super::state::Guard;
use super::{Effect, Need, Who};
use serde_json::Value;

/// The author's name for an id in one of the document's lists.
pub(crate) fn label(doc: &Value, list: &str, id: &str) -> String {
    let at = |rows: Option<&Value>| {
        rows.and_then(Value::as_array)
            .into_iter()
            .flatten()
            .find(|row| row.get("id").and_then(Value::as_str) == Some(id))
            .and_then(|row| row.get("label").or_else(|| row.get("name")))
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty())
            .map(str::to_string)
    };
    // A pile is named on its own page, next to the pile.
    if list == "zones" {
        if let Some(name) = doc["presents"]["studio_piles"][id].as_str() {
            return name.into();
        }
    }
    at(doc.pointer(&format!("/journeys/{list}")))
        .or_else(|| at(doc.get(list)))
        .unwrap_or_else(|| id.to_string())
}

/// What an unmet requirement asks for.
pub fn describe(doc: &Value, need: &Need) -> String {
    let whose = |who: &Who| match who {
        Who::Target => "The target needs",
        _ => "Needs",
    };
    match need {
        Need::Resource {
            resource,
            at_least,
            who,
            not,
        } => {
            let name = label(doc, "resources", resource);
            if *not {
                format!("Needs less than {at_least} {name}")
            } else {
                format!("{} {at_least} {name}", whose(who))
            }
        }
        Need::Clock {
            track,
            at_least,
            not,
        } => {
            let name = label(doc, "tracks", track);
            if *not {
                format!("{name} must be below {at_least}")
            } else {
                format!("{name} must reach {at_least}")
            }
        }
        // A fact this character has not learned is not named to them.
        Need::Fact { not, .. } => if *not {
            "You already know what this would tell you"
        } else {
            "You have not learned enough yet"
        }
        .into(),
        Need::Status { status, who, not } => {
            let name = label(doc, "conditions", status);
            if *not {
                format!("Not while {name}")
            } else {
                format!("{} {name}", whose(who))
            }
        }
        Need::Climate { climate, not } => {
            let name = label(doc, "climates", climate);
            if *not {
                format!("Not in {name}")
            } else {
                format!("Only in {name}")
            }
        }
        Need::Place { place, not } => {
            let name = label(doc, "places", place);
            if *not {
                format!("Not in {name}")
            } else {
                format!("Only in {name}")
            }
        }
        Need::Item { item, worn, not } => {
            let name = label(doc, "items", item);
            match (not, worn) {
                (true, _) => format!("Not while you have {name}"),
                (_, true) => format!("Equip {name} first"),
                _ => format!("Needs {name}"),
            }
        }
        Need::Tag { tag, worn, not } => match (not, worn) {
            (true, _) => format!("Not while you have something {tag}"),
            (_, true) => format!("Equip something {tag} first"),
            _ => format!("Needs something {tag}"),
        },
        Need::Hurt { injury, spot, not } => {
            let what = match injury.as_str() {
                "" => "an injury".to_string(),
                id => label(doc, "injuries", id),
            };
            let what = match spot.as_str() {
                "" => what,
                id => format!("{what} ({})", label(doc, "spots", id)),
            };
            match not {
                true => format!("Not with {what}"),
                false => format!("Only with {what}"),
            }
        }
        Need::Career {
            career,
            terms,
            past,
            not,
        } => {
            let what = match career.as_str() {
                "" => "a career".to_string(),
                id => label(doc, "careers", id),
            };
            let served = match terms {
                0 => String::new(),
                1 => ", 1 term".to_string(),
                terms => format!(", {terms} terms"),
            };
            match (not, past) {
                (true, true) => format!("Not for anyone who was ever in {what}{served}"),
                (true, false) => format!("Not while in {what}{served}"),
                (false, true) => format!("Only for those who have been in {what}{served}"),
                (false, false) => format!("Only while in {what}{served}"),
            }
        }
        Need::Conflict { conflict, not } => {
            let what = match conflict.as_str() {
                "" => "a conflict".to_string(),
                id => label(doc, "conflicts", id),
            };
            match not {
                false => format!("Only in the middle of this: {what}"),
                true => format!("Not in the middle of this: {what}"),
            }
        }
        Need::Project {
            project,
            finished,
            at_least,
            not,
        } => {
            let what = label(doc, "projects", project);
            let far = match finished {
                true => "finished".to_string(),
                false => format!("at {at_least}"),
            };
            match not {
                false => format!("Needs this {far}: {what}"),
                true => format!("Not with this {far}: {what}"),
            }
        }
        Need::Away { not: false } => "Only in time away".into(),
        Need::Away { not: true } => "Not in time away".into(),
        Need::Power { power, how, not } => {
            use crate::powers::Stand;
            let what = label(doc, "powers", power);
            match (not, how) {
                (false, Stand::Known) => format!("Needs {what}"),
                (true, Stand::Known) => format!("Not once you have {what}"),
                (false, Stand::Ready) => format!("Needs {what} made ready"),
                (true, Stand::Ready) => format!("Not with {what} ready"),
                (false, Stand::Held) => format!("Only while you hold {what}"),
                (true, Stand::Held) => format!("Not while you hold {what}"),
                (false, Stand::Under) => format!("Only under {what}"),
                (true, Stand::Under) => format!("Not under {what}"),
            }
        }
        Need::Advance { advance, not } => {
            let what = label(doc, "advances", advance);
            match not {
                true => format!("Not once you have {what}"),
                false => format!("Needs {what}"),
            }
        }
        Need::Bond { .. } => crate::bonds::describe(doc, need),
        Need::Said { said, not } => {
            let name = crate::telling::label(doc, said);
            match not {
                true => format!("Not once this is told: {name}"),
                false => format!("Not until this is told: {name}"),
            }
        }
        Need::Reward { reward, not } => {
            let name = label(doc, "rewards", reward);
            if *not {
                format!("Not after {name}")
            } else {
                format!("Needs {name}")
            }
        }
        Need::Token {
            token,
            at_least,
            not,
        } => {
            let name = label(doc, "tokens", token);
            if *not {
                format!("Needs fewer than {at_least} {name}")
            } else {
                format!("Needs {at_least} {name}")
            }
        }
        Need::Foe { not } => if *not {
            "Not while a foe is on you"
        } else {
            "Only while a foe is on you"
        }
        .into(),
    }
}

/// What one effect does. `None` for one that does not read.
pub(crate) fn effect(doc: &Value, effect: &Value) -> Option<String> {
    let on = |who: &Who| match who {
        Who::Actor => "",
        Who::Target => " for the target",
        Who::Party => " for everyone",
    };
    let moved = |by: i64| if by < 0 { "lowers" } else { "raises" };
    Some(match serde_json::from_value(effect.clone()).ok()? {
        Effect::Change {
            resource,
            by,
            dice,
            who,
        } => {
            let name = label(doc, "resources", &resource);
            let size = by.unsigned_abs();
            let size = match dice {
                Some(dice) => format!("{size} and {}d{}", dice.count, dice.sides),
                None => size.to_string(),
            };
            format!("{} {name} by {size}{}", moved(by), on(&who))
        }
        Effect::Clock { track, by } => {
            let name = label(doc, "tracks", &track);
            format!("{} {name} by {}", moved(by), by.unsigned_abs())
        }
        Effect::Learn { fact } => format!("teaches the fact {fact}"),
        Effect::Status {
            status,
            turns,
            remove,
            who,
        } => {
            let name = label(doc, "conditions", &status);
            let verb = if remove { "ends" } else { "starts" };
            let length = turns.map_or(String::new(), |turns| format!(" for {turns} turns"));
            format!("{verb} {name}{length}{}", on(&who))
        }
        Effect::Injure { injury, spot, who } => {
            let place = match spot.as_str() {
                "" => String::new(),
                id => format!(" ({})", label(doc, "spots", id)),
            };
            format!(
                "leaves {}{place}{}",
                label(doc, "injuries", &injury),
                on(&who)
            )
        }
        Effect::Bond {
            bond,
            by,
            about,
            ends,
            who,
        } => {
            let name = label(doc, "bonds", &bond);
            let with = match about.as_str() {
                "" => String::new(),
                id => format!(" with {}", crate::bonds::about_label(doc, id)),
            };
            match ends {
                true => format!("ends {name}{with}{}", on(&who)),
                false => format!("{by:+} {name}{with}{}", on(&who)),
            }
        }
        Effect::Mark { study, .. } => format!("marks {}", label(doc, "studies", &study)),
        Effect::Teach { power, remove, who } => {
            let what = label(doc, "powers", &power);
            match remove {
                true => format!("takes away {what}{}", on(&who)),
                false => format!("teaches {what}{}", on(&who)),
            }
        }
        Effect::Break { power, who, .. } => match power.as_str() {
            "" => format!("breaks every power{}", on(&who)),
            id => format!("breaks {}{}", label(doc, "powers", id), on(&who)),
        },
        Effect::Conflict {
            conflict,
            begin,
            wins,
            loses,
        } => {
            let what = label(doc, "conflicts", &conflict);
            match (begin, wins, loses) {
                (true, ..) => format!("begins {what}"),
                (_, wins, 0) => format!("{wins:+} towards winning {what}"),
                (_, 0, loses) => format!("{loses:+} towards losing {what}"),
                _ => format!("{wins:+} towards winning {what} and {loses:+} towards losing it"),
            }
        }
        Effect::Project {
            project,
            by,
            halt,
            resume,
        } => {
            let what = label(doc, "projects", &project);
            match (halt, resume) {
                (true, _) => format!("interrupts {what}"),
                (_, true) => format!("lets {what} go on"),
                _ => format!("{by:+} to {what}"),
            }
        }
        Effect::Away { ends: false } => "gives the party time away".into(),
        Effect::Away { ends: true } => "ends the time away".into(),
        Effect::Dismiss { who } => format!("ends the career{}", on(&who)),
        Effect::Die { who } => format!("ends a life{}", on(&who)),
        Effect::Go { place } => format!("goes to {}", label(doc, "places", &place)),
        Effect::Climate { climate, place } => {
            let at = match place.as_str() {
                "" => String::new(),
                place => format!(" at {}", label(doc, "places", place)),
            };
            let climate = label(doc, "climates", &climate);
            format!("changes the climate{at} to {climate}")
        }
        Effect::Gain { item, who } => format!("gains {}{}", label(doc, "items", &item), on(&who)),
        Effect::Lose { item, who } => format!("loses {}{}", label(doc, "items", &item), on(&who)),
        Effect::Grant { ability, remove } => {
            let verb = if remove { "takes away" } else { "grants" };
            format!("{verb} {}", label(doc, "procedures", &ability))
        }
        Effect::Token { token, by, who } => {
            let name = label(doc, "tokens", &token);
            let verb = if by < 0 { "removes" } else { "adds" };
            format!("{verb} {} {name}{}", by.unsigned_abs(), on(&who))
        }
        Effect::Draw { from, to, count } => format!(
            "draws {count} from {} to {}",
            label(doc, "zones", &from),
            label(doc, "zones", &to)
        ),
        Effect::Table { table } => format!("rolls on {}", label(doc, "tables", &table)),
        Effect::Aim { aim, status } => {
            format!("sets the aim {aim} to {}", status.replace('_', " "))
        }
        Effect::Find { feature } => format!("finds {}", label(doc, "features", &feature)),
        Effect::Bring { fight, place } => {
            let name = label(doc, "encounters", &fight);
            match place.as_str() {
                "" => format!("begins {name}"),
                place => format!("begins {name} at {}", label(doc, "places", place)),
            }
        }
        Effect::Send { person, place } => {
            let name = label(doc, "people", &person);
            match place.as_str() {
                "" => format!("sends {name} away"),
                place => format!("sends {name} to {}", label(doc, "places", place)),
            }
        }
        Effect::Calm { foe } if foe.is_empty() => "makes the foe stand down".into(),
        Effect::Calm { foe } => {
            let name = label(doc, "fight/foes", &foe);
            format!("makes {name} stand down")
        }
        Effect::End { outcome } => format!("ends the game: {outcome}"),
    })
}

/// What has to hold before a derived action is offered.
pub(crate) fn guard(doc: &Value, guard: &Value) -> Option<String> {
    let guard: Guard = serde_json::from_value(guard.clone()).ok()?;
    let named = |list: &str, id: &Option<String>| id.as_ref().map(|id| label(doc, list, id));
    let scope = &guard.scope;
    let mut parts = Vec::new();
    let mut add = |part: Option<String>| parts.extend(part);
    add(named("places", &scope.at).map(|name| format!("at {name}")));
    add(scope.person.as_ref().map(|id| format!("{id} is here")));
    add(named("items", &scope.worn).map(|name| format!("{name} is equipped")));
    add(named("items", &scope.stowed).map(|name| format!("{name} is carried")));
    add(named("items", &scope.charged).map(|name| format!("{name} has uses left")));
    add(named("procedures", &scope.granted).map(|name| format!("{name} was granted")));
    add(scope.pile.as_ref().map(|(pile, card)| {
        let pile = label(doc, "zones", pile);
        if card.is_empty() {
            format!("{pile} holds a card")
        } else {
            format!("{pile} holds {}", label(doc, "cards", card))
        }
    }));
    add(scope.foe.then(|| "a foe is here".into()));
    add(scope
        .limit
        .as_ref()
        .map(|(_, most)| format!("done fewer than {most} times")));
    add(named("items", &guard.fits).map(|name| format!("{name} fits its slot")));
    add(guard
        .market
        .as_ref()
        .map(|_| "the market has something they can pay for".into()));
    add(named("zones", &guard.space).map(|name| format!("{name} has space")));
    add(named("zones", &guard.stock).map(|name| format!("{name} has cards")));
    for need in &guard.needs {
        let line = describe(doc, need);
        // The refusal does not name a fact. The Book is the author's, so it does.
        parts.push(match need {
            Need::Fact { fact, not } => {
                format!("the fact {fact} is {}known", if *not { "not " } else { "" })
            }
            _ => line[..1].to_lowercase() + &line[1..],
        });
    }
    Some(parts.join(" and ")).filter(|line| !line.is_empty())
}
