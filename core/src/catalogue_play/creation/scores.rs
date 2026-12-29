//! Sheets built on six ability scores, a people and a class.

use super::*;

/// What a score gives to everything it is used for.
fn bonus(score: i64) -> i64 {
    (score - 10).div_euclid(2)
}

fn each(scores: &Rated, bonus: impl Fn(i64) -> i64) -> Rated {
    Rated(
        scores
            .0
            .iter()
            .map(|(name, score)| (name.clone(), bonus(*score)))
            .collect(),
    )
}

/// The scores bought with points, up to `highest`. `one_low` lets a single one
/// start below 10.
fn point_buy(
    draft: &mut Draft,
    tables: &Value,
    (highest, one_low): (i64, bool),
    total: i64,
) -> Rated {
    let costs = &tables["COST"];
    let mut bought = draft.rated("point_buy");
    let mut kept = Rated::default();
    for name in ids(&tables["ABILITIES"]) {
        let score = bought.or(&name, 10);
        bought.set(&name, score);
        kept.set(&name, score);
        if costs.get(score.to_string()).is_none() {
            draft.issue(format!(
                "{name} must be bought at 8–{highest} (it is {score})."
            ));
        }
    }
    let spent = bought
        .values()
        .map(|score| costs[score.to_string().as_str()].as_i64().unwrap_or(99))
        .sum();
    if one_low && bought.values().filter(|score| *score < 10).count() > 1 {
        draft.issue("Only one ability may start below 10.");
    }
    draft.put("point_buy", kept.json());
    draft.budget("Ability points", spent, total, "point_buy");
    bought
}

/// The row picked at `key`, with its name.
fn pick(draft: &mut Draft, key: &str, table: &Value, label: &str) -> Option<(String, Value)> {
    let name = draft.choice(key, &names(table), label)?;
    let row = table[name.as_str()].clone();
    Some((name, row))
}

fn fallback(picked: Option<(String, Value)>, table: &Value, name: &str) -> (String, Value) {
    picked.unwrap_or_else(|| (name.to_string(), table[name].clone()))
}

/// The feat a line names, without what it was taken for.
fn feat_name(line: &str) -> &str {
    line.split(" (").next().unwrap_or(line)
}

/// Feats that make two skills better.
const PAIRED: &[(&str, [&str; 2])] = &[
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
];

pub(super) fn d20(draft: &mut Draft, tables: &Value) {
    draft.need_name("character");
    let total = draft.rule("point_buy", 25);
    let bought = point_buy(draft, tables, (18, false), total);
    let race = pick(draft, "race", &tables["RACES"], "Race");
    let (_, race) = fallback(race, &tables["RACES"], "Human");
    let class = pick(draft, "class", &tables["CLASSES"], "Class");
    let (class, row) = fallback(class, &tables["CLASSES"], "Fighter");
    let class = class.as_str();
    let low = class.to_lowercase();
    draft.choice("alignment", &ids(&tables["ALIGNMENTS"]), "Alignment");
    let alignment = draft.said("alignment");
    let lawful = alignment.to_lowercase().contains("lawful");
    if class == "Monk" && !lawful {
        draft.issue("A monk must be lawful.");
    }
    if class == "Paladin" && alignment != "Lawful good" {
        draft.issue("A paladin must be lawful good.");
    }
    if class == "Barbarian" && lawful {
        draft.issue("A barbarian cannot be lawful.");
    }
    let raised = numbers(&race[0]);
    let mut scores = Rated::default();
    for name in ids(&tables["ABILITIES"]) {
        scores.set(&name, bought.of(&name) + raised.of(&name));
    }
    let mods = each(&scores, bonus);
    draft.put("scores", scores.json());
    draft.put("abilities", mods.json());
    let small = race[1] == "Small";
    let human = draft.sheet["race"] == "Human";

    let ranks = draft.rated("skill_ranks");
    let own = ids(&row[5]);
    let budget = (whole(&row[3]) + mods.of("INT")).max(1) * 4 + if human { 4 } else { 0 };
    let mut spent = 0;
    for (name, rank) in &ranks.0 {
        if tables["SKILLS"][name.as_str()].is_null() {
            draft.issue(format!("{name} is not a 3.5 skill."));
            continue;
        }
        let (kind, cap, cost) = if own.contains(name) {
            ("class", 4, 1)
        } else {
            ("cross-class", 2, 2)
        };
        if !(0..=cap).contains(rank) {
            draft.issue(format!(
                "{name}: {kind} skills max {cap} ranks at 1st level."
            ));
        }
        spent += rank * cost;
    }
    draft.budget("Skill points", spent, budget, "skill_ranks");
    draft.put("skill_ranks", ranks.filled().json());

    let armour_name = either(draft.said("armour"), "None");
    let shield_name = either(draft.said("shield"), "None");
    let mut armour = &tables["ARMOUR"][armour_name.as_str()];
    let mut shield = &tables["SHIELDS"][shield_name.as_str()];
    if armour.is_null() {
        draft.issue(format!("{armour_name} is not armour in these rules."));
        armour = &tables["ARMOUR"]["None"];
    }
    if shield.is_null() {
        draft.issue(format!("{shield_name} is not a shield in these rules."));
        shield = &tables["SHIELDS"]["None"];
    }
    let rank = |kind: &Value| whole(&tables["ARMOUR_RANK"][raw_text(kind).as_str()]);
    if rank(&armour[3]) > rank(&row[4]) {
        let kind = raw_text(&armour[3]);
        draft.issue(format!("A {low} is not proficient with {kind} armour."));
    }
    let metal = ["Chain shirt", "Scale mail", "Chainmail", "Breastplate"];
    if class == "Druid" && metal.contains(&armour_name.as_str()) {
        draft.issue("Druids will not wear metal armour.");
    }
    if shield_name != "None" && ["Monk", "Sorcerer", "Wizard"].contains(&class) {
        draft.issue(format!("A {low} is not proficient with shields."));
    }
    if shield_name == "Tower shield" && class != "Fighter" {
        draft.issue("Only fighters are proficient with tower shields.");
    }
    let penalty = whole(&armour[2]) + whole(&shield[1]);
    let (trained, hampered) = (ids(&tables["TRAINED_ONLY"]), ids(&tables["ARMOUR_CHECK"]));
    let mut totals = Rated::default();
    for (name, ability) in fields(&tables["SKILLS"]) {
        let rank = ranks.of(&name);
        if rank == 0 && trained.contains(&name) {
            continue;
        }
        let mut total = rank + mods.of(&raw_text(&ability)) + whole(&race[3][name.as_str()]);
        if hampered.contains(&name) {
            total += penalty;
        }
        if name == "Swim" {
            total += penalty * 2;
        }
        if name == "Hide" && small {
            total += 4;
        }
        totals.set(&name, total);
    }

    let given = match class {
        "Wizard" => Some("Scribe Scroll"),
        "Ranger" => Some("Track"),
        "Monk" => Some("Improved Unarmed Strike"),
        _ => None,
    };
    let mut feats = draft.list("feats");
    feats.retain(|feat| Some(feat.as_str()) != given);
    let allowed = 1 + i64::from(human) + i64::from(class == "Fighter");
    let known = ids(&tables["FEATS"]);
    for feat in &feats {
        if !has(&known, feat_name(feat)) {
            draft.issue(format!("{feat} is not a 3.5 feat on this list."));
        }
    }
    let count = feats.len() as i64;
    if count != allowed {
        let many = plural(allowed);
        draft.issue(format!("Choose {allowed} feat{many} ({count} chosen)."));
    }
    let martial = ids(&tables["FIGHTER_FEATS"]);
    if class == "Fighter" && !feats.iter().any(|feat| has(&martial, feat_name(feat))) {
        draft.issue("A fighter's bonus feat must be a fighter feat.");
    }
    let attack = whole(&row[1]);
    if has(&feats, "Weapon Finesse") && attack < 1 {
        draft.issue("Weapon Finesse needs base attack +1.");
    }
    if has(&feats, "Precise Shot") && !has(&feats, "Point Blank Shot") {
        draft.issue("Precise Shot needs Point Blank Shot.");
    }
    let casts = ["Bard", "Cleric", "Druid", "Sorcerer", "Wizard"].contains(&class);
    if has(&feats, "Spell Focus") && !casts {
        draft.issue("Spell Focus needs the ability to cast spells.");
    }
    if let Some(given) = given {
        feats.insert(0, given.into());
    }
    draft.put("feats", feats.clone());
    let has_feat = |name: &str| has(&feats, name);
    for (_, skills) in PAIRED.iter().filter(|(feat, _)| has_feat(feat)) {
        for name in skills {
            if totals.get(name).is_some() {
                totals.add(name, 2);
            }
        }
    }

    let good = ids(&row[2]);
    let lucky = i64::from(draft.sheet["race"] == "Halfling");
    let mut saves = Rated::default();
    for (save, ability, feat) in [
        ("Fortitude", "CON", "Great Fortitude"),
        ("Reflex", "DEX", "Lightning Reflexes"),
        ("Will", "WIS", "Iron Will"),
    ] {
        let strong = if has(&good, save) { 2 } else { 0 };
        let feat = if has_feat(feat) { 2 } else { 0 };
        saves.set(save, strong + mods.of(ability) + lucky + feat);
    }
    draft.put("saves", saves.json());
    for (name, value) in &saves.0 {
        totals.set(name, *value);
    }
    if class == "Cleric" {
        let domains = draft.tidy("domains");
        let known = ids(&tables["DOMAINS"]);
        if domains.len() != 2 || domains.iter().any(|name| !known.contains(name)) {
            draft.issue("A cleric chooses two domains.");
        }
    }

    let tough = if has_feat("Toughness") { 3 } else { 0 };
    draft.hp((whole(&row[0]) + mods.of("CON") + tough).max(1));
    let dodge = mods.of("DEX").min(whole(&armour[1]));
    let mut ac = 10 + whole(&armour[0]) + whole(&shield[0]) + dodge + i64::from(small);
    if class == "Monk" && armour_name == "None" && shield_name == "None" {
        ac += mods.of("WIS").max(0);
    }
    ac += i64::from(has_feat("Dodge"));
    draft.put("ac", ac);
    draft.put("bab", attack);
    let ready = if has_feat("Improved Initiative") {
        4
    } else {
        0
    };
    draft.put("initiative", mods.of("DEX") + ready);
    let fast = class == "Barbarian" && rank(&armour[3]) < 3;
    let speed = whole(&race[2]) + if fast { 10 } else { 0 };
    draft.put("speed", format!("{speed} ft"));

    let mut weapon = draft.said("weapon");
    if tables["WEAPONS"][weapon.as_str()].is_null() {
        draft.issue("Choose a weapon.");
        weapon = "Unarmed strike".into();
    }
    let arm = &tables["WEAPONS"][weapon.as_str()];
    let unarmed = weapon == "Unarmed strike";
    let mut die = if class == "Monk" && unarmed {
        "1d6".to_string()
    } else {
        raw_text(&arm[0])
    };
    let nimble = ["Dagger", "Rapier", "Short sword", "Unarmed strike"].contains(&weapon.as_str());
    let ranged = arm[2] == "ranged";
    let use_dex = ranged || (has_feat("Weapon Finesse") && nimble);
    let aim = mods.of(if use_dex { "DEX" } else { "STR" });
    let focus = feats.iter().any(|feat| feat.starts_with("Weapon Focus"));
    let to_hit = attack + aim + i64::from(small) + i64::from(focus);
    draft.put("to_hit", to_hit);
    let force = if !ranged || weapon == "Sling" {
        mods.of("STR")
    } else {
        0
    };
    if small {
        die = match die.as_str() {
            "1d3" => "1d2",
            "1d4" => "1d3",
            "1d6" => "1d4",
            "1d8" => "1d6",
            "1d12" | "2d6" => "1d10",
            other => other,
        }
        .into();
    }
    let damage = with_sign(&die, force);
    draft.put("damage", damage.clone());
    draft.put(
        "weapons",
        json!([{"name": weapon, "attack": format!("{to_hit:+}"), "damage": damage, "critical": arm[1]}]),
    );
    totals.set(&weapon, to_hit);
    draft.put("skills", totals.json());
    let mut features = rows(&row[6]).to_vec();
    features.push(race[4].clone());
    draft.put("features", features);
    draft.put("level", 1);
    let species = draft.sheet["race"].clone();
    draft.put("species", species);
    languages(draft);
    if draft.tidy("spells").is_empty() && casts {
        draft.issue(format!("List the {low}'s starting spells."));
    }
    draft.tidy("gear");
}

fn languages(draft: &mut Draft) {
    if draft.tidy("languages").is_empty() {
        draft.put("languages", json!(["Common"]));
    }
}

pub(super) fn fifth(draft: &mut Draft, tables: &Value) {
    draft.need_name("character");
    let total = draft.rule("point_buy", 27);
    let bought = point_buy(draft, tables, (15, false), total);
    let race = pick(draft, "race", &tables["RACES"], "Race");
    let race_name = text(&draft.sheet["race"]);
    let (_, race) = fallback(race, &tables["RACES"], "Human");
    let class = pick(draft, "class", &tables["CLASSES"], "Class");
    let (class, row) = fallback(class, &tables["CLASSES"], "Fighter");
    let class = class.as_str();
    let low = class.to_lowercase();
    let past = pick(
        draft,
        "background_choice",
        &tables["BACKGROUNDS"],
        "Background",
    );
    let past = past.map_or_else(Vec::new, |(_, skills)| ids(&skills));
    let past_name = text(&draft.sheet["background_choice"]);
    draft.choice("alignment", &ids(&tables["ALIGNMENTS"]), "Alignment");

    let raised = numbers(&race[0]);
    let abilities = ids(&tables["ABILITIES"]);
    let mut scores = Rated::default();
    for name in &abilities {
        scores.set(name, bought.of(name) + raised.of(name));
    }
    let mixed = race_name == "Half-elf";
    if mixed {
        let mut picks = draft.list("asi_choice");
        picks.retain(|name| abilities.contains(name) && name != "CHA");
        picks.sort();
        picks.dedup();
        if picks.len() != 2 {
            draft.issue("A half-elf raises two abilities other than CHA by 1.");
        }
        for name in &picks {
            scores.add(name, 1);
        }
    }
    let mods = each(&scores, bonus);
    let trained = whole(&tables["PROF"]);
    draft.put("scores", scores.json());
    draft.put("abilities", mods.json());
    draft.put("proficiency_bonus", trained);

    let chosen = draft.list("class_skills");
    let offered = ids(&row[3]);
    for name in chosen.iter().filter(|name| !offered.contains(name)) {
        draft.issue(format!("{name} is not a {low} skill choice."));
    }
    let (want, count) = (whole(&row[2]), distinct(&chosen));
    if count != want {
        draft.issue(format!("A {low} chooses {want} skills ({count} chosen)."));
    }
    let mut twice: Vec<String> = chosen.clone();
    twice.retain(|name| past.contains(name));
    twice.sort();
    twice.dedup();
    if !twice.is_empty() {
        let twice = twice.join(", ");
        draft.issue(format!(
            "{twice} already comes from the background; choose another."
        ));
    }
    let extra = draft.list("extra_skills");
    if mixed && distinct(&extra) != 2 {
        draft.issue("A half-elf chooses two more skills.");
    }
    let mut proficient = [chosen, past, ids(&race[2])].concat();
    if mixed {
        proficient.extend(extra);
    }
    proficient.sort();
    proficient.dedup();
    let rogue = class == "Rogue";
    let expert = if rogue {
        draft.list("expertise")
    } else {
        Vec::new()
    };
    if rogue {
        if distinct(&expert) != 2 {
            draft.issue("A rogue picks two expertise proficiencies.");
        }
        for name in &expert {
            if name != "Thieves' tools" && !proficient.contains(name) {
                draft.issue(format!(
                    "Expertise in {name} needs proficiency in it first."
                ));
            }
        }
    }
    let mut told = proficient.clone();
    if rogue {
        told.push("Thieves' tools".into());
    }
    draft.put("proficiencies", told);

    let mut totals = Rated::default();
    for (name, ability) in fields(&tables["SKILLS"]) {
        let times = i64::from(proficient.contains(&name)) * (1 + i64::from(expert.contains(&name)));
        totals.set(&name, mods.of(&raw_text(&ability)) + trained * times);
    }
    let strong = ids(&row[1]);
    let mut saves = Rated::default();
    for name in &abilities {
        let save = raw_text(&tables["SAVE_NAMES"][name.as_str()]);
        let value = mods.of(name) + trained * i64::from(strong.contains(name));
        saves.set(&save, value);
        totals.set(&save, value);
    }
    draft.put("saves", saves.json());

    let armour_name = either(draft.said("armour"), "None");
    let mut armour = &tables["ARMOUR"][armour_name.as_str()];
    if armour.is_null() {
        draft.issue(format!("{armour_name} is not armour in these rules."));
        armour = &tables["ARMOUR"]["None"];
    }
    let worn = raw_text(&row[4]);
    let rank = |kind: &str| whole(&tables["RANK"][kind]);
    let kind = raw_text(&armour[2]);
    if rank(&kind) > rank(worn.split('+').next().unwrap_or("none")) {
        draft.issue(format!("A {low} is not proficient with {kind} armour."));
    }
    let shield = draft.sheet["shield"] == "Yes";
    if shield && !worn.contains("shield") {
        draft.issue(format!("A {low} is not proficient with shields."));
    }
    let needed = whole(&armour[4]);
    if needed != 0 && scores.of("STR") < needed {
        draft.issue(format!(
            "{armour_name} needs STR {needed} (speed −10 ft otherwise)."
        ));
    }
    let metal = [
        "Chain shirt",
        "Scale mail",
        "Breastplate",
        "Half plate",
        "Ring mail",
        "Chain mail",
        "Splint",
        "Plate",
    ];
    if class == "Druid" && metal.contains(&armour_name.as_str()) {
        draft.issue("Druids will not wear metal armour.");
    }
    let bare = armour_name == "None";
    let dex = mods.of("DEX");
    let ac = if bare && class == "Barbarian" {
        10 + dex + mods.of("CON")
    } else if bare && class == "Monk" && !shield {
        10 + dex + mods.of("WIS")
    } else {
        whole(&armour[0]) + dex.min(whole(&armour[1]))
    };
    draft.put("ac", ac + if shield { 2 } else { 0 });
    let mut features = ids(&row[5]);
    if truthy(&armour[3]) {
        features.push("Stealth at disadvantage (armour)".into());
    }
    let sturdy = i64::from(race_name == "Hill dwarf");
    draft.hp((whole(&row[0]) + mods.of("CON") + sturdy).max(1));
    draft.put("initiative", dex);
    draft.put("speed", format!("{} ft", whole(&race[1])));

    let mut weapon = draft.said("weapon");
    if tables["WEAPONS"][weapon.as_str()].is_null() {
        draft.issue("Choose a weapon.");
        weapon = "Club".into();
    }
    let arm = &tables["WEAPONS"][weapon.as_str()];
    let mut skilled = arm[2] == "simple"
        || has(&ids(&tables["MARTIAL"]), class)
        || has(&ids(&tables["SIMPLE_PLUS"][class]), &weapon);
    let light = ["Dagger", "Quarterstaff", "Light crossbow", "Club"];
    if ["Wizard", "Sorcerer"].contains(&class) && !light.contains(&weapon.as_str()) {
        skilled = false;
    }
    if !skilled {
        let weapon = weapon.to_lowercase();
        draft.issue(format!("A {low} is not proficient with a {weapon}."));
    }
    let force = match arm[3].as_str() {
        Some("ranged") => dex,
        Some("finesse") => dex.max(mods.of("STR")),
        _ => mods.of("STR"),
    };
    let to_hit = force + if skilled { trained } else { 0 };
    let damage = with_sign(&raw_text(&arm[0]), force);
    draft.put("to_hit", to_hit);
    draft.put("damage", damage.clone());
    let kind = raw_text(&arm[1]);
    draft.put(
        "weapons",
        json!([{"name": weapon, "attack": format!("{to_hit:+}"), "damage": format!("{damage} {kind}")}]),
    );
    totals.set(&weapon, to_hit);
    draft.put("skills", totals.json());
    features.extend(ids(&race[3]));
    if !past_name.is_empty() {
        features.push(format!("Background: {past_name}"));
    }
    draft.put("features", features);
    draft.put("species", race_name);
    draft.put("level", 1);
    languages(draft);
    if draft.tidy("spells").is_empty() && truthy(&row[6]) {
        draft.issue(format!("List the {low}'s cantrips and first-level spells."));
    }
    draft.tidy("gear");
}

pub(super) fn fourth(draft: &mut Draft, tables: &Value) {
    draft.need_name("character");
    let total = draft.rule("point_buy", 22) + 10;
    let bought = point_buy(draft, tables, (18, true), total);
    let race = pick(draft, "race", &tables["RACES"], "Race");
    let race_name = text(&draft.sheet["race"]);
    let (_, race) = fallback(race, &tables["RACES"], "Human");
    let class = pick(draft, "class", &tables["CLASSES"], "Class");
    let (class, row) = fallback(class, &tables["CLASSES"], "Fighter");
    let low = class.to_lowercase();
    let human = race_name == "Human";
    let versed = human || race_name == "Eladrin";
    let mut scores = bought;
    for name in ids(&race[0]) {
        scores.add(&name, 2);
    }
    if human {
        let picked = draft.said("human_bonus");
        if ids(&tables["ABILITIES"]).contains(&picked) {
            scores.add(&picked, 2);
        } else {
            draft.issue("A human adds +2 to one ability.");
        }
    }
    let mods = each(&scores, bonus);
    draft.put("scores", scores.json());
    draft.put("abilities", mods.json());

    let trained = draft.list("trained");
    let required: Vec<Vec<String>> = ids(&row[3])
        .iter()
        .map(|choice| choice.split('|').map(String::from).collect())
        .collect();
    for choice in &required {
        if !choice.iter().any(|name| trained.contains(name)) {
            let choice = choice.join(" or ");
            draft.issue(format!("A {low} is trained in {choice}."));
        }
    }
    let want = required.len() as i64 + whole(&row[5]) + i64::from(versed);
    let offered = ids(&row[4]);
    for name in &trained {
        if tables["SKILLS"][name.as_str()].is_null() {
            draft.issue(format!("{name} is not a 4e skill."));
        } else if !offered.contains(name) && !required.concat().contains(name) && !versed {
            draft.issue(format!("{name} is not on the {low} skill list."));
        }
    }
    let count = distinct(&trained);
    if count != want {
        draft.issue(format!("Train {want} skills ({count} chosen)."));
    }
    draft.put("trained", trained.clone());

    let mut armour_name = either(draft.said("armour"), "Cloth");
    if tables["ARMOUR"][armour_name.as_str()].is_null() {
        draft.issue(format!("{armour_name} is not armour in these rules."));
        armour_name = "Cloth".into();
    }
    let armour = &tables["ARMOUR"][armour_name.as_str()];
    let order = ids(&tables["ARMOUR_ORDER"]);
    let weight = |name: &str| order.iter().position(|row| row == name);
    let most = raw_text(&row[6]);
    if weight(&armour_name) > weight(&most) {
        let most = most.to_lowercase();
        draft.issue(format!("A {low} is trained in armour up to {most}."));
    }
    let shield_name = either(draft.said("shield"), "None");
    let shield = match &tables["SHIELDS"][shield_name.as_str()] {
        Value::Null => &tables["SHIELDS"]["None"],
        shield => shield,
    };
    let bears = truthy(&row[7]) && (shield_name != "Heavy" || row[7] == "Heavy");
    if shield_name != "None" && !bears {
        let shield = shield_name.to_lowercase();
        draft.issue(format!("A {low} is not trained with {shield} shields."));
    }
    let penalty = whole(&armour[1]) + whole(&shield[1]);
    let hampered = ids(&tables["ARMOUR_PENALTY"]);
    let mut totals = Rated::default();
    for (name, ability) in fields(&tables["SKILLS"]) {
        let mut total = mods.of(&raw_text(&ability)) + whole(&race[2][name.as_str()]);
        if trained.contains(&name) {
            total += 5;
        }
        if hampered.contains(&name) {
            total += penalty;
        }
        totals.set(&name, total);
    }
    let better = |a: &str, b: &str| mods.of(a).max(mods.of(b));
    let cover = whole(&shield[0]);
    let quick = if truthy(&armour[3]) {
        0
    } else {
        better("DEX", "INT")
    };
    let own = 10 + i64::from(human);
    let mut defences = Rated::default();
    defences.set("AC", 10 + whole(&armour[0]) + cover + quick);
    for (name, a, b, more) in [
        ("Fortitude", "STR", "CON", 0),
        ("Reflex", "DEX", "INT", cover),
        ("Will", "WIS", "CHA", 0),
    ] {
        let value = own + better(a, b) + whole(&row[2][name]) + more;
        defences.set(name, value);
        totals.set(name, value);
    }
    draft.put("defences", defences.json());
    draft.put("ac", defences.of("AC"));
    let feats = draft.list("feats");
    let tough = if has(&feats, "Toughness") { 5 } else { 0 };
    let hp = whole(&row[0]) + scores.of("CON") + tough;
    draft.hp(hp);
    draft.put("bloodied", hp.div_euclid(2));
    draft.put("surge_value", hp.div_euclid(4));
    let surges = whole(&row[1]) + mods.of("CON");
    draft.put("surges", surges);
    draft.put("max_surges", surges);
    draft.put("initiative", mods.of("DEX"));
    draft.put("speed", whole(&race[1]) + whole(&armour[2]));

    let at_will = draft.tidy("at_will");
    let encounter = draft.tidy("encounter");
    let daily = draft.tidy("daily");
    let want = if human { 3 } else { 2 };
    if at_will.len() != want {
        draft.issue(format!("Choose {want} at-will attack powers."));
    }
    if encounter.len() != 1 {
        draft.issue("Choose one encounter attack power.");
    }
    if daily.len() != 1 {
        draft.issue("Choose one daily attack power.");
    }
    let mut powers = Vec::new();
    for (label, list) in [
        ("At-will", at_will),
        ("Encounter", encounter),
        ("Daily", daily),
    ] {
        powers.extend(list.iter().map(|name| format!("{label}: {name}")));
    }
    draft.put("powers", powers);
    let want = 1 + i64::from(human);
    if feats.len() as i64 != want {
        draft.issue(format!("Choose {want} feat{}.", plural(want)));
    }
    draft.put("feats", feats);

    let mut ability = either(draft.said("weapon_ability"), "STR");
    if !ids(&tables["ABILITIES"]).contains(&ability) {
        ability = "STR".into();
    }
    let weapon = text(&draft.sheet["weapon"]);
    if weapon.is_empty() {
        draft.issue("Name a weapon or implement.");
    }
    let to_hit = mods.of(&ability) + draft.number("weapon_proficiency", 0);
    let die = either(draft.said("weapon_damage"), "1d4");
    let damage = with_sign(die.trim(), mods.of(&ability));
    draft.put("to_hit", to_hit);
    draft.put("damage", damage.clone());
    let named = either(weapon.clone(), "Weapon");
    draft.put(
        "weapons",
        json!([{"name": named, "attack": format!("{to_hit:+} vs AC"), "damage": damage}]),
    );
    if !weapon.is_empty() {
        totals.set(&weapon, to_hit);
    }
    draft.put("skills", totals.json());
    draft.put("features", [ids(&row[8]), ids(&race[3])].concat());
    draft.put("species", race_name);
    draft.put("level", 1);
    draft.tidy("gear");
}

/// What a score gives where the scores are rolled.
fn old_bonus(score: i64) -> i64 {
    match score {
        ..=3 => -3,
        4..=5 => -2,
        6..=8 => -1,
        9..=12 => 0,
        13..=15 => 1,
        16..=17 => 2,
        _ => 3,
    }
}

pub(super) fn rolled(draft: &mut Draft, tables: &Value) {
    draft.need_name("adventurer");
    let abilities = ids(&tables["ABILITIES"]);
    if draft.roll == "rolled" {
        let mut thrown = Rated::default();
        for name in &abilities {
            let score = draft.dice(3);
            thrown.set(name, score);
        }
        draft.put("rolled", thrown.json());
        draft.put("scores", thrown.json());
    }
    let class = pick(draft, "class", &tables["CLASSES"], "Class");
    let (class, row) = fallback(class, &tables["CLASSES"], "Fighter");
    let class = class.as_str();
    let low = class.to_lowercase();
    let die = whole(&row[0]);
    if draft.roll == "hp" {
        let hp = draft.die(die);
        draft.put("hp_roll", hp);
    }

    let thrown = draft.rated("rolled");
    if abilities.iter().any(|name| thrown.get(name).is_none()) {
        draft.issue("Roll 3d6 in order for all six abilities.");
    }
    let mut wanted = draft.rated("scores");
    if wanted.0.is_empty() {
        wanted = thrown.clone();
    }
    let primes = ids(&row[1]);
    let (mut raised, mut lowered) = (0, 0);
    let (mut first, mut scores) = (Rated::default(), Rated::default());
    for name in &abilities {
        let from = thrown.or(name, 10);
        let to = wanted.or(name, from);
        first.set(name, from);
        scores.set(name, to);
        if !(3..=18).contains(&from) {
            draft.issue(format!("Rolled {name} must be 3–18."));
        }
        if to > from {
            if !primes.contains(name) {
                let primes = primes.join(", ");
                draft.issue(format!("Only a prime requisite ({primes}) may be raised."));
            }
            raised += to - from;
        } else if to < from {
            if !["STR", "INT", "WIS"].contains(&name.as_str()) || primes.contains(name) {
                draft.issue(format!("{name} cannot be lowered."));
            }
            if to < 9 {
                draft.issue(format!("{name} cannot be lowered below 9."));
            }
            lowered += from - to;
        }
    }
    if lowered != 0 && lowered != raised * 2 {
        let buys = lowered / 2;
        draft.issue(format!(
            "Lowering {lowered} points buys {buys} in the prime requisite (you raised {raised})."
        ));
    }
    if raised != 0 && lowered < raised * 2 {
        draft.issue("Each point of prime requisite costs two points lowered.");
    }
    for (name, need) in numbers(&row[2]).0 {
        if scores.of(&name) < need {
            draft.issue(format!("A {low} needs {name} {need}."));
        }
    }
    draft.put("rolled", first.json());
    draft.put("scores", scores.json());
    let mods = each(&scores, old_bonus);
    draft.put("abilities", mods.json());
    draft.choice("alignment", &ids(&tables["ALIGNMENTS"]), "Alignment");

    let mut hp = draft.number("hp_roll", 0);
    if !(1..=die).contains(&hp) {
        draft.issue(format!("Roll the d{die} hit die."));
        hp = hp.clamp(1, die);
    }
    draft.put("hp_roll", hp);
    draft.hp((hp + mods.of("CON")).max(1));

    let mut armour = either(draft.said("armour"), "None");
    let shield = draft.sheet["shield"] == "Yes";
    if tables["ARMOUR"][armour.as_str()].is_null() {
        draft.issue(format!("{armour} is not armour in these rules."));
        armour = "None".into();
    }
    if class == "Magic-User" && (armour != "None" || shield) {
        draft.issue("Magic-users wear no armour and carry no shield.");
    }
    if class == "Thief" && (!["None", "Leather"].contains(&armour.as_str()) || shield) {
        draft.issue("Thieves wear leather armour at most, with no shield.");
    }
    let mut weapon = draft.said("weapon");
    if tables["WEAPONS"][weapon.as_str()].is_null() {
        draft.issue("Choose a weapon.");
        weapon = "Dagger".into();
    }
    let held = |list: &[&str]| list.contains(&weapon.as_str());
    let large = held(&["Two-handed sword", "Long bow"]);
    match class {
        "Cleric" if !held(&["Mace", "War hammer", "Staff", "Sling"]) => {
            draft.issue("Clerics use only blunt weapons.");
        }
        "Magic-User" if weapon != "Dagger" => {
            draft.issue("Magic-users may use only a dagger.");
        }
        "Halfling" if large => {
            draft.issue("Halflings cannot use two-handed swords or long bows.");
        }
        "Dwarf" if large => {
            draft.issue("Dwarves cannot use two-handed swords or long bows.");
        }
        _ => {}
    }
    let ac = whole(&tables["ARMOUR"][armour.as_str()]) - i64::from(shield) - mods.of("DEX");
    draft.put("ac", ac);
    draft.put("thac0", 19);
    let ranged = held(&["Short bow", "Long bow", "Crossbow", "Sling"]);
    let (to_hit, force) = if ranged {
        (mods.of("DEX") + i64::from(class == "Halfling"), 0)
    } else {
        (mods.of("STR"), mods.of("STR"))
    };
    draft.put("to_hit", to_hit);
    let damage = with_sign(&raw_text(&tables["WEAPONS"][weapon.as_str()]), force);
    draft.put("damage", damage.clone());
    draft.put(
        "weapons",
        json!([{"name": weapon, "damage": damage, "attack": format!("THAC0 19, {to_hit:+}")}]),
    );
    let mut saves = Rated::default();
    for (name, value) in ids(&tables["SAVES"]).iter().zip(rows(&row[3])) {
        let wise = ["Wands", "Spells"].contains(&name.as_str());
        saves.set(name, whole(value) - if wise { mods.of("WIS") } else { 0 });
    }
    draft.put("stats", saves.json());
    draft.put("saves", saves.json());
    let mut skills = Rated::default();
    skills.set("Attack", to_hit);
    if class == "Thief" {
        let mut own = numbers(&tables["THIEF"]);
        for (name, value) in &own.0 {
            skills.set(name, *value);
        }
        own.set("Hear Noise (in 6)", 2);
        draft.put("thief_skills", own.json());
    }
    draft.put("skills", skills.json());
    let spells = draft.tidy("spells").len();
    let casts = ["Magic-User", "Elf"].contains(&class);
    if casts && spells != 1 {
        draft.issue("A starting spellbook holds one 1st-level spell.");
    }
    if !casts && spells != 0 {
        draft.issue("Only magic-users and elves start with a spell.");
    }
    let mut spoken = draft.list("languages");
    if spoken.is_empty() {
        let side = either(draft.said("alignment"), "Neutral");
        spoken = vec!["Common".into(), format!("{side} alignment tongue")];
    }
    let extra = mods.of("INT").max(0);
    let born = if ["Dwarf", "Elf", "Halfling"].contains(&class) {
        4
    } else {
        0
    };
    if spoken.len() as i64 > 2 + extra + born {
        let (score, many) = (scores.of("INT"), plural(extra));
        draft.issue(format!("INT {score} allows {extra} extra language{many}."));
    }
    draft.put("languages", spoken);
    draft.put("features", row[4].clone());
    draft.put("level", 1);
    draft.tidy("gear");
}
