//! A new game of a built-in ruleset, laid out from its scenario document, and
//! what a saved one needs when it is opened again.

use serde_json::{json, Map, Value};

use super::journal::Moment;
use super::table::{missing, now, refuse, Play, Table};
use super::value::*;

pub(super) const VERBS: &[(&str, &str)] = &[
    ("study", "study_mark"),
    ("recall", "recall_mark"),
    ("resolve", "resolve_pending"),
];
pub(super) const PHASES: &[&str] = &["combat", "noncombat", "either"];

/// Detail from character creation that sheets show beside the numbers.
pub(super) const CREATED: &[&str] = &[
    "scores",
    "concept",
    "features",
    "proficiencies",
    "feats",
    "spells",
    "defences",
    "surges",
    "max_surges",
    "surge_value",
    "bloodied",
    "playbook",
    "alias",
    "vice",
    "vice_purveyor",
    "special_abilities",
    "max_trauma",
    "clan",
    "sire",
    "chronicle",
    "generation",
    "blood_per_turn",
    "nature",
    "demeanor",
    "disciplines",
    "backgrounds",
    "virtues",
    "humanity_bonus",
    "willpower_bonus",
    "freebies_left",
    "health_marked",
    "merits",
    "flaws",
    "talents",
    "mutations",
    "advantages",
    "disadvantages",
    "quirks",
    "secondary",
    "skill_points",
    "thrust",
    "swing",
    "points",
    "points_left",
    "points_spent",
    "life_form",
    "type",
    "starting_ability",
    "starting_loot",
    "stat_points",
    "effort_points",
    "effort_bonus",
    "basic_loot",
    "hearts",
    "defense",
    "alignment",
    "languages",
    "speed",
    "initiative",
    "focus",
    "archetype",
    "key_attribute",
    "key_skill",
    "friend",
    "rival",
    "drives",
    "description",
    "method",
    "race",
    "deity",
    "point_buy",
    "skill_ranks",
    "domains",
    "background_choice",
    "asi_choice",
    "class_skills",
    "extra_skills",
    "expertise",
    "proficiency_bonus",
    "traits_text",
    "ideals",
    "bonds",
    "flaws_text",
    "human_bonus",
    "trained",
    "at_will",
    "encounter",
    "daily",
    "weapon",
    "armour",
    "shield",
    "weapon_damage",
    "weapon_ability",
    "weapon_proficiency",
    "skill_dice",
    "special_dice",
    "mastered",
    "trade",
    "belief",
    "parentage",
    "items",
    "rolled",
    "hp_roll",
    "thac0",
    "hunger",
    "power",
    "hit_dice",
    "fields",
    "tracks",
];

/// Lay out a new campaign. `rules` holds the ruleset's `profile` and `runtime`.
pub(crate) fn campaign(
    document: &Value,
    rules: &Value,
    id: &str,
    seed: Option<i64>,
) -> Play<Value> {
    let ruleset = text(&document["ruleset"]).to_lowercase();
    let runtime = &rules["runtime"];
    let checks = pinned_checks(runtime);
    if checks["kind"] != "checks" {
        return missing("a new game of these rules");
    }
    // A protocol of the book's own is pinned whole, with its checks inside.
    let own_protocol = runtime["kind"] == "declarative";
    let debate = &checks["spec"]["frame"];
    if truthy(&rules["profile"]["quorum"]) && !debate.is_object() {
        return missing("a new debate");
    }
    let start = raw_text(&document["starting_location"]);
    let locations = indexed(&document["locations"])?;
    let items = indexed(&document["items"])?;
    let npcs = indexed(&document["npcs"])?;
    let mut people = Map::new();
    let mut place = |id: &str, kind: &str, name: String, data: Value| {
        people.insert(
            id.to_string(),
            json!({"id": id, "kind": kind, "name": name, "data": data}),
        );
    };
    for (key, row) in &npcs {
        place(&own_id(row, key), "npc", raw_text(&row["name"]), npc(row));
    }
    for (key, row) in &items {
        place(
            &own_id(row, key),
            "object",
            raw_text(&row["name"]),
            item(row),
        );
    }
    for (key, row) in &locations {
        place(
            &own_id(row, key),
            "location",
            raw_text(&row["name"]),
            location(row),
        );
    }
    for member in rows(&document["party"]) {
        let id = either(
            raw_text(&member["id"]),
            either(raw_text(&member["name"]), "pc"),
        );
        let tuned = if own_protocol {
            &Value::Null
        } else {
            &rules["profile"]["rules"]
        };
        let data = character(document, member, &start, &items, tuned);
        place(&id, "pc", either(raw_text(&member["name"]), "PC"), data);
    }
    for (key, meeting) in indexed(&document["encounters"])? {
        let meeting_id = own_id(&meeting, &key);
        for foe in rows(&meeting["enemies"]) {
            let name = either(raw_text(&foe["name"]), "enemy");
            let id = either(raw_text(&foe["id"]), format!("enemy-{name}"));
            let mut data = enemy(foe, &meeting, &meeting_id);
            if own_protocol {
                data["hidden"] = json!(truthy(&foe["hidden"]));
            }
            place(&id, "enemy", name, data);
        }
    }
    if own_protocol {
        stand_in_places(&mut people, &locations);
    }
    let at = now();
    let mut campaign = json!({
        "id": id, "scenario_id": raw_text(&document["id"]), "ruleset": ruleset,
        "status": "active", "created_at": at, "updated_at": at,
        "current_location": (!start.is_empty()).then_some(start),
        "objectives": aims(document), "entities": people, "edges": attitudes(&npcs),
        "facts": facts(document), "roll_log": [], "event_log": [], "utterances": [],
        "runtime": runtime, "procedure_state": {}, "play_source": "unknown",
        "scenario_revision": null, "seed": null, "deterministic": true, "roller_state": null,
    });
    if debate.is_object() {
        super::debate::lay_out(&mut campaign, document, debate)?;
    }
    index(&mut campaign);
    choose_case(&mut campaign, &document["case_variants"], seed);
    Ok(campaign)
}

/// The checks a game was started with, on their own or inside a book's protocol.
pub(super) fn pinned_checks(runtime: &Value) -> &Value {
    if runtime["kind"] == "declarative" {
        &runtime["check"]
    } else {
        runtime
    }
}

/// Someone who was put at a place by its name stands at its id.
fn stand_in_places(people: &mut Map<String, Value>, locations: &Map<String, Value>) {
    for person in people.values_mut() {
        if !["pc", "npc", "enemy"].contains(&text(&person["kind"]).as_str()) {
            continue;
        }
        let Some(named) = person["data"]["location"].as_str() else {
            continue;
        };
        if let Some((id, _)) = found(locations, named) {
            person["data"]["location"] = json!(id);
        }
    }
}

/// Everyone sees where they stand as a saved game opens. Doing it again adds nothing.
pub(crate) fn open(table: &mut Table) {
    let here = table.here();
    let party = table.ids_of("pc");
    if !here.is_empty() {
        for who in &party {
            table.reveal_adjacent(who, &here);
            table.unlock(who, &Moment::new("start", ""));
        }
    }
    index(&mut table.campaign);
    table.relate_speech();
    table.settle();
    for who in &party {
        let carried: Vec<String> = rows(&table.data(who)["inventory"])
            .iter()
            .map(|card| raw_text(&card["id"]))
            .chain(table.hands(who))
            .filter(|id| !id.is_empty())
            .collect();
        for item in carried {
            table.note_item(who, &item);
        }
    }
}

/// The rows of a section by their id, or by name where they have none.
fn indexed(section: &Value) -> Play<Map<String, Value>> {
    let mut out = Map::new();
    for row in rows(section) {
        let key = either(raw_text(&row["id"]), raw_text(&row["name"]));
        if key.is_empty() {
            return refuse("A row in this scenario has no id or name");
        }
        out.insert(key, row.clone());
    }
    Ok(out)
}

fn own_id(row: &Value, key: &str) -> String {
    either(raw_text(&row["id"]), key)
}

fn or_else(value: &Value, unset: Value) -> Value {
    if value.is_null() {
        unset
    } else {
        value.clone()
    }
}

/// One value on its own counts as a list of one.
fn listed(value: &Value) -> Vec<Value> {
    match value {
        Value::Null => Vec::new(),
        Value::Array(rows) => rows.clone(),
        one => vec![one.clone()],
    }
}

fn without(row: &Value, taken: &[&str]) -> Map<String, Value> {
    fields(row)
        .into_iter()
        .filter(|(key, _)| !taken.contains(&key.as_str()))
        .collect()
}

pub(super) fn npc(row: &Value) -> Value {
    let mut data = json!({
        "personality": or_else(&row["personality"], json!("")),
        "motivations": or_else(&row["motivations"], json!("")),
        "knowledge": listed(&row["knowledge"]), "relationships": listed(&row["relationships"]),
    });
    let taken = [
        "id",
        "name",
        "personality",
        "motivations",
        "knowledge",
        "relationships",
        "reacts_to",
    ];
    extend(&mut data, without(row, &taken));
    data
}

fn item(row: &Value) -> Value {
    let mut data = json!({
        "kind": raw_text(&row["kind"]), "effect": row["effect"], "light": whole(&row["light"]),
        "abilities": rows(&row["abilities"]),
    });
    let taken = ["id", "name", "kind", "effect", "abilities", "light"];
    extend(&mut data, without(row, &taken));
    data
}

fn extend(data: &mut Value, more: Map<String, Value>) {
    if let Some(data) = data.as_object_mut() {
        data.extend(more);
    }
}

/// A mixer level between silent and full, when one is written.
fn gain(value: &Value) -> Value {
    let level = match value {
        Value::String(text) => text.trim().parse().ok(),
        value => value.as_f64(),
    };
    level.map_or(Value::Null, |level: f64| json!(level.clamp(0.0, 1.0)))
}

/// What a place keeps from its scenario.
pub(super) fn location(row: &Value) -> Value {
    let sounds = &row["ambience"];
    let (bed, mut layers) = match rows(sounds).split_first() {
        Some((bed, rest)) => {
            let name = if bed.is_object() {
                either(raw_text(&bed["file"]), raw_text(&bed["name"]))
            } else {
                raw_text(bed)
            };
            (name.trim().to_string(), rest.to_vec())
        }
        None => (text(sounds), Vec::new()),
    };
    if !rows(&row["ambience_layers"]).is_empty() {
        layers = rows(&row["ambience_layers"]).to_vec();
    }
    let described = if truthy(&row["description"]) {
        row["description"].clone()
    } else {
        or_else(&row["text"], json!(""))
    };
    json!({
        "description": described, "exits": rows(&row["exits"]), "modifies": fields(&row["modifies"]),
        "environment": text(&row["environment"]).to_lowercase(),
        "draws": raw_text(&row["draws"]), "clock": rows(&row["clock"]),
        "ambience": bed, "ambience_layers": layers, "ambience_gain": gain(&row["ambience_gain"]),
        "music": text(&row["music"]), "music_gain": gain(&row["music_gain"]),
        "surface": text(&row["surface"]).to_lowercase(), "art": text(&row["art"]),
        "features": rows(&row["features"]), "exit_locks": fields(&row["exit_locks"]),
        "target": row["target"],
    })
}

fn aims(document: &Value) -> Map<String, Value> {
    rows(&document["objectives"])
        .iter()
        .map(|row| {
            let set = |key: &str, unset: &str| or_else(&row[key], json!(unset));
            let mut aim = json!({
                "status": "open", "description": set("description", ""), "when": set("when", "start"),
            });
            if truthy(&row["requires_fact"]) {
                aim["requires_fact"] = json!(raw_text(&row["requires_fact"]));
            }
            let steps: Vec<Value> = rows(&row["updates"])
                .iter()
                .filter_map(|step| {
                    let fact = text(&step["requires_fact"]);
                    let said = raw_text(&step["description"]);
                    let said = said.split_whitespace().collect::<Vec<_>>().join(" ");
                    (!fact.is_empty() && !said.is_empty())
                        .then(|| json!({"requires_fact": fact, "description": said}))
                })
                .collect();
            if !steps.is_empty() {
                aim["updates"] = json!(steps);
            }
            let name = if row.is_object() {
                raw_text(&row["name"])
            } else {
                raw_text(row)
            };
            (name, aim)
        })
        .collect()
}

fn facts(document: &Value) -> Vec<Value> {
    rows(&document["facts"])
        .iter()
        .map(|row| {
            let id = either(raw_text(&row["id"]), super::table::new_id("f"));
            json!({"id": id, "kind": or_else(&row["kind"], json!("world")),
                   "text": or_else(&row["text"], json!("")), "known_by": rows(&row["known_by"])})
        })
        .collect()
}

/// Who changes their mind when a fact comes out.
fn attitudes(npcs: &Map<String, Value>) -> Vec<Value> {
    let mut edges = Vec::new();
    for (key, row) in npcs {
        for fact in listed(&row["reacts_to"]) {
            edges.push(json!({
                "src": own_id(row, key), "dst": fact, "relation": "reacts_to",
                "data": {"note": "attitude shifts if this fact is present"},
            }));
        }
    }
    edges
}

/// The sheet half of a character. Scenarios, premade characters and the
/// character builder all lay down this shape.
pub(crate) fn sheet(member: &Value) -> Value {
    let map = |key: &str| json!(fields(&member[key]));
    let list = |key: &str| json!(rows(&member[key]));
    let words = |key: &str| json!(text(&member[key]));
    let any = |keys: &[&str], unset: Value| {
        keys.iter()
            .find_map(|key| member.get(*key).cloned())
            .unwrap_or(unset)
    };
    let listed = |key: &str| match &member[key] {
        Value::Array(_) => list(key),
        value if truthy(value) => json!([raw_text(value)]),
        _ => json!([]),
    };
    let mut data = json!({
        "hp": any(&["hp"], json!(10)), "max_hp": any(&["max_hp", "hp"], json!(10)),
        "ac": any(&["ac"], json!(10)), "to_hit": any(&["to_hit"], json!(0)),
        "species": any(&["species", "race"], Value::Null),
        "modifiers": any(&["abilities", "modifiers"], json!({})),
        "max_sanity": any(&["max_sanity", "sanity"], Value::Null),
        "refresh_attention": any(&["refresh_attention", "attention"], Value::Null),
        "level": match whole(&member["level"]) { 0 => 1, level => level },
        "powers": listed("powers"), "gear": listed("gear"),
        "role": text(&member["role"]).to_lowercase(),
        "quorum_free_challenge": false, "quorum_free_propose_used": false,
        "occupation": either(raw_text(&member["occupation"]), raw_text(&member["background"])).trim(),
        "weapons": rows(&member["weapons"]).iter()
            .filter(|weapon| weapon.is_object() || weapon.is_string()).collect::<Vec<_>>(),
    });
    for key in [
        "damage",
        "class",
        "bab",
        "willpower",
        "blood",
        "humanity",
        "sanity",
        "luck",
        "stuff",
        "fate_points",
        "refresh",
        "attention",
        "stress",
        "max_stress",
        "trauma",
        "harm",
        "fp",
        "physical_stress",
        "mental_stress",
        "age",
        "magic_points",
        "max_magic_points",
        "mov",
        "build",
        "damage_bonus",
    ] {
        data[key] = member[key].clone();
    }
    for key in [
        "background",
        "look",
        "portrait",
        "heritage",
        "weapon_group",
        "sex",
        "residence",
        "birthplace",
        "spending_level",
        "cash",
        "assets",
    ] {
        data[key] = words(key);
    }
    for key in [
        "saves",
        "thief_skills",
        "locations",
        "skills",
        "characteristics",
        "actions",
        "attributes",
        "stats",
        "effort",
        "ranks",
        "pools",
        "investigative",
        "general",
        "consequences",
        "backstory",
    ] {
        data[key] = map(key);
    }
    for key in [
        "aspects",
        "stunts",
        "traits",
        "stance",
        "loot",
        "occupation_skills",
    ] {
        data[key] = list(key);
    }
    for key in CREATED {
        match member.get(*key) {
            None | Some(Value::Null) => {}
            Some(Value::String(text)) if text.is_empty() => {}
            Some(value) => data[*key] = value.clone(),
        }
    }
    data
}

fn character(
    document: &Value,
    member: &Value,
    start: &str,
    items: &Map<String, Value>,
    rules: &Value,
) -> Value {
    let mut data = sheet(member);
    let own_dice = match whole(&rules["die_count"]) {
        0 if !truthy(rules) => 2,
        0 => 4,
        dice => dice.max(1),
    };
    let journal: Vec<&Value> = rows(&document["journal"])
        .iter()
        .filter(|entry| truthy(&entry["id"]))
        .collect();
    let inventory: Vec<Value> = rows(&member["inventory"])
        .iter()
        .filter_map(|wanted| found(items, &raw_text(wanted)))
        .map(|(id, row)| {
            json!({"id": id, "name": raw_text(&row["name"]), "kind": raw_text(&row["kind"]),
                   "effect": row["effect"], "abilities": rows(&row["abilities"])})
        })
        .collect();
    let mut dice: Vec<Value> = rows(&member["dice"])
        .iter()
        .map(super::forge::own_die)
        .collect();
    let sides = match &rules["die_sides"] {
        Value::Null => 4,
        sides => whole(sides).max(1),
    };
    if !dice.is_empty() && truthy(rules) {
        dice = Table::conformed(&dice, own_dice, sides);
    }
    let unlocked = match whole(&member["dice_unlocked"]) {
        0 => own_dice,
        dice => dice,
    };
    let more = json!({
        "dice": dice, "pool": {}, "proficiency": super::pool::shown_on(&dice, unlocked),
        "dice_chosen": dice.is_empty(),
        "sheet_chosen": member["choose_sheet"] == false,
        "vitals_chosen": member.get("vitals_chosen").cloned()
            .unwrap_or(json!(dice.is_empty())),
        "face_points": whole(&member["face_points"]),
        "dice_unlocked": unlocked,
        "reactions": rows(&document["reactions"]), "verb_phase": phases(&document["verb_phase"]),
        "known_places": if start.is_empty() { json!([]) } else { json!([start]) },
        "journal_book": journal,
        "journal_unlocked": journal.iter().filter(|entry| entry["unlock"]["on"] == "start")
            .map(|entry| raw_text(&entry["id"])).collect::<Vec<_>>(),
        "journal_talk": {}, "inventory": inventory,
    });
    extend(&mut data, fields(&more));
    data
}

/// An item or a place by id or by name, in any case.
fn found<'a>(items: &'a Map<String, Value>, wanted: &str) -> Option<(String, &'a Value)> {
    let low = wanted.to_lowercase();
    items
        .get_key_value(wanted)
        .or_else(|| {
            items.iter().find(|(key, row)| {
                key.to_lowercase() == low || raw_text(&row["name"]).to_lowercase() == low
            })
        })
        .map(|(key, row)| (own_id(row, key), row))
}

fn phases(table: &Value) -> Map<String, Value> {
    fields(table)
        .into_iter()
        .filter_map(|(verb, phase)| {
            let verb = verb.trim();
            let verb = VERBS
                .iter()
                .find_map(|(other, own)| (*other == verb).then_some(*own))
                .unwrap_or(verb);
            let phase = text(&phase).to_lowercase();
            (!verb.is_empty() && PHASES.contains(&phase.as_str()))
                .then(|| (verb.to_string(), json!(phase)))
        })
        .collect()
}

fn enemy(foe: &Value, meeting: &Value, meeting_id: &str) -> Value {
    let named = |keys: &[&Value]| {
        let first = keys.iter().find(|value| truthy(value));
        first.map_or_else(String::new, |value| text(value))
    };
    let set = |key: &str, unset: Value| foe.get(key).cloned().unwrap_or(unset);
    // One table of how much harder each kind of attempt is against this foe.
    let mut resist = fields(&foe["resist"]);
    resist.extend(fields(&foe["modifies"]));
    for (kind, ease) in fields(&foe["vuln"]) {
        let held = resist.get(&kind).map_or(0, whole);
        resist.insert(kind, json!(held - whole(&ease)));
    }
    let mut data = json!({
        "hp": set("hp", json!(1)), "max_hp": set("hp", set("max_hp", json!(1))),
        "ac": set("ac", json!(10)), "to_hit": set("to_hit", json!(0)), "damage": foe["damage"],
        "resist": resist, "location": meeting["location"], "encounter": meeting_id,
        "tier": named(&[&foe["tier"], &meeting["tier"]]).to_lowercase(),
    });
    for key in ["pool", "soak"] {
        if !foe[key].is_null() && foe[key] != "" {
            data[key] = json!(whole(&foe[key]));
        }
    }
    for (key, value) in [
        // The meeting's own note is the author's word to the GM, and stays there.
        ("journal", named(&[&foe["journal"]])),
        ("trigger", named(&[&foe["trigger"], &meeting["trigger"]])),
        ("template", named(&[&foe["template_id"], &foe["template"]])),
        ("art", named(&[&foe["art"]])),
    ] {
        if !value.is_empty() {
            data[key] = json!(value);
        }
    }
    let tables = |value: &Value| -> Vec<Value> {
        rows(value)
            .iter()
            .filter(|row| row.is_object())
            .cloned()
            .collect()
    };
    for key in ["attack_table", "attacks", "weak_points", "clocks"] {
        if !rows(&foe[key]).is_empty() {
            data[key] = json!(tables(&foe[key]));
        }
    }
    if data.get("attacks").is_some() && foe["attack_choice"].is_object() {
        let pick = &foe["attack_choice"];
        data["attack_choice"] =
            json!({"die": raw_text(&pick["die"]), "table": tables(&pick["table"])});
    }
    let body = text(&foe["body_shot"]).to_lowercase();
    if data.get("weak_points").is_some() && !body.is_empty() {
        data["body_shot"] = json!(body);
    }
    data
}

// -- the graph ----------------------------------------------------------------

/// Places, what is in them, and who holds what, as links a later walk can follow.
fn index(campaign: &mut Value) {
    let mut table = Table::new(campaign.take(), Value::Null);
    for place in table.ids_of("location") {
        for feature in table.features_at(&place) {
            let local = text(&feature["id"]);
            if local.is_empty() {
                continue;
            }
            let id = format!("{place}#{local}");
            if table.by_id(&id).is_none() {
                table.campaign["entities"][id.as_str()] = json!({
                    "id": id, "kind": "feature", "name": either(raw_text(&feature["name"]), local.clone()),
                    "data": {"location": place, "local_id": local, "hidden": truthy(&feature["hidden"]),
                             "text": or_else(&feature["text"], json!(""))},
                });
            }
            table.link(&place, &id, "has_feature");
        }
    }
    for id in table.ids_of("object") {
        let data = table.data(&id).clone();
        let (at, feature) = (raw_text(&data["at"]), raw_text(&data["feature"]));
        table.link(&id, &at, "located_at");
        if !at.is_empty() && !feature.is_empty() {
            let tucked = truthy(&data["tucked"]);
            let relation = if tucked { "sealed_in" } else { "placed_on" };
            table.link(&id, &format!("{at}#{feature}"), relation);
        }
        table.link(&raw_text(&data["held_by"]), &id, "holds");
    }
    for fact in rows(&table.campaign["facts"]).to_vec() {
        for who in ids(&fact["known_by"]) {
            table.link(&who, &raw_text(&fact["id"]), "knows");
        }
    }
    for who in table.ids_of("pc") {
        for card in rows(&table.data(&who)["inventory"]).to_vec() {
            let id = raw_text(if card.is_string() { &card } else { &card["id"] });
            table.link(&who, &id, "holds");
            table.link(&who, &id, "knows");
        }
    }
    *campaign = table.campaign;
}

/// A scenario may hide its clues in one of several ways. The seed picks which.
fn choose_case(campaign: &mut Value, variants: &Value, seed: Option<i64>) {
    let variants = fields(variants);
    if variants.is_empty() {
        return;
    }
    let mut names: Vec<&String> = variants.keys().collect();
    names.sort();
    let pick = names[seed.unwrap_or(0).rem_euclid(names.len() as i64) as usize].clone();
    let lodging = raw_text(&variants[&pick]["lodging"]);
    if let Some(facts) = campaign["facts"].as_array_mut() {
        facts.push(
            json!({"id": "case-variant", "kind": "gm_secret", "known_by": [],
                          "text": format!("variant={pick};lodging={lodging}")}),
        );
    }
    let Some(entities) = campaign["entities"].as_object_mut() else {
        return;
    };
    let belongs = |entity: &Value| match &entity["data"]["variant"] {
        Value::Null => true,
        Value::Array(names) => names.is_empty() || names.iter().any(|name| name == pick.as_str()),
        name => raw_text(name) == pick,
    };
    let dropped: Vec<String> = entities
        .iter()
        .filter(|(_, entity)| entity["kind"] == "object" && !belongs(entity))
        .map(|(id, _)| id.clone())
        .collect();
    entities.retain(|id, _| !has(&dropped, id));
    // The copy of a clue that stayed takes the id the rest of the scenario uses.
    let renamed: Vec<(String, String)> = entities
        .iter()
        .filter(|(_, entity)| entity["kind"] == "object")
        .map(|(id, entity)| (id.clone(), text(&entity["data"]["alias_id"])))
        .filter(|(_, alias)| !alias.is_empty())
        .collect();
    for (id, alias) in &renamed {
        let Some(mut entity) = entities.remove(id) else {
            continue;
        };
        entity["id"] = json!(alias);
        drop_key(&mut entity["data"], "alias_id");
        drop_key(&mut entity["data"], "variant");
        entities.insert(alias.clone(), entity);
    }
    if let Some(edges) = campaign["edges"].as_array_mut() {
        for edge in edges.iter_mut() {
            for end in ["src", "dst"] {
                if let Some((_, alias)) = renamed.iter().find(|(id, _)| edge[end] == id.as_str()) {
                    edge[end] = json!(alias);
                }
            }
        }
        edges.retain(|edge| {
            !["src", "dst"]
                .iter()
                .any(|end| has(&dropped, edge[*end].as_str().unwrap_or_default()))
        });
    }
}
