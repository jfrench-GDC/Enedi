//! A scenario row as named text fields, and back.

use super::*;

pub(super) fn str_field(row: &serde_json::Value, key: &str) -> String {
    row.get(key)
        .and_then(|v| v.as_str())
        .unwrap_or("")
        .to_string()
}

pub(super) fn split_lines(text: &str) -> Vec<String> {
    text.lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect()
}

/// Scenario text (newline list or JSON) → value stored on a kit row.
pub(super) fn text_to_kit_value(text: &str) -> serde_json::Value {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return serde_json::Value::Array(vec![]);
    }
    if let Ok(parsed) = serde_json::from_str::<serde_json::Value>(trimmed) {
        return parsed;
    }
    serde_json::Value::Array(
        split_lines(text)
            .into_iter()
            .map(serde_json::Value::String)
            .collect(),
    )
}

/// Kit row field → text shown in the scenario editor.
pub(super) fn kit_field_to_text(row: &serde_json::Value, key: &str) -> String {
    match row.get(key) {
        None | Some(serde_json::Value::Null) => String::new(),
        Some(serde_json::Value::String(s)) => s.clone(),
        Some(serde_json::Value::Array(items)) if items.iter().all(|v| v.is_string()) => items
            .iter()
            .filter_map(|v| v.as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        Some(serde_json::Value::Array(items)) => {
            serde_json::to_string_pretty(&serde_json::Value::Array(items.clone()))
                .unwrap_or_default()
        }
        Some(value) => serde_json::to_string_pretty(value).unwrap_or_else(|_| value.to_string()),
    }
}

pub(super) fn bool_text(value: bool) -> String {
    if value { "true".into() } else { "false".into() }
}

pub(super) fn layer_bed_index(bed: &str) -> Option<usize> {
    bed.strip_prefix("layer.")?.parse().ok()
}

pub(super) fn read_triggers(
    get: &impl Fn(&str) -> String,
    prefix: &str,
    triggers: &mut [BedTrigger],
) {
    for (index, trigger) in triggers.iter_mut().enumerate() {
        trigger.event = get(&format!("{prefix}.{index}.event"));
        trigger.state = get(&format!("{prefix}.{index}.state"));
        trigger.fade = get(&format!("{prefix}.{index}.fade"));
    }
}

pub(super) fn write_triggers(
    pairs: &mut Vec<(String, String)>,
    prefix: &str,
    triggers: &[BedTrigger],
) {
    for (index, trigger) in triggers.iter().enumerate() {
        pairs.push((format!("{prefix}.{index}.event"), trigger.event.clone()));
        pairs.push((format!("{prefix}.{index}.state"), trigger.state.clone()));
        pairs.push((format!("{prefix}.{index}.fade"), trigger.fade.clone()));
    }
}

/// Clock beats, exits, and feature results on the open scenario.
///
/// Ids are `clock:{place}:{index}`, `exit:{from}:{to}`, and
/// `feature:{place}:{feature}:fail|partial|open`.
pub fn scenario_events(scene: &Scenario) -> Vec<(String, String)> {
    let place_name = |id: &str| -> String {
        scene
            .places
            .iter()
            .find(|place| place.id == id)
            .map(|place| {
                let name = place.name.trim();
                if name.is_empty() {
                    place.id.clone()
                } else {
                    name.to_string()
                }
            })
            .unwrap_or_else(|| id.to_string())
    };
    let mut events = Vec::new();
    for place in &scene.places {
        let here = place_name(&place.id);
        for (index, beat) in place.clock.iter().enumerate() {
            let id = format!("clock:{}:{index}", place.id);
            let mut label = format!("Clock · {here} · beat {}", index + 1);
            let text = beat.text.trim();
            if !text.is_empty() {
                let line = text.lines().next().unwrap_or(text).trim();
                let clip: String = line.chars().take(56).collect();
                label.push_str(" · ");
                label.push_str(&clip);
                if line.chars().count() > 56 {
                    label.push('…');
                }
            }
            events.push((id, label));
        }
        for exit in &place.exits {
            let id = format!("exit:{}:{exit}", place.id);
            events.push((id, format!("Exit · {here} to {}", place_name(exit))));
        }
        for feature in &place.features {
            let name = feature.name.trim();
            let feature_name = if name.is_empty() {
                feature.id.clone()
            } else {
                name.to_string()
            };
            for (slug, word) in [("fail", "Fail"), ("partial", "Partial"), ("open", "Open")] {
                let id = format!("feature:{}:{}:{slug}", place.id, feature.id);
                events.push((id, format!("{here} · {feature_name} · {word}")));
            }
        }
    }
    let mut counts: HashMap<String, usize> = HashMap::new();
    for (_, label) in &events {
        *counts.entry(label.clone()).or_insert(0) += 1;
    }
    for (id, label) in &mut events {
        if counts.get(label.as_str()).copied().unwrap_or(0) > 1 {
            label.push_str(" · ");
            label.push_str(id);
        }
    }
    events
}

pub(super) fn sound_from(get: &impl Fn(&str) -> String, key: &str) -> Sound {
    Sound {
        file: get(&format!("sound.{key}")),
        gain: get(&format!("gain.{key}")),
    }
}

pub(super) fn scene_pairs(pairs: &mut Vec<(String, String)>, scene: &Scenario) {
    pairs.push(("name".into(), scene.title.clone()));
    pairs.push(("description".into(), scene.description.clone()));
    pairs.push(("setup".into(), scene.setup.clone()));
    pairs.push(("voice".into(), scene.voice.clone()));
    pairs.push(("art".into(), scene.art.clone()));
    pairs.push(("starting".into(), scene.starting.clone()));
    pairs.push(("ending".into(), scene.ending.clone()));
}

pub(super) fn place_pairs(pairs: &mut Vec<(String, String)>, place: &Place) {
    pairs.push(("name".into(), place.name.clone()));
    pairs.push(("description".into(), place.description.clone()));
    pairs.push(("ambience".into(), place.ambience.clone()));
    pairs.push(("ambience_gain".into(), place.ambience_gain.clone()));
    write_triggers(pairs, "ambience.trigger", &place.ambience_triggers);
    pairs.push(("music".into(), place.music.clone()));
    pairs.push(("music_gain".into(), place.music_gain.clone()));
    pairs.push(("surface".into(), place.surface.clone()));
    pairs.push(("climate".into(), place.climate.clone()));
    pairs.push(("environment".into(), place.environment.clone()));
    for (index, layer) in place.layers.iter().enumerate() {
        pairs.push((format!("layer.{index}.file"), layer.file.clone()));
        pairs.push((format!("layer.{index}.gain"), layer.gain.clone()));
        write_triggers(pairs, &format!("layer.{index}.trigger"), &layer.triggers);
    }
    for (index, beat) in place.clock.iter().enumerate() {
        pairs.push((format!("clock.{index}.after"), beat.after_round.clone()));
        pairs.push((format!("clock.{index}.verb"), beat.verb.clone()));
        pairs.push((format!("clock.{index}.encounter"), beat.encounter.clone()));
        pairs.push((format!("clock.{index}.text"), beat.text.clone()));
        pairs.push((format!("clock.{index}.climate"), beat.climate.clone()));
        pairs.push((format!("clock.{index}.stinger"), beat.stinger.clone()));
        pairs.push((format!("clock.{index}.chance"), beat.chance.clone()));
        pairs.push((format!("clock.{index}.miss_text"), beat.miss_text.clone()));
        pairs.push((format!("clock.{index}.status"), beat.status.clone()));
        pairs.push((format!("clock.{index}.rounds"), beat.rounds.clone()));
        pairs.push((format!("clock.{index}.event"), beat.event.clone()));
        pairs.push((format!("clock.{index}.ability"), beat.ability.clone()));
    }
    for exit in &place.exits {
        let door = place.doors.iter().find(|door| door.to == *exit);
        let empty = Door::default();
        let door = door.unwrap_or(&empty);
        pairs.push((format!("door.{exit}.locked"), bool_text(door.locked)));
        pairs.push((format!("door.{exit}.template_id"), door.template_id.clone()));
        pairs.push((format!("door.{exit}.opens"), door.opens_with.clone()));
        pairs.push((
            format!("door.{exit}.feature"),
            door.opens_with_feature.clone(),
        ));
        pairs.push((format!("door.{exit}.fact"), door.requires_fact.clone()));
        pairs.push((format!("door.{exit}.hint"), door.hint.clone()));
        pairs.push((format!("door.{exit}.force"), bool_text(door.force)));
        pairs.push((format!("door.{exit}.force.label"), door.force_label.clone()));
        pairs.push((
            format!("door.{exit}.force.ability"),
            door.force_ability.clone(),
        ));
        pairs.push((format!("door.{exit}.force.tag"), door.force_tag.clone()));
        pairs.push((format!("door.{exit}.force.dc"), door.force_dc.clone()));
        pairs.push((
            format!("door.{exit}.force.partial"),
            door.force_partial.clone(),
        ));
        pairs.push((
            format!("door.{exit}.force.cost_ability"),
            door.force_cost_ability.clone(),
        ));
        pairs.push((format!("door.{exit}.force.cost"), door.force_cost.clone()));
        pairs.push((format!("door.{exit}.force.fail"), door.force_fail.clone()));
        pairs.push((
            format!("door.{exit}.force.partial_line"),
            door.force_partial_line.clone(),
        ));
        pairs.push((
            format!("door.{exit}.force.success"),
            door.force_success.clone(),
        ));
        pairs.push((
            format!("door.{exit}.force.partial_damage"),
            door.force_partial_damage.clone(),
        ));
        pairs.push((
            format!("door.{exit}.force.fail_damage"),
            door.force_fail_damage.clone(),
        ));
    }
}

pub(super) fn feature_pairs(pairs: &mut Vec<(String, String)>, feature: &Feature) {
    pairs.push(("name".into(), feature.name.clone()));
    pairs.push(("text".into(), feature.text.clone()));
    pairs.push(("words".into(), feature.words.clone()));
    pairs.push(("hidden".into(), bool_text(feature.hidden)));
    pairs.push(("ability".into(), feature.check.ability.clone()));
    pairs.push(("tag".into(), feature.check.tag.clone()));
    pairs.push(("dc".into(), feature.check.dc.clone()));
    pairs.push(("partial".into(), feature.check.partial.clone()));
    pairs.push(("prose.fail".into(), feature.prose.fail.clone()));
    pairs.push(("prose.partial".into(), feature.prose.partial.clone()));
    pairs.push(("prose.open".into(), feature.prose.open.clone()));
    pairs.push(("requires_item".into(), feature.requires_item.clone()));
    pairs.push(("blocked_by".into(), feature.blocked_by.clone()));
    pairs.push(("text_unblocked".into(), feature.text_unblocked.clone()));
    pairs.push(("wake_encounter".into(), feature.wake_encounter.clone()));
    sound_pairs(pairs, "fail", &feature.fail_sound);
    sound_pairs(pairs, "partial", &feature.partial_sound);
    sound_pairs(pairs, "open", &feature.open_sound);
}

pub(super) fn person_pairs(pairs: &mut Vec<(String, String)>, person: &Person) {
    pairs.push(("name".into(), person.name.clone()));
    pairs.push(("template_id".into(), person.template_id.clone()));
    pairs.push(("place".into(), person.place.clone()));
    pairs.push(("portrait".into(), person.portrait.clone()));
    pairs.push(("personality".into(), person.personality.clone()));
    pairs.push(("motivations".into(), person.motivations.clone()));
    pairs.push(("knowledge".into(), person.knowledge.clone()));
    pairs.push(("relationships".into(), person.relationships.clone()));
    character::pairs(pairs, person);
    pairs.push(("reacts".into(), person.reacts_to.clone()));
    pairs.push(("plea_dc".into(), person.plea_dc.clone()));
    pairs.push(("knife_dc".into(), person.knife_dc.clone()));
    pairs.push(("knife.revealed_by".into(), person.knife.revealed_by.clone()));
    pairs.push(("knife.ask.ability".into(), person.knife.ask_ability.clone()));
    pairs.push(("knife.ask.cost".into(), person.knife.ask_cost.clone()));
    pairs.push((
        "knife.force.ability".into(),
        person.knife.force_ability.clone(),
    ));
    pairs.push(("knife.force.dc".into(), person.knife.force_dc.clone()));
    pairs.push(("knife.force.cost".into(), person.knife.force_cost.clone()));
    pairs.push((
        "knife.force.needs_refusal".into(),
        bool_text(person.knife.force_needs_refusal),
    ));
    let mut keys: Vec<String> = NPC_LINES.iter().map(|key| (*key).to_string()).collect();
    for (key, _) in &person.lines {
        if !keys.iter().any(|row| row == key) {
            keys.push(key.clone());
        }
    }
    for key in keys {
        let text = person
            .lines
            .iter()
            .find(|(row, _)| row == &key)
            .map(|(_, text)| text.clone())
            .unwrap_or_default();
        pairs.push((format!("line.{key}"), text));
    }
    for key in NPC_LINES {
        let sound = person
            .sounds
            .iter()
            .find(|(row, _)| row == key)
            .map(|(_, sound)| sound.clone())
            .unwrap_or_default();
        sound_pairs(pairs, key, &sound);
    }
}

pub(super) fn item_pairs(pairs: &mut Vec<(String, String)>, item: &Item) {
    pairs.push(("name".into(), item.name.clone()));
    pairs.push(("template_id".into(), item.template_id.clone()));
    pairs.push(("kind".into(), item.kind.clone()));
    pairs.push(("at".into(), item.at.clone()));
    pairs.push(("feature".into(), item.feature.clone()));
    pairs.push(("tucked".into(), bool_text(item.tucked)));
    pairs.push((
        "light".into(),
        if item.light > 0 {
            item.light.to_string()
        } else {
            String::new()
        },
    ));
    pairs.push(("lit".into(), bool_text(item.lit != Some(false))));
    pairs.push(("kindles".into(), bool_text(item.kindles)));
    pairs.push(("found".into(), item.note.clone()));
    pairs.push(("text".into(), item.text.clone()));
    pairs.push(("journal".into(), item.journal.clone()));
    pairs.push(("discovers".into(), item.discovers.clone()));
    pairs.push(("effect".into(), item.effect.clone()));
    pairs.push(("abilities".into(), item.abilities.clone()));
    sound_pairs(pairs, "read", &item.read_sound);
    sound_pairs(pairs, "take", &item.take_sound);
    for (index, clock) in item.clocks.iter().enumerate() {
        pairs.push((
            format!("eclock.{index}.id"),
            clock
                .get("id")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
        ));
        pairs.push((
            format!("eclock.{index}.type"),
            clock
                .get("type")
                .and_then(|v| v.as_str())
                .unwrap_or("item")
                .to_string(),
        ));
        pairs.push((
            format!("eclock.{index}.shape"),
            clock
                .get("shape")
                .and_then(|v| v.as_str())
                .unwrap_or("progress")
                .to_string(),
        ));
        pairs.push((
            format!("eclock.{index}.visibility"),
            clock
                .get("visibility")
                .and_then(|v| v.as_str())
                .unwrap_or("hidden")
                .to_string(),
        ));
        pairs.push((
            format!("eclock.{index}.label"),
            clock
                .get("label")
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
        ));
        let when = clock.get("when");
        pairs.push((
            format!("eclock.{index}.when_kind"),
            when.and_then(|v| v.get("kind"))
                .and_then(|v| v.as_str())
                .unwrap_or("item_use")
                .to_string(),
        ));
        if let Some(obj) = when.and_then(|v| v.as_object()) {
            for (key, value) in obj {
                if key == "kind" {
                    continue;
                }
                let text = match value {
                    serde_json::Value::Number(n) => n.to_string(),
                    serde_json::Value::String(t) => t.clone(),
                    serde_json::Value::Bool(b) => b.to_string(),
                    _ => String::new(),
                };
                pairs.push((format!("eclock.{index}.when_{key}"), text));
            }
        }
        pairs.push((
            format!("eclock.{index}.maximum"),
            clock
                .get("maximum")
                .map(|v| match v {
                    serde_json::Value::Number(n) => n.to_string(),
                    serde_json::Value::String(text) => text.clone(),
                    _ => String::new(),
                })
                .unwrap_or_default(),
        ));
        let on_fill = clock.get("on_fill");
        pairs.push((
            format!("eclock.{index}.on_fill_op"),
            on_fill
                .and_then(|v| v.get("op"))
                .and_then(|v| v.as_str())
                .unwrap_or("break_item")
                .to_string(),
        ));
        pairs.push((
            format!("eclock.{index}.on_fill_text"),
            on_fill
                .and_then(|v| v.get("text"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
        ));
        pairs.push((
            format!("eclock.{index}.on_fill_stinger"),
            on_fill
                .and_then(|v| v.get("stinger").or_else(|| v.get("sfx")))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
        ));
        for key in [
            "climate",
            "encounter",
            "status",
            "rounds",
            "event",
            "ability",
        ] {
            pairs.push((
                format!("eclock.{index}.on_fill_{key}"),
                on_fill
                    .and_then(|v| v.get(key))
                    .map(|v| match v {
                        serde_json::Value::Number(n) => n.to_string(),
                        serde_json::Value::String(text) => text.clone(),
                        _ => String::new(),
                    })
                    .unwrap_or_default(),
            ));
        }
        pairs.push((
            format!("eclock.{index}.chance"),
            on_fill
                .and_then(|v| v.get("chance"))
                .map(|v| match v {
                    serde_json::Value::Number(n) => n.to_string(),
                    serde_json::Value::String(text) => text.clone(),
                    _ => String::new(),
                })
                .unwrap_or_default(),
        ));
        pairs.push((
            format!("eclock.{index}.miss_text"),
            on_fill
                .and_then(|v| v.get("miss_text"))
                .and_then(|v| v.as_str())
                .unwrap_or("")
                .to_string(),
        ));
    }
}

pub(super) fn sound_pairs(pairs: &mut Vec<(String, String)>, key: &str, sound: &Sound) {
    pairs.push((format!("sound.{key}"), sound.file.clone()));
    pairs.push((format!("gain.{key}"), sound.gain.clone()));
}
