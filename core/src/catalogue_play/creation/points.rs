//! Sheets with long skill lists: percentages, and dots with freebie points.

use super::*;

const TALKING: &[&str] = &["Charm", "Fast Talk", "Intimidate", "Persuade"];
const OPEN: &[&str] = &[
    "Art/Craft",
    "Science",
    "Fighting",
    "Firearms",
    "Pilot",
    "Survival",
];

/// What an untrained character has in a skill, or nothing when it is no skill.
fn untrained(tables: &Value, skill: &str, chars: &Rated) -> Option<i64> {
    match &tables["SKILLS"][skill] {
        Value::Number(base) => return base.as_i64(),
        Value::String(from) if from == "DEX/2" => return Some(chars.of("DEX").div_euclid(2)),
        Value::String(from) => return Some(chars.of(from)),
        _ => {}
    }
    let (head, special) = skill.strip_suffix(')')?.split_once('(')?;
    let special = special.trim();
    match &tables["SPECIALITY_BASE"][head.trim()] {
        Value::Object(known) => known.get(special)?.as_i64(),
        Value::Number(base) if !special.is_empty() => base.as_i64(),
        _ => None,
    }
}

/// `EDU*2+DEX|STR*2` worked out for this character.
fn worked_out(formula: &str, chars: &Rated) -> i64 {
    formula
        .replace(' ', "")
        .split('+')
        .map(|term| {
            let (names, times) = term.split_once('*').unwrap_or((term, "1"));
            let best = names.split('|').map(|name| chars.of(name)).max();
            best.unwrap_or(0) * times.parse::<i64>().unwrap_or(1).clamp(-MOST, MOST)
        })
        .sum()
}

fn fills(slot: &str, skill: &str) -> bool {
    match slot {
        "any" => skill != "Cthulhu Mythos",
        "interpersonal" => TALKING.contains(&skill),
        "Language" => skill.starts_with("Language (") && skill != "Language (Own)",
        _ if slot.contains('|') => slot.split('|').any(|slot| fills(slot, skill)),
        _ if OPEN.contains(&slot) => skill == slot || skill.starts_with(&format!("{slot} (")),
        _ => skill == slot,
    }
}

/// The occupation's places that the picks leave empty, the narrowest filled first.
fn unfilled(slots: &[String], picked: &[String]) -> Vec<String> {
    let mut order: Vec<&String> = slots.iter().collect();
    order.sort_by_key(|slot| {
        let wide = *slot == "interpersonal" || slot.contains('|');
        (*slot == "any", wide, *slot)
    });
    let mut left = picked.to_vec();
    let mut missing = Vec::new();
    for slot in order {
        match left.iter().position(|skill| fills(slot, skill)) {
            Some(at) => drop(left.remove(at)),
            None => missing.push(slot.clone()),
        }
    }
    missing
}

fn slot_words(slot: &str) -> String {
    match slot {
        "interpersonal" => "one of Charm, Fast Talk, Intimidate or Persuade".into(),
        "any" => "any one other skill".into(),
        "Language" => "a Language (Other)".into(),
        "Art/Craft" => format!("an {slot} speciality"),
        "Science" | "Fighting" | "Firearms" => format!("a {slot} speciality"),
        _ => slot.split('|').collect::<Vec<_>>().join(" or "),
    }
}

fn thousands(value: i64) -> String {
    let digits = value.to_string();
    let mut out = String::new();
    for (at, digit) in digits.chars().enumerate() {
        if at > 0 && (digits.len() - at).is_multiple_of(3) {
            out.push(',');
        }
        out.push(digit);
    }
    out
}

/// How a credit rating lives, what it carries and what it owns.
fn wealth(credit: i64, coins: bool) -> [String; 3] {
    if coins {
        let level = match credit {
            ..=0 => "Destitute",
            1..=9 => "Poor",
            10..=49 => "Comfortable",
            _ => "Wealthy",
        };
        let goods = format!("{} coin in property and goods", credit * 20);
        return [level.into(), format!("{} coin", credit * 2), goods];
    }
    let (level, cash, assets) = match credit {
        ..=0 => return ["Penniless ($0.50/day)", "$0.50", "None"].map(String::from),
        1..=9 => ("Poor ($2/day)", 1, 10),
        10..=49 => ("Average ($10/day)", 2, 50),
        50..=89 => ("Wealthy ($50/day)", 5, 500),
        90..=98 => ("Rich ($250/day)", 20, 2000),
        _ => {
            return ["Super rich ($5,000/day)", "$50,000", "$5,000,000+"].map(String::from);
        }
    };
    let money = |times: i64| format!("${}", thousands(credit * times));
    [level.into(), money(cash), money(assets)]
}

pub(super) fn percentile(draft: &mut Draft, tables: &Value) {
    let coins = descends(draft.profile, "brp") || draft.rules["edition"] == "brp";
    draft.need_name("investigator");
    let names = ids(&tables["CHARS"]);
    let steady = ids(&tables["TWO_D6"]);
    if draft.roll == "characteristics" {
        let mut thrown = Rated::default();
        for name in &names {
            let sum = if steady.contains(name) {
                draft.dice(2) + 6
            } else {
                draft.dice(3)
            };
            thrown.set(name, sum * 5);
        }
        draft.put("characteristics", thrown.json());
        draft.put("method", "rolled");
    }
    if draft.roll == "luck" {
        let mut luck = draft.dice(3) * 5;
        if (15..=19).contains(&draft.number("age", 25)) {
            luck = luck.max(draft.dice(3) * 5);
        }
        draft.put("luck", luck);
    }
    let rated = draft.rated("characteristics");
    let mut chars = Rated::default();
    for name in &names {
        chars.set(name, rated.or(name, 50));
    }
    // A number under any other name still counts against the points.
    let strays: i64 = rated.sum() - names.iter().map(|name| rated.of(name)).sum::<i64>();
    draft.put("characteristics", chars.json());
    let age = draft.number("age", 25);
    draft.put("age", age);
    let bands: Vec<Vec<i64>> = rows(&tables["AGE_BANDS"])
        .iter()
        .map(|band| rows(band).iter().map(whole).collect())
        .collect();
    let mut band = bands.iter().find(|band| (band[0]..=band[1]).contains(&age));
    if band.is_none() {
        draft.issue("Age must be 15–89.");
        band = bands.get(1);
    }
    let (worn, slower) = band.map_or((0, 0), |band| (band[2] + band[3] + band[4], band[5]));
    let method = either(draft.said("method"), "points");
    draft.put("method", method.clone());
    for name in &names {
        let low = if steady.contains(name) { 40 } else { 15 };
        let value = chars.of(name);
        if !(low - worn..=90).contains(&value) {
            draft.issue(format!("{name} {value} is outside {low}–90."));
        }
        if value % 5 != 0 && method == "rolled" {
            draft.issue(format!("Rolled {name} should be a multiple of 5."));
        }
    }
    if method == "points" {
        let total = draft.rule("characteristic_points", 460) - worn;
        let spent = chars.sum() + strays;
        draft.budget("Characteristic points", spent, total, "characteristics");
    }
    if !(15..=90).contains(&draft.number("luck", 0)) {
        draft.issue("Roll Luck (3D6×5).");
    }

    let [strength, size, dex, pow] = ["STR", "SIZ", "DEX", "POW"].map(|name| chars.of(name));
    draft.hp((chars.of("CON") + size).div_euclid(10));
    draft.put("magic_points", pow.div_euclid(5));
    draft.put("max_magic_points", pow.div_euclid(5));
    draft.put("sanity", pow);
    draft.put("max_sanity", pow);
    let pace = if dex < size && strength < size {
        7
    } else if dex > size && strength > size {
        9
    } else {
        8
    };
    draft.put("mov", (pace - slower).max(1));
    let builds = rows(&tables["BUILD"]);
    let row = builds
        .iter()
        .find(|row| strength + size <= whole(&row[0]))
        .map_or((json!(5), json!("+4D6")), |row| {
            (row[1].clone(), row[2].clone())
        });
    let plain = row.1 == "None";
    draft.put("build", row.0);
    draft.put("damage_bonus", row.1);

    let mut jobs = tables[if coins {
        "BRP_OCCUPATIONS"
    } else {
        "COC_OCCUPATIONS"
    }]
    .clone();
    let own = fields(&draft.rules["occupations"]);
    if !own.is_empty() {
        let unset = |value: &Value, unset: Value| {
            if value.is_null() {
                unset
            } else {
                value.clone()
            }
        };
        let rows = own
            .iter()
            .filter(|(_, row)| row.is_object())
            .map(|(name, row)| {
                let points = unset(&row["points"], json!("EDU*4"));
                let credit = unset(&row["credit"], json!([9, 30]));
                (name.clone(), json!([points, credit, rows(&row["skills"])]))
            });
        jobs = json!(rows.collect::<Map<_, _>>());
    }
    let job = draft.choice("occupation", &super::names(&jobs), "Occupation");
    let spec = job.as_ref().map(|name| &jobs[name.as_str()]);
    let earned = spec.map_or(0, |spec| worked_out(&raw_text(&spec[0]), &chars));

    let raw = draft.rated("skills");
    let base = |name: &str| untrained(tables, name, &chars);
    let mut skills = Rated::default();
    for (name, _) in fields(&tables["SKILLS"]) {
        skills.set(&name, raw.or(&name, base(&name).unwrap_or(0)).max(0));
    }
    for (name, value) in &raw.0 {
        if skills.get(name).is_some() {
            continue;
        }
        if base(name).is_none() {
            draft.issue(format!(
                "{name} is not a Call of Cthulhu skill (name a speciality like Science (Astronomy))."
            ));
            continue;
        }
        skills.set(name, *value);
    }
    let mut picked = draft.list("occupation_skills");
    picked.retain(|name| name != "Credit Rating");
    for name in &picked {
        if skills.get(name).is_none() {
            skills.set(name, base(name).unwrap_or(0));
        }
    }
    draft.put("occupation_skills", picked.clone());

    let (mut at_work, mut at_home) = (0, 0);
    for (name, value) in &skills.0 {
        let base = base(name).unwrap_or(0);
        if name == "Cthulhu Mythos" {
            if *value != 0 {
                draft.issue("Cthulhu Mythos starts at 0; no investigator begins knowing.");
            }
            continue;
        }
        if *value > 99 {
            draft.issue(format!("{name} cannot exceed 99."));
        }
        if *value < base {
            draft.issue(format!("{name} cannot go below its base {base}%."));
            continue;
        }
        if picked.contains(name) || name == "Credit Rating" {
            at_work += value - base;
        } else {
            at_home += value - base;
        }
    }
    let credit = skills.of("Credit Rating");
    // Occupation skills may also take interest points once occupation points run out.
    let over = (at_work - earned).max(0);
    if let (Some(spec), Some(job)) = (spec, &job) {
        if picked.len() != 8 {
            let count = picked.len();
            draft.issue(format!("Choose 8 occupation skills ({count} chosen)."));
        }
        for slot in unfilled(&ids(&spec[2]), &picked) {
            let slot = slot_words(&slot);
            draft.issue(format!("{job} needs {slot} among its skills."));
        }
        let (low, high) = (whole(&spec[1][0]), whole(&spec[1][1]));
        if !(low..=high).contains(&credit) {
            draft.issue(format!(
                "Credit Rating for a {job} must be {low}–{high} (it is {credit})."
            ));
        }
        draft.budget("Occupation points", at_work.min(earned), earned, "skills");
    }
    let interest = chars.of("INT") * 2;
    draft.budget(
        "Personal interest points",
        at_home + over,
        interest,
        "skills",
    );
    skills
        .0
        .retain(|(name, value)| *value != 0 || name == "Credit Rating" || name == "Cthulhu Mythos");
    draft.put("skills", skills.json());
    for (key, value) in ["spending_level", "cash", "assets"]
        .iter()
        .zip(wealth(credit, coins))
    {
        draft.put(key, value);
    }

    let mut weapons = rows(&draft.sheet["weapons"]).to_vec();
    weapons.retain(|weapon| truthy(&weapon["name"]));
    let bare = |weapon: &Value| {
        let name = raw_text(&weapon["name"]).to_lowercase();
        name.starts_with("unarmed")
    };
    if !weapons.iter().any(bare) {
        let damage = if plain { "1D3" } else { "1D3+DB" };
        weapons.insert(
            0,
            json!({"name": "Unarmed", "skill": "Fighting (Brawl)", "damage": damage, "range": "—",
                   "attacks": "1", "ammo": "—", "malf": "—"}),
        );
    }
    draft.put("weapons", weapons);
    draft.tidy("gear");
    let mut story = fields(&draft.sheet["backstory"]);
    story.retain(|_, words| !text(words).is_empty());
    for words in story.values_mut() {
        *words = json!(raw_text(words));
    }
    let untold = story.is_empty();
    draft.put("backstory", story);
    if untold {
        draft.issue(
            "Write at least one backstory entry (ideology, people, places, possessions or traits).",
        );
    }
}

/// Names the ruleset publishes for its own sheet, else the ones given.
pub(super) fn published(profile: &Value, key: &str, unset: Vec<String>) -> Vec<String> {
    let sheet = &profile["procedures"]["sheet"];
    let filled = |list: &Value| list.is_array() && truthy(list);
    let lists = if fields(sheet).values().any(filled) {
        sheet
    } else {
        &profile["rules"]
    };
    let mut names: Vec<String> = rows(&lists[key]).iter().map(text).collect();
    names.retain(|name| !name.is_empty());
    if names.is_empty() {
        unset
    } else {
        names
    }
}

pub(super) type Groups = Vec<(String, Vec<String>)>;

/// The names under their usual headings. Any other name is Other.
pub(super) fn under_headings(names: Vec<String>, groups: &Value) -> Groups {
    let mut out: Groups = super::names(groups)
        .into_iter()
        .chain(["Other".into()])
        .map(|group| (group, Vec::new()))
        .collect();
    for name in names {
        let at = out
            .iter()
            .position(|(group, _)| ids(&groups[group.as_str()]).contains(&name));
        let last = out.len() - 1;
        out[at.unwrap_or(last)].1.push(name);
    }
    out.retain(|(_, names)| !names.is_empty());
    out
}

fn orders(rows: &[i64]) -> Vec<Vec<i64>> {
    if rows.is_empty() {
        return vec![Vec::new()];
    }
    let mut out = Vec::new();
    for at in 0..rows.len() {
        let mut rest = rows.to_vec();
        let first = rest.remove(at);
        for mut order in orders(&rest) {
            order.insert(0, first);
            out.push(order);
        }
    }
    out
}

/// Give the biggest share to where it leaves least unspent, and answer what is over.
fn shares(draft: &mut Draft, spent: &Rated, shares: &Value, what: &str) -> i64 {
    let mut shares: Vec<i64> = rows(shares)
        .iter()
        .map(|share| number_or(share, 0))
        .collect();
    shares.resize(spent.0.len(), 0);
    let gap = |order: &Vec<i64>| {
        let pairs = || spent.values().zip(order.iter().copied());
        let short: i64 = pairs().map(|(spent, share)| (share - spent).max(0)).sum();
        let extra: i64 = pairs().map(|(spent, share)| (spent - share).max(0)).sum();
        (short, extra)
    };
    let order = orders(&shares).into_iter().min_by_key(gap);
    let order = order.unwrap_or_default();
    let section = what.to_lowercase();
    for ((group, spent), share) in spent.0.iter().zip(&order) {
        let label = format!("{what}: {group}");
        draft.budget(&label, *spent.min(share), *share, &section);
    }
    gap(&order).1
}

pub(super) fn dots(draft: &mut Draft, tables: &Value) {
    draft.need_name("character");
    let profile = draft.profile;
    let called = format!(
        "{} {}",
        raw_text(&profile["id"]),
        raw_text(&profile["name"])
    )
    .to_lowercase();
    let undead = match &draft.rules["splat"] {
        kind if truthy(kind) => kind == "vampire",
        _ => called.contains("vampire") || called.contains("masquerade"),
    };
    let mut budgets = if undead {
        json!({"attributes": [7, 5, 3], "abilities": [13, 9, 5], "disciplines": 3,
               "backgrounds": 5, "virtues": 7, "freebies": 15})
    } else {
        json!({"attributes": [6, 4, 3], "abilities": [11, 7, 4], "disciplines": 0,
               "backgrounds": 5, "virtues": 7, "freebies": 21})
    };
    for (key, value) in fields(&draft.rules) {
        if let Some(budget) = budgets.get_mut(&key) {
            *budget = value;
        }
    }
    let allowed = |key: &str| number_or(&budgets[key], 0);
    let cost = |key: &str| whole(&tables["FREEBIE_COST"][key]);
    let kinds = ids(&tables["ARCHETYPES"]);
    draft.choice("nature", &kinds, "Nature");
    draft.choice("demeanor", &kinds, "Demeanor");
    let clan = if undead {
        draft.choice("clan", &names(&tables["CLANS"]), "Clan")
    } else {
        None
    };
    let hideous = clan.as_deref() == Some("Nosferatu");

    let groups = &tables["GROUPS"];
    let groups = under_headings(published(profile, "attributes", grouped(groups)), groups);
    let rated = draft.rated("attributes");
    let (mut attributes, mut spent) = (Rated::default(), Rated::default());
    for (group, names) in &groups {
        spent.set(group, 0);
        for name in names {
            let fixed = hideous && name == "Appearance";
            let base = i64::from(!fixed);
            let value = rated.or(name, base);
            if fixed && value != 0 {
                draft.issue("Nosferatu Appearance is always 0.");
            }
            if !(base..=5).contains(&value) {
                draft.issue(format!("{name} must be {base}–5."));
            }
            attributes.set(name, value);
            spent.add(group, (value - base).max(0));
        }
    }
    for (name, _) in &rated.0 {
        if attributes.get(name).is_none() {
            draft.issue(format!("{name} is not an Attribute."));
        }
    }
    let mut freebies =
        shares(draft, &spent, &budgets["attributes"], "Attributes") * cost("attribute");
    draft.put("attributes", attributes.json());

    let groups = &tables["ABILITY_GROUPS"];
    let groups = under_headings(published(profile, "abilities", grouped(groups)), groups);
    let rated = draft.rated("skills");
    let (mut abilities, mut spent, mut over) = (Rated::default(), Rated::default(), 0);
    for (group, names) in &groups {
        spent.set(group, 0);
        for name in names {
            let value = rated.of(name);
            if !(0..=5).contains(&value) {
                draft.issue(format!("{name} must be 0–5."));
            }
            over += (value - 3).max(0);
            if value != 0 {
                abilities.set(name, value);
            }
            spent.add(group, value.min(3));
        }
    }
    for (name, _) in &rated.0 {
        if !groups.iter().any(|(_, names)| names.contains(name)) {
            draft.issue(format!("{name} is not an Ability."));
        }
    }
    freebies +=
        (shares(draft, &spent, &budgets["abilities"], "Abilities") + over) * cost("ability");
    draft.put("skills", abilities.json());

    if undead {
        let powers = draft.rated("disciplines").filled();
        let clan = clan.unwrap_or_default();
        let own = ids(&tables["CLANS"][clan.as_str()]);
        let known = published(profile, "disciplines", ids(&tables["ALL_DISCIPLINES"]));
        for (name, _) in &powers.0 {
            if !own.is_empty() && !own.contains(name) {
                draft.issue(format!(
                    "{name} is not a {clan} clan Discipline; buy out-of-clan powers with experience."
                ));
            }
            if !known.contains(name) {
                draft.issue(format!("{name} is not a Discipline."));
            }
        }
        let (total, most) = (powers.sum(), allowed("disciplines"));
        draft.budget("Disciplines", total.min(most), most, "disciplines");
        freebies += (total - most).max(0) * cost("discipline");
        draft.put("disciplines", powers.json());
    }

    let backgrounds = draft.rated("backgrounds").filled();
    let mut known = published(profile, "backgrounds", ids(&tables["BACKGROUNDS"]));
    let theirs = ids(&tables["_KINDRED_ONLY"]);
    known.retain(|name| undead || !theirs.contains(name));
    let whom = if undead { "" } else { " for mortals" };
    for (name, value) in &backgrounds.0 {
        if !known.contains(name) {
            draft.issue(format!("{name} is not a Background{whom}."));
        }
        if *value > 5 {
            draft.issue(format!("{name} cannot exceed 5."));
        }
    }
    let (total, most) = (backgrounds.sum(), allowed("backgrounds"));
    draft.budget("Backgrounds", total.min(most), most, "backgrounds");
    freebies += (total - most).max(0) * cost("background");
    draft.put("backgrounds", backgrounds.json());

    let raw = draft.rated("virtues");
    let mut virtues = Rated::default();
    for name in published(profile, "virtues", ids(&tables["VIRTUES"])) {
        let value = raw.or(&name, 1);
        if !(1..=5).contains(&value) {
            draft.issue(format!("{name} must be 1–5."));
        }
        virtues.set(&name, value);
    }
    let total: i64 = virtues.values().map(|value| value - 1).sum();
    let most = allowed("virtues");
    draft.budget("Virtues", total.min(most), most, "virtues");
    freebies += (total - most).max(0) * cost("virtue");
    draft.put("virtues", virtues.json());

    let mut pools = Rated::default();
    for (pool, from) in [
        ("willpower", vec!["Courage"]),
        ("humanity", vec!["Conscience", "Self-Control"]),
    ] {
        let more = draft.number(&format!("{pool}_bonus"), 0).max(0);
        let from = from.into_iter().map(String::from).collect();
        let from = published(profile, &format!("{pool}_from"), from);
        let sum: i64 = from.iter().map(|name| virtues.of(name)).sum();
        pools.set(pool, (sum + more).min(10));
        freebies += more * cost(pool);
    }

    let costed = |lines: Vec<String>| -> Vec<(String, i64)> {
        let read = |line: String| round_cost(&line).unwrap_or((line, 0));
        lines.into_iter().map(read).collect()
    };
    let merits = costed(draft.list("merits"));
    let flaws = costed(draft.list("flaws"));
    let given: i64 = flaws.iter().map(|row| row.1).sum();
    if given > 7 {
        draft.issue("Flaws give at most 7 freebie points.");
    }
    freebies += merits.iter().map(|row| row.1).sum::<i64>();
    let available = allowed("freebies") + given.min(7);
    draft.budget("Freebie points", freebies, available, "bonus");
    draft.put("freebies_left", available - freebies);
    let shown = |rows: &[(String, i64)]| -> Vec<String> {
        rows.iter().map(|(n, v)| format!("{n} ({v})")).collect()
    };
    draft.put("merits", shown(&merits));
    draft.put("flaws", shown(&flaws));

    if undead {
        let dots = backgrounds.of("Generation").clamp(0, 5).to_string();
        let row = &tables["GENERATION"][dots.as_str()];
        pools.set("blood", whole(&row[1]));
        draft.put("generation", row[0].clone());
        draft.put("blood_per_turn", row[2].clone());
        draft.put("blood", row[1].clone());
    }
    draft.put("willpower", pools.of("willpower"));
    draft.put("humanity", pools.of("humanity"));
    draft.put("pools", pools.json());
    draft.hp(7);
    draft.put("health_marked", 0);
    draft.tidy("gear");
}
