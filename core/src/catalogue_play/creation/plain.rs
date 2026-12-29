//! Sheets that are mostly picks and words.

use super::super::forge::{dice_issues, own_die};
use super::*;

/// Dice forged face by face, and one sum shared between body and mind.
pub(super) fn dice(draft: &mut Draft) {
    draft.need_name("character");
    let rules = draft.profile["rules"].clone();
    let mut dice = rows(&draft.sheet["dice"]).to_vec();
    let problems = dice_issues(&rules, &json!(dice));
    if problems.is_empty() {
        dice = dice.iter().map(own_die).collect();
        draft.put("dice", dice.clone());
    }
    for problem in problems {
        draft.issue(format!("Dice: {problem}."));
    }
    // A die that is no die leaves nothing to count.
    if dice.iter().any(|die| truthy(die) && !die.is_object()) {
        dice.clear();
    }
    let mut shown = Rated::default();
    for face in dice.iter().flat_map(|die| rows(&die["faces"])) {
        for (name, points) in fields(&super::super::pool::face(face)) {
            shown.add(&name, i64::from(whole(&points) > 0));
        }
    }
    let mut own = Rated::default();
    for name in super::super::forge::known_faces(&rules) {
        own.set(&name, shown.of(&name));
    }
    draft.put("proficiency", own.json());
    let (hp, sanity) = (draft.number("hp", 0), draft.number("sanity", 0));
    let (total, sum) = (draft.rule("vitals", 25), hp + sanity);
    if sum != total {
        draft.issue(format!(
            "Health and Sanity must add to {total} (they add to {sum})."
        ));
    }
    for (label, value) in [("Health", hp), ("Sanity", sanity)] {
        if value < 1 {
            draft.issue(format!("{label} must be at least 1."));
        }
    }
    draft.put("max_hp", hp);
    draft.put("max_sanity", sanity);
    draft.tidy("traits");
    draft.put("vitals_chosen", true);
}

pub(super) fn modifiers(draft: &mut Draft, tables: &Value) {
    draft.need_name("adventurer");
    let own = &draft.profile["attributes"];
    let abilities = ids(if truthy(own) {
        own
    } else {
        &tables["ABILITIES"]
    });
    let rated = draft.within("abilities", &abilities, 0, 3, "Abilities");
    draft.put("abilities", rated.json());
    let total = draft.rule("ability_points", 9);
    draft.budget("Ability points", rated.sum(), total, "abilities");
    let weapon = draft.choice("weapon", &names(&tables["WEAPONS"]), "Weapon");
    let armour = draft.choice("armour", &names(&tables["ARMOUR"]), "Armour");
    let weapon = weapon.map_or(json!(["1d4", "STR"]), |name| {
        tables["WEAPONS"][name.as_str()].clone()
    });
    let armour = armour.map_or(0, |name| whole(&tables["ARMOUR"][name.as_str()]));
    let bonus = rated.of(&raw_text(&weapon[1]));
    draft.hp(8 + 2 * rated.of("STR"));
    draft.put("ac", 10 + rated.of("DEX") + armour);
    draft.put("to_hit", bonus);
    let die = raw_text(&weapon[0]);
    draft.put(
        "damage",
        if bonus == 0 {
            die
        } else {
            format!("{die}+{bonus}")
        },
    );
    draft.tidy("gear");
}

pub(super) fn aspects(draft: &mut Draft, tables: &Value) {
    draft.need_name("character");
    let renamed = descends(draft.profile, "contextbound") || draft.rules["names"] == "lattice";
    let own = ids(&draft.rules["skills"]);
    let known = if !own.is_empty() {
        own
    } else {
        let mut known = ids(&tables["FATE_SKILLS"]);
        for name in known.iter_mut().filter(|name| renamed && *name == "Crafts") {
            *name = "Craft".into();
        }
        known
    };
    let (aspect, stunt) = if renamed {
        ("Binding", "hook")
    } else {
        ("Aspect", "stunt")
    };

    let mut written: Vec<(String, String)> = Vec::new();
    for row in rows(&draft.sheet["aspects"]) {
        let (label, words) = match row.as_object().and_then(|row| row.iter().next()) {
            Some((label, words)) => (label.clone(), text(words)),
            None => (String::new(), text(row)),
        };
        if !words.is_empty() {
            written.push((label, words));
        }
    }
    if written.len() != 5 {
        let (many, count) = (aspect.to_lowercase(), written.len());
        draft.issue(format!(
            "Write five {many}s: High Concept, Trouble and three more ({count} written)."
        ));
    }
    let fixed = ["High Concept", "Trouble"];
    let kept: Vec<Value> = written
        .iter()
        .enumerate()
        .map(|(at, (label, words))| {
            let label = match fixed.get(at) {
                Some(label) => label,
                None if label.is_empty() || fixed.contains(&label.as_str()) => aspect,
                None => label.as_str(),
            };
            json!({ label: words })
        })
        .collect();
    draft.put("aspects", kept);

    let mut skills = draft.rated("skills").filled();
    for (name, value) in &skills.0 {
        if !known.contains(name) {
            draft.issue(format!("{name} is not a skill in this game."));
        }
        if !(1..=4).contains(value) {
            draft.issue(format!(
                "{name} starts between Average (+1) and Great (+4)."
            ));
        }
    }
    let pyramid = if draft.rules["pyramid"].is_object() {
        &draft.rules["pyramid"]
    } else {
        &tables["PYRAMID"]
    };
    let mut steps: Vec<(i64, i64)> = fields(pyramid)
        .iter()
        .map(|(rating, want)| (rating.trim().parse().unwrap_or(0), number_or(want, 0)))
        .collect();
    steps.sort_by(|a, b| b.cmp(a));
    for (rating, want) in steps {
        let have = skills.values().filter(|value| *value == rating).count() as i64;
        if have != want {
            let many = if want > 1 { "s" } else { "" };
            let at = rating.to_string();
            let step = either(raw_text(&tables["LADDER"][at.as_str()]), at);
            draft.issue(format!(
                "The pyramid needs {want} skill{many} at {step} (+{rating}); you have {have}."
            ));
        }
    }
    skills
        .0
        .sort_by(|a, b| b.1.cmp(&a.1).then_with(|| a.0.cmp(&b.0)));
    draft.put("skills", skills.json());

    let stunts = draft.list("stunts");
    let (free, written) = (draft.rule("free_stunts", 3), stunts.len() as i64);
    let base = if truthy(&draft.rules["refresh"]) {
        &draft.rules["refresh"]
    } else {
        &draft.profile["rules"]["refresh"]
    };
    let refresh = number_or(base, 3) - (written - free).max(0);
    if written < free {
        draft.issue(format!("Write {free} {stunt}s ({written} written)."));
    }
    if refresh < 1 {
        draft.issue("Refresh cannot drop below 1; drop a stunt.");
    }
    draft.put("stunts", stunts);
    draft.put("refresh", refresh.max(1));
    draft.put("fate_points", refresh.max(1));
    let boxes = |skill: &str| match skills.of(skill) {
        3.. => json!([1, 2, 3, 4]),
        1..=2 => json!([1, 2, 3]),
        _ => json!([1, 2]),
    };
    let body = boxes("Physique");
    let count = rows(&body).len() as i64;
    draft.put("physical_stress", body);
    draft.put("mental_stress", boxes("Will"));
    let mut hurts = json!({"Mild": "", "Moderate": "", "Severe": ""});
    if skills.of("Physique") >= 5 {
        hurts["Mild (physical)"] = json!("");
    }
    if skills.of("Will") >= 5 {
        hurts["Mild (mental)"] = json!("");
    }
    draft.put("consequences", hurts);
    draft.hp(count);
}

pub(super) fn playbook(draft: &mut Draft, tables: &Value) {
    draft.need_name("scoundrel");
    let books = &tables["PLAYBOOKS"];
    let picked = draft.choice("playbook", &names(books), "Playbook");
    let book = picked
        .as_ref()
        .map_or(&Value::Null, |name| &books[name.as_str()]);
    for (key, table, label) in [
        ("heritage", "HERITAGES", "Heritage"),
        ("background_choice", "BACKGROUNDS", "Background"),
        ("vice", "VICES", "Vice"),
    ] {
        draft.choice(key, &ids(&tables[table]), label);
    }
    if draft.blank("vice_purveyor") {
        draft.issue("Name your vice purveyor.");
    }
    let rated = draft.rated("actions");
    let every = grouped(&tables["ACTIONS"]);
    for (name, _) in &rated.0 {
        if !every.contains(name) {
            draft.issue(format!("{name} is not an action."));
        }
    }
    let start = numbers(&book[0]);
    let most = draft.rule("max_dots", 2);
    let mut actions = Rated::default();
    for name in &every {
        let value = rated.or(name, start.of(name));
        actions.set(name, value);
        if value < start.of(name) {
            let least = start.of(name);
            draft.issue(format!("{name} cannot drop below the playbook's {least}."));
        }
        if value > most {
            draft.issue(format!("{name} may have at most 2 dots at creation."));
        }
    }
    let free = draft.rule("free_dots", 4);
    draft.budget("Action dots", actions.sum() - start.sum(), free, "actions");
    draft.put("actions", actions.json());
    let mut attributes = Rated::default();
    for (name, group) in fields(&tables["ACTIONS"]) {
        let trained = ids(&group).iter().filter(|a| actions.of(a) > 0).count();
        attributes.set(&name, trained as i64);
    }
    draft.put("attributes", attributes.json());

    let special = draft.tidy("special_abilities");
    match (&special[..], &picked) {
        ([own], Some(name)) if !ids(&book[2]).contains(own) => {
            draft.issue(format!("{own} is not a {name} ability."));
        }
        ([_], _) => {}
        _ => draft.issue("Choose one special ability."),
    }
    for (key, who) in [("friend", "close friend"), ("rival", "rival")] {
        if draft.blank(key) {
            draft.issue(format!("Name your {who}."));
        }
    }
    let most = draft.rule("max_stress", 9);
    draft.put("stress", 0);
    draft.put("max_stress", most);
    draft.put("trauma", 0);
    draft.put("max_trauma", 4);
    draft.put("harm", json!([]));
    draft.put("concept", raw_text(&book[1]));
    draft.hp(3);
    draft.tidy("gear");
}

pub(super) fn seat(draft: &mut Draft, tables: &Value) {
    draft.need_name("seat");
    let role = text(&draft.sheet["role"]).to_lowercase();
    draft.put("role", role);
    draft.choice("role", &names(&tables["ROLES"]), "Role");
    let stance = draft.tidy("stance");
    if !(2..=3).contains(&stance.len()) {
        draft.issue("Write two or three stance tags.");
    }
    let attention = draft.rule("attention", whole(&tables["DEFAULT_ATTENTION"]));
    draft.put("attention", attention);
    draft.put("refresh_attention", attention);
    let abilities = ids(&draft.profile["rules"]["abilities"]);
    if !abilities.is_empty() {
        let rated = draft.within("abilities", &abilities, 0, 3, "Abilities");
        draft.put("abilities", rated.json());
        let total = draft.rule("ability_points", 6);
        draft.budget("Ability points", rated.sum(), total, "abilities");
    }
    draft.hp(1);
}

pub(super) fn traits(draft: &mut Draft, tables: &Value) {
    draft.need_name("adventurer");
    let heritages = &tables["HERITAGES"];
    let picked = draft.choice("heritage", &names(heritages), "Heritage");
    let heritage = picked
        .as_ref()
        .map_or(&Value::Null, |name| &heritages[name.as_str()]);
    let own = raw_text(&heritage[1]);
    let mut traits = draft.list("traits");
    traits.retain(|name| *name != own);
    let want = if draft.sheet["heritage"] == "Human" {
        4
    } else {
        3
    };
    let known = ids(&tables["TRAITS"]);
    for name in traits.iter().filter(|name| !known.contains(name)) {
        draft.issue(format!("{name} is not on the Trait List."));
    }
    let count = traits.len() as i64;
    if distinct(&traits) != count {
        draft.issue("Traits must be unique.");
    }
    if count != want {
        draft.issue(format!("Choose {want} traits ({count} chosen)."));
    }
    let tough = has(&traits, "Tough");
    let focus = has(&traits, "Marksman");
    if !own.is_empty() {
        traits.insert(0, own);
    }
    draft.put("traits", traits);
    let group = draft.choice("weapon_group", &names(&tables["GROUPS"]), "Weapon group");
    if draft.sheet["heritage"] == "Karhu" && group.as_deref() == Some("Ranged") {
        draft.issue("Karhu cannot use ranged weapons.");
    }
    let group = draft.said("weapon_group").to_lowercase();
    draft.put("weapon_group", group);
    if draft.blank("mastered") {
        draft.issue("Name the weapon you have Mastered.");
    }
    for (key, label) in [("trade", "family trade"), ("belief", "belief")] {
        if draft.blank(key) {
            draft.issue(format!("Write your {label}."));
        }
    }
    let hp = if picked.is_some() {
        whole(&heritage[0])
    } else {
        6
    };
    draft.hp(hp + if tough { 2 } else { 0 });
    draft.put("focus", focus);
    draft.tidy("gear");
}

/// A character in words, with the numbers the ruleset declares for its own.
pub(super) fn written(draft: &mut Draft) {
    draft.need_name("character");
    for key in ["traits", "drives", "gear"] {
        draft.tidy(key);
    }
    if !truthy(&draft.sheet["traits"]) {
        draft.issue("Give them at least one trait.");
    }
    let spec = &draft.profile["character"];
    if !spec.is_object() {
        return;
    }
    let number = |value: &Value, unset: i64| value.as_i64().unwrap_or(unset);
    let mut spent = 0;
    let (mut own, mut tracks) = (Rated::default(), Rated::default());
    for (kind, kept) in [("fields", &mut own), ("tracks", &mut tracks)] {
        for row in rows(&spec[kind]) {
            let name = raw_text(&row["id"]);
            if name.trim().is_empty() {
                continue;
            }
            let low = number(&row["min"], 0);
            let high = number(&row["max"], low);
            let value = match draft.sheet[&name].as_i64() {
                Some(value) => value,
                None if kind == "fields" => number(&row["initial"], low),
                None => continue,
            };
            if value < low || value > high {
                draft.issue(format!("{name} is outside {low}–{high}."));
            }
            if kind == "fields" {
                spent += value;
            }
            kept.set(&name, value);
        }
    }
    for (key, kept) in [("fields", own), ("tracks", tracks)] {
        if !kept.0.is_empty() {
            draft.put(key, kept.json());
        } else if let Some(sheet) = draft.sheet.as_object_mut() {
            sheet.shift_remove(key);
        }
    }
    if let Some(budget) = spec["budget"].as_i64() {
        // Spending less than all of it is allowed, so this is shown, not demanded.
        draft.budgets.push(json!({
            "label": "Creation budget", "used": spent, "total": budget, "section": "numbers",
        }));
        if spent > budget {
            draft.issue(format!("Creation budget: {spent} spent of {budget}."));
        }
    }
    let carried = rows(&draft.sheet["gear"]).len() as i64;
    if let Some(most) = spec["loadout"].as_i64().filter(|most| carried > *most) {
        draft.issue(format!("Loadout: {carried} carried of {most}."));
    }
}
