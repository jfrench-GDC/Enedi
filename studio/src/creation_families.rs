fn check_written(profile: &Value, _roll: Option<&str>, result: &mut ResultSheet) {
    need_name(result, "character");
    for key in ["traits", "drives", "gear"] {
        result.sheet[key] = json!(text_list(&result.sheet, key));
    }
    if result.sheet["traits"]
        .as_array()
        .is_none_or(|rows| rows.is_empty())
    {
        result.issue("Give them at least one trait.");
    }
    let Some(spec) = profile.get("character").and_then(Value::as_object) else {
        return;
    };
    let mut spent = 0;
    for field in spec
        .get("fields")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(name) = field
            .get("id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|id| !id.is_empty())
        else {
            continue;
        };
        let low = whole(field.get("min"), 0);
        let high = whole(field.get("max"), low);
        let value = if result.sheet.get(name).and_then(Value::as_i64).is_some()
            && !result.sheet.get(name).is_some_and(Value::is_boolean)
        {
            result.sheet[name].as_i64().unwrap()
        } else {
            whole(field.get("initial"), low)
        };
        if value < low || value > high {
            result.issue(format!("{name} is outside {low}–{high}."));
        }
        spent += value;
    }
    for track in spec
        .get("tracks")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let Some(name) = track
            .get("id")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|id| !id.is_empty())
        else {
            continue;
        };
        let Some(value) = result.sheet.get(name).and_then(Value::as_i64) else {
            continue;
        };
        if result.sheet.get(name).is_some_and(Value::is_boolean) {
            continue;
        }
        let low = whole(track.get("min"), 0);
        let high = whole(track.get("max"), low);
        if value < low || value > high {
            result.issue(format!("{name} is outside {low}–{high}."));
        }
    }
    if let Some(budget) = spec.get("budget").and_then(Value::as_i64) {
        if spent > budget {
            result.issue(format!("Creation budget: {spent} spent of {budget}."));
        }
    }
    let gear = result
        .sheet
        .get("gear")
        .and_then(Value::as_array)
        .map(Vec::len)
        .unwrap_or(0);
    if let Some(loadout) = spec.get("loadout").and_then(Value::as_i64) {
        if gear as i64 > loadout {
            result.issue(format!("Loadout: {gear} carried of {loadout}."));
        }
    }
}

fn dice_shape(rules: &Value) -> (i64, i64, i64, i64) {
    let get = |key: &str, default: i64| as_int(rules.get(key), default);
    (
        get("die_count", 4).max(1),
        get("die_sides", 4).max(1),
        get("face_cap", 1).max(1),
        get("point_budget", 10).max(0),
    )
}

fn allowed_attributes(rules: &Value) -> Vec<String> {
    if let Some(rows) = rules.get("attributes").and_then(Value::as_array) {
        let names: Vec<String> = rows
            .iter()
            .filter_map(Value::as_str)
            .map(str::trim)
            .filter(|name| !name.is_empty())
            .map(str::to_string)
            .collect();
        if !names.is_empty() {
            return names;
        }
    }
    ["Brawn", "Finesse", "Vision", "Insight"]
        .into_iter()
        .map(str::to_string)
        .collect()
}

fn normalise_face(face: &Value) -> Map<String, Value> {
    if face.is_null() || face.as_i64() == Some(0) || face.as_str() == Some("") {
        return Map::new();
    }
    if let Some(text) = face.as_str() {
        if text.trim().eq_ignore_ascii_case("blank") || text.trim().is_empty() {
            return Map::new();
        }
    }
    if let Some(map) = face.as_object() {
        let mut out = Map::new();
        for (key, value) in map {
            out.insert(key.clone(), json!(as_int(Some(value), 0)));
        }
        return out;
    }
    Map::new()
}

fn check_dicebound(profile: &Value, _roll: Option<&str>, result: &mut ResultSheet) {
    need_name(result, "character");
    let rules = profile.get("rules").cloned().unwrap_or(json!({}));
    let (count, sides, cap, budget) = dice_shape(&rules);
    let attrs = allowed_attributes(&rules);
    let dice = result
        .sheet
        .get("dice")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut problems = Vec::new();
    if dice.len() as i64 != count {
        problems.push(if count != 1 {
            format!("a level-1 character has exactly {count} dice")
        } else {
            "a level-1 character has exactly one die".into()
        });
    }
    let mut total = 0;
    for (i, die) in dice.iter().enumerate() {
        let Some(map) = die.as_object() else {
            problems.push(format!("die {} is not a mapping", i + 1));
            continue;
        };
        let faces = map
            .get("faces")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if faces.len() as i64 != sides {
            problems.push(format!("die {} must have {sides} faces", i + 1));
        }
        for (j, face) in faces.iter().enumerate() {
            let norm = normalise_face(face);
            let pts: i64 = norm.values().map(|v| v.as_i64().unwrap_or(0)).sum();
            total += pts;
            if pts > cap {
                problems.push(format!(
                    "die {} face {} has {pts} points, over the cap of {cap}",
                    i + 1,
                    j + 1
                ));
            }
            for (attr, val) in &norm {
                if !attrs.iter().any(|name| name == attr) {
                    problems.push(format!(
                        "die {} face {} uses unknown attribute {attr:?}",
                        i + 1,
                        j + 1
                    ));
                }
                if val.as_i64().unwrap_or(0) < 0 {
                    problems.push(format!(
                        "die {} face {} gives negative points",
                        i + 1,
                        j + 1
                    ));
                }
            }
        }
    }
    if dice.len() as i64 == count && total != budget {
        problems.push(format!("face points must total {budget}, not {total}"));
    }
    for problem in &problems {
        result.issue(format!("Dice: {problem}."));
    }
    let mut stored = Vec::new();
    if problems.is_empty() {
        for die in &dice {
            let id = die.get("id").and_then(Value::as_str).unwrap_or("die");
            let faces: Vec<Value> = die
                .get("faces")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .map(|face| Value::Object(normalise_face(face)))
                .collect();
            stored.push(json!({"id": id, "faces": faces}));
        }
        result.sheet["dice"] = json!(stored);
    }
    let source = if problems.is_empty() {
        result.sheet["dice"].as_array().cloned().unwrap_or_default()
    } else {
        dice
    };
    let mut prof = Map::new();
    for die in &source {
        for face in die
            .get("faces")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let norm = normalise_face(face);
            for (attr, pts) in norm {
                if pts.as_i64().unwrap_or(0) > 0 {
                    let next = prof.get(&attr).and_then(Value::as_i64).unwrap_or(0) + 1;
                    prof.insert(attr, json!(next));
                }
            }
        }
    }
    let mut sheet_prof = Map::new();
    for attr in &attrs {
        sheet_prof.insert(
            attr.clone(),
            json!(prof.get(attr).and_then(Value::as_i64).unwrap_or(0)),
        );
    }
    result.sheet["proficiency"] = Value::Object(sheet_prof);
    let hp = as_int_key(&result.sheet, "hp", 0);
    let san = as_int_key(&result.sheet, "sanity", 0);
    let vitals = rule_int(&creation_rules(profile), "vitals", 25);
    if hp + san != vitals {
        result.issue(format!(
            "Health and Sanity must add to {vitals} (they add to {}).",
            hp + san
        ));
    }
    for (label, value) in [("Health", hp), ("Sanity", san)] {
        if value < 1 {
            result.issue(format!("{label} must be at least 1."));
        }
    }
    result.sheet["max_hp"] = json!(hp);
    result.sheet["max_sanity"] = json!(san);
    result.sheet["traits"] = json!(text_list(&result.sheet, "traits"));
    result.sheet["vitals_chosen"] = json!(true);
}

const EMBER_WEAPONS: &[(&str, &str, &str)] = &[
    ("Dagger", "1d4", "DEX"),
    ("Short sword", "1d6", "DEX"),
    ("Mace", "1d6", "STR"),
    ("Spear", "1d6", "STR"),
    ("Longsword", "1d8", "STR"),
    ("Warhammer", "1d8", "STR"),
    ("Shortbow", "1d6", "DEX"),
    ("Sling", "1d4", "DEX"),
    ("Staff", "1d6", "STR"),
];
const EMBER_ARMOUR: &[(&str, i64)] = &[
    ("None", 0),
    ("Leather", 1),
    ("Mail", 2),
    ("Leather and shield", 2),
    ("Mail and shield", 3),
];

fn check_ember(profile: &Value, _roll: Option<&str>, result: &mut ResultSheet) {
    need_name(result, "adventurer");
    let abilities = strings(profile, "attributes", &["STR", "DEX", "WIS", "INT", "CHA"]);
    let rated_map = check_ratings(result, "abilities", &abilities, 0, 3, "Abilities");
    result.sheet["abilities"] = Value::Object(rated_map.clone());
    let spent: i64 = rated_map.values().map(|v| v.as_i64().unwrap_or(0)).sum();
    result.budget(
        "Ability points",
        spent as f64,
        rule_int(&creation_rules(profile), "ability_points", 9) as f64,
        "abilities",
    );
    let weapon_names: Vec<&str> = EMBER_WEAPONS.iter().map(|row| row.0).collect();
    let armour_names: Vec<&str> = EMBER_ARMOUR.iter().map(|row| row.0).collect();
    let weapon_ok = check_choice(result, "weapon", &weapon_names, "Weapon");
    let armour_ok = check_choice(result, "armour", &armour_names, "Armour");
    let weapon = result
        .sheet
        .get("weapon")
        .and_then(Value::as_str)
        .unwrap_or("");
    let (die, ab) = if weapon_ok {
        EMBER_WEAPONS
            .iter()
            .find(|row| row.0 == weapon)
            .map(|row| (row.1, row.2))
            .unwrap_or(("1d4", "STR"))
    } else {
        ("1d4", "STR")
    };
    let modifier = rated(&rated_map, ab, 0);
    let str_score = rated(&rated_map, "STR", 0);
    let dex = rated(&rated_map, "DEX", 0);
    result.sheet["max_hp"] = json!(8 + 2 * str_score);
    result.sheet["hp"] = result.sheet["max_hp"].clone();
    let armour = result
        .sheet
        .get("armour")
        .and_then(Value::as_str)
        .unwrap_or("");
    let armour_bonus = if armour_ok {
        EMBER_ARMOUR
            .iter()
            .find(|row| row.0 == armour)
            .map(|row| row.1)
            .unwrap_or(0)
    } else {
        0
    };
    result.sheet["ac"] = json!(10 + dex + armour_bonus);
    result.sheet["to_hit"] = json!(modifier);
    result.sheet["damage"] = json!(if modifier != 0 {
        format!("{die}+{modifier}")
    } else {
        die.to_string()
    });
    result.sheet["gear"] = json!(text_list(&result.sheet, "gear"));
}

fn check_fate(profile: &Value, _roll: Option<&str>, result: &mut ResultSheet) {
    need_name(result, "character");
    let rules = creation_rules(profile);
    let lattice = lineage(profile).iter().any(|id| id == "contextbound")
        || rules.get("names").and_then(Value::as_str) == Some("lattice");
    let default_skills = [
        "Athletics",
        "Burglary",
        "Contacts",
        "Crafts",
        "Deceive",
        "Drive",
        "Empathy",
        "Fight",
        "Investigate",
        "Lore",
        "Notice",
        "Physique",
        "Provoke",
        "Rapport",
        "Resources",
        "Shoot",
        "Stealth",
        "Will",
    ];
    let skills_list = if let Some(rows) = rules.get("skills").and_then(Value::as_array) {
        rows.iter()
            .filter_map(Value::as_str)
            .map(str::to_string)
            .collect::<Vec<_>>()
    } else if lattice {
        default_skills
            .iter()
            .map(|name| if *name == "Crafts" { "Craft" } else { *name }.to_string())
            .collect()
    } else {
        default_skills
            .iter()
            .map(|name| (*name).to_string())
            .collect()
    };
    let label = if lattice { "Binding" } else { "Aspect" };
    let stunt = if lattice { "Hook" } else { "Stunt" };
    let points = if lattice { "Tokens" } else { "Fate points" };
    let _ = points;
    let raw = result.sheet.get("aspects").cloned().unwrap_or(json!([]));
    let mut aspects = Vec::new();
    if let Some(rows) = raw.as_array() {
        for item in rows {
            let (lbl, text) = if let Some(map) = item.as_object() {
                if let Some((key, value)) = map.iter().next() {
                    (key.clone(), value.as_str().unwrap_or("").trim().to_string())
                } else {
                    (String::new(), String::new())
                }
            } else {
                (
                    String::new(),
                    item.as_str().unwrap_or("").trim().to_string(),
                )
            };
            if !text.is_empty() {
                aspects.push((lbl, text));
            }
        }
    }
    if aspects.len() != 5 {
        result.issue(format!(
            "Write five {}s: High Concept, Trouble and three more ({} written).",
            label.to_lowercase(),
            aspects.len()
        ));
    }
    let mut stored = Vec::new();
    for (n, (lbl, text)) in aspects.iter().enumerate() {
        let key = if n < 2 {
            ["High Concept", "Trouble"][n].to_string()
        } else if !lbl.is_empty() && lbl != "High Concept" && lbl != "Trouble" {
            lbl.clone()
        } else {
            label.to_string()
        };
        stored.push(json!({ key: text }));
    }
    result.sheet["aspects"] = json!(stored);
    let rated_map = ratings(&result.sheet, "skills");
    let mut skills = Map::new();
    for (name, value) in &rated_map {
        let value = value.as_i64().unwrap_or(0);
        if value == 0 {
            continue;
        }
        if !skills_list.iter().any(|row| row == name) {
            result.issue(format!("{name} is not a skill in this game."));
        }
        if !(1..=4).contains(&value) {
            result.issue(format!(
                "{name} starts between Average (+1) and Great (+4)."
            ));
        }
        skills.insert(name.clone(), json!(value));
    }
    let mut pyramid = vec![(4, 1), (3, 2), (2, 3), (1, 4)];
    if let Some(map) = rules.get("pyramid").and_then(Value::as_object) {
        pyramid = map
            .iter()
            .map(|(k, v)| (as_int(Some(&json!(k)), 0), as_int(Some(v), 0)))
            .collect();
    }
    pyramid.sort_by(|a, b| b.0.cmp(&a.0));
    let ladder = |rating: i64| match rating {
        4 => "Great".to_string(),
        3 => "Good".to_string(),
        2 => "Fair".to_string(),
        1 => "Average".to_string(),
        other => other.to_string(),
    };
    for (rating, want) in pyramid {
        let have = skills
            .values()
            .filter(|value| value.as_i64() == Some(rating))
            .count() as i64;
        if have != want {
            result.issue(format!(
                "The pyramid needs {want} skill{} at {} (+{rating}); you have {have}.",
                if want > 1 { "s" } else { "" },
                ladder(rating)
            ));
        }
    }
    let mut ordered: Vec<(String, i64)> = skills
        .iter()
        .map(|(k, v)| (k.clone(), v.as_i64().unwrap_or(0)))
        .collect();
    ordered.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    let mut sorted = Map::new();
    for (name, value) in ordered {
        sorted.insert(name, json!(value));
    }
    result.sheet["skills"] = Value::Object(sorted.clone());
    let stunts = text_list(&result.sheet, "stunts");
    let free = rule_int(&rules, "free_stunts", 3);
    let base_refresh = if rules.get("refresh").is_some() {
        rule_int(&rules, "refresh", 3)
    } else {
        as_int(profile.pointer("/rules/refresh"), 3)
    };
    let refresh = base_refresh - (stunts.len() as i64 - free).max(0);
    if (stunts.len() as i64) < free {
        result.issue(format!(
            "Write {free} {}s ({} written).",
            stunt.to_lowercase(),
            stunts.len()
        ));
    }
    if refresh < 1 {
        result.issue("Refresh cannot drop below 1; drop a stunt.");
    }
    result.sheet["stunts"] = json!(stunts);
    result.sheet["refresh"] = json!(refresh.max(1));
    result.sheet["fate_points"] = result.sheet["refresh"].clone();
    let boxes = |skill: &str| {
        let value = sorted.get(skill).and_then(Value::as_i64).unwrap_or(0);
        if value >= 3 {
            json!([1, 2, 3, 4])
        } else if value >= 1 {
            json!([1, 2, 3])
        } else {
            json!([1, 2])
        }
    };
    result.sheet["physical_stress"] = boxes("Physique");
    result.sheet["mental_stress"] = boxes("Will");
    let mut consequences = json!({"Mild": "", "Moderate": "", "Severe": ""});
    if sorted.get("Physique").and_then(Value::as_i64).unwrap_or(0) >= 5 {
        consequences["Mild (physical)"] = json!("");
    }
    if sorted.get("Will").and_then(Value::as_i64).unwrap_or(0) >= 5 {
        consequences["Mild (mental)"] = json!("");
    }
    result.sheet["consequences"] = consequences;
    let hp = result.sheet["physical_stress"]
        .as_array()
        .map(Vec::len)
        .unwrap_or(0);
    result.sheet["hp"] = json!(hp);
    result.sheet["max_hp"] = json!(hp);
}

fn check_tiny(_profile: &Value, _roll: Option<&str>, result: &mut ResultSheet) {
    need_name(result, "adventurer");
    const HERITAGES: &[(&str, i64, &str)] = &[
        ("Human", 6, ""),
        ("Fey", 6, "Bow Mastery"),
        ("Dwarf", 8, "Dark Vision"),
        ("Goblin", 4, "Goblin Agility"),
        ("Karhu", 7, "Powerful Claws"),
        ("Lizardfolk", 6, "Cold-Blooded"),
        ("Treefolk", 9, "Ancient Heart"),
    ];
    const TRAITS: &[&str] = &[
        "Acrobat",
        "Alchemist",
        "Armor Master",
        "Barfighter",
        "Beastspeaker",
        "Berserker",
        "Blacksmith",
        "Brawler",
        "Charismatic",
        "Cleave",
        "Dark-fighter",
        "Defender",
        "Diehard",
        "Drunken Master",
        "Dungeoneer",
        "Educated",
        "Eidetic Memory",
        "Familiar",
        "Fleet of Foot",
        "Healer",
        "Insightful",
        "Lucky",
        "Marksman",
        "Martial Artist",
        "Nimble Fingers",
        "Opportunist",
        "Perceptive",
        "Quartermaster",
        "Quick Shot",
        "Sneaky",
        "Spell Reader",
        "Spell-Touched",
        "Strong",
        "Survivalist",
        "Tough",
        "Tracker",
        "Trapmaster",
        "Vigilant",
    ];
    const GROUPS: &[&str] = &["Light Melee", "Heavy Melee", "Ranged"];
    let heritage_names: Vec<&str> = HERITAGES.iter().map(|row| row.0).collect();
    let heritage = if check_choice(result, "heritage", &heritage_names, "Heritage") {
        let name = result.sheet["heritage"].as_str().unwrap_or("");
        HERITAGES.iter().find(|row| row.0 == name).copied()
    } else {
        None
    };
    let picked: Vec<String> = text_list(&result.sheet, "traits")
        .into_iter()
        .filter(|trait_name| heritage.is_none_or(|row| trait_name != row.2))
        .collect();
    let want = if result.sheet.get("heritage").and_then(Value::as_str) == Some("Human") {
        4
    } else {
        3
    };
    for trait_name in &picked {
        if !TRAITS.contains(&trait_name.as_str()) {
            result.issue(format!("{trait_name} is not on the Trait List."));
        }
    }
    let unique: std::collections::BTreeSet<_> = picked.iter().cloned().collect();
    if unique.len() != picked.len() {
        result.issue("Traits must be unique.");
    }
    if picked.len() != want {
        result.issue(format!("Choose {want} traits ({} chosen).", picked.len()));
    }
    let mut traits = Vec::new();
    if let Some(row) = heritage {
        if !row.2.is_empty() {
            traits.push(row.2.to_string());
        }
    }
    traits.append(&mut picked.clone());
    result.sheet["traits"] = json!(traits);
    let group = result
        .sheet
        .get("weapon_group")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    if check_choice(result, "weapon_group", GROUPS, "Weapon group")
        && result.sheet.get("heritage").and_then(Value::as_str) == Some("Karhu")
        && group == "Ranged"
    {
        result.issue("Karhu cannot use ranged weapons.");
    }
    result.sheet["weapon_group"] = json!(group.to_lowercase());
    if result
        .sheet
        .get("mastered")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .is_empty()
    {
        result.issue("Name the weapon you have Mastered.");
    }
    for (key, label) in [("trade", "family trade"), ("belief", "belief")] {
        if result
            .sheet
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .is_empty()
        {
            result.issue(format!("Write your {label}."));
        }
    }
    let mut hp = heritage.map(|row| row.1).unwrap_or(6);
    if picked.iter().any(|name| name == "Tough") {
        hp += 2;
    }
    result.sheet["hp"] = json!(hp);
    result.sheet["max_hp"] = json!(hp);
    result.sheet["focus"] = json!(picked.iter().any(|name| name == "Marksman"));
    result.sheet["gear"] = json!(text_list(&result.sheet, "gear"));
}

fn check_pool(profile: &Value, _roll: Option<&str>, result: &mut ResultSheet) {
    need_name(result, "character");
    let rules = creation_rules(profile);
    let book = profile.get("rules").cloned().unwrap_or(json!({}));
    let attrs = if book.get("attributes").and_then(Value::as_array).is_some() {
        strings(
            &book,
            "attributes",
            &["Strength", "Agility", "Wits", "Empathy"],
        )
    } else {
        strings(
            profile,
            "attributes",
            &["Strength", "Agility", "Wits", "Empathy"],
        )
    };
    let skills = strings(
        &book,
        "skills",
        &[
            "Endure",
            "Force",
            "Fight",
            "Sneak",
            "Move",
            "Shoot",
            "Scout",
            "Comprehend",
            "Survive",
            "Manipulate",
            "Heal",
            "Insight",
        ],
    );
    let mut archetypes: Vec<(String, String, Vec<String>, Vec<String>)> = Vec::new();
    if let Some(own) = rules.get("archetypes").and_then(Value::as_object) {
        if !own.is_empty() {
            for (name, spec) in own {
                if let Some(map) = spec.as_object() {
                    archetypes.push((
                        name.clone(),
                        map.get("attribute")
                            .and_then(Value::as_str)
                            .unwrap_or("")
                            .to_string(),
                        map.get("skills")
                            .and_then(Value::as_array)
                            .into_iter()
                            .flatten()
                            .filter_map(Value::as_str)
                            .map(str::to_string)
                            .collect(),
                        map.get("talents")
                            .and_then(Value::as_array)
                            .into_iter()
                            .flatten()
                            .filter_map(Value::as_str)
                            .map(str::to_string)
                            .collect(),
                    ));
                }
            }
        }
    }
    if archetypes.is_empty() {
        const BUILTIN: &[(&str, &str, &[&str], &[&str])] = &[
            (
                "Soldier",
                "Strength",
                &["Endure", "Fight", "Shoot"],
                &["Bodyguard", "Hard Hitter", "Sharpshooter"],
            ),
            (
                "Brute",
                "Strength",
                &["Endure", "Force", "Fight"],
                &["Unbreakable", "Rampage", "Iron Grip"],
            ),
            (
                "Scout",
                "Agility",
                &["Move", "Scout", "Survive"],
                &["Pathfinder", "Fast Footwork", "Eagle Eye"],
            ),
            (
                "Rogue",
                "Agility",
                &["Sneak", "Move", "Manipulate"],
                &["Light Fingers", "Backstab", "Shadow"],
            ),
            (
                "Scholar",
                "Wits",
                &["Comprehend", "Insight", "Scout"],
                &["Lore Keeper", "Analyst", "Polyglot"],
            ),
            (
                "Tinker",
                "Wits",
                &["Comprehend", "Force", "Survive"],
                &["Jury-Rigger", "Scrounger", "Inventor"],
            ),
            (
                "Medic",
                "Empathy",
                &["Heal", "Insight", "Endure"],
                &["Field Surgeon", "Calm Voice", "Herbalist"],
            ),
            (
                "Leader",
                "Empathy",
                &["Manipulate", "Insight", "Fight"],
                &["Commanding", "Inspiring", "Negotiator"],
            ),
        ];
        for (name, attr, arch_skills, talents) in BUILTIN {
            if attrs.iter().any(|row| row == attr)
                && arch_skills
                    .iter()
                    .all(|skill| skills.iter().any(|row| row == skill))
            {
                archetypes.push((
                    (*name).into(),
                    (*attr).into(),
                    arch_skills.iter().map(|s| (*s).to_string()).collect(),
                    talents.iter().map(|s| (*s).to_string()).collect(),
                ));
            }
        }
    }
    let names: Vec<&str> = archetypes.iter().map(|row| row.0.as_str()).collect();
    let arch = if check_choice(result, "archetype", &names, "Archetype") {
        let chosen = result.sheet["archetype"].as_str().unwrap_or("");
        archetypes.iter().find(|row| row.0 == chosen)
    } else {
        None
    };
    let key_attr = arch.map(|row| row.1.as_str());
    let key_skills: std::collections::BTreeSet<String> = arch
        .map(|row| row.2.iter().cloned().collect())
        .unwrap_or_default();
    let rated_attrs = ratings(&result.sheet, "attributes");
    let mut values = Map::new();
    for attr in &attrs {
        let value = rated(&rated_attrs, attr, 2);
        let top = if Some(attr.as_str()) == key_attr {
            5
        } else {
            4
        };
        if !(2..=top).contains(&value) {
            result.issue(format!(
                "{attr} must be 2–{top}{}.",
                if top == 5 { " (key attribute)" } else { "" }
            ));
        }
        values.insert(attr.clone(), json!(value));
    }
    result.sheet["attributes"] = Value::Object(values.clone());
    let spent: i64 = values.values().map(|v| v.as_i64().unwrap_or(0)).sum();
    result.budget(
        "Attribute points",
        spent as f64,
        rule_int(&rules, "attribute_points", 14) as f64,
        "attributes",
    );
    let rated_skills = ratings(&result.sheet, "skills");
    let mut out = Map::new();
    for skill in &skills {
        let value = rated(&rated_skills, skill, 0);
        let top = if key_skills.contains(skill) { 3 } else { 1 };
        if !(0..=top).contains(&value) {
            result.issue(format!(
                "{skill} may be at most {top} at creation{}.",
                if top == 3 { " (archetype skill)" } else { "" }
            ));
        }
        out.insert(skill.clone(), json!(value));
    }
    for skill in rated_skills.keys() {
        if !skills.iter().any(|row| row == skill) {
            result.issue(format!("{skill} is not a skill in this game."));
        }
    }
    result.sheet["skills"] = Value::Object(out.clone());
    let skill_spent: i64 = out.values().map(|v| v.as_i64().unwrap_or(0)).sum();
    result.budget(
        "Skill points",
        skill_spent as f64,
        rule_int(&rules, "skill_points", 10) as f64,
        "skills",
    );
    let talents = text_list(&result.sheet, "talents");
    if talents.len() != 1 {
        result.issue("Choose one talent.");
    } else if let Some(arch) = arch {
        if !arch.3.iter().any(|talent| talent == &talents[0]) {
            result.issue(format!(
                "{} is not a {} talent.",
                talents[0],
                result.sheet["archetype"].as_str().unwrap_or("")
            ));
        }
    }
    result.sheet["talents"] = json!(talents);
    if let Some(key) = key_attr {
        result.sheet["key_attribute"] = json!(key);
    }
    let health = values
        .get("Strength")
        .and_then(Value::as_i64)
        .or_else(|| {
            attrs
                .first()
                .and_then(|name| values.get(name).and_then(Value::as_i64))
        })
        .unwrap_or(2);
    result.sheet["hp"] = json!(health);
    result.sheet["max_hp"] = json!(health);
    result.sheet["gear"] = json!(text_list(&result.sheet, "gear"));
}

fn check_quorum(profile: &Value, _roll: Option<&str>, result: &mut ResultSheet) {
    need_name(result, "seat");
    let rules = creation_rules(profile);
    let role = result
        .sheet
        .get("role")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_lowercase();
    result.sheet["role"] = json!(role);
    check_choice(result, "role", &["composer", "critic", "scout"], "Role");
    let stance = text_list(&result.sheet, "stance");
    if !(2..=3).contains(&stance.len()) {
        result.issue("Write two or three stance tags.");
    }
    result.sheet["stance"] = json!(stance);
    let attention = rule_int(&rules, "attention", 3);
    result.sheet["attention"] = json!(attention);
    result.sheet["refresh_attention"] = json!(attention);
    let abilities: Vec<String> = profile
        .pointer("/rules/abilities")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_string)
        .collect();
    if !abilities.is_empty() {
        let rated_map = check_ratings(result, "abilities", &abilities, 0, 3, "Abilities");
        result.sheet["abilities"] = Value::Object(rated_map.clone());
        let spent: i64 = rated_map.values().map(|v| v.as_i64().unwrap_or(0)).sum();
        result.budget(
            "Ability points",
            spent as f64,
            rule_int(&rules, "ability_points", 6) as f64,
            "abilities",
        );
    }
    result.sheet["hp"] = json!(1);
    result.sheet["max_hp"] = json!(1);
}

fn costed_paren(line: &str) -> Option<(String, i64)> {
    let trimmed = line.trim();
    let open = trimmed.rfind('(')?;
    let close = trimmed.rfind(')')?;
    if close != trimmed.len() - 1 || open >= close {
        return None;
    }
    let cost = trimmed[open + 1..close].trim().parse().ok()?;
    Some((trimmed[..open].trim().to_string(), cost))
}

fn check_amber(profile: &Value, _roll: Option<&str>, result: &mut ResultSheet) {
    need_name(result, "Amberite");
    const ATTRS: &[&str] = &["Psyche", "Strength", "Endurance", "Warfare"];
    const POWERS: &[(&str, i64)] = &[
        ("Pattern Imprint", 50),
        ("Logrus Mastery", 45),
        ("Trump Artistry", 40),
        ("Shape Shifting", 35),
        ("Power Words", 10),
        ("Magic Sorcery", 15),
        ("Conjuration", 20),
    ];
    let bought = ratings(&result.sheet, "ranks");
    let mut ranks = Map::new();
    let mut spent = 0;
    for attr in ATTRS {
        let level = result
            .sheet
            .get(format!("rank_{}", attr.to_lowercase()))
            .and_then(Value::as_str)
            .unwrap_or("Amber");
        let points = rated(&bought, attr, 0).max(0);
        let sold = match level {
            "Chaos" => Some(-10),
            "Human" => Some(-25),
            _ => None,
        };
        if let Some(value) = sold {
            if points != 0 {
                result.issue(format!(
                    "{attr} cannot be both sold to {level} rank and bid above Amber."
                ));
            }
            ranks.insert((*attr).into(), json!(value));
            spent += value;
        } else {
            ranks.insert((*attr).into(), json!(points));
            spent += points;
        }
    }
    let mut powers = Vec::new();
    for line in text_list(&result.sheet, "powers") {
        let name = costed_paren(&line)
            .map(|row| row.0)
            .unwrap_or_else(|| line.clone());
        let Some((_, cost)) = POWERS.iter().find(|row| row.0 == name) else {
            result.issue(format!("{name} is not an Amber power."));
            continue;
        };
        powers.push(name);
        spent += cost;
    }
    if powers.iter().any(|name| name == "Pattern Imprint")
        && powers.iter().any(|name| name == "Logrus Mastery")
    {
        result.issue("Pattern and Logrus cannot be held together.");
    }
    let mut items = Vec::new();
    for line in text_list(&result.sheet, "items") {
        let Some((_, cost)) = costed_paren(&line) else {
            result.issue(format!("Give “{line}” its point cost, e.g. {line} (2)."));
            continue;
        };
        items.push(line);
        spent += cost;
    }
    let total = rule_int(&creation_rules(profile), "points", 100);
    let stuff = total - spent;
    if stuff < -10 {
        result.issue(format!(
            "{spent} points spent; at most 10 over ({total}) as Bad Stuff."
        ));
    }
    result.sheet["ranks"] = Value::Object(ranks.clone());
    result.sheet["powers"] = json!(powers);
    result.sheet["items"] = json!(items);
    result.sheet["stuff"] = json!(stuff);
    result.sheet["points_spent"] = json!(spent);
    let endurance = ranks.get("Endurance").and_then(Value::as_i64).unwrap_or(0);
    let hp = (10 + endurance / 10).max(1);
    result.sheet["hp"] = json!(hp);
    result.sheet["max_hp"] = json!(hp);
}

fn check_fitd(profile: &Value, _roll: Option<&str>, result: &mut ResultSheet) {
    need_name(result, "scoundrel");
    let rules = creation_rules(profile);
    const ACTIONS: &[(&str, &[&str])] = &[
        ("Insight", &["Hunt", "Study", "Survey", "Tinker"]),
        ("Prowess", &["Finesse", "Prowl", "Skirmish", "Wreck"]),
        ("Resolve", &["Attune", "Command", "Consort", "Sway"]),
    ];
    const PLAYBOOKS: &[(&str, &[(&str, i64)], &str, &[&str])] = &[
        (
            "Cutter",
            &[("Skirmish", 2), ("Command", 1)],
            "A dangerous and intimidating fighter",
            &[
                "Battleborn",
                "Bodyguard",
                "Ghost Fighter",
                "Leader",
                "Mule",
                "Not to Be Trifled With",
                "Savage",
                "Vigorous",
            ],
        ),
        (
            "Hound",
            &[("Hunt", 2), ("Survey", 1)],
            "A deadly sharpshooter and tracker",
            &[
                "Sharpshooter",
                "Focused",
                "Ghost Hunter",
                "Scout",
                "Survivor",
                "Tough as Nails",
                "Vengeful",
            ],
        ),
        (
            "Leech",
            &[("Tinker", 2), ("Wreck", 1)],
            "A saboteur and technician",
            &[
                "Alchemist",
                "Analyst",
                "Artificer",
                "Fortitude",
                "Ghost Ward",
                "Physicker",
                "Saboteur",
                "Venomous",
            ],
        ),
        (
            "Lurk",
            &[("Prowl", 2), ("Finesse", 1)],
            "A stealthy infiltrator and burglar",
            &[
                "Infiltrator",
                "Ambush",
                "Daredevil",
                "The Devil's Footsteps",
                "Expertise",
                "Ghost Veil",
                "Reflexes",
                "Shadow",
            ],
        ),
        (
            "Slide",
            &[("Sway", 2), ("Consort", 1)],
            "A subtle manipulator and spy",
            &[
                "Rook's Gambit",
                "Cloak & Dagger",
                "Ghost Voice",
                "Like Looking into a Mirror",
                "A Little Something on the Side",
                "Mesmerism",
                "Subterfuge",
                "Trust in Me",
            ],
        ),
        (
            "Spider",
            &[("Consort", 2), ("Study", 1)],
            "A devious mastermind",
            &[
                "Foresight",
                "Calculating",
                "Connected",
                "Functioning Vice",
                "Ghost Contract",
                "Jail Bird",
                "Mastermind",
                "Weaving the Web",
            ],
        ),
        (
            "Whisper",
            &[("Attune", 2), ("Study", 1)],
            "An arcane adept and channeler",
            &[
                "Compel",
                "Ghost Mind",
                "Iron Will",
                "Occultist",
                "Ritual",
                "Strange Methods",
                "Tempest",
                "Warded",
            ],
        ),
    ];
    let playbook_names: Vec<&str> = PLAYBOOKS.iter().map(|row| row.0).collect();
    let playbook = if check_choice(result, "playbook", &playbook_names, "Playbook") {
        let name = result.sheet["playbook"].as_str().unwrap_or("");
        PLAYBOOKS.iter().find(|row| row.0 == name)
    } else {
        None
    };
    check_choice(
        result,
        "heritage",
        &[
            "Akoros",
            "The Dagger Isles",
            "Iruvia",
            "Severos",
            "Skovlan",
            "Tycheros",
        ],
        "Heritage",
    );
    check_choice(
        result,
        "background_choice",
        &[
            "Academic",
            "Labor",
            "Law",
            "Trade",
            "Military",
            "Noble",
            "Underworld",
        ],
        "Background",
    );
    check_choice(
        result,
        "vice",
        &[
            "Faith",
            "Gambling",
            "Luxury",
            "Obligation",
            "Pleasure",
            "Stupor",
            "Weird",
        ],
        "Vice",
    );
    if result
        .sheet
        .get("vice_purveyor")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .is_empty()
    {
        result.issue("Name your vice purveyor.");
    }
    let rated_map = ratings(&result.sheet, "actions");
    let every: Vec<&str> = ACTIONS
        .iter()
        .flat_map(|row| row.1.iter().copied())
        .collect();
    for name in rated_map.keys() {
        if !every.contains(&name.as_str()) {
            result.issue(format!("{name} is not an action."));
        }
    }
    let start = playbook.map(|row| row.1).unwrap_or(&[]);
    let start_of = |name: &str| {
        start
            .iter()
            .find(|row| row.0 == name)
            .map(|row| row.1)
            .unwrap_or(0)
    };
    let mut actions = Map::new();
    for name in &every {
        let value = rated(&rated_map, name, start_of(name));
        if value < start_of(name) {
            result.issue(format!(
                "{name} cannot drop below the playbook's {}.",
                start_of(name)
            ));
        }
        if value > rule_int(&rules, "max_dots", 2) {
            result.issue(format!("{name} may have at most 2 dots at creation."));
        }
        actions.insert((*name).into(), json!(value));
    }
    let added: i64 = actions
        .values()
        .map(|v| v.as_i64().unwrap_or(0))
        .sum::<i64>()
        - start.iter().map(|row| row.1).sum::<i64>();
    result.budget(
        "Action dots",
        added as f64,
        rule_int(&rules, "free_dots", 4) as f64,
        "actions",
    );
    result.sheet["actions"] = Value::Object(actions.clone());
    let mut attributes = Map::new();
    for (attr, names) in ACTIONS {
        let count = names
            .iter()
            .filter(|name| actions.get(**name).and_then(Value::as_i64).unwrap_or(0) > 0)
            .count();
        attributes.insert((*attr).into(), json!(count));
    }
    result.sheet["attributes"] = Value::Object(attributes);
    let special = text_list(&result.sheet, "special_abilities");
    if special.len() != 1 {
        result.issue("Choose one special ability.");
    } else if let Some(playbook) = playbook {
        if !playbook.3.contains(&special[0].as_str()) {
            result.issue(format!(
                "{} is not a {} ability.",
                special[0],
                result.sheet["playbook"].as_str().unwrap_or("")
            ));
        }
    }
    result.sheet["special_abilities"] = json!(special);
    for key in ["friend", "rival"] {
        if result
            .sheet
            .get(key)
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .is_empty()
        {
            result.issue(format!(
                "Name your {}.",
                if key == "friend" {
                    "close friend"
                } else {
                    "rival"
                }
            ));
        }
    }
    result.sheet["stress"] = json!(0);
    result.sheet["max_stress"] = json!(rule_int(&rules, "max_stress", 9));
    result.sheet["trauma"] = json!(0);
    result.sheet["max_trauma"] = json!(4);
    result.sheet["harm"] = json!([]);
    result.sheet["concept"] = json!(playbook.map(|row| row.2).unwrap_or(""));
    result.sheet["hp"] = json!(3);
    result.sheet["max_hp"] = json!(3);
    result.sheet["gear"] = json!(text_list(&result.sheet, "gear"));
}

fn check_gumshoe(profile: &Value, _roll: Option<&str>, result: &mut ResultSheet) {
    need_name(result, "investigator");
    let rules = creation_rules(profile);
    const INVESTIGATIVE: &[&str] = &[
        "Anthropology",
        "Archaeology",
        "Architecture",
        "Art History",
        "History",
        "Languages",
        "Law",
        "Occult Studies",
        "Research",
        "Trivia",
        "Bullshit Detector",
        "Bureaucracy",
        "Cop Talk",
        "Flattery",
        "Interrogation",
        "Intimidation",
        "Reassurance",
        "Streetwise",
        "Chemistry",
        "Cryptography",
        "Data Recovery",
        "Evidence Collection",
        "Forensic Accounting",
        "Forensic Pathology",
        "Photography",
    ];
    const GENERAL: &[&str] = &[
        "Athletics",
        "Disguise",
        "Driving",
        "Explosive Devices",
        "Filch",
        "First Aid",
        "Health",
        "Infiltration",
        "Mechanics",
        "Preparedness",
        "Scuffling",
        "Sense Trouble",
        "Shadowing",
        "Shooting",
        "Stability",
        "Surveillance",
    ];
    let free = |name: &str| {
        if name == "Health" || name == "Stability" {
            1
        } else {
            0
        }
    };
    let raw_inv = ratings(&result.sheet, "investigative");
    let mut inv = Map::new();
    for (name, value) in &raw_inv {
        let value = value.as_i64().unwrap_or(0);
        if value == 0 {
            continue;
        }
        if !INVESTIGATIVE.contains(&name.as_str()) {
            result.issue(format!("{name} is not an investigative ability."));
        }
        if value < 0 {
            result.issue(format!("{name} cannot be negative."));
        }
        inv.insert(name.clone(), json!(value));
    }
    let inv_spent: i64 = inv.values().map(|v| v.as_i64().unwrap_or(0)).sum();
    result.budget(
        "Investigative points",
        inv_spent as f64,
        rule_int(&rules, "investigative_points", 20) as f64,
        "investigative",
    );
    let raw = ratings(&result.sheet, "general");
    let mut general = Map::new();
    for name in GENERAL {
        let value = rated(&raw, name, free(name));
        if value < free(name) {
            result.issue(format!("{name} starts at {}.", free(name)));
        }
        if value != 0 {
            general.insert((*name).into(), json!(value));
        }
    }
    for name in raw.keys() {
        if !GENERAL.contains(&name.as_str()) {
            result.issue(format!("{name} is not a general ability."));
        }
    }
    let spent: i64 = general
        .iter()
        .map(|(name, value)| (value.as_i64().unwrap_or(0) - free(name)).max(0))
        .sum();
    result.budget(
        "General points",
        spent as f64,
        rule_int(&rules, "general_points", 60) as f64,
        "general",
    );
    let mut ordered: Vec<i64> = general.values().map(|v| v.as_i64().unwrap_or(0)).collect();
    ordered.sort_by(|a, b| b.cmp(a));
    if ordered.len() >= 2 && ordered[0] > 2 * ordered[1] {
        result.issue(format!(
            "Your highest general ability ({}) is more than double the next ({}).",
            ordered[0], ordered[1]
        ));
    }
    result.sheet["investigative"] = Value::Object(inv);
    result.sheet["general"] = Value::Object(general.clone());
    let hp = general.get("Health").and_then(Value::as_i64).unwrap_or(1);
    result.sheet["hp"] = json!(hp);
    result.sheet["max_hp"] = json!(hp);
    result.sheet["gear"] = json!(text_list(&result.sheet, "gear"));
}

fn trailing_cost(line: &str) -> i64 {
    let Some(open) = line.rfind('(') else {
        return 0;
    };
    let Some(close) = line.rfind(')') else {
        return 0;
    };
    if close < open {
        return 0;
    }
    line[open + 1..close].trim().parse().unwrap_or(0)
}

fn check_ore(profile: &Value, _roll: Option<&str>, result: &mut ResultSheet) {
    need_name(result, "character");
    let rules = creation_rules(profile);
    const STATS: &[&str] = &[
        "Body",
        "Coordination",
        "Sense",
        "Knowledge",
        "Command",
        "Charm",
    ];
    let stats_names = strings(profile, "attributes", STATS);
    const SKILLS: &[(&str, &[&str])] = &[
        (
            "Body",
            &["Athletics", "Endurance", "Fight", "Parry", "Run", "Vigor"],
        ),
        (
            "Coordination",
            &[
                "Climb",
                "Dodge",
                "Ride",
                "Stealth",
                "Weapon (Sword)",
                "Weapon (Bow)",
                "Weapon (Spear)",
            ],
        ),
        (
            "Sense",
            &[
                "Direction",
                "Eerie",
                "Empathy",
                "Hearing",
                "Scrutinize",
                "Sight",
                "Taste/Touch/Smell",
            ],
        ),
        (
            "Knowledge",
            &[
                "Healing",
                "Language (Native)",
                "Lore",
                "Strategy",
                "Tactics",
                "Student (Law)",
            ],
        ),
        ("Command", &["Haggle", "Inspire", "Intimidate"]),
        ("Charm", &["Fascinate", "Graces", "Jest", "Lie", "Plead"]),
    ];
    let rated_stats = ratings(&result.sheet, "stats");
    let mut stats = Map::new();
    for name in &stats_names {
        let value = rated(&rated_stats, name, 1);
        if !(1..=5).contains(&value) {
            result.issue(format!("{name} must be 1d–5d."));
        }
        stats.insert(name.clone(), json!(value));
    }
    let dice = ratings(&result.sheet, "skill_dice");
    let mut pools = Map::new();
    for (name, value) in &dice {
        let value = value.as_i64().unwrap_or(0);
        if value == 0 {
            continue;
        }
        let stat = SKILLS.iter().find_map(|(stat, skills)| {
            if stats_names.iter().any(|row| row == stat) && skills.contains(&name.as_str()) {
                Some(*stat)
            } else {
                None
            }
        });
        let Some(stat) = stat else {
            result.issue(format!("{name} is not a skill under any stat."));
            continue;
        };
        if !(0..=5).contains(&value) {
            result.issue(format!("{name} must be 0–5 dice."));
        }
        let pool = stats.get(stat).and_then(Value::as_i64).unwrap_or(1) + value;
        if pool > 10 {
            result.issue(format!(
                "{name} makes a {pool}-die pool; no pool goes above 10."
            ));
        }
        pools.insert(name.clone(), json!(pool.min(10)));
    }
    let specials = text_list(&result.sheet, "special_dice");
    let advantages = text_list(&result.sheet, "advantages");
    let spent = stats
        .values()
        .map(|v| v.as_i64().unwrap_or(1) - 1)
        .sum::<i64>()
        * 5
        + dice.values().map(|v| v.as_i64().unwrap_or(0)).sum::<i64>()
        + specials.iter().map(|line| trailing_cost(line)).sum::<i64>()
        + advantages
            .iter()
            .map(|line| trailing_cost(line))
            .sum::<i64>();
    for line in &specials {
        let low = line.to_lowercase();
        if !(low.starts_with("expert die") || low.starts_with("master die")) {
            result.issue(format!(
                "“{line}” should read Expert Die: Skill (1) or Master Die: Skill (5)."
            ));
        } else if low.starts_with("master die") && trailing_cost(line) != 5 {
            result.issue("A Master Die costs 5 points.");
        } else if low.starts_with("expert die") && trailing_cost(line) != 1 {
            result.issue("An Expert Die costs 1 point.");
        }
    }
    result.budget(
        "Build points",
        spent as f64,
        rule_int(&rules, "points", 75) as f64,
        "stats",
    );
    result.sheet["stats"] = Value::Object(stats);
    let mut kept = Map::new();
    for (name, value) in dice {
        if value.as_i64().unwrap_or(0) != 0 {
            kept.insert(name, value);
        }
    }
    result.sheet["skill_dice"] = Value::Object(kept);
    result.sheet["skills"] = Value::Object(pools);
    result.sheet["special_dice"] = json!(specials);
    result.sheet["advantages"] = json!(advantages);
    result.sheet["locations"] = json!({
        "Head (10)": {"boxes": 4, "shock": 0, "killing": 0},
        "Torso (7–9)": {"boxes": 10, "shock": 0, "killing": 0},
        "Right arm (5–6)": {"boxes": 5, "shock": 0, "killing": 0},
        "Left arm (3–4)": {"boxes": 5, "shock": 0, "killing": 0},
        "Right leg (2)": {"boxes": 5, "shock": 0, "killing": 0},
        "Left leg (1)": {"boxes": 5, "shock": 0, "killing": 0},
    });
    result.sheet["hp"] = json!(34);
    result.sheet["max_hp"] = json!(34);
    result.sheet["gear"] = json!(text_list(&result.sheet, "gear"));
}

fn check_icrpg(profile: &Value, _roll: Option<&str>, result: &mut ResultSheet) {
    need_name(result, "hero");
    let rules = creation_rules(profile);
    const STATS: &[&str] = &["STR", "DEX", "CON", "INT", "WIS", "CHA"];
    const EFFORTS: &[(&str, i64)] = &[
        ("Basic", 4),
        ("Weapons", 6),
        ("Guns", 8),
        ("Magic", 10),
        ("Ultimate", 12),
    ];
    const LIFE: &[(&str, &[(&str, i64)])] = &[
        ("Human", &[("INT", 1), ("CHA", 1)]),
        ("Dwarf", &[("STR", 1), ("CON", 1)]),
        ("Elf", &[("DEX", 1), ("CHA", 1)]),
        ("Torton", &[("CON", 1), ("Magic", 1)]),
        ("Gerblin", &[("DEX", 1), ("Guns", 1)]),
    ];
    const TYPES: &[(&str, &[&str], &[&str])] = &[
        (
            "Warrior",
            &["Slayer", "Defender", "Pit Fighter"],
            &["Weapon Gem", "Shield Glove", "Battle Standard"],
        ),
        (
            "Hunter",
            &["Quick Draw", "Dead Eye", "Trap Expert"],
            &["Crystal Scope", "Arcane Cartridge", "Trap Launcher"],
        ),
        (
            "Shadow",
            &["Assassin", "Thief", "Scout"],
            &["Dagger Kit", "Spider Claws", "Pocket Cloak"],
        ),
        (
            "Bard",
            &["Battle Hymn", "Provoker", "Thespian"],
            &["Fine Instrument", "Heirloom", "Reverse Cloak"],
        ),
        (
            "Mage",
            &["Spell Scholar", "Wild Power", "Dark Pact"],
            &["Astral Grimoire", "Memory Ring", "The Master's Skull"],
        ),
        (
            "Priest",
            &["Elemental", "Healer", "Monk"],
            &["Greenstaff", "Book of Truths", "Amber Beads"],
        ),
    ];
    const LOOT: &[(&str, i64)] = &[
        ("Adventurer's Pack", 0),
        ("Miner's Pack", 0),
        ("Polar Pack", 0),
        ("Fisherman's Satchel", 0),
        ("Mender's Toolbox", 0),
        ("Healer's Case", 0),
        ("Climbing Gear", 0),
        ("Mixed Armor Garb", 2),
        ("Heavy Plate and Chain Armor", 4),
        ("Common Shield", 2),
        ("Iron Shield", 3),
        ("Traveler's Garb", 1),
        ("Sword and Scabbard", 0),
        ("Battle Axe and Harness", 0),
        ("Spearman's Kit", 0),
        ("Bow and Quiver", 0),
        ("Crossbow and Bolt Kit", 0),
        ("Warhammer", 0),
        ("Great Sword", 0),
        ("Knife Belt", 0),
        ("Knight's Weapon Kit", 0),
        ("Quarter Staff and Wraps", 0),
        ("Exotic Weaponry", 0),
        ("Maps", 0),
    ];
    let life_names: Vec<&str> = LIFE.iter().map(|row| row.0).collect();
    let type_names: Vec<&str> = TYPES.iter().map(|row| row.0).collect();
    let life = if check_choice(result, "life_form", &life_names, "Life form") {
        LIFE.iter()
            .find(|row| row.0 == result.sheet["life_form"].as_str().unwrap_or(""))
    } else {
        None
    };
    let kind = if check_choice(result, "type", &type_names, "Type") {
        TYPES
            .iter()
            .find(|row| row.0 == result.sheet["type"].as_str().unwrap_or(""))
    } else {
        None
    };
    if let Some(kind) = kind {
        let ability = result
            .sheet
            .get("starting_ability")
            .and_then(Value::as_str)
            .unwrap_or("");
        if !kind.1.contains(&ability) {
            result.issue(format!(
                "Choose a {} starting ability: {}.",
                result.sheet["type"].as_str().unwrap_or(""),
                kind.1.join(", ")
            ));
        }
        let loot = result
            .sheet
            .get("starting_loot")
            .and_then(Value::as_str)
            .unwrap_or("");
        if !kind.2.contains(&loot) {
            result.issue(format!(
                "Choose a {} starting loot: {}.",
                result.sheet["type"].as_str().unwrap_or(""),
                kind.2.join(", ")
            ));
        }
    }
    let points = ratings(&result.sheet, "stat_points");
    let effort_pts = ratings(&result.sheet, "effort_points");
    for name in points.keys() {
        if !STATS.contains(&name.as_str()) {
            result.issue(format!("{name} is not a stat."));
        }
    }
    for name in effort_pts.keys() {
        if !EFFORTS.iter().any(|row| row.0 == name) {
            result.issue(format!("{name} is not an Effort."));
        }
    }
    result.budget(
        "Stat points",
        points
            .values()
            .map(|v| v.as_i64().unwrap_or(0))
            .sum::<i64>() as f64,
        rule_int(&rules, "stat_points", 6) as f64,
        "stat_points",
    );
    result.budget(
        "Effort points",
        effort_pts
            .values()
            .map(|v| v.as_i64().unwrap_or(0))
            .sum::<i64>() as f64,
        rule_int(&rules, "effort_points", 4) as f64,
        "effort_points",
    );
    let bonus_of = |name: &str| {
        life.and_then(|row| row.1.iter().find(|item| item.0 == name).map(|item| item.1))
            .unwrap_or(0)
    };
    let mut stats = Map::new();
    for name in STATS {
        let value = rated(&points, name, 0) + bonus_of(name);
        if value > 10 {
            result.issue(format!("{name} cannot exceed +10."));
        }
        stats.insert((*name).into(), json!(value));
    }
    let mut bonus = Map::new();
    for (name, _) in EFFORTS {
        bonus.insert(
            (*name).into(),
            json!(rated(&effort_pts, name, 0) + bonus_of(name)),
        );
    }
    let loot = text_list(&result.sheet, "basic_loot");
    for item in &loot {
        if !LOOT.iter().any(|row| row.0 == item) {
            result.issue(format!("{item} is not Alfheim basic loot."));
        }
    }
    if loot.len() != 4 {
        result.issue(format!("Take 4 basic loot ({} chosen).", loot.len()));
    }
    let armour: i64 = loot
        .iter()
        .map(|item| {
            LOOT.iter()
                .find(|row| row.0 == item)
                .map(|row| row.1)
                .unwrap_or(0)
        })
        .sum();
    result.sheet["stat_points"] = Value::Object(points);
    result.sheet["effort_points"] = Value::Object(effort_pts);
    result.sheet["basic_loot"] = json!(loot.clone());
    result.sheet["stats"] = Value::Object(stats.clone());
    let mut effort = Map::new();
    for (name, die) in EFFORTS {
        effort.insert((*name).into(), json!(die));
    }
    result.sheet["effort"] = Value::Object(effort);
    result.sheet["effort_bonus"] = Value::Object(bonus);
    result.sheet["hearts"] = json!(1);
    result.sheet["hp"] = json!(10);
    result.sheet["max_hp"] = json!(10);
    let con = stats.get("CON").and_then(Value::as_i64).unwrap_or(0);
    result.sheet["defense"] = json!(10 + con + armour);
    result.sheet["ac"] = result.sheet["defense"].clone();
    let mut carried = Vec::new();
    if let Some(start) = result.sheet.get("starting_loot").and_then(Value::as_str) {
        if !start.is_empty() {
            carried.push(json!(start));
        }
    }
    carried.extend(loot.into_iter().map(|item| json!(item)));
    result.sheet["loot"] = json!(carried);
    result.sheet["features"] = if result
        .sheet
        .get("starting_ability")
        .and_then(Value::as_str)
        .is_some_and(|s| !s.is_empty())
    {
        json!([format!(
            "Starting ability: {}",
            result.sheet["starting_ability"].as_str().unwrap_or("")
        )])
    } else {
        json!([])
    };
}

fn osr_mod(score: i64) -> i64 {
    if score <= 3 {
        -3
    } else if score <= 5 {
        -2
    } else if score <= 8 {
        -1
    } else if score <= 12 {
        0
    } else if score <= 15 {
        1
    } else if score <= 17 {
        2
    } else {
        3
    }
}

fn check_osr(_profile: &Value, roll: Option<&str>, result: &mut ResultSheet) {
    need_name(result, "adventurer");
    const ABILITIES: &[&str] = &["STR", "INT", "WIS", "DEX", "CON", "CHA"];
    const SAVES: &[&str] = &["Death", "Wands", "Paralysis", "Breath", "Spells"];
    const CLASSES: &[(&str, i64, &[&str], &[(&str, i64)], &[i64], &[&str])] = &[
        (
            "Cleric",
            6,
            &["WIS"],
            &[],
            &[11, 12, 14, 16, 15],
            &["Turn undead", "Spells from 2nd level", "No edged weapons"],
        ),
        (
            "Fighter",
            8,
            &["STR"],
            &[],
            &[12, 13, 14, 15, 16],
            &["Any armour and weapon"],
        ),
        (
            "Magic-User",
            4,
            &["INT"],
            &[],
            &[13, 14, 13, 16, 15],
            &["Spellbook: one 1st-level spell", "No armour", "Dagger only"],
        ),
        (
            "Thief",
            4,
            &["DEX"],
            &[],
            &[13, 14, 13, 16, 15],
            &[
                "Thief skills",
                "Backstab (+4, ×2 damage)",
                "Leather armour only",
            ],
        ),
        (
            "Dwarf",
            8,
            &["STR"],
            &[("CON", 9)],
            &[8, 9, 10, 13, 12],
            &[
                "Infravision 60'",
                "Detect construction tricks",
                "Listen at doors 2-in-6",
            ],
        ),
        (
            "Elf",
            6,
            &["INT", "STR"],
            &[("INT", 9)],
            &[12, 13, 13, 15, 15],
            &[
                "Infravision 60'",
                "Detect secret doors 2-in-6",
                "Immune to ghoul paralysis",
                "Spellbook: one 1st-level spell",
            ],
        ),
        (
            "Halfling",
            6,
            &["DEX", "STR"],
            &[("DEX", 9), ("CON", 9)],
            &[8, 9, 10, 13, 12],
            &["Hide 90% outdoors", "+1 missiles", "−2 AC vs large foes"],
        ),
    ];
    const THIEF: &[(&str, i64)] = &[
        ("Climb Sheer Surfaces", 87),
        ("Find/Remove Traps", 10),
        ("Hide in Shadows", 10),
        ("Move Silently", 20),
        ("Open Locks", 15),
        ("Pick Pockets", 20),
    ];
    const ARMOUR: &[(&str, i64)] = &[
        ("None", 9),
        ("Leather", 7),
        ("Chain mail", 5),
        ("Plate mail", 3),
    ];
    const WEAPONS: &[(&str, &str)] = &[
        ("Dagger", "1d4"),
        ("Short sword", "1d6"),
        ("Sword", "1d8"),
        ("Two-handed sword", "1d10"),
        ("Mace", "1d6"),
        ("War hammer", "1d6"),
        ("Hand axe", "1d6"),
        ("Battle axe", "1d8"),
        ("Spear", "1d6"),
        ("Staff", "1d4"),
        ("Short bow", "1d6"),
        ("Long bow", "1d6"),
        ("Crossbow", "1d6"),
        ("Sling", "1d4"),
    ];
    let mut rng = Rng::entropy();
    if roll == Some("rolled") {
        let mut rolled = Map::new();
        for ability in ABILITIES {
            rolled.insert(
                (*ability).into(),
                json!((0..3).map(|_| rng.randint(1, 6)).sum::<i64>()),
            );
        }
        result.sheet["rolled"] = Value::Object(rolled.clone());
        result.sheet["scores"] = Value::Object(rolled);
    }
    let class_names: Vec<&str> = CLASSES.iter().map(|row| row.0).collect();
    let mut cls_name = result
        .sheet
        .get("class")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let mut cls = if check_choice(result, "class", &class_names, "Class") {
        CLASSES.iter().find(|row| row.0 == cls_name)
    } else {
        None
    };
    if cls.is_none() {
        cls_name = "Fighter".into();
        cls = CLASSES.iter().find(|row| row.0 == "Fighter");
    }
    let cls = cls.unwrap();
    let (hd, primes, minimums, saves, features) = (cls.1, cls.2, cls.3, cls.4, cls.5);
    if roll == Some("hp") {
        result.sheet["hp_roll"] = json!(rng.randint(1, hd));
    }
    let rolled = ratings(&result.sheet, "rolled");
    if ABILITIES
        .iter()
        .filter(|name| rolled.contains_key(**name))
        .count()
        != 6
    {
        result.issue("Roll 3d6 in order for all six abilities.");
    }
    let mut scores = ratings(&result.sheet, "scores");
    if scores.is_empty() {
        scores = rolled.clone();
    }
    let mut raised = 0;
    let mut lowered = 0;
    for ability in ABILITIES {
        let r = rated(&rolled, ability, 10);
        let s = if scores.contains_key(*ability) {
            rated(&scores, ability, r)
        } else {
            scores.insert((*ability).into(), json!(r));
            r
        };
        if !(3..=18).contains(&r) {
            result.issue(format!("Rolled {ability} must be 3–18."));
        }
        if s > r {
            if !primes.contains(ability) {
                result.issue(format!(
                    "Only a prime requisite ({}) may be raised.",
                    primes.join(", ")
                ));
            }
            raised += s - r;
        } else if s < r {
            if !["STR", "INT", "WIS"].contains(ability) || primes.contains(ability) {
                result.issue(format!("{ability} cannot be lowered."));
            }
            if s < 9 {
                result.issue(format!("{ability} cannot be lowered below 9."));
            }
            lowered += r - s;
        }
    }
    if lowered != 0 && lowered != raised * 2 {
        result.issue(format!(
            "Lowering {lowered} points buys {} in the prime requisite (you raised {raised}).",
            lowered / 2
        ));
    }
    if raised != 0 && lowered < raised * 2 {
        result.issue("Each point of prime requisite costs two points lowered.");
    }
    for (ability, need) in minimums {
        if rated(&scores, ability, 10) < *need {
            result.issue(format!(
                "A {} needs {ability} {need}.",
                cls_name.to_lowercase()
            ));
        }
    }
    let mut rolled_out = Map::new();
    let mut scores_out = Map::new();
    let mut mods = Map::new();
    for ability in ABILITIES {
        rolled_out.insert((*ability).into(), json!(rated(&rolled, ability, 10)));
        let score = rated(&scores, ability, rated(&rolled, ability, 10));
        scores_out.insert((*ability).into(), json!(score));
        mods.insert((*ability).into(), json!(osr_mod(score)));
    }
    result.sheet["rolled"] = Value::Object(rolled_out);
    result.sheet["scores"] = Value::Object(scores_out.clone());
    result.sheet["abilities"] = Value::Object(mods.clone());
    check_choice(
        result,
        "alignment",
        &["Lawful", "Neutral", "Chaotic"],
        "Alignment",
    );
    let mut hp_roll = as_int_key(&result.sheet, "hp_roll", 0);
    if !(1..=hd).contains(&hp_roll) {
        result.issue(format!("Roll the d{hd} hit die."));
        hp_roll = hp_roll.clamp(1, hd);
    }
    result.sheet["hp_roll"] = json!(hp_roll);
    let con = mods.get("CON").and_then(Value::as_i64).unwrap_or(0);
    let hp = (hp_roll + con).max(1);
    result.sheet["hp"] = json!(hp);
    result.sheet["max_hp"] = json!(hp);
    let mut armour = result
        .sheet
        .get("armour")
        .and_then(Value::as_str)
        .unwrap_or("None")
        .to_string();
    let shield = result.sheet.get("shield").and_then(Value::as_str) == Some("Yes");
    if !ARMOUR.iter().any(|row| row.0 == armour) {
        result.issue(format!("{armour} is not armour in these rules."));
        armour = "None".into();
    }
    if cls_name == "Magic-User" && (armour != "None" || shield) {
        result.issue("Magic-users wear no armour and carry no shield.");
    }
    if cls_name == "Thief" && (!["None", "Leather"].contains(&armour.as_str()) || shield) {
        result.issue("Thieves wear leather armour at most, with no shield.");
    }
    let mut weapon = result
        .sheet
        .get("weapon")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    if !WEAPONS.iter().any(|row| row.0 == weapon) {
        result.issue("Choose a weapon.");
        weapon = "Dagger".into();
    }
    if cls_name == "Cleric" && !["Mace", "War hammer", "Staff", "Sling"].contains(&weapon.as_str())
    {
        result.issue("Clerics use only blunt weapons.");
    }
    if cls_name == "Magic-User" && weapon != "Dagger" {
        result.issue("Magic-users may use only a dagger.");
    }
    if (cls_name == "Halfling" || cls_name == "Dwarf")
        && ["Two-handed sword", "Long bow"].contains(&weapon.as_str())
    {
        result.issue(format!(
            "{} cannot use two-handed swords or long bows.",
            if cls_name == "Halfling" {
                "Halflings"
            } else {
                "Dwarves"
            }
        ));
    }
    let dex = mods.get("DEX").and_then(Value::as_i64).unwrap_or(0);
    let str_mod = mods.get("STR").and_then(Value::as_i64).unwrap_or(0);
    let ac = ARMOUR
        .iter()
        .find(|row| row.0 == armour)
        .map(|row| row.1)
        .unwrap_or(9)
        - i64::from(shield)
        - dex;
    result.sheet["ac"] = json!(ac);
    result.sheet["thac0"] = json!(19);
    let ranged = ["Short bow", "Long bow", "Crossbow", "Sling"].contains(&weapon.as_str());
    let to_hit = if ranged {
        dex + i64::from(cls_name == "Halfling")
    } else {
        str_mod
    };
    result.sheet["to_hit"] = json!(to_hit);
    let die = WEAPONS
        .iter()
        .find(|row| row.0 == weapon)
        .map(|row| row.1)
        .unwrap_or("1d4");
    result.sheet["damage"] = json!(if ranged || str_mod == 0 {
        die.to_string()
    } else {
        format!("{die}{str_mod:+}")
    });
    result.sheet["weapons"] = json!([{
        "name": weapon,
        "damage": result.sheet["damage"],
        "attack": format!("THAC0 19, {to_hit:+}"),
    }]);
    let wis = mods.get("WIS").and_then(Value::as_i64).unwrap_or(0);
    let mut stats = Map::new();
    for (name, value) in SAVES.iter().zip(saves.iter()) {
        let adj = if *name == "Wands" || *name == "Spells" {
            wis
        } else {
            0
        };
        stats.insert((*name).into(), json!(value - adj));
    }
    result.sheet["stats"] = Value::Object(stats.clone());
    result.sheet["saves"] = Value::Object(stats);
    let mut skills = json!({"Attack": to_hit});
    if cls_name == "Thief" {
        let mut thief = Map::new();
        for (name, value) in THIEF {
            thief.insert((*name).into(), json!(value));
            skills[*name] = json!(value);
        }
        thief.insert("Hear Noise (in 6)".into(), json!(2));
        result.sheet["thief_skills"] = Value::Object(thief);
    }
    result.sheet["skills"] = skills;
    let spells = text_list(&result.sheet, "spells");
    if ["Magic-User", "Elf"].contains(&cls_name.as_str()) && spells.len() != 1 {
        result.issue("A starting spellbook holds one 1st-level spell.");
    }
    if !["Magic-User", "Elf"].contains(&cls_name.as_str()) && !spells.is_empty() {
        result.issue("Only magic-users and elves start with a spell.");
    }
    result.sheet["spells"] = json!(spells);
    let mut languages = text_list(&result.sheet, "languages");
    if languages.is_empty() {
        languages = vec![
            "Common".into(),
            format!(
                "{} alignment tongue",
                result
                    .sheet
                    .get("alignment")
                    .and_then(Value::as_str)
                    .unwrap_or("Neutral")
            ),
        ];
    }
    let extra = mods.get("INT").and_then(Value::as_i64).unwrap_or(0).max(0);
    let allowance = 2
        + extra
        + if ["Dwarf", "Elf", "Halfling"].contains(&cls_name.as_str()) {
            4
        } else {
            0
        };
    if languages.len() as i64 > allowance {
        result.issue(format!(
            "INT {} allows {extra} extra language{}.",
            scores_out.get("INT").and_then(Value::as_i64).unwrap_or(10),
            if extra != 1 { "s" } else { "" }
        ));
    }
    result.sheet["languages"] = json!(languages);
    result.sheet["features"] = json!(features);
    result.sheet["level"] = json!(1);
    result.sheet["gear"] = json!(text_list(&result.sheet, "gear"));
}

const COC_CHARS: &[&str] = &["STR", "CON", "SIZ", "DEX", "APP", "INT", "POW", "EDU"];
const TWO_D6: &[&str] = &["SIZ", "INT", "EDU"];
const INTERPERSONAL: &[&str] = &["Charm", "Fast Talk", "Intimidate", "Persuade"];

fn percentile_brp(profile: &Value) -> bool {
    lineage(profile).iter().any(|id| id == "brp")
        || creation_rules(profile)
            .get("edition")
            .and_then(Value::as_str)
            == Some("brp")
}

fn skill_base(skill: &str, chars: &Map<String, Value>) -> Option<i64> {
    const SKILLS: &[(&str, &str)] = &[
        ("Accounting", "5"),
        ("Anthropology", "1"),
        ("Appraise", "5"),
        ("Archaeology", "1"),
        ("Art/Craft (Photography)", "5"),
        ("Art/Craft (Acting)", "5"),
        ("Art/Craft (Literature)", "5"),
        ("Charm", "15"),
        ("Climb", "20"),
        ("Credit Rating", "0"),
        ("Cthulhu Mythos", "0"),
        ("Disguise", "5"),
        ("Dodge", "DEX/2"),
        ("Drive Auto", "20"),
        ("Electrical Repair", "10"),
        ("Fast Talk", "5"),
        ("Fighting (Brawl)", "25"),
        ("Firearms (Handgun)", "20"),
        ("Firearms (Rifle/Shotgun)", "25"),
        ("First Aid", "30"),
        ("History", "5"),
        ("Intimidate", "15"),
        ("Jump", "20"),
        ("Language (Latin)", "1"),
        ("Language (Own)", "EDU"),
        ("Law", "5"),
        ("Library Use", "20"),
        ("Listen", "20"),
        ("Locksmith", "1"),
        ("Mechanical Repair", "10"),
        ("Medicine", "1"),
        ("Natural World", "10"),
        ("Navigate", "10"),
        ("Occult", "5"),
        ("Operate Heavy Machinery", "1"),
        ("Persuade", "10"),
        ("Pilot (Aircraft)", "1"),
        ("Psychoanalysis", "1"),
        ("Psychology", "10"),
        ("Ride", "5"),
        ("Science (Biology)", "1"),
        ("Science (Chemistry)", "1"),
        ("Science (Pharmacy)", "1"),
        ("Sleight of Hand", "10"),
        ("Spot Hidden", "25"),
        ("Stealth", "20"),
        ("Survival", "10"),
        ("Swim", "20"),
        ("Throw", "20"),
        ("Track", "10"),
    ];
    if let Some((_, base)) = SKILLS.iter().find(|row| row.0 == skill) {
        return Some(match *base {
            "DEX/2" => rated(chars, "DEX", 0) / 2,
            "EDU" => rated(chars, "EDU", 0),
            other => other.parse().unwrap_or(0),
        });
    }
    if let Some((head, spec)) = skill
        .strip_suffix(')')
        .and_then(|text| text.split_once('('))
    {
        let head = head.trim();
        let spec = spec.trim();
        let found = match head {
            "Art/Craft" => Some(5),
            "Science" | "Language" | "Pilot" => Some(1),
            "Survival" => Some(10),
            "Fighting" => Some(match spec {
                "Brawl" => 25,
                "Axe" | "Garrote" => 15,
                "Flail" | "Chainsaw" => 10,
                "Spear" | "Sword" => 20,
                "Whip" => 5,
                _ => return None,
            }),
            "Firearms" => Some(match spec {
                "Handgun" => 20,
                "Rifle/Shotgun" => 25,
                "Bow" | "Submachine Gun" => 15,
                "Heavy Weapons" | "Machine Gun" => 10,
                _ => return None,
            }),
            _ => None,
        };
        if found.is_some() && !spec.is_empty() {
            return found;
        }
    }
    None
}

fn occupation_points(formula: &str, chars: &Map<String, Value>) -> i64 {
    let mut total = 0;
    for term in formula.replace(' ', "").split('+') {
        let (names, mult) = term.split_once('*').unwrap_or((term, "1"));
        let best = names
            .split('|')
            .map(|name| rated(chars, name, 0))
            .max()
            .unwrap_or(0);
        total += best * mult.parse::<i64>().unwrap_or(1);
    }
    total
}

fn skill_matches(token: &str, skill: &str) -> bool {
    if token == "any" {
        return skill != "Cthulhu Mythos";
    }
    if token == "interpersonal" {
        return INTERPERSONAL.contains(&skill);
    }
    if token.contains('|') {
        return token.split('|').any(|part| skill_matches(part, skill));
    }
    if token == "Language" {
        return skill.starts_with("Language (") && skill != "Language (Own)";
    }
    if [
        "Art/Craft",
        "Science",
        "Fighting",
        "Firearms",
        "Pilot",
        "Survival",
    ]
    .contains(&token)
    {
        return skill == token || skill.starts_with(&format!("{token} ("));
    }
    skill == token
}

fn cover_tokens(tokens: &[&str], picked: &[String]) -> Vec<String> {
    let mut left = picked.to_vec();
    let mut missing = Vec::new();
    let mut order = tokens.to_vec();
    order.sort_by_key(|token| {
        (
            *token == "any",
            *token == "interpersonal" || token.contains('|'),
            *token,
        )
    });
    for token in order {
        if let Some(index) = left.iter().position(|skill| skill_matches(token, skill)) {
            left.remove(index);
        } else {
            missing.push(token.to_string());
        }
    }
    missing
}

fn token_label(token: &str) -> String {
    match token {
        "interpersonal" => "one of Charm, Fast Talk, Intimidate or Persuade".into(),
        "any" => "any one other skill".into(),
        "Language" => "a Language (Other)".into(),
        other if other.contains('|') => other.split('|').collect::<Vec<_>>().join(" or "),
        "Art/Craft" | "Science" | "Fighting" | "Firearms" => {
            format!(
                "{} {token} speciality",
                if token.starts_with(['A', 'E', 'I', 'O', 'U']) {
                    "an"
                } else {
                    "a"
                }
            )
        }
        other => other.to_string(),
    }
}

fn wealth(credit: i64, brp: bool) -> (String, String, String) {
    if brp {
        let level = if credit <= 0 {
            "Destitute"
        } else if credit < 10 {
            "Poor"
        } else if credit < 50 {
            "Comfortable"
        } else {
            "Wealthy"
        };
        return (
            level.into(),
            format!("{} coin", credit * 2),
            format!("{} coin in property and goods", credit * 20),
        );
    }
    if credit <= 0 {
        return (
            "Penniless ($0.50/day)".into(),
            "$0.50".into(),
            "None".into(),
        );
    }
    if credit <= 9 {
        return (
            "Poor ($2/day)".into(),
            format!("${credit}"),
            format!("${}", thousands(credit * 10)),
        );
    }
    if credit <= 49 {
        return (
            "Average ($10/day)".into(),
            format!("${}", credit * 2),
            format!("${}", thousands(credit * 50)),
        );
    }
    if credit <= 89 {
        return (
            "Wealthy ($50/day)".into(),
            format!("${}", credit * 5),
            format!("${}", thousands(credit * 500)),
        );
    }
    if credit <= 98 {
        return (
            "Rich ($250/day)".into(),
            format!("${}", thousands(credit * 20)),
            format!("${}", thousands(credit * 2000)),
        );
    }
    (
        "Super rich ($5,000/day)".into(),
        "$50,000".into(),
        "$5,000,000+".into(),
    )
}

fn thousands(value: i64) -> String {
    let sign = if value < 0 { "-" } else { "" };
    let digits = value.abs().to_string();
    let mut out = String::new();
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    format!("{sign}{out}")
}

fn occupations_for(profile: &Value) -> Vec<(String, String, (i64, i64), Vec<String>)> {
    let rules = creation_rules(profile);
    if let Some(own) = rules.get("occupations").and_then(Value::as_object) {
        if !own.is_empty() {
            return own
                .iter()
                .filter_map(|(name, spec)| {
                    let map = spec.as_object()?;
                    let credit = map.get("credit").and_then(Value::as_array);
                    Some((
                        name.clone(),
                        map.get("points")
                            .and_then(Value::as_str)
                            .unwrap_or("EDU*4")
                            .to_string(),
                        (
                            credit
                                .and_then(|rows| rows.first())
                                .map(|v| as_int(Some(v), 9))
                                .unwrap_or(9),
                            credit
                                .and_then(|rows| rows.get(1))
                                .map(|v| as_int(Some(v), 30))
                                .unwrap_or(30),
                        ),
                        map.get("skills")
                            .and_then(Value::as_array)
                            .into_iter()
                            .flatten()
                            .filter_map(Value::as_str)
                            .map(str::to_string)
                            .collect(),
                    ))
                })
                .collect();
        }
    }
    let table: &[(&str, &str, (i64, i64), &[&str])] = if percentile_brp(profile) {
        &[
            (
                "Scholar",
                "EDU*4",
                (10, 40),
                &[
                    "History",
                    "Library Use",
                    "Language",
                    "Language (Own)",
                    "Natural World|Occult",
                    "Science",
                    "Psychology",
                    "any",
                ],
            ),
            (
                "Healer",
                "EDU*4",
                (10, 40),
                &[
                    "First Aid",
                    "Medicine",
                    "Natural World",
                    "Science (Biology)",
                    "Psychology",
                    "Listen",
                    "interpersonal",
                    "any",
                ],
            ),
            (
                "Soldier",
                "EDU*2+DEX|STR*2",
                (5, 25),
                &[
                    "Climb|Swim",
                    "Dodge",
                    "Fighting",
                    "Firearms",
                    "Stealth",
                    "Survival",
                    "First Aid",
                    "any",
                ],
            ),
            (
                "Thief",
                "EDU*2+DEX*2",
                (5, 30),
                &[
                    "Appraise",
                    "Climb",
                    "Locksmith",
                    "Sleight of Hand",
                    "Stealth",
                    "Spot Hidden",
                    "interpersonal",
                    "any",
                ],
            ),
            (
                "Ranger",
                "EDU*2+DEX|STR*2",
                (5, 25),
                &[
                    "Navigate",
                    "Natural World",
                    "Survival",
                    "Track",
                    "Firearms",
                    "Stealth",
                    "Listen",
                    "any",
                ],
            ),
            (
                "Mechanic",
                "EDU*4",
                (9, 30),
                &[
                    "Electrical Repair",
                    "Mechanical Repair",
                    "Operate Heavy Machinery",
                    "Drive Auto",
                    "Science",
                    "Spot Hidden",
                    "Locksmith",
                    "any",
                ],
            ),
        ]
    } else {
        &[
            (
                "Antiquarian",
                "EDU*4",
                (30, 70),
                &[
                    "Appraise",
                    "Art/Craft",
                    "History",
                    "Library Use",
                    "Language",
                    "interpersonal",
                    "Spot Hidden",
                    "any",
                ],
            ),
            (
                "Author",
                "EDU*4",
                (9, 30),
                &[
                    "Art/Craft (Literature)",
                    "History",
                    "Library Use",
                    "Natural World|Occult",
                    "Language",
                    "Language (Own)",
                    "Psychology",
                    "any",
                ],
            ),
            (
                "Clergy",
                "EDU*4",
                (9, 60),
                &[
                    "Accounting",
                    "History",
                    "Library Use",
                    "Listen",
                    "Language",
                    "interpersonal",
                    "Psychology",
                    "any",
                ],
            ),
            (
                "Dilettante",
                "EDU*2+APP*2",
                (50, 99),
                &[
                    "Art/Craft",
                    "Firearms",
                    "Language",
                    "Ride",
                    "interpersonal",
                    "any",
                    "any",
                    "any",
                ],
            ),
            (
                "Doctor of Medicine",
                "EDU*4",
                (30, 80),
                &[
                    "First Aid",
                    "Language (Latin)",
                    "Medicine",
                    "Psychology",
                    "Science (Biology)",
                    "Science (Pharmacy)",
                    "any",
                    "any",
                ],
            ),
            (
                "Journalist",
                "EDU*4",
                (9, 30),
                &[
                    "Art/Craft (Photography)",
                    "History",
                    "Library Use",
                    "Language (Own)",
                    "interpersonal",
                    "Psychology",
                    "any",
                    "any",
                ],
            ),
            (
                "Lawyer",
                "EDU*4",
                (30, 80),
                &[
                    "Accounting",
                    "Law",
                    "Library Use",
                    "interpersonal",
                    "interpersonal",
                    "Psychology",
                    "any",
                    "any",
                ],
            ),
            (
                "Librarian",
                "EDU*4",
                (9, 35),
                &[
                    "Accounting",
                    "Library Use",
                    "Language",
                    "Language (Own)",
                    "any",
                    "any",
                    "any",
                    "any",
                ],
            ),
            (
                "Nurse",
                "EDU*4",
                (9, 30),
                &[
                    "First Aid",
                    "Listen",
                    "Medicine",
                    "interpersonal",
                    "Psychology",
                    "Science (Biology)",
                    "Science (Chemistry)",
                    "Spot Hidden",
                ],
            ),
            (
                "Parapsychologist",
                "EDU*4",
                (9, 30),
                &[
                    "Anthropology",
                    "Art/Craft (Photography)",
                    "History",
                    "Library Use",
                    "Occult",
                    "Language",
                    "Psychology",
                    "any",
                ],
            ),
            (
                "Police Detective",
                "EDU*2+DEX|STR*2",
                (20, 50),
                &[
                    "Art/Craft (Acting)|Disguise",
                    "Firearms",
                    "Law",
                    "Listen",
                    "interpersonal",
                    "Psychology",
                    "Spot Hidden",
                    "any",
                ],
            ),
            (
                "Private Investigator",
                "EDU*2+DEX|STR*2",
                (9, 30),
                &[
                    "Art/Craft (Photography)",
                    "Disguise",
                    "Law",
                    "Library Use",
                    "interpersonal",
                    "Psychology",
                    "Spot Hidden",
                    "any",
                ],
            ),
            (
                "Professor",
                "EDU*4",
                (20, 70),
                &[
                    "Library Use",
                    "Language",
                    "Language (Own)",
                    "Psychology",
                    "any",
                    "any",
                    "any",
                    "any",
                ],
            ),
            (
                "Soldier",
                "EDU*2+DEX|STR*2",
                (9, 30),
                &[
                    "Climb|Swim",
                    "Dodge",
                    "Fighting",
                    "Firearms",
                    "Stealth",
                    "Survival",
                    "First Aid|Mechanical Repair|Language",
                    "First Aid|Mechanical Repair|Language",
                ],
            ),
        ]
    };
    table
        .iter()
        .map(|row| {
            (
                row.0.to_string(),
                row.1.to_string(),
                row.2,
                row.3.iter().map(|s| (*s).to_string()).collect(),
            )
        })
        .collect()
}

fn check_percentile(profile: &Value, roll: Option<&str>, result: &mut ResultSheet) {
    let brp = percentile_brp(profile);
    let rules = creation_rules(profile);
    need_name(result, "investigator");
    let mut rng = Rng::entropy();
    if roll == Some("characteristics") {
        let mut chars = Map::new();
        for name in COC_CHARS {
            let value = if TWO_D6.contains(name) {
                (rng.randint(1, 6) + rng.randint(1, 6) + 6) * 5
            } else {
                (0..3).map(|_| rng.randint(1, 6)).sum::<i64>() * 5
            };
            chars.insert((*name).into(), json!(value));
        }
        result.sheet["characteristics"] = Value::Object(chars);
        result.sheet["method"] = json!("rolled");
    }
    if roll == Some("luck") {
        let mut luck = (0..3).map(|_| rng.randint(1, 6)).sum::<i64>() * 5;
        if (15..=19).contains(&as_int_key(&result.sheet, "age", 25)) {
            luck = luck.max((0..3).map(|_| rng.randint(1, 6)).sum::<i64>() * 5);
        }
        result.sheet["luck"] = json!(luck);
    }
    let mut chars = ratings(&result.sheet, "characteristics");
    for name in COC_CHARS {
        if !chars.contains_key(*name) {
            chars.insert((*name).into(), json!(50));
        }
    }
    let mut ordered = Map::new();
    for name in COC_CHARS {
        ordered.insert((*name).into(), json!(rated(&chars, name, 50)));
    }
    result.sheet["characteristics"] = Value::Object(ordered.clone());
    let age = as_int_key(&result.sheet, "age", 25);
    result.sheet["age"] = json!(age);
    const BANDS: &[(i64, i64, i64, i64, i64, i64)] = &[
        (15, 19, 0, 0, 10, 0),
        (20, 39, 0, 0, 0, 0),
        (40, 49, 5, 5, 0, 1),
        (50, 59, 10, 10, 0, 2),
        (60, 69, 20, 15, 0, 3),
        (70, 79, 40, 20, 0, 4),
        (80, 89, 80, 25, 0, 5),
    ];
    let mut band = BANDS
        .iter()
        .find(|row| row.0 <= age && age <= row.1)
        .copied();
    if band.is_none() {
        result.issue("Age must be 15–89.");
        band = Some(BANDS[1]);
    }
    let band = band.unwrap();
    let method = result
        .sheet
        .get("method")
        .and_then(Value::as_str)
        .unwrap_or("points")
        .to_string();
    result.sheet["method"] = json!(method.clone());
    for name in COC_CHARS {
        let low = if TWO_D6.contains(name) { 40 } else { 15 };
        let value = rated(&ordered, name, 50);
        if value < low - band.2 - band.3 - band.4 || value > 90 {
            result.issue(format!("{name} {value} is outside {low}–90."));
        }
        if value % 5 != 0 && method == "rolled" {
            result.issue(format!("Rolled {name} should be a multiple of 5."));
        }
    }
    if method == "points" {
        let deduct = band.2 + band.3 + band.4;
        result.budget(
            "Characteristic points",
            COC_CHARS
                .iter()
                .map(|name| rated(&ordered, name, 50))
                .sum::<i64>() as f64,
            (rule_int(&rules, "characteristic_points", 460) - deduct) as f64,
            "characteristics",
        );
    }
    let luck = as_int_key(&result.sheet, "luck", 0);
    if !(15..=90).contains(&luck) {
        result.issue("Roll Luck (3D6×5).");
    }
    let hp = (rated(&ordered, "CON", 50) + rated(&ordered, "SIZ", 50)) / 10;
    result.sheet["hp"] = json!(hp);
    result.sheet["max_hp"] = json!(hp);
    result.sheet["magic_points"] = json!(rated(&ordered, "POW", 50) / 5);
    result.sheet["max_magic_points"] = result.sheet["magic_points"].clone();
    result.sheet["sanity"] = json!(rated(&ordered, "POW", 50));
    result.sheet["max_sanity"] = result.sheet["sanity"].clone();
    let dex = rated(&ordered, "DEX", 50);
    let siz = rated(&ordered, "SIZ", 50);
    let str_score = rated(&ordered, "STR", 50);
    let mov = if dex < siz && str_score < siz {
        7
    } else if dex > siz && str_score > siz {
        9
    } else {
        8
    };
    result.sheet["mov"] = json!((mov - band.5).max(1));
    let total = str_score + siz;
    const BUILD: &[(i64, i64, &str)] = &[
        (64, -2, "-2"),
        (84, -1, "-1"),
        (124, 0, "None"),
        (164, 1, "+1D4"),
        (204, 2, "+1D6"),
        (284, 3, "+2D6"),
        (364, 4, "+3D6"),
    ];
    let (build, bonus) = BUILD
        .iter()
        .find(|row| total <= row.0)
        .map(|row| (row.1, row.2))
        .unwrap_or((5, "+4D6"));
    result.sheet["build"] = json!(build);
    result.sheet["damage_bonus"] = json!(bonus);
    let occs = occupations_for(profile);
    let occ_names: Vec<&str> = occs.iter().map(|row| row.0.as_str()).collect();
    let chosen = check_choice(result, "occupation", &occ_names, "Occupation");
    let spec = if chosen {
        occs.iter()
            .find(|row| row.0 == result.sheet["occupation"].as_str().unwrap_or(""))
    } else {
        None
    };
    let occ_points = spec
        .map(|row| occupation_points(&row.1, &ordered))
        .unwrap_or(0);
    let interest = rated(&ordered, "INT", 50) * 2;
    let raw = ratings(&result.sheet, "skills");
    let mut skills = Map::new();
    const SKILL_NAMES: &[&str] = &[
        "Accounting",
        "Anthropology",
        "Appraise",
        "Archaeology",
        "Art/Craft (Photography)",
        "Art/Craft (Acting)",
        "Art/Craft (Literature)",
        "Charm",
        "Climb",
        "Credit Rating",
        "Cthulhu Mythos",
        "Disguise",
        "Dodge",
        "Drive Auto",
        "Electrical Repair",
        "Fast Talk",
        "Fighting (Brawl)",
        "Firearms (Handgun)",
        "Firearms (Rifle/Shotgun)",
        "First Aid",
        "History",
        "Intimidate",
        "Jump",
        "Language (Latin)",
        "Language (Own)",
        "Law",
        "Library Use",
        "Listen",
        "Locksmith",
        "Mechanical Repair",
        "Medicine",
        "Natural World",
        "Navigate",
        "Occult",
        "Operate Heavy Machinery",
        "Persuade",
        "Pilot (Aircraft)",
        "Psychoanalysis",
        "Psychology",
        "Ride",
        "Science (Biology)",
        "Science (Chemistry)",
        "Science (Pharmacy)",
        "Sleight of Hand",
        "Spot Hidden",
        "Stealth",
        "Survival",
        "Swim",
        "Throw",
        "Track",
    ];
    for name in SKILL_NAMES {
        let base = skill_base(name, &ordered).unwrap_or(0);
        skills.insert((*name).into(), json!(rated(&raw, name, base).max(0)));
    }
    for (name, value) in &raw {
        if skills.contains_key(name) {
            continue;
        }
        if skill_base(name, &ordered).is_none() {
            result.issue(format!(
                "{name} is not a Call of Cthulhu skill (name a speciality like Science (Astronomy))."
            ));
            continue;
        }
        skills.insert(name.clone(), value.clone());
    }
    let picked: Vec<String> = text_list(&result.sheet, "occupation_skills")
        .into_iter()
        .filter(|name| name != "Credit Rating")
        .collect();
    for name in &picked {
        if !skills.contains_key(name) {
            skills.insert(name.clone(), json!(skill_base(name, &ordered).unwrap_or(0)));
        }
    }
    result.sheet["occupation_skills"] = json!(picked.clone());
    let mut spent_occ = 0;
    let mut spent_int = 0;
    let skill_names: Vec<String> = skills.keys().cloned().collect();
    for name in skill_names {
        let value = rated(&skills, &name, 0);
        let base = skill_base(&name, &ordered).unwrap_or(0);
        if name == "Cthulhu Mythos" {
            if value != 0 {
                result.issue("Cthulhu Mythos starts at 0; no investigator begins knowing.");
            }
            continue;
        }
        if value > 99 {
            result.issue(format!("{name} cannot exceed 99."));
        }
        if value < base {
            result.issue(format!("{name} cannot go below its base {base}%."));
            continue;
        }
        let gain = value - base;
        if picked.iter().any(|row| row == &name) || name == "Credit Rating" {
            spent_occ += gain;
        } else {
            spent_int += gain;
        }
    }
    let overflow = (spent_occ - occ_points).max(0);
    if let Some(spec) = spec {
        if picked.len() != 8 {
            result.issue(format!(
                "Choose 8 occupation skills ({} chosen).",
                picked.len()
            ));
        }
        let tokens: Vec<&str> = spec.3.iter().map(String::as_str).collect();
        for token in cover_tokens(&tokens, &picked) {
            result.issue(format!(
                "{} needs {} among its skills.",
                result.sheet["occupation"].as_str().unwrap_or(""),
                token_label(&token)
            ));
        }
        let credit = rated(&skills, "Credit Rating", 0);
        if credit < spec.2.0 || credit > spec.2.1 {
            result.issue(format!(
                "Credit Rating for a {} must be {}–{} (it is {credit}).",
                result.sheet["occupation"].as_str().unwrap_or(""),
                spec.2.0,
                spec.2.1
            ));
        }
        result.budget(
            "Occupation points",
            spent_occ.min(occ_points) as f64,
            occ_points as f64,
            "skills",
        );
    }
    result.budget(
        "Personal interest points",
        (spent_int + overflow) as f64,
        interest as f64,
        "skills",
    );
    let mut kept = Map::new();
    for (name, value) in &skills {
        let value = value.as_i64().unwrap_or(0);
        if value != 0 || name == "Credit Rating" || name == "Cthulhu Mythos" {
            kept.insert(name.clone(), json!(value));
        }
    }
    result.sheet["skills"] = Value::Object(kept);
    let (level, cash, assets) = wealth(rated(&skills, "Credit Rating", 0), brp);
    result.sheet["spending_level"] = json!(level);
    result.sheet["cash"] = json!(cash);
    result.sheet["assets"] = json!(assets);
    let mut weapons: Vec<Value> = result
        .sheet
        .get("weapons")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|row| {
            row.get("name")
                .and_then(Value::as_str)
                .is_some_and(|name| !name.is_empty())
        })
        .cloned()
        .collect();
    if !weapons.iter().any(|row| {
        row.get("name")
            .and_then(Value::as_str)
            .is_some_and(|name| name.to_lowercase().starts_with("unarmed"))
    }) {
        weapons.insert(0, json!({
            "name": "Unarmed",
            "skill": "Fighting (Brawl)",
            "damage": if bonus == "None" || bonus == "0" { "1D3".to_string() } else { "1D3+DB".to_string() },
            "range": "—",
            "attacks": "1",
            "ammo": "—",
            "malf": "—",
        }));
    }
    result.sheet["weapons"] = json!(weapons);
    result.sheet["gear"] = json!(text_list(&result.sheet, "gear"));
    let story = result
        .sheet
        .get("backstory")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let mut kept_story = Map::new();
    for (key, value) in story {
        let text = value.as_str().unwrap_or("").to_string();
        if !text.trim().is_empty() {
            kept_story.insert(key, json!(text));
        }
    }
    if kept_story.is_empty() {
        result.issue(
            "Write at least one backstory entry (ideology, people, places, possessions or traits).",
        );
    }
    result.sheet["backstory"] = Value::Object(kept_story);
}

fn d20_mod(score: i64) -> i64 {
    (score - 10).div_euclid(2)
}

fn check_d20(profile: &Value, _roll: Option<&str>, result: &mut ResultSheet) {
    need_name(result, "character");
    let rules = creation_rules(profile);
    const ABILITIES: &[&str] = &["STR", "DEX", "CON", "INT", "WIS", "CHA"];
    const COST: &[(i64, i64)] = &[
        (8, 0),
        (9, 1),
        (10, 2),
        (11, 3),
        (12, 4),
        (13, 5),
        (14, 6),
        (15, 8),
        (16, 10),
        (17, 13),
        (18, 16),
    ];
    let cost_of = |score: i64| {
        COST.iter()
            .find(|row| row.0 == score)
            .map(|row| row.1)
            .unwrap_or(99)
    };
    let mut bought = ratings(&result.sheet, "point_buy");
    for ability in ABILITIES {
        if !bought.contains_key(*ability) {
            bought.insert((*ability).into(), json!(10));
        }
        let value = rated(&bought, ability, 10);
        if !COST.iter().any(|row| row.0 == value) {
            result.issue(format!("{ability} must be bought at 8–18 (it is {value})."));
        }
    }
    let mut point_buy = Map::new();
    for ability in ABILITIES {
        point_buy.insert((*ability).into(), json!(rated(&bought, ability, 10)));
    }
    result.sheet["point_buy"] = Value::Object(point_buy.clone());
    result.budget(
        "Ability points",
        ABILITIES
            .iter()
            .map(|name| cost_of(rated(&point_buy, name, 10)))
            .sum::<i64>() as f64,
        rule_int(&rules, "point_buy", 25) as f64,
        "point_buy",
    );
    const RACES: &[(&str, &[(&str, i64)], &str, i64, &[(&str, i64)], &str)] = &[
        (
            "Human",
            &[],
            "Medium",
            30,
            &[],
            "Bonus feat; 4 extra skill points at 1st level.",
        ),
        (
            "Dwarf",
            &[("CON", 2), ("CHA", -2)],
            "Medium",
            20,
            &[],
            "Darkvision 60 ft; stonecunning; +2 saves vs poison and spells.",
        ),
        (
            "Elf",
            &[("DEX", 2), ("CON", -2)],
            "Medium",
            30,
            &[("Listen", 2), ("Search", 2), ("Spot", 2)],
            "Low-light vision; immune to sleep; +2 saves vs enchantment.",
        ),
        (
            "Gnome",
            &[("CON", 2), ("STR", -2)],
            "Small",
            20,
            &[("Listen", 2)],
            "Low-light vision; +2 saves vs illusions.",
        ),
        (
            "Half-elf",
            &[],
            "Medium",
            30,
            &[
                ("Listen", 1),
                ("Search", 1),
                ("Spot", 1),
                ("Diplomacy", 2),
                ("Gather Information", 2),
            ],
            "Low-light vision; immune to sleep; elven blood.",
        ),
        (
            "Half-orc",
            &[("STR", 2), ("INT", -2), ("CHA", -2)],
            "Medium",
            30,
            &[],
            "Darkvision 60 ft; orc blood.",
        ),
        (
            "Halfling",
            &[("DEX", 2), ("STR", -2)],
            "Small",
            20,
            &[
                ("Climb", 2),
                ("Jump", 2),
                ("Listen", 2),
                ("Move Silently", 2),
            ],
            "+1 all saves; +1 thrown weapons; +2 vs fear.",
        ),
    ];
    const SKILLS: &[(&str, &str)] = &[
        ("Appraise", "INT"),
        ("Balance", "DEX"),
        ("Bluff", "CHA"),
        ("Climb", "STR"),
        ("Concentration", "CON"),
        ("Craft", "INT"),
        ("Decipher Script", "INT"),
        ("Diplomacy", "CHA"),
        ("Disable Device", "INT"),
        ("Disguise", "CHA"),
        ("Escape Artist", "DEX"),
        ("Forgery", "INT"),
        ("Gather Information", "CHA"),
        ("Handle Animal", "CHA"),
        ("Heal", "WIS"),
        ("Hide", "DEX"),
        ("Intimidate", "CHA"),
        ("Jump", "STR"),
        ("Knowledge (arcana)", "INT"),
        ("Knowledge (dungeoneering)", "INT"),
        ("Knowledge (geography)", "INT"),
        ("Knowledge (history)", "INT"),
        ("Knowledge (local)", "INT"),
        ("Knowledge (nature)", "INT"),
        ("Knowledge (nobility and royalty)", "INT"),
        ("Knowledge (religion)", "INT"),
        ("Knowledge (the planes)", "INT"),
        ("Listen", "WIS"),
        ("Move Silently", "DEX"),
        ("Open Lock", "DEX"),
        ("Perform", "CHA"),
        ("Profession", "WIS"),
        ("Ride", "DEX"),
        ("Search", "INT"),
        ("Sense Motive", "WIS"),
        ("Sleight of Hand", "DEX"),
        ("Spellcraft", "INT"),
        ("Spot", "WIS"),
        ("Survival", "WIS"),
        ("Swim", "STR"),
        ("Tumble", "DEX"),
        ("Use Magic Device", "CHA"),
        ("Use Rope", "DEX"),
    ];
    let trained_only = |name: &str| {
        [
            "Decipher Script",
            "Disable Device",
            "Handle Animal",
            "Open Lock",
            "Profession",
            "Sleight of Hand",
            "Spellcraft",
            "Tumble",
            "Use Magic Device",
        ]
        .contains(&name)
            || name.starts_with("Knowledge")
    };
    const ARMOUR_CHECK: &[&str] = &[
        "Balance",
        "Climb",
        "Escape Artist",
        "Hide",
        "Jump",
        "Move Silently",
        "Sleight of Hand",
        "Tumble",
    ];
    const CLASSES: &[(&str, i64, i64, &[&str], i64, &str, &[&str], &[&str])] = &[
        (
            "Barbarian",
            12,
            1,
            &["Fortitude"],
            4,
            "medium",
            &[
                "Climb",
                "Craft",
                "Handle Animal",
                "Intimidate",
                "Jump",
                "Listen",
                "Ride",
                "Survival",
                "Swim",
            ],
            &["Fast movement (+10 ft)", "Illiteracy", "Rage 1/day"],
        ),
        (
            "Bard",
            6,
            0,
            &["Reflex", "Will"],
            6,
            "light",
            &[
                "Appraise",
                "Balance",
                "Bluff",
                "Climb",
                "Concentration",
                "Craft",
                "Decipher Script",
                "Diplomacy",
                "Disguise",
                "Escape Artist",
                "Gather Information",
                "Hide",
                "Jump",
                "Knowledge (arcana)",
                "Knowledge (dungeoneering)",
                "Knowledge (geography)",
                "Knowledge (history)",
                "Knowledge (local)",
                "Knowledge (nature)",
                "Knowledge (nobility and royalty)",
                "Knowledge (religion)",
                "Knowledge (the planes)",
                "Listen",
                "Move Silently",
                "Perform",
                "Profession",
                "Sense Motive",
                "Sleight of Hand",
                "Spellcraft",
                "Swim",
                "Tumble",
                "Use Magic Device",
            ],
            &[
                "Bardic music",
                "Bardic knowledge",
                "Countersong",
                "Fascinate",
                "Inspire courage +1",
                "Spells (CHA)",
            ],
        ),
        (
            "Cleric",
            8,
            0,
            &["Fortitude", "Will"],
            2,
            "heavy",
            &[
                "Concentration",
                "Craft",
                "Diplomacy",
                "Heal",
                "Knowledge (arcana)",
                "Knowledge (history)",
                "Knowledge (religion)",
                "Knowledge (the planes)",
                "Profession",
                "Spellcraft",
            ],
            &[
                "Aura",
                "Spells (WIS)",
                "Two domains",
                "Turn or rebuke undead",
                "Spontaneous casting",
            ],
        ),
        (
            "Druid",
            8,
            0,
            &["Fortitude", "Will"],
            4,
            "medium",
            &[
                "Concentration",
                "Craft",
                "Diplomacy",
                "Handle Animal",
                "Heal",
                "Knowledge (nature)",
                "Listen",
                "Profession",
                "Ride",
                "Spellcraft",
                "Spot",
                "Survival",
                "Swim",
            ],
            &[
                "Animal companion",
                "Nature sense",
                "Wild empathy",
                "Spells (WIS)",
                "No metal armour",
            ],
        ),
        (
            "Fighter",
            10,
            1,
            &["Fortitude"],
            2,
            "heavy",
            &[
                "Climb",
                "Craft",
                "Handle Animal",
                "Intimidate",
                "Jump",
                "Ride",
                "Swim",
            ],
            &["Bonus fighter feat"],
        ),
        (
            "Monk",
            8,
            0,
            &["Fortitude", "Reflex", "Will"],
            4,
            "none",
            &[
                "Balance",
                "Climb",
                "Concentration",
                "Craft",
                "Diplomacy",
                "Escape Artist",
                "Hide",
                "Jump",
                "Knowledge (arcana)",
                "Knowledge (religion)",
                "Listen",
                "Move Silently",
                "Perform",
                "Profession",
                "Sense Motive",
                "Spot",
                "Swim",
                "Tumble",
            ],
            &[
                "AC bonus (WIS)",
                "Flurry of blows",
                "Unarmed strike 1d6",
                "Bonus feat",
            ],
        ),
        (
            "Paladin",
            10,
            1,
            &["Fortitude"],
            2,
            "heavy",
            &[
                "Concentration",
                "Craft",
                "Diplomacy",
                "Handle Animal",
                "Heal",
                "Knowledge (nobility and royalty)",
                "Knowledge (religion)",
                "Profession",
                "Ride",
                "Sense Motive",
            ],
            &["Aura of good", "Detect evil", "Smite evil 1/day"],
        ),
        (
            "Ranger",
            8,
            1,
            &["Fortitude", "Reflex"],
            6,
            "light",
            &[
                "Climb",
                "Concentration",
                "Craft",
                "Handle Animal",
                "Heal",
                "Hide",
                "Jump",
                "Knowledge (dungeoneering)",
                "Knowledge (geography)",
                "Knowledge (nature)",
                "Listen",
                "Move Silently",
                "Profession",
                "Ride",
                "Search",
                "Spot",
                "Survival",
                "Swim",
                "Use Rope",
            ],
            &["1st favoured enemy", "Track", "Wild empathy"],
        ),
        (
            "Rogue",
            6,
            0,
            &["Reflex"],
            8,
            "light",
            &[
                "Appraise",
                "Balance",
                "Bluff",
                "Climb",
                "Craft",
                "Decipher Script",
                "Diplomacy",
                "Disable Device",
                "Disguise",
                "Escape Artist",
                "Forgery",
                "Gather Information",
                "Hide",
                "Intimidate",
                "Jump",
                "Knowledge (local)",
                "Listen",
                "Move Silently",
                "Open Lock",
                "Perform",
                "Profession",
                "Search",
                "Sense Motive",
                "Sleight of Hand",
                "Spot",
                "Swim",
                "Tumble",
                "Use Magic Device",
                "Use Rope",
            ],
            &["Sneak attack +1d6", "Trapfinding"],
        ),
        (
            "Sorcerer",
            4,
            0,
            &["Will"],
            2,
            "none",
            &[
                "Bluff",
                "Concentration",
                "Craft",
                "Knowledge (arcana)",
                "Profession",
                "Spellcraft",
            ],
            &[
                "Summon familiar",
                "Spells (CHA): 4 cantrips, 2 first-level known",
            ],
        ),
        (
            "Wizard",
            4,
            0,
            &["Will"],
            2,
            "none",
            &[
                "Concentration",
                "Craft",
                "Decipher Script",
                "Knowledge (arcana)",
                "Knowledge (dungeoneering)",
                "Knowledge (geography)",
                "Knowledge (history)",
                "Knowledge (local)",
                "Knowledge (nature)",
                "Knowledge (nobility and royalty)",
                "Knowledge (religion)",
                "Knowledge (the planes)",
                "Profession",
                "Spellcraft",
            ],
            &[
                "Scribe Scroll",
                "Summon familiar",
                "Spellbook: all cantrips + 3 + INT first-level spells",
            ],
        ),
    ];
    let rank = |name: &str| match name {
        "none" => 0,
        "light" => 1,
        "medium" => 2,
        "heavy" => 3,
        _ => 0,
    };
    const ARMOUR: &[(&str, i64, i64, i64, &str)] = &[
        ("None", 0, 99, 0, "none"),
        ("Padded", 1, 8, 0, "light"),
        ("Leather", 2, 6, 0, "light"),
        ("Studded leather", 3, 5, -1, "light"),
        ("Chain shirt", 4, 4, -2, "light"),
        ("Hide", 3, 4, -3, "medium"),
        ("Scale mail", 4, 3, -4, "medium"),
        ("Chainmail", 5, 2, -5, "medium"),
        ("Breastplate", 5, 3, -4, "medium"),
        ("Banded mail", 6, 1, -6, "heavy"),
        ("Half-plate", 7, 0, -7, "heavy"),
        ("Full plate", 8, 1, -6, "heavy"),
    ];
    const SHIELDS: &[(&str, i64, i64)] = &[
        ("None", 0, 0),
        ("Buckler", 1, -1),
        ("Light shield", 1, -1),
        ("Heavy shield", 2, -2),
        ("Tower shield", 4, -10),
    ];
    const WEAPONS: &[(&str, &str, &str, &str)] = &[
        ("Unarmed strike", "1d3", "×2", "melee"),
        ("Dagger", "1d4", "19–20/×2", "melee"),
        ("Club", "1d6", "×2", "melee"),
        ("Quarterstaff", "1d6", "×2", "melee"),
        ("Mace, heavy", "1d8", "×2", "melee"),
        ("Morningstar", "1d8", "×2", "melee"),
        ("Shortspear", "1d6", "×2", "melee"),
        ("Rapier", "1d6", "18–20/×2", "melee"),
        ("Short sword", "1d6", "19–20/×2", "melee"),
        ("Longsword", "1d8", "19–20/×2", "melee"),
        ("Battleaxe", "1d8", "×3", "melee"),
        ("Greataxe", "1d12", "×3", "melee"),
        ("Greatsword", "2d6", "19–20/×2", "melee"),
        ("Scimitar", "1d6", "18–20/×2", "melee"),
        ("Warhammer", "1d8", "×3", "melee"),
        ("Light crossbow", "1d8", "19–20/×2", "ranged"),
        ("Shortbow", "1d6", "×3", "ranged"),
        ("Longbow", "1d8", "×3", "ranged"),
        ("Sling", "1d4", "×2", "ranged"),
        ("Javelin", "1d6", "×2", "ranged"),
    ];
    const FEATS: &[&str] = &[
        "Acrobatic",
        "Agile",
        "Alertness",
        "Animal Affinity",
        "Athletic",
        "Blind-Fight",
        "Brew Potion",
        "Combat Casting",
        "Combat Expertise",
        "Combat Reflexes",
        "Deceitful",
        "Deft Hands",
        "Diligent",
        "Dodge",
        "Endurance",
        "Eschew Materials",
        "Extra Turning",
        "Great Fortitude",
        "Improved Initiative",
        "Improved Unarmed Strike",
        "Investigator",
        "Iron Will",
        "Lightning Reflexes",
        "Magical Aptitude",
        "Martial Weapon Proficiency",
        "Mounted Combat",
        "Negotiator",
        "Nimble Fingers",
        "Persuasive",
        "Point Blank Shot",
        "Power Attack",
        "Precise Shot",
        "Quick Draw",
        "Run",
        "Self-Sufficient",
        "Skill Focus",
        "Spell Focus",
        "Spell Penetration",
        "Stealthy",
        "Toughness",
        "Track",
        "Two-Weapon Fighting",
        "Weapon Finesse",
        "Weapon Focus",
    ];
    const FIGHTER_FEATS: &[&str] = &[
        "Blind-Fight",
        "Combat Expertise",
        "Combat Reflexes",
        "Dodge",
        "Improved Initiative",
        "Improved Unarmed Strike",
        "Mounted Combat",
        "Point Blank Shot",
        "Power Attack",
        "Precise Shot",
        "Quick Draw",
        "Two-Weapon Fighting",
        "Weapon Finesse",
        "Weapon Focus",
    ];
    const DOMAINS: &[&str] = &[
        "Air",
        "Animal",
        "Chaos",
        "Death",
        "Destruction",
        "Earth",
        "Evil",
        "Fire",
        "Good",
        "Healing",
        "Knowledge",
        "Law",
        "Luck",
        "Magic",
        "Plant",
        "Protection",
        "Strength",
        "Sun",
        "Travel",
        "Trickery",
        "War",
        "Water",
    ];
    const ALIGNMENTS: &[&str] = &[
        "Lawful good",
        "Neutral good",
        "Chaotic good",
        "Lawful neutral",
        "True neutral",
        "Chaotic neutral",
        "Lawful evil",
        "Neutral evil",
        "Chaotic evil",
    ];
    let race_names: Vec<&str> = RACES.iter().map(|row| row.0).collect();
    let race_ok = check_choice(result, "race", &race_names, "Race");
    let race = if race_ok {
        RACES
            .iter()
            .find(|row| row.0 == result.sheet["race"].as_str().unwrap_or(""))
            .unwrap_or(&RACES[0])
    } else {
        &RACES[0]
    };
    let class_names: Vec<&str> = CLASSES.iter().map(|row| row.0).collect();
    let cls_ok = check_choice(result, "class", &class_names, "Class");
    let cls_name = if cls_ok {
        result.sheet["class"]
            .as_str()
            .unwrap_or("Fighter")
            .to_string()
    } else {
        "Fighter".into()
    };
    let cls = CLASSES
        .iter()
        .find(|row| row.0 == cls_name)
        .unwrap_or(&CLASSES[4]);
    check_choice(result, "alignment", ALIGNMENTS, "Alignment");
    let alignment = result
        .sheet
        .get("alignment")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    if cls_name == "Monk" && !alignment.to_lowercase().contains("lawful") {
        result.issue("A monk must be lawful.");
    }
    if cls_name == "Paladin" && alignment != "Lawful good" {
        result.issue("A paladin must be lawful good.");
    }
    if cls_name == "Barbarian" && alignment.to_lowercase().contains("lawful") {
        result.issue("A barbarian cannot be lawful.");
    }
    let mut scores = Map::new();
    let mut mods = Map::new();
    for ability in ABILITIES {
        let bonus = race
            .1
            .iter()
            .find(|row| row.0 == *ability)
            .map(|row| row.1)
            .unwrap_or(0);
        let score = rated(&point_buy, ability, 10) + bonus;
        scores.insert((*ability).into(), json!(score));
        mods.insert((*ability).into(), json!(d20_mod(score)));
    }
    result.sheet["scores"] = Value::Object(scores);
    result.sheet["abilities"] = Value::Object(mods.clone());
    let small = race.2 == "Small";
    let ranks = ratings(&result.sheet, "skill_ranks");
    let budget = (cls.4 + mods.get("INT").and_then(Value::as_i64).unwrap_or(0)).max(1) * 4
        + if result.sheet.get("race").and_then(Value::as_str) == Some("Human") {
            4
        } else {
            0
        };
    let mut spent = 0;
    for (name, rank_value) in &ranks {
        let rank_value = rank_value.as_i64().unwrap_or(0);
        if !SKILLS.iter().any(|row| row.0 == name) {
            result.issue(format!("{name} is not a 3.5 skill."));
            continue;
        }
        let own = cls.6.contains(&name.as_str());
        let cap = if own { 4 } else { 2 };
        if !(0..=cap).contains(&rank_value) {
            result.issue(format!(
                "{name}: {} skills max {cap} ranks at 1st level.",
                if own { "class" } else { "cross-class" }
            ));
        }
        spent += rank_value * if own { 1 } else { 2 };
    }
    result.budget("Skill points", spent as f64, budget as f64, "skill_ranks");
    let mut kept_ranks = Map::new();
    for (name, value) in ranks {
        if value.as_i64().unwrap_or(0) != 0 {
            kept_ranks.insert(name, value);
        }
    }
    result.sheet["skill_ranks"] = Value::Object(kept_ranks.clone());
    let armour_name = result
        .sheet
        .get("armour")
        .and_then(Value::as_str)
        .unwrap_or("None")
        .to_string();
    let shield_name = result
        .sheet
        .get("shield")
        .and_then(Value::as_str)
        .unwrap_or("None")
        .to_string();
    let mut armour = ARMOUR.iter().find(|row| row.0 == armour_name).copied();
    let mut shield = SHIELDS.iter().find(|row| row.0 == shield_name).copied();
    if armour.is_none() {
        result.issue(format!("{armour_name} is not armour in these rules."));
        armour = Some(ARMOUR[0]);
    }
    if shield.is_none() {
        result.issue(format!("{shield_name} is not a shield in these rules."));
        shield = Some(SHIELDS[0]);
    }
    let armour = armour.unwrap();
    let shield = shield.unwrap();
    if rank(armour.4) > rank(cls.5) {
        result.issue(format!(
            "A {} is not proficient with {} armour.",
            cls_name.to_lowercase(),
            armour.4
        ));
    }
    if cls_name == "Druid"
        && ["Chain shirt", "Scale mail", "Chainmail", "Breastplate"].contains(&armour_name.as_str())
    {
        result.issue("Druids will not wear metal armour.");
    }
    if shield_name != "None" && ["Monk", "Sorcerer", "Wizard"].contains(&cls_name.as_str()) {
        result.issue(format!(
            "A {} is not proficient with shields.",
            cls_name.to_lowercase()
        ));
    }
    if shield_name == "Tower shield" && cls_name != "Fighter" {
        result.issue("Only fighters are proficient with tower shields.");
    }
    let acp = armour.3 + shield.2;
    let mut totals = Map::new();
    for (name, ability) in SKILLS {
        let rank_value = rated(&kept_ranks, name, 0);
        if rank_value == 0 && trained_only(name) {
            continue;
        }
        let mut total = rank_value
            + mods.get(*ability).and_then(Value::as_i64).unwrap_or(0)
            + race
                .4
                .iter()
                .find(|row| row.0 == *name)
                .map(|row| row.1)
                .unwrap_or(0);
        if ARMOUR_CHECK.contains(name) {
            total += acp;
        }
        if *name == "Swim" {
            total += acp * 2;
        }
        if *name == "Hide" && small {
            total += 4;
        }
        totals.insert((*name).into(), json!(total));
    }
    let feats = text_list(&result.sheet, "feats");
    let allowed = 1
        + i64::from(result.sheet.get("race").and_then(Value::as_str) == Some("Human"))
        + i64::from(cls_name == "Fighter");
    let mut auto = Vec::new();
    if cls_name == "Wizard" {
        auto.push("Scribe Scroll".to_string());
    }
    if cls_name == "Ranger" {
        auto.push("Track".to_string());
    }
    if cls_name == "Monk" {
        auto.push("Improved Unarmed Strike".to_string());
    }
    let chosen: Vec<String> = feats
        .into_iter()
        .filter(|feat| !auto.contains(feat))
        .collect();
    for feat in &chosen {
        let base = feat.split(" (").next().unwrap_or(feat);
        if !FEATS.contains(&base) {
            result.issue(format!("{feat} is not a 3.5 feat on this list."));
        }
    }
    if chosen.len() as i64 != allowed {
        result.issue(format!(
            "Choose {allowed} feat{} ({} chosen).",
            if allowed > 1 { "s" } else { "" },
            chosen.len()
        ));
    }
    if cls_name == "Fighter"
        && !chosen
            .iter()
            .any(|feat| FIGHTER_FEATS.contains(&feat.split(" (").next().unwrap_or(feat)))
    {
        result.issue("A fighter's bonus feat must be a fighter feat.");
    }
    if chosen.iter().any(|feat| feat == "Weapon Finesse") && cls.2 < 1 {
        result.issue("Weapon Finesse needs base attack +1.");
    }
    if chosen.iter().any(|feat| feat == "Precise Shot")
        && !chosen.iter().any(|feat| feat == "Point Blank Shot")
    {
        result.issue("Precise Shot needs Point Blank Shot.");
    }
    if chosen.iter().any(|feat| feat == "Spell Focus")
        && !["Bard", "Cleric", "Druid", "Sorcerer", "Wizard"].contains(&cls_name.as_str())
    {
        result.issue("Spell Focus needs the ability to cast spells.");
    }
    let mut all_feats = auto;
    all_feats.extend(chosen);
    result.sheet["feats"] = json!(all_feats.clone());
    for (feat, skills) in [
        ("Alertness", ["Listen", "Spot"]),
        ("Stealthy", ["Hide", "Move Silently"]),
        ("Negotiator", ["Diplomacy", "Sense Motive"]),
        ("Persuasive", ["Bluff", "Intimidate"]),
        ("Investigator", ["Gather Information", "Search"]),
        ("Athletic", ["Climb", "Swim"]),
        ("Acrobatic", ["Jump", "Tumble"]),
        ("Agile", ["Balance", "Escape Artist"]),
        ("Deft Hands", ["Sleight of Hand", "Use Rope"]),
        ("Diligent", ["Appraise", "Decipher Script"]),
        ("Self-Sufficient", ["Heal", "Survival"]),
        ("Deceitful", ["Disguise", "Forgery"]),
        ("Magical Aptitude", ["Spellcraft", "Use Magic Device"]),
        ("Animal Affinity", ["Handle Animal", "Ride"]),
        ("Nimble Fingers", ["Disable Device", "Open Lock"]),
    ] {
        if all_feats.iter().any(|row| row == feat) {
            for name in skills {
                if let Some(value) = totals.get(name).and_then(Value::as_i64) {
                    totals.insert(name.into(), json!(value + 2));
                }
            }
        }
    }
    let mut saves = json!({
        "Fortitude": i64::from(cls.3.contains(&"Fortitude")) * 2 + mods.get("CON").and_then(Value::as_i64).unwrap_or(0),
        "Reflex": i64::from(cls.3.contains(&"Reflex")) * 2 + mods.get("DEX").and_then(Value::as_i64).unwrap_or(0),
        "Will": i64::from(cls.3.contains(&"Will")) * 2 + mods.get("WIS").and_then(Value::as_i64).unwrap_or(0),
    });
    if result.sheet.get("race").and_then(Value::as_str) == Some("Halfling") {
        for key in ["Fortitude", "Reflex", "Will"] {
            saves[key] = json!(saves[key].as_i64().unwrap_or(0) + 1);
        }
    }
    for (feat, save) in [
        ("Great Fortitude", "Fortitude"),
        ("Lightning Reflexes", "Reflex"),
        ("Iron Will", "Will"),
    ] {
        if all_feats.iter().any(|row| row == feat) {
            saves[save] = json!(saves[save].as_i64().unwrap_or(0) + 2);
        }
    }
    result.sheet["saves"] = saves.clone();
    if let Some(map) = saves.as_object() {
        for (key, value) in map {
            totals.insert(key.clone(), value.clone());
        }
    }
    if cls_name == "Cleric" {
        let domains = text_list(&result.sheet, "domains");
        if domains.len() != 2 || domains.iter().any(|name| !DOMAINS.contains(&name.as_str())) {
            result.issue("A cleric chooses two domains.");
        }
        result.sheet["domains"] = json!(domains);
    }
    let hp = (cls.1
        + mods.get("CON").and_then(Value::as_i64).unwrap_or(0)
        + if all_feats.iter().any(|row| row == "Toughness") {
            3
        } else {
            0
        })
    .max(1);
    result.sheet["hp"] = json!(hp);
    result.sheet["max_hp"] = json!(hp);
    let dex_ac = mods
        .get("DEX")
        .and_then(Value::as_i64)
        .unwrap_or(0)
        .min(armour.2);
    let mut ac = 10 + armour.1 + shield.1 + dex_ac + i64::from(small);
    if cls_name == "Monk" && armour_name == "None" && shield_name == "None" {
        ac += mods.get("WIS").and_then(Value::as_i64).unwrap_or(0).max(0);
    }
    if all_feats.iter().any(|row| row == "Dodge") {
        ac += 1;
    }
    result.sheet["ac"] = json!(ac);
    result.sheet["bab"] = json!(cls.2);
    result.sheet["initiative"] = json!(
        mods.get("DEX").and_then(Value::as_i64).unwrap_or(0)
            + if all_feats.iter().any(|row| row == "Improved Initiative") {
                4
            } else {
                0
            }
    );
    result.sheet["speed"] = json!(format!(
        "{} ft",
        race.3
            + if cls_name == "Barbarian" && rank(armour.4) < 3 {
                10
            } else {
                0
            }
    ));
    let mut weapon = result
        .sheet
        .get("weapon")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    if !WEAPONS.iter().any(|row| row.0 == weapon) {
        result.issue("Choose a weapon.");
        weapon = "Unarmed strike".into();
    }
    let weapon_row = WEAPONS.iter().find(|row| row.0 == weapon).unwrap();
    let mut die = weapon_row.1.to_string();
    if cls_name == "Monk" && weapon == "Unarmed strike" {
        die = "1d6".into();
    }
    let finesse = all_feats.iter().any(|row| row == "Weapon Finesse")
        && ["Dagger", "Rapier", "Short sword", "Unarmed strike"].contains(&weapon.as_str());
    let attack_mod = if weapon_row.3 == "ranged" || finesse {
        mods.get("DEX").and_then(Value::as_i64).unwrap_or(0)
    } else {
        mods.get("STR").and_then(Value::as_i64).unwrap_or(0)
    };
    let focus = i64::from(
        all_feats
            .iter()
            .any(|feat| feat.starts_with("Weapon Focus")),
    );
    let to_hit = cls.2 + attack_mod + i64::from(small) + focus;
    result.sheet["to_hit"] = json!(to_hit);
    let dmg = if weapon_row.3 == "melee" || weapon == "Sling" {
        mods.get("STR").and_then(Value::as_i64).unwrap_or(0)
    } else {
        0
    };
    if small {
        die = match die.as_str() {
            "1d3" => "1d2",
            "1d4" => "1d3",
            "1d6" => "1d4",
            "1d8" => "1d6",
            "1d12" => "1d10",
            "2d6" => "1d10",
            other => other,
        }
        .into();
    }
    result.sheet["damage"] = json!(if dmg != 0 {
        format!("{die}{dmg:+}")
    } else {
        die
    });
    result.sheet["weapons"] = json!([{"name": weapon, "attack": format!("{to_hit:+}"), "damage": result.sheet["damage"], "critical": weapon_row.2}]);
    totals.insert(weapon, json!(to_hit));
    result.sheet["skills"] = Value::Object(totals);
    let mut features: Vec<Value> = cls.7.iter().map(|row| json!(row)).collect();
    features.push(json!(race.5));
    result.sheet["features"] = json!(features);
    result.sheet["level"] = json!(1);
    result.sheet["species"] = result.sheet.get("race").cloned().unwrap_or(json!(""));
    let mut languages = text_list(&result.sheet, "languages");
    if languages.is_empty() {
        languages.push("Common".into());
    }
    result.sheet["languages"] = json!(languages);
    result.sheet["spells"] = json!(text_list(&result.sheet, "spells"));
    if ["Wizard", "Sorcerer", "Cleric", "Druid", "Bard"].contains(&cls_name.as_str())
        && result.sheet["spells"]
            .as_array()
            .is_none_or(|rows| rows.is_empty())
    {
        result.issue(format!(
            "List the {}'s starting spells.",
            cls_name.to_lowercase()
        ));
    }
    result.sheet["gear"] = json!(text_list(&result.sheet, "gear"));
}

fn check_fifth(profile: &Value, _roll: Option<&str>, result: &mut ResultSheet) {
    need_name(result, "character");
    let rules = creation_rules(profile);
    const ABILITIES: &[&str] = &["STR", "DEX", "CON", "INT", "WIS", "CHA"];
    const COST: &[(i64, i64)] = &[
        (8, 0),
        (9, 1),
        (10, 2),
        (11, 3),
        (12, 4),
        (13, 5),
        (14, 7),
        (15, 9),
    ];
    let cost_of = |score: i64| {
        COST.iter()
            .find(|row| row.0 == score)
            .map(|row| row.1)
            .unwrap_or(99)
    };
    const SKILLS: &[(&str, &str)] = &[
        ("Acrobatics", "DEX"),
        ("Animal Handling", "WIS"),
        ("Arcana", "INT"),
        ("Athletics", "STR"),
        ("Deception", "CHA"),
        ("History", "INT"),
        ("Insight", "WIS"),
        ("Intimidation", "CHA"),
        ("Investigation", "INT"),
        ("Medicine", "WIS"),
        ("Nature", "INT"),
        ("Perception", "WIS"),
        ("Performance", "CHA"),
        ("Persuasion", "CHA"),
        ("Religion", "INT"),
        ("Sleight of Hand", "DEX"),
        ("Stealth", "DEX"),
        ("Survival", "WIS"),
    ];
    const SAVE_NAMES: &[(&str, &str)] = &[
        ("STR", "Strength save"),
        ("DEX", "Dexterity save"),
        ("CON", "Constitution save"),
        ("INT", "Intelligence save"),
        ("WIS", "Wisdom save"),
        ("CHA", "Charisma save"),
    ];
    const RACES: &[(&str, &[(&str, i64)], i64, &[&str], &[&str])] = &[
        (
            "Human",
            &[
                ("STR", 1),
                ("DEX", 1),
                ("CON", 1),
                ("INT", 1),
                ("WIS", 1),
                ("CHA", 1),
            ],
            30,
            &[],
            &["Extra language"],
        ),
        (
            "Hill dwarf",
            &[("CON", 2), ("WIS", 1)],
            25,
            &[],
            &[
                "Darkvision",
                "Dwarven resilience",
                "Stonecunning",
                "Dwarven toughness (+1 HP/level)",
            ],
        ),
        (
            "High elf",
            &[("DEX", 2), ("INT", 1)],
            30,
            &["Perception"],
            &["Darkvision", "Fey ancestry", "Trance", "Cantrip (INT)"],
        ),
        (
            "Lightfoot halfling",
            &[("DEX", 2), ("CHA", 1)],
            25,
            &[],
            &[
                "Lucky",
                "Brave",
                "Halfling nimbleness",
                "Naturally stealthy",
            ],
        ),
        (
            "Dragonborn",
            &[("STR", 2), ("CHA", 1)],
            30,
            &[],
            &[
                "Draconic ancestry",
                "Breath weapon 2d6",
                "Damage resistance",
            ],
        ),
        (
            "Rock gnome",
            &[("INT", 2), ("CON", 1)],
            25,
            &[],
            &["Darkvision", "Gnome cunning", "Artificer's lore", "Tinker"],
        ),
        (
            "Half-elf",
            &[("CHA", 2)],
            30,
            &[],
            &[
                "Darkvision",
                "Fey ancestry",
                "Skill versatility (two skills)",
            ],
        ),
        (
            "Half-orc",
            &[("STR", 2), ("CON", 1)],
            30,
            &["Intimidation"],
            &["Darkvision", "Relentless endurance", "Savage attacks"],
        ),
        (
            "Tiefling",
            &[("CHA", 2), ("INT", 1)],
            30,
            &[],
            &["Darkvision", "Hellish resistance", "Infernal legacy"],
        ),
    ];
    const CLASSES: &[(&str, i64, &[&str], i64, &[&str], &str, &[&str], bool)] = &[
        (
            "Barbarian",
            12,
            &["STR", "CON"],
            2,
            &[
                "Animal Handling",
                "Athletics",
                "Intimidation",
                "Nature",
                "Perception",
                "Survival",
            ],
            "medium+shield",
            &["Rage (2/day)", "Unarmoured defence (10 + DEX + CON)"],
            false,
        ),
        (
            "Bard",
            8,
            &["DEX", "CHA"],
            3,
            &[
                "Acrobatics",
                "Animal Handling",
                "Arcana",
                "Athletics",
                "Deception",
                "History",
                "Insight",
                "Intimidation",
                "Investigation",
                "Medicine",
                "Nature",
                "Perception",
                "Performance",
                "Persuasion",
                "Religion",
                "Sleight of Hand",
                "Stealth",
                "Survival",
            ],
            "light",
            &["Spellcasting (CHA)", "Bardic inspiration (d6)"],
            true,
        ),
        (
            "Cleric",
            8,
            &["WIS", "CHA"],
            2,
            &["History", "Insight", "Medicine", "Persuasion", "Religion"],
            "medium+shield",
            &["Spellcasting (WIS)", "Divine domain"],
            true,
        ),
        (
            "Druid",
            8,
            &["INT", "WIS"],
            2,
            &[
                "Arcana",
                "Animal Handling",
                "Insight",
                "Medicine",
                "Nature",
                "Perception",
                "Religion",
                "Survival",
            ],
            "medium+shield",
            &["Druidic", "Spellcasting (WIS)"],
            true,
        ),
        (
            "Fighter",
            10,
            &["STR", "CON"],
            2,
            &[
                "Acrobatics",
                "Animal Handling",
                "Athletics",
                "History",
                "Insight",
                "Intimidation",
                "Perception",
                "Survival",
            ],
            "heavy+shield",
            &["Fighting style", "Second wind"],
            false,
        ),
        (
            "Monk",
            8,
            &["STR", "DEX"],
            2,
            &[
                "Acrobatics",
                "Athletics",
                "History",
                "Insight",
                "Religion",
                "Stealth",
            ],
            "none",
            &["Unarmoured defence (10 + DEX + WIS)", "Martial arts (d4)"],
            false,
        ),
        (
            "Paladin",
            10,
            &["WIS", "CHA"],
            2,
            &[
                "Athletics",
                "Insight",
                "Intimidation",
                "Medicine",
                "Persuasion",
                "Religion",
            ],
            "heavy+shield",
            &["Divine sense", "Lay on hands (5 HP)"],
            false,
        ),
        (
            "Ranger",
            10,
            &["STR", "DEX"],
            3,
            &[
                "Animal Handling",
                "Athletics",
                "Insight",
                "Investigation",
                "Nature",
                "Perception",
                "Stealth",
                "Survival",
            ],
            "medium+shield",
            &["Favoured enemy", "Natural explorer"],
            false,
        ),
        (
            "Rogue",
            8,
            &["DEX", "INT"],
            4,
            &[
                "Acrobatics",
                "Athletics",
                "Deception",
                "Insight",
                "Intimidation",
                "Investigation",
                "Perception",
                "Performance",
                "Persuasion",
                "Sleight of Hand",
                "Stealth",
            ],
            "light",
            &[
                "Expertise (two skills)",
                "Sneak attack 1d6",
                "Thieves' cant",
            ],
            false,
        ),
        (
            "Sorcerer",
            6,
            &["CON", "CHA"],
            2,
            &[
                "Arcana",
                "Deception",
                "Insight",
                "Intimidation",
                "Persuasion",
                "Religion",
            ],
            "none",
            &["Spellcasting (CHA)", "Sorcerous origin"],
            true,
        ),
        (
            "Warlock",
            8,
            &["WIS", "CHA"],
            2,
            &[
                "Arcana",
                "Deception",
                "History",
                "Intimidation",
                "Investigation",
                "Nature",
                "Religion",
            ],
            "light",
            &["Otherworldly patron", "Pact magic (CHA)"],
            true,
        ),
        (
            "Wizard",
            6,
            &["INT", "WIS"],
            2,
            &[
                "Arcana",
                "History",
                "Insight",
                "Investigation",
                "Medicine",
                "Religion",
            ],
            "none",
            &["Spellcasting (INT)", "Arcane recovery"],
            true,
        ),
    ];
    const BACKGROUNDS: &[(&str, &[&str])] = &[
        ("Acolyte", &["Insight", "Religion"]),
        ("Charlatan", &["Deception", "Sleight of Hand"]),
        ("Criminal", &["Deception", "Stealth"]),
        ("Entertainer", &["Acrobatics", "Performance"]),
        ("Folk Hero", &["Animal Handling", "Survival"]),
        ("Guild Artisan", &["Insight", "Persuasion"]),
        ("Hermit", &["Medicine", "Religion"]),
        ("Noble", &["History", "Persuasion"]),
        ("Outlander", &["Athletics", "Survival"]),
        ("Sage", &["Arcana", "History"]),
        ("Sailor", &["Athletics", "Perception"]),
        ("Soldier", &["Athletics", "Intimidation"]),
        ("Urchin", &["Sleight of Hand", "Stealth"]),
    ];
    const ARMOUR: &[(&str, i64, i64, &str, bool, i64)] = &[
        ("None", 10, 99, "none", false, 0),
        ("Padded", 11, 99, "light", true, 0),
        ("Leather", 11, 99, "light", false, 0),
        ("Studded leather", 12, 99, "light", false, 0),
        ("Hide", 12, 2, "medium", false, 0),
        ("Chain shirt", 13, 2, "medium", false, 0),
        ("Scale mail", 14, 2, "medium", true, 0),
        ("Breastplate", 14, 2, "medium", false, 0),
        ("Half plate", 15, 2, "medium", true, 0),
        ("Ring mail", 14, 0, "heavy", true, 0),
        ("Chain mail", 16, 0, "heavy", true, 13),
        ("Splint", 17, 0, "heavy", true, 15),
        ("Plate", 18, 0, "heavy", true, 15),
    ];
    let rank = |name: &str| match name {
        "none" => 0,
        "light" => 1,
        "medium" => 2,
        "heavy" => 3,
        _ => 0,
    };
    const WEAPONS: &[(&str, &str, &str, &str, &str)] = &[
        ("Club", "1d4", "bludgeoning", "simple", ""),
        ("Dagger", "1d4", "piercing", "simple", "finesse"),
        ("Handaxe", "1d6", "slashing", "simple", ""),
        ("Mace", "1d6", "bludgeoning", "simple", ""),
        ("Quarterstaff", "1d6", "bludgeoning", "simple", ""),
        ("Spear", "1d6", "piercing", "simple", ""),
        ("Light crossbow", "1d8", "piercing", "simple", "ranged"),
        ("Shortbow", "1d6", "piercing", "simple", "ranged"),
        ("Battleaxe", "1d8", "slashing", "martial", ""),
        ("Longsword", "1d8", "slashing", "martial", ""),
        ("Rapier", "1d8", "piercing", "martial", "finesse"),
        ("Scimitar", "1d6", "slashing", "martial", "finesse"),
        ("Shortsword", "1d6", "piercing", "martial", "finesse"),
        ("Warhammer", "1d8", "bludgeoning", "martial", ""),
        ("Greataxe", "1d12", "slashing", "martial", ""),
        ("Greatsword", "2d6", "slashing", "martial", ""),
        ("Longbow", "1d8", "piercing", "martial", "ranged"),
    ];
    const ALIGNMENTS: &[&str] = &[
        "Lawful good",
        "Neutral good",
        "Chaotic good",
        "Lawful neutral",
        "Neutral",
        "Chaotic neutral",
        "Lawful evil",
        "Neutral evil",
        "Chaotic evil",
    ];
    let mut bought = ratings(&result.sheet, "point_buy");
    for ability in ABILITIES {
        if !bought.contains_key(*ability) {
            bought.insert((*ability).into(), json!(10));
        }
        let value = rated(&bought, ability, 10);
        if !COST.iter().any(|row| row.0 == value) {
            result.issue(format!("{ability} must be bought at 8–15 (it is {value})."));
        }
    }
    let mut point_buy = Map::new();
    for ability in ABILITIES {
        point_buy.insert((*ability).into(), json!(rated(&bought, ability, 10)));
    }
    result.sheet["point_buy"] = Value::Object(point_buy.clone());
    result.budget(
        "Ability points",
        ABILITIES
            .iter()
            .map(|name| cost_of(rated(&point_buy, name, 10)))
            .sum::<i64>() as f64,
        rule_int(&rules, "point_buy", 27) as f64,
        "point_buy",
    );
    let race_names: Vec<&str> = RACES.iter().map(|row| row.0).collect();
    let race_name = result
        .sheet
        .get("race")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let race = if check_choice(result, "race", &race_names, "Race") {
        RACES
            .iter()
            .find(|row| row.0 == race_name)
            .unwrap_or(&RACES[0])
    } else {
        &RACES[0]
    };
    let class_names: Vec<&str> = CLASSES.iter().map(|row| row.0).collect();
    let mut cls_name = result
        .sheet
        .get("class")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let cls = if check_choice(result, "class", &class_names, "Class") {
        CLASSES
            .iter()
            .find(|row| row.0 == cls_name)
            .unwrap_or(&CLASSES[4])
    } else {
        cls_name = "Fighter".into();
        &CLASSES[4]
    };
    let bg_names: Vec<&str> = BACKGROUNDS.iter().map(|row| row.0).collect();
    let bg_name = result
        .sheet
        .get("background_choice")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let bg = if check_choice(result, "background_choice", &bg_names, "Background") {
        BACKGROUNDS
            .iter()
            .find(|row| row.0 == bg_name)
            .map(|row| row.1)
            .unwrap_or(&[])
    } else {
        &[]
    };
    check_choice(result, "alignment", ALIGNMENTS, "Alignment");
    let mut scores = Map::new();
    for ability in ABILITIES {
        let bonus = race
            .1
            .iter()
            .find(|row| row.0 == *ability)
            .map(|row| row.1)
            .unwrap_or(0);
        scores.insert(
            (*ability).into(),
            json!(rated(&point_buy, ability, 10) + bonus),
        );
    }
    if race_name == "Half-elf" {
        let picks: Vec<String> = text_list(&result.sheet, "asi_choice")
            .into_iter()
            .filter(|name| ABILITIES.contains(&name.as_str()) && name != "CHA")
            .collect();
        let unique: std::collections::BTreeSet<_> = picks.iter().cloned().collect();
        if unique.len() != 2 {
            result.issue("A half-elf raises two abilities other than CHA by 1.");
        }
        for ability in unique {
            let next = scores.get(&ability).and_then(Value::as_i64).unwrap_or(10) + 1;
            scores.insert(ability, json!(next));
        }
    }
    let mut mods = Map::new();
    for ability in ABILITIES {
        mods.insert(
            (*ability).into(),
            json!(d20_mod(
                scores.get(*ability).and_then(Value::as_i64).unwrap_or(10)
            )),
        );
    }
    result.sheet["scores"] = Value::Object(scores.clone());
    result.sheet["abilities"] = Value::Object(mods.clone());
    result.sheet["proficiency_bonus"] = json!(2);
    let chosen = text_list(&result.sheet, "class_skills");
    for skill in &chosen {
        if !cls.4.contains(&skill.as_str()) {
            result.issue(format!(
                "{skill} is not a {} skill choice.",
                cls_name.to_lowercase()
            ));
        }
    }
    let unique_chosen: std::collections::BTreeSet<_> = chosen.iter().cloned().collect();
    if unique_chosen.len() as i64 != cls.3 {
        result.issue(format!(
            "A {} chooses {} skills ({} chosen).",
            cls_name.to_lowercase(),
            cls.3,
            unique_chosen.len()
        ));
    }
    let overlap: Vec<String> = unique_chosen
        .iter()
        .filter(|skill| bg.contains(&skill.as_str()))
        .cloned()
        .collect();
    if !overlap.is_empty() {
        let mut names = overlap;
        names.sort();
        result.issue(format!(
            "{} already comes from the background; choose another.",
            names.join(", ")
        ));
    }
    let extra = text_list(&result.sheet, "extra_skills");
    if race_name == "Half-elf" {
        let unique: std::collections::BTreeSet<_> = extra.iter().cloned().collect();
        if unique.len() != 2 {
            result.issue("A half-elf chooses two more skills.");
        }
    }
    let mut proficient: std::collections::BTreeSet<String> = unique_chosen;
    proficient.extend(bg.iter().map(|s| (*s).to_string()));
    proficient.extend(race.3.iter().map(|s| (*s).to_string()));
    if race_name == "Half-elf" {
        proficient.extend(extra);
    }
    let expertise: std::collections::BTreeSet<String> = if cls_name == "Rogue" {
        text_list(&result.sheet, "expertise").into_iter().collect()
    } else {
        Default::default()
    };
    if cls_name == "Rogue" {
        if expertise.len() != 2 {
            result.issue("A rogue picks two expertise proficiencies.");
        }
        for skill in &expertise {
            if skill != "Thieves' tools" && !proficient.contains(skill) {
                result.issue(format!(
                    "Expertise in {skill} needs proficiency in it first."
                ));
            }
        }
    }
    let mut prof_list: Vec<String> = proficient.iter().cloned().collect();
    prof_list.sort();
    if cls_name == "Rogue" {
        prof_list.push("Thieves' tools".into());
    }
    result.sheet["proficiencies"] = json!(prof_list);
    let mut totals = Map::new();
    for (name, ability) in SKILLS {
        let mut bonus = mods.get(*ability).and_then(Value::as_i64).unwrap_or(0);
        if proficient.contains(*name) {
            bonus += 2 * if expertise.contains(*name) { 2 } else { 1 };
        }
        totals.insert((*name).into(), json!(bonus));
    }
    let mut saves = Map::new();
    for (ability, label) in SAVE_NAMES {
        let bonus = mods.get(*ability).and_then(Value::as_i64).unwrap_or(0)
            + if cls.2.contains(ability) { 2 } else { 0 };
        saves.insert((*label).into(), json!(bonus));
        totals.insert((*label).into(), json!(bonus));
    }
    result.sheet["saves"] = Value::Object(saves);
    let armour_name = result
        .sheet
        .get("armour")
        .and_then(Value::as_str)
        .unwrap_or("None")
        .to_string();
    let mut armour = ARMOUR.iter().find(|row| row.0 == armour_name).copied();
    if armour.is_none() {
        result.issue(format!("{armour_name} is not armour in these rules."));
        armour = Some(ARMOUR[0]);
    }
    let armour = armour.unwrap();
    let allowed = cls.5.split('+').next().unwrap_or("none");
    if rank(armour.3) > rank(allowed) {
        result.issue(format!(
            "A {} is not proficient with {} armour.",
            cls_name.to_lowercase(),
            armour.3
        ));
    }
    let shield = result.sheet.get("shield").and_then(Value::as_str) == Some("Yes");
    if shield && !cls.5.contains("shield") {
        result.issue(format!(
            "A {} is not proficient with shields.",
            cls_name.to_lowercase()
        ));
    }
    if armour.5 != 0 && scores.get("STR").and_then(Value::as_i64).unwrap_or(0) < armour.5 {
        result.issue(format!(
            "{armour_name} needs STR {} (speed −10 ft otherwise).",
            armour.5
        ));
    }
    if cls_name == "Druid"
        && [
            "Chain shirt",
            "Scale mail",
            "Breastplate",
            "Half plate",
            "Ring mail",
            "Chain mail",
            "Splint",
            "Plate",
        ]
        .contains(&armour_name.as_str())
    {
        result.issue("Druids will not wear metal armour.");
    }
    let dex = mods.get("DEX").and_then(Value::as_i64).unwrap_or(0);
    let mut ac = if armour_name == "None" && cls_name == "Barbarian" {
        10 + dex + mods.get("CON").and_then(Value::as_i64).unwrap_or(0)
    } else if armour_name == "None" && cls_name == "Monk" && !shield {
        10 + dex + mods.get("WIS").and_then(Value::as_i64).unwrap_or(0)
    } else {
        armour.1 + dex.min(armour.2)
    };
    if shield {
        ac += 2;
    }
    result.sheet["ac"] = json!(ac);
    let mut features: Vec<String> = cls.6.iter().map(|s| (*s).to_string()).collect();
    if armour.4 {
        features.push("Stealth at disadvantage (armour)".into());
    }
    let hp = (cls.1
        + mods.get("CON").and_then(Value::as_i64).unwrap_or(0)
        + i64::from(race_name == "Hill dwarf"))
    .max(1);
    result.sheet["hp"] = json!(hp);
    result.sheet["max_hp"] = json!(hp);
    result.sheet["initiative"] = json!(dex);
    result.sheet["speed"] = json!(format!("{} ft", race.2));
    let mut weapon = result
        .sheet
        .get("weapon")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    if !WEAPONS.iter().any(|row| row.0 == weapon) {
        result.issue("Choose a weapon.");
        weapon = "Club".into();
    }
    let weapon_row = WEAPONS.iter().find(|row| row.0 == weapon).unwrap();
    let martial = ["Barbarian", "Fighter", "Paladin", "Ranger"].contains(&cls_name.as_str());
    let simple_plus = match cls_name.as_str() {
        "Bard" | "Rogue" => ["Longsword", "Rapier", "Shortsword"].as_slice(),
        "Monk" => ["Shortsword"].as_slice(),
        "Druid" => ["Scimitar"].as_slice(),
        _ => [].as_slice(),
    };
    let mut proficient_weapon =
        weapon_row.3 == "simple" || martial || simple_plus.contains(&weapon.as_str());
    if ["Wizard", "Sorcerer"].contains(&cls_name.as_str())
        && !["Dagger", "Quarterstaff", "Light crossbow", "Club"].contains(&weapon.as_str())
    {
        proficient_weapon = false;
    }
    if !proficient_weapon {
        result.issue(format!(
            "A {} is not proficient with a {}.",
            cls_name.to_lowercase(),
            weapon.to_lowercase()
        ));
    }
    let str_mod = mods.get("STR").and_then(Value::as_i64).unwrap_or(0);
    let use_mod = if weapon_row.4 == "ranged" {
        dex
    } else if weapon_row.4 == "finesse" {
        str_mod.max(dex)
    } else {
        str_mod
    };
    let to_hit = use_mod + if proficient_weapon { 2 } else { 0 };
    result.sheet["to_hit"] = json!(to_hit);
    result.sheet["damage"] = json!(if use_mod != 0 {
        format!("{}{use_mod:+}", weapon_row.1)
    } else {
        weapon_row.1.to_string()
    });
    result.sheet["weapons"] = json!([{"name": weapon, "attack": format!("{to_hit:+}"), "damage": format!("{} {}", result.sheet["damage"].as_str().unwrap_or(""), weapon_row.2)}]);
    totals.insert(weapon, json!(to_hit));
    result.sheet["skills"] = Value::Object(totals);
    features.extend(race.4.iter().map(|s| (*s).to_string()));
    if !bg_name.is_empty() {
        features.push(format!("Background: {bg_name}"));
    }
    result.sheet["features"] = json!(features);
    result.sheet["species"] = json!(race_name);
    result.sheet["level"] = json!(1);
    let mut languages = text_list(&result.sheet, "languages");
    if languages.is_empty() {
        languages.push("Common".into());
    }
    result.sheet["languages"] = json!(languages);
    result.sheet["spells"] = json!(text_list(&result.sheet, "spells"));
    if cls.7
        && result.sheet["spells"]
            .as_array()
            .is_none_or(|rows| rows.is_empty())
    {
        result.issue(format!(
            "List the {}'s cantrips and first-level spells.",
            cls_name.to_lowercase()
        ));
    }
    result.sheet["gear"] = json!(text_list(&result.sheet, "gear"));
}

fn check_fourth(profile: &Value, _roll: Option<&str>, result: &mut ResultSheet) {
    need_name(result, "character");
    const ABILITIES: &[&str] = &["STR", "CON", "DEX", "INT", "WIS", "CHA"];
    const COST: &[(i64, i64)] = &[
        (8, 0),
        (9, 1),
        (10, 2),
        (11, 3),
        (12, 4),
        (13, 5),
        (14, 7),
        (15, 9),
        (16, 11),
        (17, 14),
        (18, 18),
    ];
    let cost_of = |score: i64| {
        COST.iter()
            .find(|row| row.0 == score)
            .map(|row| row.1)
            .unwrap_or(99)
    };
    const SKILLS: &[(&str, &str)] = &[
        ("Acrobatics", "DEX"),
        ("Arcana", "INT"),
        ("Athletics", "STR"),
        ("Bluff", "CHA"),
        ("Diplomacy", "CHA"),
        ("Dungeoneering", "WIS"),
        ("Endurance", "CON"),
        ("Heal", "WIS"),
        ("History", "INT"),
        ("Insight", "WIS"),
        ("Intimidate", "CHA"),
        ("Nature", "WIS"),
        ("Perception", "WIS"),
        ("Religion", "INT"),
        ("Stealth", "DEX"),
        ("Streetwise", "CHA"),
        ("Thievery", "DEX"),
    ];
    const ARMOUR_PENALTY: &[&str] = &[
        "Acrobatics",
        "Athletics",
        "Endurance",
        "Stealth",
        "Thievery",
    ];
    const RACES: &[(&str, &[&str], i64, &[(&str, i64)], &[&str])] = &[
        (
            "Dragonborn",
            &["STR", "CHA"],
            6,
            &[("History", 2), ("Intimidate", 2)],
            &["Dragon breath", "Dragonborn fury"],
        ),
        (
            "Dwarf",
            &["CON", "WIS"],
            5,
            &[("Dungeoneering", 2), ("Endurance", 2)],
            &[
                "Low-light vision",
                "Dwarven resilience",
                "Stand your ground",
            ],
        ),
        (
            "Eladrin",
            &["DEX", "INT"],
            6,
            &[("Arcana", 2), ("History", 2)],
            &["Fey step", "Trance", "Extra trained skill"],
        ),
        (
            "Elf",
            &["DEX", "WIS"],
            7,
            &[("Nature", 2), ("Perception", 2)],
            &["Elven accuracy", "Wild step", "Group awareness"],
        ),
        (
            "Half-elf",
            &["CON", "CHA"],
            6,
            &[("Diplomacy", 2), ("Insight", 2)],
            &["Dilettante", "Group diplomacy"],
        ),
        (
            "Halfling",
            &["DEX", "CHA"],
            6,
            &[("Acrobatics", 2), ("Thievery", 2)],
            &["Second chance", "Nimble reaction", "Bold"],
        ),
        (
            "Human",
            &[],
            6,
            &[],
            &[
                "+2 to one ability",
                "Bonus feat",
                "Bonus at-will power",
                "Bonus trained skill",
                "+1 Fortitude, Reflex, Will",
            ],
        ),
        (
            "Tiefling",
            &["INT", "CHA"],
            6,
            &[("Bluff", 2), ("Stealth", 2)],
            &["Infernal wrath", "Bloodhunt", "Fire resistance"],
        ),
    ];
    const CLASSES: &[(
        &str,
        i64,
        i64,
        &[(&str, i64)],
        &[&str],
        &[&str],
        i64,
        &str,
        Option<&str>,
        &[&str],
    )] = &[
        (
            "Cleric",
            12,
            7,
            &[("Will", 2)],
            &["Religion"],
            &["Arcana", "Diplomacy", "Heal", "History", "Insight"],
            3,
            "Chainmail",
            None,
            &["Channel Divinity", "Healer's lore", "Healing word"],
        ),
        (
            "Fighter",
            15,
            9,
            &[("Fortitude", 2)],
            &[],
            &["Athletics", "Endurance", "Heal", "Intimidate", "Streetwise"],
            3,
            "Scale",
            Some("Heavy"),
            &[
                "Combat challenge",
                "Combat superiority",
                "Fighter weapon talent",
            ],
        ),
        (
            "Paladin",
            15,
            10,
            &[("Fortitude", 1), ("Reflex", 1), ("Will", 1)],
            &["Religion"],
            &[
                "Diplomacy",
                "Endurance",
                "Heal",
                "History",
                "Insight",
                "Intimidate",
            ],
            3,
            "Plate",
            Some("Heavy"),
            &["Channel Divinity", "Divine challenge", "Lay on hands"],
        ),
        (
            "Ranger",
            12,
            6,
            &[("Fortitude", 1), ("Reflex", 1)],
            &["Dungeoneering|Nature"],
            &[
                "Acrobatics",
                "Athletics",
                "Dungeoneering",
                "Endurance",
                "Heal",
                "Nature",
                "Perception",
                "Stealth",
            ],
            4,
            "Hide",
            None,
            &["Fighting style", "Hunter's quarry", "Prime shot"],
        ),
        (
            "Rogue",
            12,
            6,
            &[("Reflex", 2)],
            &["Stealth", "Thievery"],
            &[
                "Acrobatics",
                "Athletics",
                "Bluff",
                "Dungeoneering",
                "Insight",
                "Intimidate",
                "Perception",
                "Streetwise",
            ],
            4,
            "Leather",
            None,
            &[
                "First strike",
                "Rogue tactics",
                "Rogue weapon talent",
                "Sneak attack 2d6",
            ],
        ),
        (
            "Warlock",
            12,
            6,
            &[("Reflex", 1), ("Will", 1)],
            &["Arcana"],
            &[
                "Bluff",
                "History",
                "Insight",
                "Intimidate",
                "Religion",
                "Streetwise",
                "Thievery",
            ],
            4,
            "Leather",
            None,
            &[
                "Eldritch blast",
                "Eldritch pact",
                "Prime shot",
                "Shadow walk",
                "Warlock's curse",
            ],
        ),
        (
            "Warlord",
            12,
            7,
            &[("Fortitude", 1), ("Will", 1)],
            &[],
            &[
                "Athletics",
                "Diplomacy",
                "Endurance",
                "Heal",
                "History",
                "Intimidate",
            ],
            4,
            "Chainmail",
            Some("Heavy"),
            &["Combat leader", "Commanding presence", "Inspiring word"],
        ),
        (
            "Wizard",
            10,
            6,
            &[("Will", 2)],
            &["Arcana"],
            &[
                "Diplomacy",
                "Dungeoneering",
                "History",
                "Insight",
                "Nature",
                "Religion",
            ],
            3,
            "Cloth",
            None,
            &[
                "Arcane implement mastery",
                "Cantrips",
                "Ritual casting",
                "Spellbook",
            ],
        ),
    ];
    const ARMOUR: &[(&str, i64, i64, i64, bool)] = &[
        ("Cloth", 0, 0, 0, false),
        ("Leather", 2, 0, 0, false),
        ("Hide", 3, -1, 0, false),
        ("Chainmail", 6, -1, -1, true),
        ("Scale", 7, 0, -1, true),
        ("Plate", 8, -2, -1, true),
    ];
    const SHIELDS: &[(&str, i64, i64)] = &[("None", 0, 0), ("Light", 1, 0), ("Heavy", 2, -2)];
    const ALIGNMENTS: &[&str] = &["Good", "Lawful good", "Unaligned", "Evil", "Chaotic evil"];
    let mut bought = ratings(&result.sheet, "point_buy");
    for ability in ABILITIES {
        if !bought.contains_key(*ability) {
            bought.insert((*ability).into(), json!(10));
        }
        let value = rated(&bought, ability, 10);
        if !COST.iter().any(|row| row.0 == value) {
            result.issue(format!("{ability} must be bought at 8–18 (it is {value})."));
        }
    }
    if ABILITIES
        .iter()
        .filter(|name| rated(&bought, name, 10) < 10)
        .count()
        > 1
    {
        result.issue("Only one ability may start below 10.");
    }
    let mut point_buy = Map::new();
    for ability in ABILITIES {
        point_buy.insert((*ability).into(), json!(rated(&bought, ability, 10)));
    }
    result.sheet["point_buy"] = Value::Object(point_buy.clone());
    result.budget(
        "Ability points",
        ABILITIES
            .iter()
            .map(|name| cost_of(rated(&point_buy, name, 10)))
            .sum::<i64>() as f64,
        (rule_int(&creation_rules(profile), "point_buy", 22) + 10) as f64,
        "point_buy",
    );
    let race_names: Vec<&str> = RACES.iter().map(|row| row.0).collect();
    let race_name = result
        .sheet
        .get("race")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let race = if check_choice(result, "race", &race_names, "Race") {
        RACES
            .iter()
            .find(|row| row.0 == race_name)
            .unwrap_or(&RACES[6])
    } else {
        &RACES[6]
    };
    let class_names: Vec<&str> = CLASSES.iter().map(|row| row.0).collect();
    let mut cls_name = result
        .sheet
        .get("class")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let cls = if check_choice(result, "class", &class_names, "Class") {
        CLASSES
            .iter()
            .find(|row| row.0 == cls_name)
            .unwrap_or(&CLASSES[1])
    } else {
        cls_name = "Fighter".into();
        &CLASSES[1]
    };
    let human = race_name == "Human";
    let mut scores = point_buy.clone();
    for ability in race.1 {
        let next = scores.get(*ability).and_then(Value::as_i64).unwrap_or(10) + 2;
        scores.insert((*ability).into(), json!(next));
    }
    if human {
        let pick = result
            .sheet
            .get("human_bonus")
            .and_then(Value::as_str)
            .unwrap_or("");
        if !ABILITIES.contains(&pick) {
            result.issue("A human adds +2 to one ability.");
        } else {
            let next = scores.get(pick).and_then(Value::as_i64).unwrap_or(10) + 2;
            scores.insert(pick.into(), json!(next));
        }
    }
    let mut mods = Map::new();
    for ability in ABILITIES {
        mods.insert(
            (*ability).into(),
            json!(d20_mod(
                scores.get(*ability).and_then(Value::as_i64).unwrap_or(10)
            )),
        );
    }
    result.sheet["scores"] = Value::Object(scores.clone());
    result.sheet["abilities"] = Value::Object(mods.clone());
    let trained = text_list(&result.sheet, "trained");
    for req in cls.4 {
        if !req
            .split('|')
            .any(|name| trained.iter().any(|row| row == name))
        {
            result.issue(format!(
                "A {} is trained in {}.",
                cls_name.to_lowercase(),
                req.split('|').collect::<Vec<_>>().join(" or ")
            ));
        }
    }
    let expected =
        cls.4.len() as i64 + cls.6 + i64::from(human) + i64::from(race_name == "Eladrin");
    for skill in &trained {
        if !SKILLS.iter().any(|row| row.0 == skill) {
            result.issue(format!("{skill} is not a 4e skill."));
        } else if !cls.5.contains(&skill.as_str())
            && !cls
                .4
                .iter()
                .any(|req| req.split('|').any(|name| name == skill))
            && !(human || race_name == "Eladrin")
        {
            result.issue(format!(
                "{skill} is not on the {} skill list.",
                cls_name.to_lowercase()
            ));
        }
    }
    let unique: std::collections::BTreeSet<_> = trained.iter().cloned().collect();
    if unique.len() as i64 != expected {
        result.issue(format!(
            "Train {expected} skills ({} chosen).",
            unique.len()
        ));
    }
    result.sheet["trained"] = json!(trained.clone());
    let mut armour_name = result
        .sheet
        .get("armour")
        .and_then(Value::as_str)
        .unwrap_or("Cloth")
        .to_string();
    let mut armour = ARMOUR.iter().find(|row| row.0 == armour_name).copied();
    if armour.is_none() {
        result.issue(format!("{armour_name} is not armour in these rules."));
        armour_name = "Cloth".into();
        armour = Some(ARMOUR[0]);
    }
    let armour = armour.unwrap();
    let order = |name: &str| ARMOUR.iter().position(|row| row.0 == name).unwrap_or(0);
    if order(&armour_name) > order(cls.7) {
        result.issue(format!(
            "A {} is trained in armour up to {}.",
            cls_name.to_lowercase(),
            cls.7.to_lowercase()
        ));
    }
    let shield_name = result
        .sheet
        .get("shield")
        .and_then(Value::as_str)
        .unwrap_or("None")
        .to_string();
    let shield = SHIELDS
        .iter()
        .find(|row| row.0 == shield_name)
        .copied()
        .unwrap_or(SHIELDS[0]);
    if shield_name != "None"
        && (cls.8.is_none() || (shield_name == "Heavy" && cls.8 != Some("Heavy")))
    {
        result.issue(format!(
            "A {} is not trained with {} shields.",
            cls_name.to_lowercase(),
            shield_name.to_lowercase()
        ));
    }
    let penalty = armour.2 + shield.2;
    let mut totals = Map::new();
    for (name, ability) in SKILLS {
        let total = mods.get(*ability).and_then(Value::as_i64).unwrap_or(0)
            + if trained.iter().any(|row| row == name) {
                5
            } else {
                0
            }
            + race
                .3
                .iter()
                .find(|row| row.0 == *name)
                .map(|row| row.1)
                .unwrap_or(0)
            + if ARMOUR_PENALTY.contains(name) {
                penalty
            } else {
                0
            };
        totals.insert((*name).into(), json!(total));
    }
    let human_def = i64::from(human);
    let ac_ability = if armour.4 {
        0
    } else {
        mods.get("DEX")
            .and_then(Value::as_i64)
            .unwrap_or(0)
            .max(mods.get("INT").and_then(Value::as_i64).unwrap_or(0))
    };
    let def_bonus = |name: &str| {
        cls.3
            .iter()
            .find(|row| row.0 == name)
            .map(|row| row.1)
            .unwrap_or(0)
    };
    let defences = json!({
        "AC": 10 + armour.1 + shield.1 + ac_ability,
        "Fortitude": 10 + mods.get("STR").and_then(Value::as_i64).unwrap_or(0).max(mods.get("CON").and_then(Value::as_i64).unwrap_or(0)) + def_bonus("Fortitude") + human_def,
        "Reflex": 10 + mods.get("DEX").and_then(Value::as_i64).unwrap_or(0).max(mods.get("INT").and_then(Value::as_i64).unwrap_or(0)) + def_bonus("Reflex") + shield.1 + human_def,
        "Will": 10 + mods.get("WIS").and_then(Value::as_i64).unwrap_or(0).max(mods.get("CHA").and_then(Value::as_i64).unwrap_or(0)) + def_bonus("Will") + human_def,
    });
    result.sheet["defences"] = defences.clone();
    result.sheet["ac"] = defences["AC"].clone();
    for key in ["Fortitude", "Reflex", "Will"] {
        totals.insert(key.into(), defences[key].clone());
    }
    let feats = text_list(&result.sheet, "feats");
    let hp = cls.1
        + scores.get("CON").and_then(Value::as_i64).unwrap_or(10)
        + if feats.iter().any(|row| row == "Toughness") {
            5
        } else {
            0
        };
    result.sheet["hp"] = json!(hp);
    result.sheet["max_hp"] = json!(hp);
    result.sheet["bloodied"] = json!(hp / 2);
    result.sheet["surge_value"] = json!(hp / 4);
    let surges = cls.2 + mods.get("CON").and_then(Value::as_i64).unwrap_or(0);
    result.sheet["surges"] = json!(surges);
    result.sheet["max_surges"] = json!(surges);
    result.sheet["initiative"] = json!(mods.get("DEX").and_then(Value::as_i64).unwrap_or(0));
    result.sheet["speed"] = json!(race.2 + armour.3);
    let at_will = text_list(&result.sheet, "at_will");
    let encounter = text_list(&result.sheet, "encounter");
    let daily = text_list(&result.sheet, "daily");
    if at_will.len() != if human { 3 } else { 2 } {
        result.issue(format!(
            "Choose {} at-will attack powers.",
            if human { 3 } else { 2 }
        ));
    }
    if encounter.len() != 1 {
        result.issue("Choose one encounter attack power.");
    }
    if daily.len() != 1 {
        result.issue("Choose one daily attack power.");
    }
    result.sheet["at_will"] = json!(at_will.clone());
    result.sheet["encounter"] = json!(encounter.clone());
    result.sheet["daily"] = json!(daily.clone());
    let mut powers = Vec::new();
    powers.extend(at_will.iter().map(|p| format!("At-will: {p}")));
    powers.extend(encounter.iter().map(|p| format!("Encounter: {p}")));
    powers.extend(daily.iter().map(|p| format!("Daily: {p}")));
    result.sheet["powers"] = json!(powers);
    if feats.len() != if human { 2 } else { 1 } {
        result.issue(format!(
            "Choose {} feat{}.",
            if human { 2 } else { 1 },
            if human { "s" } else { "" }
        ));
    }
    result.sheet["feats"] = json!(feats);
    let mut ability = result
        .sheet
        .get("weapon_ability")
        .and_then(Value::as_str)
        .unwrap_or("STR")
        .to_string();
    if !ABILITIES.contains(&ability.as_str()) {
        ability = "STR".into();
    }
    let weapon = result
        .sheet
        .get("weapon")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string();
    if weapon.is_empty() {
        result.issue("Name a weapon or implement.");
    }
    let prof = as_int_key(&result.sheet, "weapon_proficiency", 0);
    let attack_mod = mods.get(&ability).and_then(Value::as_i64).unwrap_or(0);
    result.sheet["to_hit"] = json!(attack_mod + prof);
    let die = result
        .sheet
        .get("weapon_damage")
        .and_then(Value::as_str)
        .unwrap_or("1d4")
        .trim()
        .to_string();
    result.sheet["damage"] = json!(if attack_mod != 0 {
        format!("{die}{attack_mod:+}")
    } else {
        die
    });
    result.sheet["weapons"] = json!([{"name": if weapon.is_empty() { "Weapon".to_string() } else { weapon.clone() }, "attack": format!("{:+} vs AC", result.sheet["to_hit"].as_i64().unwrap_or(0)), "damage": result.sheet["damage"]}]);
    if !weapon.is_empty() {
        totals.insert(weapon, result.sheet["to_hit"].clone());
    }
    result.sheet["skills"] = Value::Object(totals);
    let mut features: Vec<String> = cls.9.iter().map(|s| (*s).to_string()).collect();
    features.extend(race.4.iter().map(|s| (*s).to_string()));
    result.sheet["features"] = json!(features);
    result.sheet["species"] = json!(race_name);
    result.sheet["level"] = json!(1);
    result.sheet["gear"] = json!(text_list(&result.sheet, "gear"));
    let _ = ALIGNMENTS;
}

fn gurps_costed(line: &str) -> (String, i64) {
    let trimmed = line.trim();
    if let Some(open) = trimmed.rfind('[') {
        if trimmed.ends_with(']') {
            if let Ok(cost) = trimmed[open + 1..trimmed.len() - 1].trim().parse::<i64>() {
                return (trimmed[..open].trim().to_string(), cost);
            }
        }
    }
    (trimmed.to_string(), 0)
}

fn gurps_skill_level(points: i64, attr: i64, difficulty: &str) -> Option<i64> {
    if points <= 0 {
        return None;
    }
    let step = if points == 1 {
        0
    } else if points < 4 {
        1
    } else if points < 8 {
        2
    } else {
        3 + (points - 8) / 4
    };
    let diff = match difficulty {
        "E" => 0,
        "A" => -1,
        "H" => -2,
        "VH" => -3,
        _ => 0,
    };
    Some(attr + diff + step)
}

fn check_gurps(profile: &Value, _roll: Option<&str>, result: &mut ResultSheet) {
    need_name(result, "character");
    let rules = creation_rules(profile);
    const ATTR_COST: &[(&str, i64)] = &[("ST", 10), ("DX", 20), ("IQ", 20), ("HT", 10)];
    const SECONDARY_COST: &[(&str, i64)] = &[("HP", 2), ("Will", 5), ("Per", 5), ("FP", 3)];
    const SKILLS: &[(&str, &str, &str)] = &[
        ("Acrobatics", "DX", "H"),
        ("Acting", "IQ", "A"),
        ("Area Knowledge", "IQ", "E"),
        ("Axe/Mace", "DX", "A"),
        ("Bow", "DX", "A"),
        ("Brawling", "DX", "E"),
        ("Broadsword", "DX", "A"),
        ("Camouflage", "IQ", "E"),
        ("Carousing", "HT", "E"),
        ("Climbing", "DX", "A"),
        ("Computer Operation", "IQ", "E"),
        ("Criminology", "IQ", "A"),
        ("Diagnosis", "IQ", "H"),
        ("Diplomacy", "IQ", "H"),
        ("Driving", "DX", "A"),
        ("Electronics Repair", "IQ", "A"),
        ("Fast-Talk", "IQ", "A"),
        ("First Aid", "IQ", "E"),
        ("Forensics", "IQ", "H"),
        ("Guns (Pistol)", "DX", "E"),
        ("Guns (Rifle)", "DX", "E"),
        ("Hidden Lore", "IQ", "A"),
        ("Hiking", "HT", "A"),
        ("History", "IQ", "H"),
        ("Holdout", "IQ", "A"),
        ("Intimidation", "Will", "A"),
        ("Interrogation", "IQ", "A"),
        ("Judo", "DX", "H"),
        ("Karate", "DX", "H"),
        ("Knife", "DX", "E"),
        ("Law", "IQ", "H"),
        ("Leadership", "IQ", "A"),
        ("Lockpicking", "IQ", "A"),
        ("Mechanic", "IQ", "A"),
        ("Naturalist", "IQ", "H"),
        ("Navigation", "IQ", "A"),
        ("Observation", "Per", "A"),
        ("Occultism", "IQ", "A"),
        ("Physician", "IQ", "H"),
        ("Pickpocket", "DX", "H"),
        ("Rapier", "DX", "A"),
        ("Research", "IQ", "A"),
        ("Riding", "DX", "A"),
        ("Running", "HT", "A"),
        ("Savoir-Faire", "IQ", "E"),
        ("Search", "Per", "A"),
        ("Shadowing", "IQ", "A"),
        ("Shield", "DX", "E"),
        ("Shortsword", "DX", "A"),
        ("Smallsword", "DX", "A"),
        ("Spear", "DX", "A"),
        ("Stealth", "DX", "A"),
        ("Streetwise", "IQ", "A"),
        ("Survival", "Per", "A"),
        ("Swimming", "HT", "E"),
        ("Tactics", "IQ", "H"),
        ("Thaumatology", "IQ", "VH"),
        ("Thrown Weapon (Knife)", "DX", "E"),
        ("Tracking", "Per", "A"),
        ("Traps", "IQ", "A"),
        ("Two-Handed Sword", "DX", "A"),
        ("Wrestling", "DX", "A"),
    ];
    const MELEE: &[&str] = &[
        "Axe/Mace",
        "Brawling",
        "Broadsword",
        "Judo",
        "Karate",
        "Knife",
        "Rapier",
        "Shortsword",
        "Smallsword",
        "Spear",
        "Two-Handed Sword",
        "Wrestling",
    ];
    const DAMAGE: &[(i64, &str, &str)] = &[
        (7, "1d-3", "1d-2"),
        (8, "1d-3", "1d-2"),
        (9, "1d-2", "1d-1"),
        (10, "1d-2", "1d"),
        (11, "1d-1", "1d+1"),
        (12, "1d-1", "1d+2"),
        (13, "1d", "2d-1"),
        (14, "1d", "2d"),
        (15, "1d+1", "2d+1"),
        (16, "1d+1", "2d+2"),
        (17, "1d+2", "3d-1"),
        (18, "1d+2", "3d"),
        (19, "2d-1", "3d+1"),
        (20, "2d-1", "3d+2"),
    ];
    let raw = ratings(&result.sheet, "attributes");
    let mut attrs = Map::new();
    for (name, _) in ATTR_COST {
        attrs.insert((*name).into(), json!(rated(&raw, name, 10)));
    }
    let mut spent = ATTR_COST
        .iter()
        .map(|(name, cost)| (rated(&attrs, name, 10) - 10) * cost)
        .sum::<i64>();
    for (name, _) in ATTR_COST {
        let value = rated(&attrs, name, 10);
        if !(7..=20).contains(&value) {
            result.issue(format!("{name} {value} is outside a hero's 7–20."));
        }
    }
    let sec = ratings(&result.sheet, "secondary");
    for name in sec.keys() {
        if !SECONDARY_COST.iter().any(|row| row.0 == name)
            && name != "Basic Speed"
            && name != "Basic Move"
        {
            result.issue(format!("{name} is not a secondary characteristic."));
        }
    }
    spent += SECONDARY_COST
        .iter()
        .map(|(name, cost)| rated(&sec, name, 0) * cost)
        .sum::<i64>();
    spent += (rated(&sec, "Basic Speed", 0) + rated(&sec, "Basic Move", 0)) * 5;
    let hp = rated(&attrs, "ST", 10) + rated(&sec, "HP", 0);
    let will = rated(&attrs, "IQ", 10) + rated(&sec, "Will", 0);
    let per = rated(&attrs, "IQ", 10) + rated(&sec, "Per", 0);
    let fp = rated(&attrs, "HT", 10) + rated(&sec, "FP", 0);
    let speed = (rated(&attrs, "HT", 10) + rated(&attrs, "DX", 10)) as f64 / 4.0
        + rated(&sec, "Basic Speed", 0) as f64 * 0.25;
    let move_score = speed as i64 + rated(&sec, "Basic Move", 0);
    if (rated(&sec, "HP", 0) as f64).abs() > rated(&attrs, "ST", 10) as f64 * 0.3 {
        result.issue("HP may differ from ST by at most ±30%.");
    }
    let adv: Vec<(String, i64)> = text_list(&result.sheet, "advantages")
        .iter()
        .map(|line| gurps_costed(line))
        .collect();
    let dis: Vec<(String, i64)> = text_list(&result.sheet, "disadvantages")
        .iter()
        .map(|line| gurps_costed(line))
        .collect();
    let quirks = text_list(&result.sheet, "quirks");
    for (name, cost) in &adv {
        if *cost <= 0 {
            result.issue(format!("Give {name} its point cost, e.g. {name} [15]."));
        }
    }
    for (name, cost) in &dis {
        if *cost >= 0 {
            result.issue(format!("Give {name} its negative cost, e.g. {name} [-10]."));
        }
    }
    let dis_total: i64 = dis.iter().map(|row| row.1).sum();
    let limit = rule_int(&rules, "disadvantage_limit", -50);
    if dis_total < limit {
        result.issue(format!(
            "Disadvantages total {dis_total}; the limit is {limit}."
        ));
    }
    if quirks.len() > 5 {
        result.issue("At most five quirks.");
    }
    spent += adv.iter().map(|row| row.1).sum::<i64>() + dis_total - quirks.len() as i64;
    let combat_reflexes = adv
        .iter()
        .any(|(name, _)| name.to_lowercase().starts_with("combat reflexes"));
    let points = ratings(&result.sheet, "skill_points");
    let mut levels = Map::new();
    for (name, pts) in &points {
        let pts = pts.as_i64().unwrap_or(0);
        let Some((_, attr, diff)) = SKILLS.iter().find(|row| row.0 == name) else {
            result.issue(format!("{name} is not on this skill list."));
            continue;
        };
        if pts != 0 && pts != 1 && pts != 2 && pts % 4 != 0 {
            result.issue(format!("{name}: skills cost 1, 2, 4, 8, 12 … points."));
        }
        let base = match *attr {
            "Will" => will,
            "Per" => per,
            other => rated(&attrs, other, 10),
        };
        if let Some(level) = gurps_skill_level(pts, base, diff) {
            levels.insert(name.clone(), json!(level));
            spent += pts;
        }
    }
    let total = rule_int(&rules, "points", 150);
    result.budget("Character points", spent as f64, total as f64, "attributes");
    let melee: Vec<i64> = levels
        .iter()
        .filter(|(name, _)| MELEE.contains(&name.as_str()))
        .map(|(_, value)| value.as_i64().unwrap_or(0))
        .collect();
    let parry = melee
        .iter()
        .max()
        .map(|level| level / 2 + 3 + i64::from(combat_reflexes));
    let block = levels
        .get("Shield")
        .and_then(Value::as_i64)
        .map(|level| level / 2 + 3 + i64::from(combat_reflexes));
    let dodge = speed as i64 + 3 + i64::from(combat_reflexes);
    let mut stats = json!({
        "Will": will, "Per": per, "Basic Speed": speed, "Basic Move": move_score, "Dodge": dodge, "HP": hp, "FP": fp,
    });
    if let Some(parry) = parry {
        stats["Parry"] = json!(parry);
    }
    if let Some(block) = block {
        stats["Block"] = json!(block);
    }
    result.sheet["attributes"] = Value::Object(attrs.clone());
    let mut kept_sec = Map::new();
    for (name, value) in sec {
        if value.as_i64().unwrap_or(0) != 0 {
            kept_sec.insert(name, value);
        }
    }
    result.sheet["secondary"] = Value::Object(kept_sec);
    let mut kept_points = Map::new();
    for (name, value) in points {
        if value.as_i64().unwrap_or(0) != 0 {
            kept_points.insert(name, value);
        }
    }
    result.sheet["skill_points"] = Value::Object(kept_points);
    result.sheet["skills"] = Value::Object(levels);
    result.sheet["stats"] = stats;
    result.sheet["hp"] = json!(hp);
    result.sheet["max_hp"] = json!(hp);
    result.sheet["fp"] = json!(fp);
    let st = rated(&attrs, "ST", 10).clamp(7, 20);
    let (thrust, swing) = DAMAGE
        .iter()
        .find(|row| row.0 == st)
        .map(|row| (row.1, row.2))
        .unwrap_or(("1d-2", "1d"));
    result.sheet["thrust"] = json!(thrust);
    result.sheet["swing"] = json!(swing);
    result.sheet["advantages"] = json!(
        adv.iter()
            .map(|(n, c)| format!("{n} [{c}]"))
            .collect::<Vec<_>>()
    );
    result.sheet["disadvantages"] = json!(
        dis.iter()
            .map(|(n, c)| format!("{n} [{c}]"))
            .collect::<Vec<_>>()
    );
    result.sheet["quirks"] = json!(quirks);
    result.sheet["points"] = json!(total);
    result.sheet["points_left"] = json!(total - spent);
    result.sheet["gear"] = json!(text_list(&result.sheet, "gear"));
}

fn permutations(values: &[i64]) -> Vec<Vec<i64>> {
    if values.len() <= 1 {
        return vec![values.to_vec()];
    }
    let mut out = Vec::new();
    for i in 0..values.len() {
        let mut rest = values.to_vec();
        let head = rest.remove(i);
        for mut tail in permutations(&rest) {
            let mut row = vec![head];
            row.append(&mut tail);
            if !out.contains(&row) {
                out.push(row);
            }
        }
    }
    out
}

fn priority_spend(
    result: &mut ResultSheet,
    spends: &[(String, i64)],
    priorities: &[i64],
    what: &str,
    cost: i64,
) -> i64 {
    let mut best: Option<((i64, i64), Vec<i64>)> = None;
    for order in permutations(priorities) {
        let extra: i64 = spends
            .iter()
            .zip(order.iter())
            .map(|((_, spend), p)| (*spend - *p).max(0))
            .sum();
        let short: i64 = spends
            .iter()
            .zip(order.iter())
            .map(|((_, spend), p)| (*p - *spend).max(0))
            .sum();
        let key = (short, extra);
        if best.as_ref().is_none_or(|row| key < row.0) {
            best = Some((key, order));
        }
    }
    let ((_, extra), order) = best.unwrap_or(((0, 0), priorities.to_vec()));
    for ((group, spend), p) in spends.iter().zip(order.iter()) {
        result.budget(
            &format!("{what}: {group}"),
            (*spend).min(*p) as f64,
            *p as f64,
            &what.to_lowercase(),
        );
    }
    extra * cost
}

fn storyteller_costed(lines: Vec<String>) -> Vec<(String, i64)> {
    lines
        .into_iter()
        .map(|line| costed_paren(&line).unwrap_or((line, 0)))
        .collect()
}

fn check_storyteller(profile: &Value, _roll: Option<&str>, result: &mut ResultSheet) {
    need_name(result, "character");
    let rules = creation_rules(profile);
    let vampire = if let Some(splat) = rules.get("splat").and_then(Value::as_str) {
        splat == "vampire"
    } else {
        let text = format!(
            "{} {}",
            profile.get("id").and_then(Value::as_str).unwrap_or(""),
            profile.get("name").and_then(Value::as_str).unwrap_or("")
        )
        .to_lowercase();
        text.contains("vampire") || text.contains("masquerade")
    };
    let mut nums = if vampire {
        json!({"attributes": [7, 5, 3], "abilities": [13, 9, 5], "disciplines": 3, "backgrounds": 5, "virtues": 7, "freebies": 15})
    } else {
        json!({"attributes": [6, 4, 3], "abilities": [11, 7, 4], "disciplines": 0, "backgrounds": 5, "virtues": 7, "freebies": 21})
    };
    for key in [
        "attributes",
        "abilities",
        "disciplines",
        "backgrounds",
        "virtues",
        "freebies",
    ] {
        if let Some(value) = rules.get(key) {
            nums[key] = value.clone();
        }
    }
    const ARCHETYPES: &[&str] = &[
        "Architect",
        "Autocrat",
        "Bon Vivant",
        "Bravo",
        "Caregiver",
        "Celebrant",
        "Child",
        "Competitor",
        "Conformist",
        "Conniver",
        "Curmudgeon",
        "Deviant",
        "Director",
        "Fanatic",
        "Gallant",
        "Judge",
        "Loner",
        "Martyr",
        "Masochist",
        "Monster",
        "Pedagogue",
        "Penitent",
        "Perfectionist",
        "Rebel",
        "Rogue",
        "Survivor",
        "Thrill-Seeker",
        "Traditionalist",
        "Trickster",
        "Visionary",
    ];
    const GROUPS: &[(&str, &[&str])] = &[
        ("Physical", &["Strength", "Dexterity", "Stamina"]),
        ("Social", &["Charisma", "Manipulation", "Appearance"]),
        ("Mental", &["Perception", "Intelligence", "Wits"]),
    ];
    const ABILITY_GROUPS: &[(&str, &[&str])] = &[
        (
            "Talents",
            &[
                "Alertness",
                "Athletics",
                "Awareness",
                "Brawl",
                "Empathy",
                "Expression",
                "Intimidation",
                "Leadership",
                "Streetwise",
                "Subterfuge",
            ],
        ),
        (
            "Skills",
            &[
                "Animal Ken",
                "Crafts",
                "Drive",
                "Etiquette",
                "Firearms",
                "Larceny",
                "Melee",
                "Performance",
                "Stealth",
                "Survival",
            ],
        ),
        (
            "Knowledges",
            &[
                "Academics",
                "Computer",
                "Finance",
                "Investigation",
                "Law",
                "Medicine",
                "Occult",
                "Politics",
                "Science",
                "Technology",
            ],
        ),
    ];
    const CLANS: &[(&str, &[&str])] = &[
        ("Assamite", &["Celerity", "Obfuscate", "Quietus"]),
        ("Brujah", &["Celerity", "Potence", "Presence"]),
        ("Followers of Set", &["Obfuscate", "Presence", "Serpentis"]),
        ("Gangrel", &["Animalism", "Fortitude", "Protean"]),
        ("Giovanni", &["Dominate", "Necromancy", "Potence"]),
        ("Lasombra", &["Dominate", "Obtenebration", "Potence"]),
        ("Malkavian", &["Auspex", "Dementation", "Obfuscate"]),
        ("Nosferatu", &["Animalism", "Obfuscate", "Potence"]),
        ("Ravnos", &["Animalism", "Chimerstry", "Fortitude"]),
        ("Toreador", &["Auspex", "Celerity", "Presence"]),
        ("Tremere", &["Auspex", "Dominate", "Thaumaturgy"]),
        ("Tzimisce", &["Animalism", "Auspex", "Vicissitude"]),
        ("Ventrue", &["Dominate", "Fortitude", "Presence"]),
        ("Caitiff", &[]),
    ];
    check_choice(result, "nature", ARCHETYPES, "Nature");
    check_choice(result, "demeanor", ARCHETYPES, "Demeanor");
    let mut clan = None;
    if vampire {
        let clan_names: Vec<&str> = CLANS.iter().map(|row| row.0).collect();
        if check_choice(result, "clan", &clan_names, "Clan") {
            clan = result
                .sheet
                .get("clan")
                .and_then(Value::as_str)
                .map(str::to_string);
        }
    }
    let bucket = |names: Vec<String>, groups: &[(&str, &[&str])]| {
        let mut out: Vec<(String, Vec<String>)> = groups
            .iter()
            .map(|(group, _)| ((*group).to_string(), Vec::new()))
            .collect();
        let mut other = Vec::new();
        for name in names {
            if groups
                .iter()
                .any(|(_, members)| members.contains(&name.as_str()))
            {
                if let Some(row) = out
                    .iter_mut()
                    .find(|(group, _)| group == members_group(groups, &name).unwrap_or(""))
                {
                    row.1.push(name);
                }
            } else {
                other.push(name);
            }
        }
        if !other.is_empty() {
            out.push(("Other".into(), other));
        }
        out.retain(|(_, members)| !members.is_empty());
        out
    };
    let attr_names = names_of(
        profile,
        "attributes",
        &GROUPS
            .iter()
            .flat_map(|row| row.1.iter().copied())
            .collect::<Vec<_>>(),
    );
    let ability_names = names_of(
        profile,
        "abilities",
        &ABILITY_GROUPS
            .iter()
            .flat_map(|row| row.1.iter().copied())
            .collect::<Vec<_>>(),
    );
    let attr_groups = bucket(attr_names, GROUPS);
    let ability_groups = bucket(ability_names, ABILITY_GROUPS);
    let mut attr_priorities: Vec<i64> = nums["attributes"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|v| as_int(Some(v), 0))
        .collect();
    let mut ability_priorities: Vec<i64> = nums["abilities"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|v| as_int(Some(v), 0))
        .collect();
    while attr_priorities.len() < attr_groups.len() {
        attr_priorities.push(0);
    }
    while ability_priorities.len() < ability_groups.len() {
        ability_priorities.push(0);
    }
    attr_priorities.truncate(attr_groups.len());
    ability_priorities.truncate(ability_groups.len());
    let rated_attrs = ratings(&result.sheet, "attributes");
    let mut attrs = Map::new();
    let mut spends = Vec::new();
    for (group, names) in &attr_groups {
        let mut spend = 0;
        for name in names {
            let base = if name == "Appearance" && clan.as_deref() == Some("Nosferatu") {
                0
            } else {
                1
            };
            let value = rated(&rated_attrs, name, base);
            if clan.as_deref() == Some("Nosferatu") && name == "Appearance" && value != 0 {
                result.issue("Nosferatu Appearance is always 0.");
            }
            if value < base || value > 5 {
                result.issue(format!("{name} must be {base}–5."));
            }
            attrs.insert(name.clone(), json!(value));
            spend += (value - base).max(0);
        }
        spends.push((group.clone(), spend));
    }
    for name in rated_attrs.keys() {
        if !attrs.contains_key(name) {
            result.issue(format!("{name} is not an Attribute."));
        }
    }
    let mut freebies = priority_spend(result, &spends, &attr_priorities, "Attributes", 5);
    result.sheet["attributes"] = Value::Object(attrs);
    let rated_skills = ratings(&result.sheet, "skills");
    let mut abilities = Map::new();
    let mut spends = Vec::new();
    let mut over = 0;
    for (group, names) in &ability_groups {
        let mut spend = 0;
        for name in names {
            let value = rated(&rated_skills, name, 0);
            if !(0..=5).contains(&value) {
                result.issue(format!("{name} must be 0–5."));
            }
            if value > 3 {
                over += value - 3;
            }
            if value != 0 {
                abilities.insert(name.clone(), json!(value));
            }
            spend += value.min(3);
        }
        spends.push((group.clone(), spend));
    }
    for name in rated_skills.keys() {
        if !ability_groups
            .iter()
            .any(|(_, names)| names.iter().any(|row| row == name))
        {
            result.issue(format!("{name} is not an Ability."));
        }
    }
    freebies += priority_spend(result, &spends, &ability_priorities, "Abilities", 2);
    freebies += over * 2;
    result.sheet["skills"] = Value::Object(abilities);
    if vampire {
        let disc_raw = ratings(&result.sheet, "disciplines");
        let mut disc = Map::new();
        for (name, value) in disc_raw {
            if value.as_i64().unwrap_or(0) != 0 {
                disc.insert(name, value);
            }
        }
        let allowed = CLANS
            .iter()
            .find(|row| Some(row.0) == clan.as_deref())
            .map(|row| row.1)
            .unwrap_or(&[]);
        let published = names_of(profile, "disciplines", &{
            let mut all: Vec<&str> = CLANS.iter().flat_map(|row| row.1.iter().copied()).collect();
            all.sort();
            all.dedup();
            all
        });
        for name in disc.keys() {
            if !allowed.is_empty() && !allowed.contains(&name.as_str()) {
                result.issue(format!(
                    "{name} is not a {} clan Discipline; buy out-of-clan powers with experience.",
                    clan.clone().unwrap_or_default()
                ));
            }
            if !published.iter().any(|row| row == name) {
                result.issue(format!("{name} is not a Discipline."));
            }
        }
        let total: i64 = disc.values().map(|v| v.as_i64().unwrap_or(0)).sum();
        let want = as_int(nums.get("disciplines"), 3);
        result.budget(
            "Disciplines",
            total.min(want) as f64,
            want as f64,
            "disciplines",
        );
        freebies += (total - want).max(0) * 7;
        result.sheet["disciplines"] = Value::Object(disc);
    }
    let bgs_raw = ratings(&result.sheet, "backgrounds");
    let mut bgs = Map::new();
    for (name, value) in bgs_raw {
        if value.as_i64().unwrap_or(0) != 0 {
            bgs.insert(name, value);
        }
    }
    let mut allowed_bg = names_of(
        profile,
        "backgrounds",
        &[
            "Allies",
            "Alternate Identity",
            "Contacts",
            "Domain",
            "Fame",
            "Generation",
            "Herd",
            "Influence",
            "Mentor",
            "Resources",
            "Retainers",
            "Status",
        ],
    );
    if !vampire {
        allowed_bg.retain(|name| !["Domain", "Generation", "Herd"].contains(&name.as_str()));
    }
    for (name, value) in &bgs {
        if !allowed_bg.iter().any(|row| row == name) {
            result.issue(format!(
                "{name} is not a Background{}.",
                if vampire { "" } else { " for mortals" }
            ));
        }
        if value.as_i64().unwrap_or(0) > 5 {
            result.issue(format!("{name} cannot exceed 5."));
        }
    }
    let total: i64 = bgs.values().map(|v| v.as_i64().unwrap_or(0)).sum();
    let want = as_int(nums.get("backgrounds"), 5);
    result.budget(
        "Backgrounds",
        total.min(want) as f64,
        want as f64,
        "backgrounds",
    );
    freebies += (total - want).max(0);
    result.sheet["backgrounds"] = Value::Object(bgs.clone());
    let raw_virtues = ratings(&result.sheet, "virtues");
    let virtue_names = names_of(
        profile,
        "virtues",
        &["Conscience", "Self-Control", "Courage"],
    );
    let mut virtues = Map::new();
    for name in &virtue_names {
        let value = rated(&raw_virtues, name, 1);
        if !(1..=5).contains(&value) {
            result.issue(format!("{name} must be 1–5."));
        }
        virtues.insert(name.clone(), json!(value));
    }
    let total: i64 = virtues.values().map(|v| v.as_i64().unwrap_or(1) - 1).sum();
    let want = as_int(nums.get("virtues"), 7);
    result.budget("Virtues", total.min(want) as f64, want as f64, "virtues");
    freebies += (total - want).max(0) * 2;
    result.sheet["virtues"] = Value::Object(virtues.clone());
    let humanity_bonus = as_int_key(&result.sheet, "humanity_bonus", 0).max(0);
    let willpower_bonus = as_int_key(&result.sheet, "willpower_bonus", 0).max(0);
    let humanity_from = names_of(profile, "humanity_from", &["Conscience", "Self-Control"]);
    let willpower_from = names_of(profile, "willpower_from", &["Courage"]);
    let humanity = (humanity_from
        .iter()
        .map(|name| rated(&virtues, name, 0))
        .sum::<i64>()
        + humanity_bonus)
        .min(10);
    let willpower = (willpower_from
        .iter()
        .map(|name| rated(&virtues, name, 0))
        .sum::<i64>()
        + willpower_bonus)
        .min(10);
    freebies += humanity_bonus + willpower_bonus;
    let merits = storyteller_costed(text_list(&result.sheet, "merits"));
    let flaws = storyteller_costed(text_list(&result.sheet, "flaws"));
    let flaw_points: i64 = flaws.iter().map(|row| row.1).sum();
    if flaw_points > 7 {
        result.issue("Flaws give at most 7 freebie points.");
    }
    freebies += merits.iter().map(|row| row.1).sum::<i64>();
    let available = as_int(nums.get("freebies"), 15) + flaw_points.min(7);
    result.budget("Freebie points", freebies as f64, available as f64, "bonus");
    result.sheet["freebies_left"] = json!(available - freebies);
    result.sheet["merits"] = json!(
        merits
            .iter()
            .map(|(n, v)| format!("{n} ({v})"))
            .collect::<Vec<_>>()
    );
    result.sheet["flaws"] = json!(
        flaws
            .iter()
            .map(|(n, v)| format!("{n} ({v})"))
            .collect::<Vec<_>>()
    );
    let mut pools = json!({"willpower": willpower, "humanity": humanity});
    if vampire {
        let gen_dots = rated(&bgs, "Generation", 0).min(5);
        let (generation, pool, per_turn) = match gen_dots {
            0 => (13, 10, 1),
            1 => (12, 11, 1),
            2 => (11, 12, 1),
            3 => (10, 13, 1),
            4 => (9, 14, 2),
            _ => (8, 15, 3),
        };
        pools["blood"] = json!(pool);
        result.sheet["generation"] = json!(generation);
        result.sheet["blood_per_turn"] = json!(per_turn);
        result.sheet["blood"] = json!(pool);
    }
    result.sheet["pools"] = pools;
    result.sheet["willpower"] = json!(willpower);
    result.sheet["humanity"] = json!(humanity);
    result.sheet["hp"] = json!(7);
    result.sheet["max_hp"] = json!(7);
    result.sheet["health_marked"] = json!(0);
    result.sheet["gear"] = json!(text_list(&result.sheet, "gear"));
}

fn members_group<'a>(groups: &'a [(&str, &[&str])], name: &str) -> Option<&'a str> {
    groups
        .iter()
        .find(|(_, members)| members.contains(&name))
        .map(|(group, _)| *group)
}
