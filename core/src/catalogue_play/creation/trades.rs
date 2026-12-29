//! Sheets bought with one sum of points, or with a few small ones.

use super::*;

pub(super) fn ranks(draft: &mut Draft, tables: &Value) {
    draft.need_name("Amberite");
    let bought = draft.rated("ranks");
    let sold = numbers(&tables["SOLD"]);
    let costs = numbers(&tables["POWERS"]);
    let mut ranks = Rated::default();
    for name in ids(&tables["ATTRS"]) {
        let level = draft.said(&format!("rank_{}", name.to_lowercase()));
        let points = bought.of(&name).max(0);
        if sold.get(&level).is_some() && points > 0 {
            draft.issue(format!(
                "{name} cannot be both sold to {level} rank and bid above Amber."
            ));
        }
        ranks.set(&name, sold.or(&level, points));
    }
    let mut spent = ranks.sum();
    let mut powers = Vec::new();
    for line in draft.list("powers") {
        let name = round_cost(&line).map_or(line, |(name, _)| name);
        let Some(cost) = costs.get(&name) else {
            draft.issue(format!("{name} is not an Amber power."));
            continue;
        };
        powers.push(name);
        spent += cost;
    }
    if has(&powers, "Pattern Imprint") && has(&powers, "Logrus Mastery") {
        draft.issue("Pattern and Logrus cannot be held together.");
    }
    let mut items = Vec::new();
    for line in draft.list("items") {
        let Some((_, cost)) = round_cost(&line) else {
            draft.issue(format!("Give “{line}” its point cost, e.g. {line} (2)."));
            continue;
        };
        items.push(line);
        spent += cost;
    }
    let total = draft.rule("points", 100);
    let left = total - spent;
    if left < -10 {
        draft.issue(format!(
            "{spent} points spent; at most 10 over ({total}) as Bad Stuff."
        ));
    }
    draft.put("ranks", ranks.json());
    draft.put("powers", powers);
    draft.put("items", items);
    draft.put("stuff", left);
    draft.put("points_spent", spent);
    draft.hp((10 + ranks.of("Endurance").div_euclid(10)).max(1));
}

pub(super) fn abilities(draft: &mut Draft, tables: &Value) {
    draft.need_name("investigator");
    let names = grouped(&tables["INVESTIGATIVE"]);
    let found = draft.rated("investigative").filled();
    for (name, value) in &found.0 {
        if !names.contains(name) {
            draft.issue(format!("{name} is not an investigative ability."));
        }
        if *value < 0 {
            draft.issue(format!("{name} cannot be negative."));
        }
    }
    let total = draft.rule("investigative_points", 20);
    draft.budget("Investigative points", found.sum(), total, "investigative");
    let raw = draft.rated("general");
    let known = ids(&tables["GENERAL"]);
    let free = numbers(&tables["FREE"]);
    let mut general = Rated::default();
    for name in &known {
        let value = raw.or(name, free.of(name));
        if value < free.of(name) {
            draft.issue(format!("{name} starts at {}.", free.of(name)));
        }
        if value != 0 {
            general.set(name, value);
        }
    }
    for (name, _) in raw.0.iter().filter(|(name, _)| !known.contains(name)) {
        draft.issue(format!("{name} is not a general ability."));
    }
    let spent = general.0.iter().map(|(k, v)| (v - free.of(k)).max(0)).sum();
    let total = draft.rule("general_points", 60);
    draft.budget("General points", spent, total, "general");
    let mut ordered: Vec<i64> = general.values().collect();
    ordered.sort_by(|a, b| b.cmp(a));
    if let [first, second, ..] = ordered[..] {
        if first > 2 * second {
            draft.issue(format!(
                "Your highest general ability ({first}) is more than double the next ({second})."
            ));
        }
    }
    draft.put("investigative", found.json());
    draft.put("general", general.json());
    draft.hp(general.or("Health", 1));
    draft.tidy("gear");
}

pub(super) fn cards(draft: &mut Draft, tables: &Value) {
    draft.need_name("hero");
    let (lives, kinds) = (&tables["LIFE_FORMS"], &tables["TYPES"]);
    let life = draft.choice("life_form", &names(lives), "Life form");
    let life = life.map_or_else(Rated::default, |name| numbers(&lives[name.as_str()]));
    if let Some(name) = draft.choice("type", &names(kinds), "Type") {
        let kind = &kinds[name.as_str()];
        for (at, key, noun) in [
            (0, "starting_ability", "ability"),
            (1, "starting_loot", "loot"),
        ] {
            if !rows(&kind[at]).contains(&draft.sheet[key]) {
                let offered = ids(&kind[at]).join(", ");
                draft.issue(format!("Choose a {name} starting {noun}: {offered}."));
            }
        }
    }
    let points = draft.rated("stat_points");
    let efforts = draft.rated("effort_points");
    let known = ids(&tables["STATS"]);
    let dice = numbers(&tables["EFFORTS"]);
    for (name, _) in points.0.iter().filter(|(name, _)| !known.contains(name)) {
        draft.issue(format!("{name} is not a stat."));
    }
    for (name, _) in &efforts.0 {
        if dice.get(name).is_none() {
            draft.issue(format!("{name} is not an Effort."));
        }
    }
    let total = draft.rule("stat_points", 6);
    draft.budget("Stat points", points.sum(), total, "stat_points");
    let total = draft.rule("effort_points", 4);
    draft.budget("Effort points", efforts.sum(), total, "effort_points");
    let mut stats = Rated::default();
    for name in &known {
        let value = points.of(name) + life.of(name);
        if value > 10 {
            draft.issue(format!("{name} cannot exceed +10."));
        }
        stats.set(name, value);
    }
    let mut bonus = Rated::default();
    for (name, _) in &dice.0 {
        bonus.set(name, efforts.of(name) + life.of(name));
    }
    let loot = draft.list("basic_loot");
    let basic = numbers(&tables["BASIC_LOOT"]);
    for item in &loot {
        if basic.get(item).is_none() {
            draft.issue(format!("{item} is not Alfheim basic loot."));
        }
    }
    if loot.len() != 4 {
        draft.issue(format!("Take 4 basic loot ({} chosen).", loot.len()));
    }
    let armour: i64 = loot.iter().map(|item| basic.of(item)).sum();
    draft.put("stat_points", points.json());
    draft.put("effort_points", efforts.json());
    draft.put("basic_loot", loot.clone());
    draft.put("stats", stats.json());
    draft.put("effort", dice.json());
    draft.put("effort_bonus", bonus.json());
    draft.put("hearts", 1);
    draft.hp(10);
    let defence = 10 + stats.of("CON") + armour;
    draft.put("defense", defence);
    draft.put("ac", defence);
    let able = draft.said("starting_ability");
    let first = draft.sheet["starting_loot"].clone();
    let mut carried = json!(loot);
    if let Some(carried) = carried.as_array_mut().filter(|_| truthy(&first)) {
        carried.insert(0, first);
    }
    draft.put("loot", carried);
    draft.put(
        "features",
        if able.is_empty() {
            json!([])
        } else {
            json!([format!("Starting ability: {able}")])
        },
    );
}

pub(super) fn sets(draft: &mut Draft, tables: &Value) {
    draft.need_name("character");
    let own = &draft.profile["attributes"];
    let known = ids(if truthy(own) { own } else { &tables["STATS"] });
    let rated = draft.rated("stats");
    let mut stats = Rated::default();
    for name in &known {
        let value = rated.or(name, 1);
        if !(1..=5).contains(&value) {
            draft.issue(format!("{name} must be 1d–5d."));
        }
        stats.set(name, value);
    }
    let dice = draft.rated("skill_dice");
    let mut pools = Rated::default();
    for (name, value) in &dice.filled().0 {
        let under = |stat: &&String| has(&ids(&tables["SKILLS"][stat.as_str()]), name);
        let Some(stat) = known.iter().rfind(under) else {
            draft.issue(format!("{name} is not a skill under any stat."));
            continue;
        };
        if !(0..=5).contains(value) {
            draft.issue(format!("{name} must be 0–5 dice."));
        }
        let pool = stats.of(stat) + value;
        if pool > 10 {
            draft.issue(format!(
                "{name} makes a {pool}-die pool; no pool goes above 10."
            ));
        }
        pools.set(name, pool.min(10));
    }
    let specials = draft.list("special_dice");
    let advantages = draft.list("advantages");
    let extras = specials.iter().chain(&advantages);
    let spent = stats.values().map(|value| (value - 1) * 5).sum::<i64>()
        + dice.sum()
        + extras.map(|line| last_cost(line)).sum::<i64>();
    for line in &specials {
        let (low, cost) = (line.to_lowercase(), last_cost(line));
        let (master, expert) = (low.starts_with("master die"), low.starts_with("expert die"));
        if !master && !expert {
            draft.issue(format!(
                "“{line}” should read Expert Die: Skill (1) or Master Die: Skill (5)."
            ));
        } else if master && cost != 5 {
            draft.issue("A Master Die costs 5 points.");
        } else if expert && cost != 1 {
            draft.issue("An Expert Die costs 1 point.");
        }
    }
    let total = draft.rule("points", 75);
    draft.budget("Build points", spent, total, "stats");
    draft.put("stats", stats.json());
    draft.put("skill_dice", dice.filled().json());
    draft.put("skills", pools.json());
    draft.put("special_dice", specials);
    draft.put("advantages", advantages);
    let places = numbers(&tables["LOCATIONS"]);
    let boxes: Map<String, Value> = places
        .0
        .iter()
        .map(|(name, n)| (name.clone(), json!({"boxes": n, "shock": 0, "killing": 0})))
        .collect();
    draft.put("locations", boxes);
    draft.hp(places.sum());
    draft.tidy("gear");
}

/// The attribute, the skills and the talents that belong to an archetype.
type Archetype = (String, Vec<String>, Vec<String>);

pub(super) fn archetype(draft: &mut Draft, tables: &Value) {
    draft.need_name("character");
    let first = |choices: [&Value; 3]| {
        let found = choices.into_iter().find(|choice| truthy(choice));
        ids(found.unwrap_or(&Value::Null))
    };
    let (rules, plain) = (&draft.profile["rules"], &draft.profile["attributes"]);
    let attributes = first([&rules["attributes"], plain, &tables["YZ_ATTRS"]]);
    let known = first([&rules["skills"], &Value::Null, &tables["YZ_SKILLS"]]);
    let own = fields(&draft.rules["archetypes"]);
    let offered: Vec<(String, Archetype)> = if own.is_empty() {
        fields(&tables["ARCHETYPES"])
            .into_iter()
            .map(|(name, row)| (name, (raw_text(&row[0]), ids(&row[1]), ids(&row[2]))))
            .filter(|(_, (attribute, skills, _))| {
                attributes.contains(attribute) && skills.iter().all(|skill| known.contains(skill))
            })
            .collect()
    } else {
        own.into_iter()
            .filter(|(_, row)| row.is_object())
            .map(|(name, row)| {
                let attribute = raw_text(&row["attribute"]);
                (name, (attribute, ids(&row["skills"]), ids(&row["talents"])))
            })
            .collect()
    };
    let options: Vec<String> = offered.iter().map(|row| row.0.clone()).collect();
    let picked = draft.choice("archetype", &options, "Archetype");
    let chosen = picked
        .as_ref()
        .and_then(|name| offered.iter().find(|row| row.0 == *name))
        .map(|row| &row.1);
    let key = chosen.map(|row| row.0.clone());
    let trained = chosen.map(|row| row.1.clone()).unwrap_or_default();

    let rated = draft.rated("attributes");
    let mut values = Rated::default();
    for name in &attributes {
        let value = rated.or(name, 2);
        let (top, note) = if Some(name) == key.as_ref() {
            (5, " (key attribute)")
        } else {
            (4, "")
        };
        if !(2..=top).contains(&value) {
            draft.issue(format!("{name} must be 2–{top}{note}."));
        }
        values.set(name, value);
    }
    draft.put("attributes", values.json());
    let total = draft.rule("attribute_points", 14);
    draft.budget("Attribute points", values.sum(), total, "attributes");

    let rated = draft.rated("skills");
    let mut skills = Rated::default();
    for name in &known {
        let value = rated.of(name);
        let (top, note) = if trained.contains(name) {
            (3, " (archetype skill)")
        } else {
            (1, "")
        };
        if !(0..=top).contains(&value) {
            draft.issue(format!("{name} may be at most {top} at creation{note}."));
        }
        skills.set(name, value);
    }
    for (name, _) in rated.0.iter().filter(|(name, _)| !known.contains(name)) {
        draft.issue(format!("{name} is not a skill in this game."));
    }
    draft.put("skills", skills.json());
    let total = draft.rule("skill_points", 10);
    draft.budget("Skill points", skills.sum(), total, "skills");

    let talents = draft.tidy("talents");
    match (&talents[..], chosen, &picked) {
        ([talent], Some(row), Some(name)) if !row.2.contains(talent) => {
            draft.issue(format!("{talent} is not a {name} talent."));
        }
        ([_], _, _) => {}
        _ => draft.issue("Choose one talent."),
    }
    if let Some(key) = key.filter(|key| !key.is_empty()) {
        draft.put("key_attribute", key);
    }
    let first = attributes.first().map_or(2, |name| values.or(name, 2));
    draft.hp(values.or("Strength", first));
    draft.tidy("gear");
}

fn skill_level(points: i64, attribute: i64, harder: i64) -> Option<i64> {
    let step = match points {
        ..=0 => return None,
        1 => 0,
        2..=3 => 1,
        4..=7 => 2,
        _ => 3 + (points - 8) / 4,
    };
    Some(attribute + harder + step)
}

pub(super) fn advantages(draft: &mut Draft, tables: &Value) {
    draft.need_name("character");
    let raw = draft.rated("attributes");
    let mut attributes = Rated::default();
    let mut spent = 0;
    for (name, cost) in numbers(&tables["ATTR_COST"]).0 {
        let value = raw.or(&name, 10);
        spent += (value - 10) * cost;
        if !(7..=20).contains(&value) {
            draft.issue(format!("{name} {value} is outside a hero's 7–20."));
        }
        attributes.set(&name, value);
    }
    let second = draft.rated("secondary");
    let costs = numbers(&tables["SECONDARY_COST"]);
    for (name, _) in &second.0 {
        if costs.get(name).is_none() && !["Basic Speed", "Basic Move"].contains(&name.as_str()) {
            draft.issue(format!("{name} is not a secondary characteristic."));
        }
    }
    spent += costs.0.iter().map(|(k, c)| second.of(k) * c).sum::<i64>();
    spent += (second.of("Basic Speed") + second.of("Basic Move")) * 5;
    let (st, dx, iq, ht) = (
        attributes.of("ST"),
        attributes.of("DX"),
        attributes.of("IQ"),
        attributes.of("HT"),
    );
    let hp = st + second.of("HP");
    let (will, per) = (iq + second.of("Will"), iq + second.of("Per"));
    let fp = ht + second.of("FP");
    let speed = (ht + dx) as f64 / 4.0 + second.of("Basic Speed") as f64 * 0.25;
    let step = speed as i64;
    if second.of("HP").abs() as f64 > st as f64 * 0.3 {
        draft.issue("HP may differ from ST by at most ±30%.");
    }

    let costed = |lines: Vec<String>| -> Vec<(String, i64)> {
        let read = |line: String| square_cost(&line).unwrap_or((line, 0));
        lines.into_iter().map(read).collect()
    };
    let good = costed(draft.list("advantages"));
    let bad = costed(draft.list("disadvantages"));
    let quirks = draft.list("quirks");
    for (name, _) in good.iter().filter(|(_, cost)| *cost <= 0) {
        draft.issue(format!("Give {name} its point cost, e.g. {name} [15]."));
    }
    for (name, _) in bad.iter().filter(|(_, cost)| *cost >= 0) {
        draft.issue(format!("Give {name} its negative cost, e.g. {name} [-10]."));
    }
    let gained: i64 = bad.iter().map(|row| row.1).sum();
    let limit = draft.rule("disadvantage_limit", -50);
    if gained < limit {
        draft.issue(format!(
            "Disadvantages total {gained}; the limit is {limit}."
        ));
    }
    if quirks.len() > 5 {
        draft.issue("At most five quirks.");
    }
    spent += good.iter().map(|row| row.1).sum::<i64>() + gained - quirks.len() as i64;
    let quick = good
        .iter()
        .any(|(name, _)| name.to_lowercase().starts_with("combat reflexes"));
    let quick = i64::from(quick);

    let points = draft.rated("skill_points");
    let mut base = attributes.clone();
    base.set("Will", will);
    base.set("Per", per);
    let mut levels = Rated::default();
    for (name, paid) in &points.0 {
        let skill = &tables["SKILLS"][name.as_str()];
        if !skill.is_array() {
            draft.issue(format!("{name} is not on this skill list."));
            continue;
        }
        if !(0..=2).contains(paid) && paid % 4 != 0 {
            draft.issue(format!("{name}: skills cost 1, 2, 4, 8, 12 … points."));
        }
        let harder = whole(&tables["DIFF"][raw_text(&skill[1]).as_str()]);
        if let Some(level) = skill_level(*paid, base.of(&raw_text(&skill[0])), harder) {
            levels.set(name, level);
            spent += paid;
        }
    }
    let total = draft.rule("points", 150);
    draft.budget("Character points", spent, total, "attributes");

    let melee = ids(&tables["MELEE"]);
    let best = levels.0.iter().filter(|row| melee.contains(&row.0));
    let half = |level: i64| level.div_euclid(2) + 3 + quick;
    let mut stats = json!({
        "Will": will, "Per": per, "Basic Speed": speed, "Basic Move": step + second.of("Basic Move"),
        "Dodge": step + 3 + quick, "HP": hp, "FP": fp,
    });
    if let Some(level) = best.map(|row| row.1).max() {
        stats["Parry"] = json!(half(level));
    }
    if let Some(level) = levels.get("Shield") {
        stats["Block"] = json!(half(level));
    }
    draft.put("attributes", attributes.json());
    draft.put("secondary", second.filled().json());
    draft.put("skill_points", points.filled().json());
    draft.put("skills", levels.json());
    draft.put("stats", stats);
    draft.hp(hp);
    draft.put("fp", fp);
    let blow = &tables["DAMAGE"][st.clamp(7, 20).to_string().as_str()];
    draft.put("thrust", blow[0].clone());
    draft.put("swing", blow[1].clone());
    let shown = |rows: &[(String, i64)]| -> Vec<String> {
        rows.iter().map(|(n, c)| format!("{n} [{c}]")).collect()
    };
    draft.put("advantages", shown(&good));
    draft.put("disadvantages", shown(&bad));
    draft.put("quirks", quirks);
    draft.put("points", total);
    draft.put("points_left", total - spent);
    draft.tidy("gear");
}
