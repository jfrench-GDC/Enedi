//! Remaining GM context lines that read the live campaign and the authored places.
//!
//! Combat, light, exits, dice hands, the captain, and readable pages come from
//! the campaign document. A hidden page or an unnamed way out stays unnamed.

use crate::light;
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};

/// Lines the GM may read from the current fight, place, and hands.
pub fn lines(campaign: &Value, book: &Value) -> Value {
    let loc_id = text(campaign.get("current_location"));
    let pc = first_pc(campaign);
    let scene = pc.map(|row| scene_of(row, &loc_id)).unwrap_or_default();
    let threat = scene
        .get("threat")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    json!({
        "protocol": protocol_lines(campaign, book),
        "attempt": attempt_lines(book),
        "combat": combat_lines(campaign, book, pc, &scene, threat, &loc_id),
        "light": light_lines(campaign, book, pc, &scene, &loc_id),
        "exits": exit_lines(campaign, book, pc, &scene, threat, &loc_id),
        "dice": dice_lines(campaign, pc, &scene, &loc_id),
        "captain": captain_lines(campaign, pc, &scene),
        "seen": seen_lines(campaign, &scene, &loc_id),
        "pages": page_lines(campaign, pc, &loc_id),
        "quiet": quiet_lines(campaign, pc, threat),
    })
}

fn protocol_lines(campaign: &Value, book: &Value) -> Vec<String> {
    let Some(meta) = entity_of(campaign, "__quorum__") else {
        return Vec::new();
    };
    let state = meta.get("data").cloned().unwrap_or(json!({}));
    let Some(protocol) = book.get("protocol").filter(|value| value.is_object()) else {
        return Vec::new();
    };
    let frame = state
        .get("frame")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let ledger = state
        .get("ledger")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let pulse = int(state.get("pulse")).max(1);
    let ticks = int(state.get("ticks"));
    let drift = int(state.get("drift"));
    let max_drift = {
        let stored = int(state.get("max_drift"));
        if stored == 0 {
            int(protocol.get("max_drift")).max(1)
        } else {
            stored
        }
    };
    let cache = state
        .get("cache")
        .and_then(Value::as_array)
        .map(|rows| rows.len())
        .unwrap_or(0);
    let mut lines = vec![format!(
        "Pulse {pulse}: {ticks} ticks, {drift}/{max_drift} Drift, {cache} cache facts remaining."
    )];
    if protocol.get("host").and_then(Value::as_bool) == Some(true) {
        let max_open = protocol.get("max_open_challenges");
        let challenge_text = if max_open.is_none() || max_open == Some(&Value::Null) {
            "no challenge limit".into()
        } else {
            format!("at most {} open challenges", int(max_open))
        };
        lines.push(format!(
            "Lock requires {} party seals on a grounded Frame and {challenge_text}. The clock fails at {} ticks or less.",
            int(protocol.get("min_seals")),
            int(protocol.get("ticks_lte")),
        ));
    }
    if state.get("locked").and_then(Value::as_bool) == Some(true) {
        lines.push("Frame locked.".into());
    } else if state.get("failed").and_then(Value::as_bool) == Some(true) {
        lines.push(text(state.get("fail_reason")));
    }
    lines.push("Ledger (these are the citable ids):".into());
    for fact in &ledger {
        lines.push(format!(
            "  - {}: {}",
            text(fact.get("id")),
            text(fact.get("text"))
        ));
    }
    lines.push(format!("Frame {}:", frame_digest(&frame)));
    for warrant in &frame {
        lines.push(format!(
            "  - {}: {}",
            text(warrant.get("id")),
            text(warrant.get("text"))
        ));
    }
    let seats: Vec<String> = entities(campaign)
        .filter(|entity| kind(entity) == "pc")
        .map(|entity| {
            format!(
                "{} ({}, {} Attention)",
                id_of(entity),
                text(entity.pointer("/data/role")),
                int(entity.pointer("/data/attention")),
            )
        })
        .collect();
    lines.push(format!("Seats: {}", seats.join(", ")));
    lines
}

fn attempt_lines(book: &Value) -> Vec<String> {
    let note = text(book.get("attempt_note"));
    if note.is_empty() {
        Vec::new()
    } else {
        vec![note]
    }
}

fn combat_lines(
    campaign: &Value,
    book: &Value,
    pc: Option<&Value>,
    scene: &Map<String, Value>,
    threat: bool,
    loc_id: &str,
) -> Vec<String> {
    let Some(pc) = pc else {
        return Vec::new();
    };
    let pending = pc
        .pointer("/data/pending_attack")
        .filter(|value| truthy(value));
    if !threat && pending.is_none() {
        return Vec::new();
    }
    let round = int(scene.get("combat_round")).max(1);
    let mut lines = vec![if round <= 1 {
        "Combat has just begun (round 1).".into()
    } else if round == 2 {
        "Combat — round 2. The opening exchange is over; keep going from here.".into()
    } else {
        format!(
            "Combat — round {round}. This fight has been going for a while. Do not re-introduce the enemy or replay the first clash; continue from the wounds and pressure already on the table."
        )
    }];
    let foes: Vec<String> = entities(campaign)
        .filter(|entity| kind(entity) == "enemy" && alive(entity) && loc_of(entity) == loc_id)
        .map(|entity| {
            let max_hp = entity
                .pointer("/data/max_hp")
                .or_else(|| entity.pointer("/data/hp"));
            if max_hp.is_some() && !matches!(max_hp, Some(Value::Null)) {
                format!(
                    "{} ({}/{} hp)",
                    name_of(entity),
                    display(entity.pointer("/data/hp")),
                    display(max_hp)
                )
            } else {
                name_of(entity).to_string()
            }
        })
        .collect();
    if !foes.is_empty() {
        lines.push(format!("Foes still up: {}.", foes.join("; ")));
    }
    if pending.is_some() {
        lines.push("An enemy blow is pending — resolve or react before a new attack.".into());
        if let Some(reason) = reaction_block(book, pc) {
            lines.push(format!(
                "No counter action is left: {reason} The only move is to take the blow."
            ));
        }
    }
    lines
}

fn light_lines(
    campaign: &Value,
    book: &Value,
    pc: Option<&Value>,
    scene: &Map<String, Value>,
    loc_id: &str,
) -> Vec<String> {
    let Some(place) = entity_of(campaign, loc_id) else {
        return Vec::new();
    };
    let status = text(place.pointer("/data/environment")).to_ascii_lowercase();
    if status.is_empty() {
        return Vec::new();
    }
    let weather: Vec<String> = place
        .pointer("/data/weather")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|row| text(Some(row)).to_ascii_lowercase())
        .filter(|row| !row.is_empty())
        .collect();
    let sources = light_sources(campaign, pc, scene, loc_id);
    let world = book.get("world").cloned().unwrap_or(json!({}));
    let rules = book.get("rules").cloned().unwrap_or(json!({}));
    let (level, drain, tier) = light::gm_reading(&status, &sources, &weather, &world, &rules);
    let sky = if weather.is_empty() {
        String::new()
    } else {
        format!(" + {}", weather.join(", "))
    };
    let mut lines = vec![format!(
        "  light: {status}{sky} (active light +{tier} → {level}; sanity {drain:+} per round)"
    )];
    if !sources.is_empty() {
        let names: Vec<String> = sources
            .iter()
            .map(|src| {
                let name = text(src.get("name"));
                if name.is_empty() {
                    text(src.get("id"))
                } else {
                    name
                }
            })
            .collect();
        lines.push(format!("  light comes from: {}", names.join(", ")));
    }
    lines
}

fn exit_lines(
    campaign: &Value,
    book: &Value,
    pc: Option<&Value>,
    scene: &Map<String, Value>,
    threat: bool,
    loc_id: &str,
) -> Vec<String> {
    if loc_id.is_empty() {
        return Vec::new();
    }
    let pending = pc
        .and_then(|row| row.pointer("/data/pending_attack"))
        .is_some_and(truthy);
    let blocked = pending || (threat && living_enemy_here(campaign, loc_id));
    if blocked {
        return vec![
            "The way out is shut: a foe still stands here. Do not emit move, force_exit, or depart until they fall.".into(),
        ];
    }
    let authored = book
        .get("locations")
        .and_then(Value::as_object)
        .and_then(|rows| rows.get(loc_id));
    let exits: Vec<String> = authored
        .and_then(|row| row.get("exits"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|row| row.as_str().map(str::to_string))
        .collect();
    if exits.is_empty() {
        return vec!["Ways out: none. The engine will refuse a move from here.".into()];
    }
    let known: Vec<String> = pc
        .and_then(|row| row.pointer("/data/known_places"))
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|row| text(Some(row)))
        .collect();
    let mut named = Vec::new();
    let mut unnamed = Vec::new();
    for dest_id in exits {
        let dest = book
            .get("locations")
            .and_then(Value::as_object)
            .and_then(|rows| rows.get(&dest_id));
        let suffix = lock_suffix(campaign, pc, scene, loc_id, &dest_id);
        if known.iter().any(|id| id == &dest_id) {
            if let Some(dest) = dest {
                named.push(format!("{} ({dest_id}){suffix}", name_of(dest)));
            } else {
                unnamed.push(format!(
                    "{dest_id} (unnamed — do not speak a name for this way){suffix}"
                ));
            }
        } else {
            unnamed.push(format!(
                "{dest_id} (unnamed — do not speak a name for this way){suffix}"
            ));
        }
    }
    let mut lines = Vec::new();
    if !named.is_empty() {
        lines.push(format!("Ways out the player knows: {}", named.join("; ")));
    }
    if !unnamed.is_empty() {
        lines.push(format!(
            "Ways out the player has not learned the name of (the engine still accepts the id): {}",
            unnamed.join("; ")
        ));
    }
    lines
}

fn dice_lines(
    campaign: &Value,
    pc: Option<&Value>,
    scene: &Map<String, Value>,
    loc_id: &str,
) -> Vec<String> {
    let holders: Vec<&Value> = entities(campaign)
        .filter(|entity| kind(entity) == "pc" && entity.pointer("/data/dice").is_some_and(truthy))
        .collect();
    if holders.is_empty() {
        return Vec::new();
    }
    let mut lines = vec!["Dicebound — hand and pool (use roll_round then use_ability):".into()];
    for entity in holders {
        let pool = entity
            .pointer("/data/pool")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        let pool_s = if pool.is_empty() {
            "(empty — roll_round first)".into()
        } else {
            pool.iter()
                .map(|(key, value)| format!("{key} x{}", display(Some(value))))
                .collect::<Vec<_>>()
                .join(", ")
        };
        let san = entity
            .pointer("/data/sanity")
            .map(|value| format!(", sanity {}", display(Some(value))))
            .unwrap_or_default();
        lines.push(format!("  - {} pool: {pool_s}{san}", name_of(entity)));
        let carried: Vec<String> = entity
            .pointer("/data/inventory")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|card| card.get("name").and_then(Value::as_str))
            .filter(|name| !name.is_empty())
            .map(str::to_string)
            .collect();
        if !carried.is_empty() {
            lines.push(format!("      carrying: {}", carried.join(", ")));
        }
        if let Some(prof) = entity
            .pointer("/data/proficiency")
            .and_then(Value::as_object)
        {
            if !prof.is_empty() {
                let bits: Vec<String> = prof
                    .iter()
                    .map(|(key, value)| format!("{key} +{}", display(Some(value))))
                    .collect();
                lines.push(format!("      proficiency: {}", bits.join(", ")));
            }
        }
        for card in entity
            .pointer("/data/inventory")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some(abils) = card.get("abilities").and_then(Value::as_array) else {
                continue;
            };
            if abils.is_empty() {
                continue;
            }
            for ab in abils {
                let cost = ab
                    .get("cost")
                    .and_then(Value::as_object)
                    .map(|rows| {
                        rows.iter()
                            .map(|(key, value)| format!("{key}x{}", display(Some(value))))
                            .collect::<Vec<_>>()
                            .join(", ")
                    })
                    .filter(|text| !text.is_empty())
                    .unwrap_or_else(|| "free".into());
                let mut chk = String::new();
                if let Some(check) = ab.get("check").filter(|value| truthy(value)) {
                    let mut bits = vec![format!(
                        "{} DC {}",
                        text(check.get("ability")),
                        display(check.get("dc"))
                    )];
                    if let Some(tag) = check.get("tag").filter(|value| truthy(value)) {
                        bits.push(format!("tag {}", display(Some(tag))));
                    }
                    if let Some(partial) = check.get("partial").filter(|value| truthy(value)) {
                        bits.push(format!("partial {}", display(Some(partial))));
                    }
                    chk = format!(" (check {})", bits.join(", "));
                }
                lines.push(format!(
                    "      • {}.{}: {cost}{chk}",
                    text(card.get("name")).if_empty("?"),
                    text(ab.get("name")).if_empty("?"),
                ));
            }
        }
        let hands = hands_of(entity);
        let in_combat = entity.pointer("/data/pending_attack").is_some_and(truthy)
            || scene
                .get("threat")
                .and_then(Value::as_bool)
                .unwrap_or(false);
        let hand_bits: Vec<String> = hands
            .iter()
            .map(|item_id| {
                if hand_ready(entity, item_id) {
                    item_id.clone()
                } else {
                    format!("{item_id} (readied, active next round)")
                }
            })
            .collect();
        let fight = if in_combat {
            let rnd = int(scene.get("combat_round"));
            if rnd > 0 {
                format!("; IN COMBAT — round {rnd} — only an active hand item may be played")
            } else {
                "; IN COMBAT — only an active hand item may be played".into()
            }
        } else {
            "; out of combat — pack items may be used".into()
        };
        let held = if hand_bits.is_empty() {
            "(empty)".into()
        } else {
            hand_bits.join(", ")
        };
        lines.push(format!("      hands: {held}{fight}"));
        let revealed: Vec<String> = scene
            .get("revealed")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|row| text(Some(row)))
            .collect();
        let quick: Vec<String> = entities(campaign)
            .filter(|object| {
                kind(object) == "object"
                    && text(object.pointer("/data/at")) == loc_id
                    && object.pointer("/data/improvised").is_some_and(truthy)
                    && revealed.iter().any(|id| id == id_of(object))
            })
            .map(|object| name_of(object).to_string())
            .collect();
        if !quick.is_empty() {
            lines.push(format!(
                "      improvised within reach (same-round quick actions): {}",
                quick.join(", ")
            ));
        }
        let _ = pc;
    }
    lines
}

fn captain_lines(campaign: &Value, pc: Option<&Value>, scene: &Map<String, Value>) -> Vec<String> {
    let state = captain_state(campaign, scene);
    let mut lines = Vec::new();
    match state.as_deref() {
        Some("escaped") => {
            lines.push("Scene: the player left with the captain. The dock is behind them.".into());
        }
        Some("left") => {
            lines.push(
                "Scene: the captain has cast off without the player. Do not speak as him; he is not here.".into(),
            );
        }
        Some("here") => {
            lines.push(
                "Scene: the captain is at the tiller. Speak only as him when addressed. His HARD CEILING below is the whole of what he may say — answer the player's words as a person; do not dump every fact; asked beyond the ceiling he hedges or refuses (no invented prisons, kings, or inland secrets). If he plainly agrees to take the player off, emit {\"type\": \"depart\"}; if the player sends him away, emit {\"type\": \"remain\"}. If a plea to leave is genuinely in doubt, emit {\"type\": \"talk\", \"topic\": \"plea\"} (Resolve DC 12) and stop.".into(),
            );
            let knife = world_item(campaign, "knife");
            let holds_knife = pc.is_some_and(|row| has_item(row, "knife"));
            let revealed_by = entity_of(campaign, "the-captain")
                .and_then(|captain| captain.pointer("/data/knife/revealed_by"))
                .and_then(Value::as_str)
                .unwrap_or("")
                .trim();
            let mentioned = scene
                .get("knife_mentioned")
                .and_then(Value::as_bool)
                .unwrap_or(false)
                || revealed_by.is_empty();
            if knife.is_some_and(|item| text(item.pointer("/data/held_by")) == "the-captain")
                && pc.is_some()
                && !holds_knife
                && !mentioned
            {
                lines.push(
                    "The skiffman keeps a knife on his belt, but he has not brought it up yet and the player does not know of it. When he answers the player's question (talk topic ask), he mentions it in his own words: his hand stays on it; it is the only thing he trusts in the fog. Do not emit a knife talk until he has said so. Do not emit take for it.".into(),
                );
            } else if knife.is_some_and(|item| text(item.pointer("/data/held_by")) == "the-captain")
                && pc.is_some()
                && !holds_knife
            {
                lines.push(
                    "Fisher's Knife is on the skiffman's belt, not in the skiff. If their words ask, convince, or talk him into giving it, emit {\"type\": \"talk\", \"topic\": \"knife\", \"ability\": \"ask\"}. He stays. Only after he has refused (the engine records it), if their words force, take, grab, or snatch it, emit ability \"force\": he goes overboard and the player loses 1 Sanity. Before he has refused, force does nothing. Do not name either ability, or that cost, in the narration. Do not emit take for it.".into(),
                );
            }
        }
        _ => {}
    }
    lines
}

fn seen_lines(campaign: &Value, scene: &Map<String, Value>, loc_id: &str) -> Vec<String> {
    let revealed: Vec<String> = scene
        .get("revealed")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|row| text(Some(row)))
        .collect();
    let noticed: Vec<String> = entities(campaign)
        .filter(|entity| {
            kind(entity) == "object"
                && revealed.iter().any(|id| id == id_of(entity))
                && !entity.pointer("/data/improvised").is_some_and(truthy)
        })
        .map(|entity| name_of(entity).to_string())
        .collect();
    let seen_places: Vec<String> = scene
        .get("features")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|row| text(Some(row)))
        .filter(|row| !row.is_empty())
        .collect();
    let mut lines = Vec::new();
    if !seen_places.is_empty() {
        lines.push(format!(
            "Places the player can see: {}.",
            seen_places.join(", ")
        ));
    }
    if !noticed.is_empty() {
        lines.push(format!(
            "Within reach: {}. Do not name any other object.",
            noticed.join(", ")
        ));
    } else if text(scene.get("look")) == "fail" {
        lines.push(
            "Their last look found nothing new. What is openly here is still visible; do not name what the place is hiding.".into(),
        );
    } else {
        lines.push(
            "Only the places listed above are visible. Do not name a hidden place or an unrevealed object.".into(),
        );
    }
    let _ = loc_id;
    lines
}

fn page_lines(campaign: &Value, pc: Option<&Value>, loc_id: &str) -> Vec<String> {
    let Some(pc) = pc else {
        return Vec::new();
    };
    let mut readable = Vec::new();
    for object in entities(campaign) {
        if kind(object) != "object" || page_note(object).is_empty() {
            continue;
        }
        if can_read(campaign, pc, object, loc_id) {
            readable.push(format!("{} ({})", id_of(object), name_of(object)));
        }
    }
    if readable.is_empty() {
        Vec::new()
    } else {
        vec![format!(
            "Pages they can read: {}. If their words read, examine, or study one of these, emit {{\"type\": \"read\", \"actor\": \"pc\", \"item\": \"<id>\"}}. Do not roll. The engine returns the page. Do not invent what it says, and do not name a page that is not in this list.",
            readable.join(", ")
        )]
    }
}

fn quiet_lines(campaign: &Value, pc: Option<&Value>, threat: bool) -> Vec<String> {
    let scene = pc
        .map(|row| scene_of(row, &text(campaign.get("current_location"))))
        .unwrap_or_default();
    if !threat && captain_state(campaign, &scene).as_deref() != Some("escaped") {
        vec!["No threat is apparent yet. Do not invent a threat the state has not shown.".into()]
    } else {
        Vec::new()
    }
}

fn light_sources(
    campaign: &Value,
    pc: Option<&Value>,
    scene: &Map<String, Value>,
    loc_id: &str,
) -> Vec<Value> {
    let mut out = Vec::new();
    if let Some(pc) = pc {
        for item_id in hands_of(pc) {
            if let Some(world) =
                entity_of(campaign, &item_id).or_else(|| world_item(campaign, &item_id))
            {
                push_light(&mut out, world, true);
            }
        }
    }
    let revealed: Vec<String> = scene
        .get("revealed")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|row| text(Some(row)))
        .collect();
    for object in entities(campaign) {
        if kind(object) != "object" || text(object.pointer("/data/at")) != loc_id {
            continue;
        }
        if object.pointer("/data/tucked").is_some_and(truthy)
            && !revealed.iter().any(|id| id == id_of(object))
        {
            continue;
        }
        push_light(&mut out, object, false);
    }
    let seen: Vec<String> = scene
        .get("features")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|row| text(Some(row)))
        .collect();
    if let Some(place) = entity_of(campaign, loc_id) {
        for feat in place
            .pointer("/data/features")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let fid = text(feat.get("id"));
            if !fid.is_empty() && !seen.iter().any(|id| id == &fid) {
                continue;
            }
            let light = int(feat.get("light")).max(0);
            if light > 0 {
                out.push(json!({
                    "id": fid,
                    "name": text(feat.get("name")).if_empty(fid.clone()),
                    "light": light,
                    "held": false,
                    "lit": feat.get("lit").and_then(Value::as_bool) != Some(false),
                }));
            }
        }
    }
    out
}

fn push_light(out: &mut Vec<Value>, world: &Value, held: bool) {
    let light = int(world.pointer("/data/light")).max(0);
    if light <= 0 {
        return;
    }
    out.push(json!({
        "id": id_of(world),
        "name": name_of(world),
        "light": light,
        "held": held,
        "lit": world.pointer("/data/lit").and_then(Value::as_bool) != Some(false),
    }));
}

fn lock_suffix(
    campaign: &Value,
    pc: Option<&Value>,
    scene: &Map<String, Value>,
    loc_id: &str,
    dest_id: &str,
) -> String {
    let Some(place) = entity_of(campaign, loc_id) else {
        return String::new();
    };
    let Some(lock) = place
        .pointer("/data/exit_locks")
        .and_then(Value::as_object)
        .and_then(|rows| rows.get(dest_id))
        .filter(|lock| lock.as_object().is_some_and(|row| !row.is_empty()))
    else {
        return String::new();
    };
    let open = lock_open(campaign, pc, scene, dest_id, lock);
    let mut bits = Vec::new();
    if !open {
        bits.push("locked".into());
        let hint = text(lock.get("hint"));
        if !hint.is_empty() {
            bits.push(hint);
        }
        if let Some(force) = lock.get("force").filter(|value| value.is_object()) {
            let cost = force
                .get("cost")
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            let cost_txt = if cost.is_empty() {
                "free".into()
            } else {
                cost.iter()
                    .map(|(key, value)| format!("{} {key}", display(Some(value))))
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            let affordable = if cost.is_empty() {
                true
            } else if let Some(pc) = pc {
                affordable(pc, &cost)
            } else {
                false
            };
            bits.push(format!(
                "force with force_exit ({cost_txt}{})",
                if affordable {
                    "; affordable"
                } else {
                    "; not enough pool"
                }
            ));
        }
    }
    if bits.is_empty() {
        String::new()
    } else {
        format!(" [{}]", bits.join("; "))
    }
}

fn lock_open(
    campaign: &Value,
    pc: Option<&Value>,
    scene: &Map<String, Value>,
    dest_id: &str,
    lock: &Value,
) -> bool {
    let branches = lock_branches(lock);
    if branches.is_empty() {
        return true;
    }
    branches
        .iter()
        .any(|branch| branch_ok(campaign, pc, scene, dest_id, branch))
}

fn lock_branches(lock: &Value) -> Vec<Value> {
    if let Some(rows) = lock.get("any").and_then(Value::as_array) {
        if !rows.is_empty() {
            return rows.iter().filter(|row| row.is_object()).cloned().collect();
        }
    }
    let mut branch = Map::new();
    for key in ["requires_item", "requires_fact", "requires_feature_open"] {
        let value = text(lock.get(key));
        if !value.is_empty() {
            branch.insert(key.into(), json!(value));
        }
    }
    if lock.get("requires_forced").is_some_and(truthy) {
        branch.insert("requires_forced".into(), json!(true));
    }
    if branch.is_empty() {
        Vec::new()
    } else {
        vec![Value::Object(branch)]
    }
}

fn branch_ok(
    campaign: &Value,
    pc: Option<&Value>,
    scene: &Map<String, Value>,
    dest_id: &str,
    branch: &Value,
) -> bool {
    let need_item = text(branch.get("requires_item"));
    if !need_item.is_empty() && !pc.is_some_and(|row| has_item(row, &need_item)) {
        return false;
    }
    let need_fact = text(branch.get("requires_fact"));
    if !need_fact.is_empty() && !pc.is_some_and(|row| knows_fact(campaign, row, &need_fact)) {
        return false;
    }
    let need_open = text(branch.get("requires_feature_open"));
    if !need_open.is_empty() {
        let examined: Vec<String> = scene
            .get("examined")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|row| text(Some(row)))
            .collect();
        if !examined.iter().any(|id| id == &need_open) {
            return false;
        }
    }
    if branch.get("requires_forced").is_some_and(truthy) {
        let forced: Vec<String> = scene
            .get("forced_exits")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .map(|row| text(Some(row)))
            .collect();
        if !forced.iter().any(|id| id == dest_id) {
            return false;
        }
    }
    true
}

fn reaction_block(book: &Value, pc: &Value) -> Option<String> {
    let pending = pc
        .pointer("/data/pending_attack")
        .filter(|value| truthy(value))?;
    let rules = book.get("rules").cloned().unwrap_or(json!({}));
    let labels = rules.get("labels").cloned().unwrap_or(json!({}));
    if pending.get("hit_lands").is_some_and(truthy) {
        let last = pc
            .pointer("/data/reaction_last/name")
            .and_then(Value::as_str)
            .unwrap_or("react");
        let stored = text(pending.get("hit_text"));
        if !stored.is_empty() {
            return Some(stored);
        }
        let template = text(labels.get("reaction_failed"))
            .if_empty("You failed to {action} — the blow lands.");
        return Some(template.replace("{action}", &last.trim().to_ascii_lowercase()));
    }
    let limit = rules.get("reactions_per_round").and_then(|value| {
        if value.is_boolean() {
            None
        } else {
            value.as_i64().map(|n| n.max(1))
        }
    });
    let used = int(pc.pointer("/data/reactions_used"));
    if limit.is_some_and(|cap| used >= cap) {
        let line =
            text(labels.get("reaction_spent")).if_empty("You have already reacted this round.");
        return Some(line);
    }
    None
}

fn captain_state(campaign: &Value, scene: &Map<String, Value>) -> Option<String> {
    let stored = text(scene.get("captain"));
    if !stored.is_empty() {
        return Some(stored);
    }
    let captain = entity_of(campaign, "the-captain")?;
    let at = loc_of(captain);
    let here = text(campaign.get("current_location"));
    if at.is_empty() || at == here {
        Some("here".into())
    } else {
        None
    }
}

fn can_read(campaign: &Value, pc: &Value, world: &Value, loc_id: &str) -> bool {
    if has_item(pc, id_of(world)) {
        return true;
    }
    if hands_of(pc).iter().any(|id| id == id_of(world)) {
        return true;
    }
    let holder = text(world.pointer("/data/held_by"));
    if holder == id_of(pc) || holder == "pc" {
        return true;
    }
    if text(world.pointer("/data/at")) != loc_id {
        return false;
    }
    let scene = scene_of(pc, loc_id);
    scene
        .get("revealed")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .any(|row| text(Some(row)) == id_of(world))
        && {
            let _ = campaign;
            true
        }
}

fn page_note(world: &Value) -> String {
    let body = text(world.pointer("/data/text"));
    if !body.is_empty() {
        return body;
    }
    text(world.pointer("/data/found"))
}

fn has_item(pc: &Value, item: &str) -> bool {
    let wanted = item.to_ascii_lowercase();
    pc.pointer("/data/inventory")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .any(|card| {
            if let Some(row) = card.as_object() {
                text(row.get("id")).eq_ignore_ascii_case(&wanted)
                    || text(row.get("name")).eq_ignore_ascii_case(&wanted)
            } else {
                text(Some(card)).eq_ignore_ascii_case(&wanted)
            }
        })
}

fn knows_fact(campaign: &Value, pc: &Value, fact_id: &str) -> bool {
    campaign
        .get("facts")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .find(|fact| text(fact.get("id")) == fact_id)
        .is_some_and(|fact| {
            fact.get("known_by")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .any(|id| text(Some(id)) == id_of(pc))
        })
}

fn affordable(pc: &Value, cost: &Map<String, Value>) -> bool {
    let pool = pc
        .pointer("/data/pool")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    cost.iter()
        .all(|(key, value)| int(pool.get(key)) >= int(Some(value)))
}

fn hands_of(entity: &Value) -> Vec<String> {
    entity
        .pointer("/data/hands")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .map(|row| text(Some(row)))
        .filter(|row| !row.is_empty())
        .collect()
}

fn hand_ready(entity: &Value, item_id: &str) -> bool {
    let at = entity
        .pointer("/data/hand_ready")
        .and_then(Value::as_object)
        .and_then(|rows| rows.get(item_id))
        .map(|value| int(Some(value)))
        .unwrap_or(0);
    int(entity.pointer("/data/round_token")) >= at
}

fn world_item<'a>(campaign: &'a Value, item: &str) -> Option<&'a Value> {
    let key = item.trim().to_ascii_lowercase();
    entities(campaign).find(|entity| {
        kind(entity) == "object"
            && (id_of(entity).eq_ignore_ascii_case(&key)
                || name_of(entity).eq_ignore_ascii_case(&key))
    })
}

fn scene_of(pc: &Value, loc_id: &str) -> Map<String, Value> {
    pc.pointer("/data/scenes")
        .and_then(Value::as_object)
        .and_then(|rows| rows.get(loc_id))
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default()
}

fn frame_digest(frame: &[Value]) -> String {
    let mut rows = Vec::new();
    for warrant in frame {
        let mut cites: Vec<String> = warrant
            .get("cites")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|cite| cite.as_str())
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_string)
            .collect();
        cites.sort();
        let mut row = Map::new();
        row.insert("cites".into(), json!(cites));
        row.insert(
            "gap".into(),
            json!(warrant.get("gap").and_then(Value::as_bool).unwrap_or(false)),
        );
        row.insert("id".into(), json!(text(warrant.get("id"))));
        row.insert("text".into(), json!(text(warrant.get("text"))));
        rows.push(Value::Object(row));
    }
    let payload = serde_json::to_string(&rows).unwrap_or_default();
    format!("{:x}", Sha256::digest(payload.as_bytes()))[..12].to_string()
}

fn first_pc(campaign: &Value) -> Option<&Value> {
    entities(campaign).find(|entity| kind(entity) == "pc")
}

fn living_enemy_here(campaign: &Value, loc_id: &str) -> bool {
    entities(campaign)
        .any(|entity| kind(entity) == "enemy" && alive(entity) && loc_of(entity) == loc_id)
}

fn entities(campaign: &Value) -> impl Iterator<Item = &Value> {
    campaign
        .get("entities")
        .and_then(Value::as_object)
        .into_iter()
        .flat_map(|rows| rows.values())
}

fn entity_of<'a>(campaign: &'a Value, id: &str) -> Option<&'a Value> {
    campaign
        .get("entities")
        .and_then(Value::as_object)
        .and_then(|rows| rows.get(id))
}

fn kind(entity: &Value) -> &str {
    entity.get("kind").and_then(Value::as_str).unwrap_or("")
}

fn id_of(entity: &Value) -> &str {
    entity.get("id").and_then(Value::as_str).unwrap_or("")
}

fn name_of(entity: &Value) -> &str {
    entity.get("name").and_then(Value::as_str).unwrap_or("")
}

fn loc_of(entity: &Value) -> &str {
    entity
        .pointer("/data/location")
        .and_then(Value::as_str)
        .unwrap_or("")
}

fn alive(entity: &Value) -> bool {
    if entity
        .pointer("/data/conditions")
        .and_then(Value::as_array)
        .is_some_and(|rows| rows.iter().any(|item| item.as_str() == Some("dead")))
    {
        return false;
    }
    match entity.pointer("/data/hp") {
        Some(Value::Number(hp)) => hp.as_f64().unwrap_or(1.0) > 0.0,
        _ => true,
    }
}

fn text(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.trim().to_string(),
        Some(Value::Number(number)) => number.to_string(),
        Some(Value::Bool(flag)) => flag.to_string(),
        _ => String::new(),
    }
}

fn int(value: Option<&Value>) -> i64 {
    match value {
        Some(Value::Number(number)) => number
            .as_i64()
            .or_else(|| number.as_f64().map(|n| n as i64))
            .unwrap_or(0),
        Some(Value::String(text)) => text.parse().unwrap_or(0),
        _ => 0,
    }
}

fn display(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(number)) => number.to_string(),
        Some(Value::Bool(flag)) => flag.to_string(),
        Some(other) => other.to_string(),
        None => String::new(),
    }
}

fn truthy(value: &Value) -> bool {
    match value {
        Value::Null => false,
        Value::Bool(flag) => *flag,
        Value::Number(number) => number.as_f64().unwrap_or(0.0) != 0.0,
        Value::String(text) => !text.is_empty(),
        Value::Array(rows) => !rows.is_empty(),
        Value::Object(rows) => !rows.is_empty(),
    }
}

trait IfEmpty {
    fn if_empty(self, fallback: impl Into<String>) -> String;
}

impl IfEmpty for String {
    fn if_empty(self, fallback: impl Into<String>) -> String {
        if self.is_empty() {
            fallback.into()
        } else {
            self
        }
    }
}

impl IfEmpty for &str {
    fn if_empty(self, fallback: impl Into<String>) -> String {
        if self.is_empty() {
            fallback.into()
        } else {
            self.to_string()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dock() -> (Value, Value) {
        let campaign = json!({
            "current_location": "quay",
            "entities": {
                "pc": {"id": "pc", "kind": "pc", "name": "Ada", "data": {
                    "dice": [{"faces": [1, 2, 3, 4]}],
                    "pool": {"Might": 2},
                    "sanity": 4,
                    "proficiency": {"Might": 1},
                    "hands": ["lamp"],
                    "inventory": [{"id": "lamp", "name": "Lamp", "kind": "tool", "abilities": [
                        {"name": "shine", "cost": {"Might": 1}}
                    ]}],
                    "known_places": ["lane"],
                    "scenes": {"quay": {"revealed": ["lamp", "crate"], "features": ["post"], "threat": false}}
                }},
                "quay": {"id": "quay", "kind": "location", "name": "Quay", "data": {
                    "environment": "darkness",
                    "weather": ["fog"],
                    "features": [{"id": "post", "name": "Lamp post", "light": 1}]
                }},
                "lamp": {"id": "lamp", "kind": "object", "name": "Lamp", "data": {
                    "at": "quay", "light": 2, "held_by": "pc"
                }},
                "crate": {"id": "crate", "kind": "object", "name": "Crate", "data": {
                    "at": "quay", "text": "A sealed crate."
                }},
                "chart": {"id": "chart", "kind": "object", "name": "Chart", "data": {
                    "at": "quay", "text": "Hidden marks."
                }}
            }
        });
        let book = json!({
            "world": {"climates": {
                "lit": {"severity": -1, "vision": 0, "sanity": 0},
                "dim": {"severity": 0, "vision": 0, "sanity": 0},
                "fog": {"severity": 1, "vision": 1, "sanity": -1, "weather": true},
                "darkness": {"severity": 2, "vision": 2, "sanity": -2},
                "pitch": {"severity": 3, "vision": 3, "sanity": -3}
            }},
            "locations": {
                "quay": {"name": "Quay", "exits": ["lane", "steps"]},
                "lane": {"name": "Lane", "exits": ["quay"]},
                "steps": {"name": "Steps", "exits": ["quay"]}
            }
        });
        (campaign, book)
    }

    #[test]
    fn a_held_lamp_lifts_the_dark_and_an_unnamed_exit_stays_unnamed() {
        let (campaign, book) = dock();
        let play = lines(&campaign, &book);
        let blob = play.to_string();
        assert!(blob.contains("light: darkness + fog"));
        assert!(blob.contains("Lamp"));
        assert!(blob.contains("Ways out the player knows: Lane (lane)"));
        assert!(blob.contains("steps (unnamed"));
        assert!(!blob.contains("Steps (steps)"));
        assert!(blob.contains("Pages they can read: crate (Crate)"));
        assert!(!blob.contains("chart (Chart)"));
        assert!(blob.contains("Might x2"));
        let mut darker = campaign.clone();
        darker["entities"]["pc"]["data"]["hands"] = json!([]);
        let after = lines(&darker, &book);
        assert_ne!(play["light"], after["light"]);
    }

    #[test]
    fn a_live_threat_names_the_round_and_shuts_the_way_out() {
        let (mut campaign, book) = dock();
        campaign["entities"]["foe"] = json!({
            "id": "foe", "kind": "enemy", "name": "Brute",
            "data": {"location": "quay", "hp": 4, "max_hp": 6}
        });
        campaign["entities"]["pc"]["data"]["scenes"]["quay"]["threat"] = json!(true);
        campaign["entities"]["pc"]["data"]["scenes"]["quay"]["combat_round"] = json!(2);
        let play = lines(&campaign, &book);
        let blob = play.to_string();
        assert!(blob.contains("Combat — round 2"));
        assert!(blob.contains("Brute (4/6 hp)"));
        assert!(blob.contains("The way out is shut"));
        assert!(play["quiet"].as_array().unwrap().is_empty());
    }
}
