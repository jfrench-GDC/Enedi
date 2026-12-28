//! Check a Studio kernel draft before it is saved.
//!
//! The draft is data. A missing field, an unknown field, or an illegal amount
//! is refused with the path that needs a repair.

use serde_json::{json, Value};
use std::collections::HashSet;

#[derive(Default)]
struct Limits {
    order: Vec<String>,
    maxima: std::collections::HashMap<String, i64>,
}

impl Limits {
    fn from_pairs(pairs: impl IntoIterator<Item = (String, i64)>) -> Self {
        let mut limits = Self::default();
        for (name, maximum) in pairs {
            limits.insert(name, maximum);
        }
        limits
    }

    fn insert(&mut self, name: String, maximum: i64) {
        if !self.maxima.contains_key(&name) {
            self.order.push(name.clone());
        }
        self.maxima.insert(name, maximum);
    }

    fn get(&self, name: &str) -> Option<i64> {
        self.maxima.get(name).copied()
    }

    fn contains_key(&self, name: &str) -> bool {
        self.maxima.contains_key(name)
    }

    fn names(&self) -> &[String] {
        &self.order
    }
}

const POOL_HOST: &str = "pool_spend_roll";
const PROTOCOL_HOST: &str = "quorum_v1";
const HOSTS: &[&str] = &[POOL_HOST, PROTOCOL_HOST];
const TARGETS: &[&str] = &["self", "actor"];
const EFFECTS: &[&str] = &["none", "adjust", "adjust_track"];
const TRACK_KINDS: &[&str] = &["track", "clock"];
const ICONS: &[&str] = &["skull", "elder_sign", "tentacle", "scroll"];
const STRUGGLE: &[&str] = &["win", "tie", "loss"];
const MOVES: &[&str] = &[
    "cite",
    "challenge",
    "revise",
    "propose",
    "retrieve",
    "seal",
    "pass",
];
const DISCOUNT_MOVES: &[&str] = &["challenge", "propose"];
const ROLES: &[&str] = &["composer", "critic", "scout"];

/// Run an unsaved pool draft against sample actors. The campaign is not opened.
pub fn preview(request: &Value) -> Result<Value, String> {
    let spec = validate(request.get("kernels").unwrap_or(&Value::Null))?;
    if text(spec.get("host")) != POOL_HOST {
        return Err("This host requires a campaign to play protocol moves".into());
    }
    let Some(action_id) = request.get("action").and_then(Value::as_str) else {
        return Err("action: expected an action identifier".into());
    };
    let action =
        find_action(&spec, action_id).ok_or_else(|| "action: unknown action".to_string())?;
    let mut state = sample_state(&spec);
    if let Some(balances) = request.get("balances") {
        if !balances.is_object() {
            return Err("balances: expected an actor map".into());
        }
        state["balances"] = balances.clone();
    }
    if state.get("tracks").is_some() {
        if let Some(tracks) = request.get("tracks") {
            if !tracks.is_object() {
                return Err("tracks: expected an actor map".into());
            }
            state["tracks"] = tracks.clone();
        }
    }
    if state.get("hands").is_some() {
        if let Some(hands) = request.get("hands") {
            if !hands.is_object() {
                return Err("hands: expected an actor map".into());
            }
            state["hands"] = hands.clone();
        }
    }
    let mut before = json!({ "before": state["balances"].clone() });
    if let Some(tracks) = state.get("tracks") {
        before["before_tracks"] = tracks.clone();
    }
    if let Some(hands) = state.get("hands") {
        before["before_hands"] = hands.clone();
    }
    let target = if action.get("card").is_none() && text(action.get("target")) == "self" {
        "player"
    } else {
        "sample_target"
    };
    let mut play = json!({
        "spec": spec,
        "action": action_id,
        "actor": "player",
        "target": target,
        "state": state,
    });
    if action.get("roll").is_some() {
        play["face"] = request.get("face").cloned().unwrap_or(json!(1));
    }
    let resolved = crate::kernel::apply_request(&play)?;
    if let Some(map) = before.as_object_mut() {
        if let Some(resolved) = resolved.as_object() {
            for (key, value) in resolved {
                map.insert(key.clone(), value.clone());
            }
        }
    }
    Ok(before)
}

fn find_action<'a>(spec: &'a Value, action_id: &str) -> Option<&'a Value> {
    if let Some(actions) = spec.get("actions").and_then(Value::as_array) {
        if let Some(action) = actions
            .iter()
            .find(|row| row.get("id").and_then(Value::as_str) == Some(action_id))
        {
            return Some(action);
        }
    }
    spec.pointer("/card_struggle/cards")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .find_map(|card| {
            card.get("plays")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .find(|play| play.get("id").and_then(Value::as_str) == Some(action_id))
        })
}

fn sample_state(spec: &Value) -> Value {
    let mut balances = serde_json::Map::new();
    let mut tracks = serde_json::Map::new();
    let player_hand = spec
        .pointer("/card_struggle/hand")
        .cloned()
        .unwrap_or(json!([]));
    let opposition = spec
        .pointer("/card_struggle/opposition_hand")
        .cloned()
        .unwrap_or_else(|| player_hand.clone());
    for actor in ["player", "sample_target"] {
        let mut pool = serde_json::Map::new();
        for row in spec
            .get("resources")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            if let Some(id) = row.get("id").and_then(Value::as_str) {
                pool.insert(
                    id.to_string(),
                    row.get("initial").cloned().unwrap_or(json!(0)),
                );
            }
        }
        balances.insert(actor.to_string(), Value::Object(pool));
        if spec.get("tracks").is_some() {
            let mut clock = serde_json::Map::new();
            for row in spec
                .get("tracks")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                if let Some(id) = row.get("id").and_then(Value::as_str) {
                    clock.insert(
                        id.to_string(),
                        row.get("initial").cloned().unwrap_or(json!(0)),
                    );
                }
            }
            tracks.insert(actor.to_string(), Value::Object(clock));
        }
    }
    let mut state = json!({ "balances": balances });
    if spec.get("tracks").is_some() {
        state["tracks"] = Value::Object(tracks);
    }
    if spec.get("card_struggle").is_some() {
        state["hands"] = json!({
            "player": player_hand,
            "sample_target": opposition,
        });
    }
    state
}

/// Return the same spec when it is legal, or a field-addressed error.
pub fn validate(value: &Value) -> Result<Value, String> {
    let spec = object(
        value,
        "kernels",
        &["version", "host"],
        &[
            "resources",
            "actions",
            "tracks",
            "card_struggle",
            "protocol",
        ],
    )?;
    integer(spec.get("version"), "kernels.version", 1, 1)?;
    choice(spec.get("host"), "kernels.host", HOSTS)?;
    let host = text(spec.get("host"));
    if host == POOL_HOST {
        object(
            value,
            "kernels",
            &["version", "host", "resources", "actions"],
            &["tracks", "card_struggle"],
        )?;
        let minimum = if spec.get("card_struggle").is_some() {
            0
        } else {
            1
        };
        let resources = limits(spec.get("resources"), "kernels.resources", false, minimum)?;
        let tracks = if spec.get("tracks").is_some() {
            limits(spec.get("tracks"), "kernels.tracks", true, 1)?
        } else {
            Limits::default()
        };
        let mut action_ids = HashSet::new();
        for (path, row) in rows(spec.get("actions"), "kernels.actions", minimum)? {
            object(
                row,
                &path,
                &["id", "label", "target", "cost"],
                &["hit", "roll", "miss"],
            )?;
            action_ids.insert(text(row.get("id")));
            choice(row.get("target"), &format!("{path}.target"), TARGETS)?;
            amounts(
                row.get("cost"),
                &format!("{path}.cost"),
                &resources,
                "resource",
            )?;
            let roll = row.get("roll");
            if let Some(roll) = roll {
                object(
                    roll,
                    &format!("{path}.roll"),
                    &["sides"],
                    &["threshold", "outcomes"],
                )?;
                integer(roll.get("sides"), &format!("{path}.roll.sides"), 2, 100)?;
            }
            if roll.is_some_and(|roll| roll.get("outcomes").is_some()) {
                let roll = roll.unwrap();
                object(roll, &format!("{path}.roll"), &["sides", "outcomes"], &[])?;
                object(row, &path, &["id", "label", "target", "cost", "roll"], &[])?;
                let sides = roll.get("sides").and_then(Value::as_i64).unwrap_or(0);
                let mut covered = HashSet::new();
                for (at, band) in rows(roll.get("outcomes"), &format!("{path}.roll.outcomes"), 1)? {
                    object(band, &at, &["id", "label", "min", "max", "effect"], &[])?;
                    let min = integer(band.get("min"), &format!("{at}.min"), 1, sides)?;
                    let max = integer(band.get("max"), &format!("{at}.max"), min, sides)?;
                    for face in min..=max {
                        if !covered.insert(face) {
                            return Err(format!("{at}: outcome ranges overlap"));
                        }
                    }
                    effect(
                        band.get("effect"),
                        &format!("{at}.effect"),
                        &resources,
                        &tracks,
                    )?;
                }
                if covered.len() as i64 != sides {
                    return Err(format!(
                        "{path}.roll.outcomes: each die face needs an outcome"
                    ));
                }
                continue;
            }
            if row.get("hit").is_none() {
                return Err(format!("{path}.hit: required"));
            }
            if let Some(roll) = roll {
                object(roll, &format!("{path}.roll"), &["sides", "threshold"], &[])?;
                let sides = roll.get("sides").and_then(Value::as_i64).unwrap_or(0);
                integer(
                    roll.get("threshold"),
                    &format!("{path}.roll.threshold"),
                    1,
                    sides,
                )?;
            } else if row.get("miss").is_some() {
                return Err(format!("{path}.miss: requires a roll"));
            }
            for branch in ["hit", "miss"] {
                if let Some(effect_value) = row.get(branch) {
                    effect(
                        Some(effect_value),
                        &format!("{path}.{branch}"),
                        &resources,
                        &tracks,
                    )?;
                }
            }
        }
        if let Some(struggle) = spec.get("card_struggle") {
            validate_struggle(struggle, &resources, &tracks, &mut action_ids)?;
        }
        if action_ids.is_empty() {
            return Err("kernels.actions: at least one action or card play is required".into());
        }
        return Ok(value.clone());
    }
    object(value, "kernels", &["version", "host", "protocol"], &[])?;
    validate_protocol(spec.get("protocol").unwrap_or(&Value::Null))?;
    Ok(value.clone())
}

fn validate_protocol(value: &Value) -> Result<(), String> {
    let path = "kernels.protocol";
    let spec = fields(value, path, &["id", "moves", "win", "lose"], &[])?;
    if text(spec.get("id")) != PROTOCOL_HOST {
        return Err(format!("{path}.id must be {PROTOCOL_HOST}"));
    }
    let Some(moves) = spec.get("moves").and_then(Value::as_array) else {
        return Err(format!("{path}.moves must be a list"));
    };
    let mut seen = HashSet::new();
    for (index, item) in moves.iter().enumerate() {
        let row_path = format!("{path}.moves[{index}]");
        let row = fields(item, &row_path, &["id", "cost"], &["discounts"])?;
        let move_id = text(row.get("id"));
        if !MOVES.contains(&move_id.as_str()) || !seen.insert(move_id.clone()) {
            return Err(format!("{row_path}.id must be a known, unique Quorum move"));
        }
        let cost_path = format!("{row_path}.cost");
        let cost = fields(
            row.get("cost").unwrap_or(&Value::Null),
            &cost_path,
            &["Attention"],
            &[],
        )?;
        let attention =
            protocol_integer(cost.get("Attention"), &format!("{cost_path}.Attention"), 0)?;
        if let Some(discounts) = row.get("discounts") {
            let discount_path = format!("{row_path}.discounts");
            if !DISCOUNT_MOVES.contains(&move_id.as_str()) {
                return Err(format!(
                    "{discount_path} is only supported for Challenge or Propose"
                ));
            }
            let discount_map = fields(discounts, &discount_path, &[], ROLES)?;
            for (role, raw) in discount_map {
                let amount = protocol_integer(Some(raw), &format!("{discount_path}.{role}"), 0)?;
                if amount > attention {
                    return Err(format!(
                        "{discount_path}.{role} must not exceed the move cost"
                    ));
                }
            }
        }
    }
    let missing: Vec<&str> = MOVES
        .iter()
        .copied()
        .filter(|move_id| !seen.contains(*move_id))
        .collect();
    if !missing.is_empty() {
        let mut listed = missing;
        listed.sort();
        return Err(format!("{path}.moves is missing: {}", listed.join(", ")));
    }
    let win = fields(
        spec.get("win").unwrap_or(&Value::Null),
        &format!("{path}.win"),
        &["min_seals", "max_open_challenges"],
        &[],
    )?;
    if win.get("min_seals").and_then(Value::as_str) != Some("all") {
        protocol_integer(win.get("min_seals"), &format!("{path}.win.min_seals"), 1)?;
    }
    if win.get("max_open_challenges") != Some(&Value::Null) {
        protocol_integer(
            win.get("max_open_challenges"),
            &format!("{path}.win.max_open_challenges"),
            0,
        )?;
    }
    let lose = fields(
        spec.get("lose").unwrap_or(&Value::Null),
        &format!("{path}.lose"),
        &["ticks_lte", "drift_gte"],
        &[],
    )?;
    protocol_integer(lose.get("ticks_lte"), &format!("{path}.lose.ticks_lte"), 0)?;
    protocol_integer(lose.get("drift_gte"), &format!("{path}.lose.drift_gte"), 1)?;
    Ok(())
}

fn validate_struggle(
    value: &Value,
    resources: &Limits,
    tracks: &Limits,
    action_ids: &mut HashSet<String>,
) -> Result<(), String> {
    let path = "kernels.card_struggle";
    let struggle = object(
        value,
        path,
        &["icons", "hand", "cards"],
        &["opposition_hand"],
    )?;
    let icons = struggle
        .get("icons")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    id_list(struggle.get("icons"), &format!("{path}.icons"), ICONS, 1)?;
    let icon_names: Vec<String> = icons.iter().map(|row| text(Some(row))).collect();
    let mut card_ids = Vec::new();
    for (where_, card) in rows(struggle.get("cards"), &format!("{path}.cards"), 1)? {
        object(card, &where_, &["id", "label", "icons", "plays"], &[])?;
        card_ids.push(text(card.get("id")));
        let allowed = Limits::from_pairs(icon_names.iter().map(|id| (id.clone(), 9)));
        amounts(
            card.get("icons"),
            &format!("{where_}.icons"),
            &allowed,
            "icon",
        )?;
        if card
            .get("icons")
            .and_then(Value::as_object)
            .is_none_or(|map| map.is_empty())
        {
            return Err(format!("{where_}.icons: expected at least one icon"));
        }
        let card_icons: Vec<String> = card
            .get("icons")
            .and_then(Value::as_object)
            .map(|map| map.keys().cloned().collect())
            .unwrap_or_default();
        for (at, play) in rows(card.get("plays"), &format!("{where_}.plays"), 0)? {
            object(
                play,
                &at,
                &[
                    "id",
                    "label",
                    "icon",
                    "icon_cost",
                    "cost",
                    "win",
                    "tie",
                    "loss",
                ],
                &[],
            )?;
            let play_id = text(play.get("id"));
            if !action_ids.insert(play_id) {
                return Err(format!("{at}.id: duplicate action identifier"));
            }
            let icon = text(play.get("icon"));
            if !card_icons.iter().any(|known| known == &icon) {
                return Err(format!(
                    "{at}.icon: expected one of {}",
                    card_icons.join(", ")
                ));
            }
            let icon_max = card
                .pointer(&format!("/icons/{icon}"))
                .and_then(Value::as_i64)
                .unwrap_or(0);
            integer(
                play.get("icon_cost"),
                &format!("{at}.icon_cost"),
                1,
                icon_max,
            )?;
            amounts(
                play.get("cost"),
                &format!("{at}.cost"),
                resources,
                "resource",
            )?;
            for branch in STRUGGLE {
                effect(
                    play.get(*branch),
                    &format!("{at}.{branch}"),
                    resources,
                    tracks,
                )?;
            }
        }
    }
    let allowed_cards: Vec<&str> = card_ids.iter().map(String::as_str).collect();
    id_list(
        struggle.get("hand"),
        &format!("{path}.hand"),
        &allowed_cards,
        1,
    )?;
    if struggle.get("opposition_hand").is_some() {
        id_list(
            struggle.get("opposition_hand"),
            &format!("{path}.opposition_hand"),
            &allowed_cards,
            0,
        )?;
    }
    Ok(())
}

fn object<'a>(
    value: &'a Value,
    path: &str,
    required: &[&str],
    optional: &[&str],
) -> Result<&'a serde_json::Map<String, Value>, String> {
    let Some(map) = value.as_object() else {
        return Err(format!("{path}: expected an object"));
    };
    for key in required {
        if !map.contains_key(*key) {
            return Err(format!("{path}.{key}: required"));
        }
    }
    for key in map.keys() {
        if !required.contains(&key.as_str()) && !optional.contains(&key.as_str()) {
            return Err(format!("{path}.{key}: unknown field"));
        }
    }
    Ok(map)
}

fn fields<'a>(
    value: &'a Value,
    path: &str,
    required: &[&str],
    optional: &[&str],
) -> Result<&'a serde_json::Map<String, Value>, String> {
    let Some(map) = value.as_object() else {
        return Err(format!("{path} must be an object"));
    };
    let mut missing: Vec<&str> = required
        .iter()
        .copied()
        .filter(|key| !map.contains_key(*key))
        .collect();
    missing.sort();
    if !missing.is_empty() {
        return Err(format!("{path} is missing {}", missing.join(", ")));
    }
    let mut extra: Vec<&str> = map
        .keys()
        .map(String::as_str)
        .filter(|key| !required.contains(key) && !optional.contains(key))
        .collect();
    extra.sort();
    if !extra.is_empty() {
        return Err(format!("{path} has unknown fields: {}", extra.join(", ")));
    }
    Ok(map)
}

fn rows<'a>(
    value: Option<&'a Value>,
    path: &str,
    minimum: usize,
) -> Result<Vec<(String, &'a Value)>, String> {
    let Some(list) = value.and_then(Value::as_array) else {
        return Err(format!("{path}: expected {minimum}–32 entries"));
    };
    if list.len() < minimum || list.len() > 32 {
        return Err(format!("{path}: expected {minimum}–32 entries"));
    }
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for (index, row) in list.iter().enumerate() {
        let where_ = format!("{path}[{index}]");
        let id = row.get("id").and_then(Value::as_str).unwrap_or("");
        if !id_ok(id) {
            return Err(format!("{where_}.id: expected a lowercase identifier"));
        }
        if !seen.insert(id.to_string()) {
            return Err(format!("{where_}.id: duplicate identifier"));
        }
        let label = row.get("label").and_then(Value::as_str).unwrap_or("");
        if label.trim().is_empty() || label.len() > 80 {
            return Err(format!("{where_}.label: expected 1–80 characters"));
        }
        out.push((where_, row));
    }
    Ok(out)
}

fn limits(
    value: Option<&Value>,
    path: &str,
    typed: bool,
    minimum: usize,
) -> Result<Limits, String> {
    let mut limits = Limits::default();
    for (path, row) in rows(value, path, minimum)? {
        if typed {
            object(
                row,
                &path,
                &["id", "label", "initial", "maximum", "kind"],
                &[],
            )?;
            choice(row.get("kind"), &format!("{path}.kind"), TRACK_KINDS)?;
        } else {
            object(row, &path, &["id", "label", "initial", "maximum"], &[])?;
        }
        let maximum = integer(row.get("maximum"), &format!("{path}.maximum"), 1, 1000)?;
        integer(row.get("initial"), &format!("{path}.initial"), 0, maximum)?;
        limits.insert(text(row.get("id")), maximum);
    }
    Ok(limits)
}

fn amounts(value: Option<&Value>, path: &str, allowed: &Limits, noun: &str) -> Result<(), String> {
    let Some(map) = value.and_then(Value::as_object) else {
        return Err(format!("{path}: expected a {noun} map"));
    };
    for (key, amount) in map {
        let Some(maximum) = allowed.get(key) else {
            return Err(format!("{path}.{key}: unknown {noun}"));
        };
        integer(Some(amount), &format!("{path}.{key}"), 1, maximum)?;
    }
    Ok(())
}

fn effect(
    value: Option<&Value>,
    path: &str,
    resources: &Limits,
    tracks: &Limits,
) -> Result<(), String> {
    let effect = object(
        value.unwrap_or(&Value::Null),
        path,
        &["kind"],
        &["resource", "track", "amount"],
    )?;
    let kind = text(effect.get("kind"));
    choice(effect.get("kind"), &format!("{path}.kind"), EFFECTS)?;
    if kind == "none" {
        object(value.unwrap_or(&Value::Null), path, &["kind"], &[])?;
        return Ok(());
    }
    let (key, limits) = if kind == "adjust" {
        ("resource", resources)
    } else {
        ("track", tracks)
    };
    object(
        value.unwrap_or(&Value::Null),
        path,
        &["kind", key, "amount"],
        &[],
    )?;
    let named = text(effect.get(key));
    if !limits.contains_key(&named) {
        return Err(format!(
            "{path}.{key}: expected one of {}",
            limits.names().join(", ")
        ));
    }
    integer(effect.get("amount"), &format!("{path}.amount"), -1000, 1000)?;
    Ok(())
}

fn id_list(
    value: Option<&Value>,
    path: &str,
    allowed: &[&str],
    minimum: usize,
) -> Result<(), String> {
    let Some(list) = value.and_then(Value::as_array) else {
        return Err(format!(
            "{path}: expected {minimum}–{} entries",
            allowed.len()
        ));
    };
    if list.len() < minimum || list.len() > allowed.len() {
        return Err(format!(
            "{path}: expected {minimum}–{} entries",
            allowed.len()
        ));
    }
    let mut seen = HashSet::new();
    for (index, key) in list.iter().enumerate() {
        let name = text(Some(key));
        if !allowed.contains(&name.as_str()) {
            return Err(format!(
                "{path}[{index}]: expected one of {}",
                allowed.join(", ")
            ));
        }
        if !seen.insert(name) {
            return Err(format!("{path}[{index}]: duplicate identifier"));
        }
    }
    Ok(())
}

fn integer(value: Option<&Value>, path: &str, minimum: i64, maximum: i64) -> Result<i64, String> {
    let Some(number) = value.and_then(Value::as_i64) else {
        return Err(format!(
            "{path}: expected an integer from {minimum} to {maximum}"
        ));
    };
    if number < minimum || number > maximum {
        return Err(format!(
            "{path}: expected an integer from {minimum} to {maximum}"
        ));
    }
    Ok(number)
}

fn protocol_integer(value: Option<&Value>, path: &str, minimum: i64) -> Result<i64, String> {
    let Some(number) = value.and_then(Value::as_i64) else {
        return Err(format!("{path} must be an integer >= {minimum}"));
    };
    if number < minimum {
        return Err(format!("{path} must be an integer >= {minimum}"));
    }
    Ok(number)
}

fn choice(value: Option<&Value>, path: &str, choices: &[&str]) -> Result<(), String> {
    let name = text(value);
    if !choices.contains(&name.as_str()) {
        return Err(format!("{path}: expected one of {}", choices.join(", ")));
    }
    Ok(())
}

fn id_ok(id: &str) -> bool {
    let mut chars = id.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    first.is_ascii_lowercase()
        && id.len() <= 32
        && chars.all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_')
}

fn text(value: Option<&Value>) -> String {
    value.and_then(Value::as_str).unwrap_or("").to_string()
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_pool_draft_keeps_its_actions_and_an_unknown_host_is_refused() {
        let spec = json!({
            "version": 1,
            "host": "pool_spend_roll",
            "resources": [{"id": "effort", "label": "Effort", "initial": 2, "maximum": 3}],
            "actions": [{
                "id": "refresh",
                "label": "Refresh effort",
                "target": "self",
                "cost": {},
                "hit": {"kind": "adjust", "resource": "effort", "amount": 3}
            }]
        });
        assert_eq!(validate(&spec).unwrap(), spec);
        let mut broken = spec.clone();
        broken["host"] = json!("other");
        assert_eq!(
            validate(&broken).unwrap_err(),
            "kernels.host: expected one of pool_spend_roll, quorum_v1"
        );
    }

    #[test]
    fn a_card_draft_keeps_its_plays_and_an_overlapping_face_is_refused() {
        let spec = json!({
            "version": 1,
            "host": "pool_spend_roll",
            "resources": [
                {"id": "effort", "label": "Effort", "initial": 2, "maximum": 3},
                {"id": "guard", "label": "Guard", "initial": 5, "maximum": 5}
            ],
            "actions": [
                {
                    "id": "refresh",
                    "label": "Refresh effort",
                    "target": "self",
                    "cost": {},
                    "hit": {"kind": "adjust", "resource": "effort", "amount": 3}
                },
                {
                    "id": "strike",
                    "label": "Strike",
                    "target": "actor",
                    "cost": {"effort": 1},
                    "roll": {"sides": 20, "threshold": 10},
                    "hit": {"kind": "adjust", "resource": "guard", "amount": -2}
                },
                {
                    "id": "survey",
                    "label": "Survey",
                    "target": "self",
                    "cost": {},
                    "roll": {"sides": 6, "outcomes": [
                        {"id": "setback", "label": "Setback", "min": 1, "max": 2,
                         "effect": {"kind": "adjust_track", "track": "alarm", "amount": 2}},
                        {"id": "opening", "label": "Opening", "min": 3, "max": 5,
                         "effect": {"kind": "adjust_track", "track": "alarm", "amount": 1}},
                        {"id": "clear", "label": "Clear", "min": 6, "max": 6,
                         "effect": {"kind": "adjust_track", "track": "resolve", "amount": 1}}
                    ]}
                }
            ],
            "tracks": [
                {"id": "resolve", "label": "Resolve", "kind": "track", "initial": 2, "maximum": 3},
                {"id": "alarm", "label": "Alarm", "kind": "clock", "initial": 0, "maximum": 4}
            ],
            "card_struggle": {
                "icons": ["scroll", "tentacle"],
                "hand": ["lantern_notes"],
                "opposition_hand": ["tangled_mark"],
                "cards": [
                    {"id": "lantern_notes", "label": "Lantern Notes", "icons": {"scroll": 2, "tentacle": 1},
                     "plays": [
                         {"id": "interpret", "label": "Interpret the mark", "icon": "scroll",
                          "icon_cost": 1, "cost": {"effort": 1},
                          "win": {"kind": "adjust_track", "track": "resolve", "amount": -1},
                          "tie": {"kind": "none"}, "loss": {"kind": "none"}},
                         {"id": "unravel", "label": "Unravel the mark", "icon": "tentacle",
                          "icon_cost": 1, "cost": {"effort": 1},
                          "win": {"kind": "none"}, "tie": {"kind": "none"},
                          "loss": {"kind": "adjust_track", "track": "alarm", "amount": 1}}
                     ]},
                    {"id": "tangled_mark", "label": "Tangled Mark", "icons": {"scroll": 1, "tentacle": 2},
                     "plays": []}
                ]
            }
        });
        assert_eq!(validate(&spec).unwrap(), spec);
        let mut overlap = spec.clone();
        overlap["actions"][2]["roll"]["outcomes"][1]["min"] = json!(2);
        assert!(validate(&overlap).unwrap_err().contains("ranges overlap"));
        let mut unknown = spec.clone();
        unknown["actions"][2]["roll"]["outcomes"][0]["effect"]["track"] = json!("effort");
        assert!(validate(&unknown).unwrap_err().contains("effect.track"));
    }

    #[test]
    fn a_protocol_draft_keeps_its_moves_and_a_missing_move_is_refused() {
        let spec = json!({
            "version": 1,
            "host": "quorum_v1",
            "protocol": {
                "id": "quorum_v1",
                "moves": [
                    {"id": "cite", "cost": {"Attention": 0}},
                    {"id": "challenge", "cost": {"Attention": 1}, "discounts": {"critic": 1}},
                    {"id": "revise", "cost": {"Attention": 0}},
                    {"id": "propose", "cost": {"Attention": 1}, "discounts": {"composer": 1}},
                    {"id": "retrieve", "cost": {"Attention": 1}},
                    {"id": "seal", "cost": {"Attention": 0}},
                    {"id": "pass", "cost": {"Attention": 0}}
                ],
                "win": {"min_seals": "all", "max_open_challenges": null},
                "lose": {"ticks_lte": 0, "drift_gte": 3}
            }
        });
        assert_eq!(validate(&spec).unwrap(), spec);
        let mut missing = spec.clone();
        missing["protocol"]["moves"].as_array_mut().unwrap().pop();
        assert!(validate(&missing).unwrap_err().contains("moves is missing"));
        let mut extra = spec.clone();
        extra["actions"] = json!([]);
        assert_eq!(
            validate(&extra).unwrap_err(),
            "kernels.actions: unknown field"
        );
    }

    #[test]
    fn a_strike_preview_spends_effort_and_a_protocol_preview_is_refused() {
        let spec = json!({
            "version": 1,
            "host": "pool_spend_roll",
            "resources": [
                {"id": "effort", "label": "Effort", "initial": 2, "maximum": 3},
                {"id": "guard", "label": "Guard", "initial": 5, "maximum": 5}
            ],
            "actions": [
                {
                    "id": "refresh",
                    "label": "Refresh effort",
                    "target": "self",
                    "cost": {},
                    "hit": {"kind": "adjust", "resource": "effort", "amount": 3}
                },
                {
                    "id": "strike",
                    "label": "Strike",
                    "target": "actor",
                    "cost": {"effort": 1},
                    "roll": {"sides": 20, "threshold": 10},
                    "hit": {"kind": "adjust", "resource": "guard", "amount": -2}
                }
            ]
        });
        let preview = preview(&json!({
            "kernels": spec,
            "action": "strike",
            "face": 10
        }))
        .unwrap();
        assert_eq!(preview["roll"], 10);
        assert_eq!(preview["hit"], true);
        assert_eq!(preview["before"]["player"]["effort"], 2);
        assert_eq!(preview["balances"]["player"]["effort"], 1);
        assert_eq!(preview["balances"]["sample_target"]["guard"], 3);
        let protocol = json!({
            "kernels": {
                "version": 1,
                "host": "quorum_v1",
                "protocol": {
                    "id": "quorum_v1",
                    "moves": [
                        {"id": "cite", "cost": {"Attention": 0}},
                        {"id": "challenge", "cost": {"Attention": 1}, "discounts": {"critic": 1}},
                        {"id": "revise", "cost": {"Attention": 0}},
                        {"id": "propose", "cost": {"Attention": 1}, "discounts": {"composer": 1}},
                        {"id": "retrieve", "cost": {"Attention": 1}},
                        {"id": "seal", "cost": {"Attention": 0}},
                        {"id": "pass", "cost": {"Attention": 0}}
                    ],
                    "win": {"min_seals": "all", "max_open_challenges": null},
                    "lose": {"ticks_lte": 0, "drift_gte": 3}
                }
            },
            "action": "seal"
        });
        assert_eq!(
            preview_request_error(&protocol),
            "This host requires a campaign to play protocol moves"
        );
    }

    fn preview_request_error(request: &Value) -> String {
        preview(request).unwrap_err()
    }
}
