//! The form a player fills in, for a rulebook someone changed or copied.
//!
//! A family's form is data. An author can rename, add and drop the names on
//! it, so those parts are filled in again from the rulebook's own lists.

use super::points::{published, under_headings};
use super::*;

/// Which shipped form a rulebook of `family` starts from.
pub(in crate::catalogue_play) fn starts_from(profile: &Value) -> &'static str {
    match raw_text(&profile["family"]).as_str() {
        "storyteller" if undead(profile) => "vampire-masquerade",
        "storyteller" => "storyteller",
        "fate" if descends(profile, "contextbound") => "contextbound",
        "fate" => "fate",
        "brp" if descends(profile, "brp") => "brp",
        "brp" => "coc7",
        "pool" => "year-zero",
        "ember" => "ember-lite",
        "dicebound" => "dicebound",
        "ore" => "ore",
        "fitd" => "fitd",
        "gumshoe" => "gumshoe",
        "osr" => "osr",
        "tiny" => "tiny",
        "icrpg" => "icrpg",
        "gurps" => "gurps",
        "d20" => "d20",
        "fourth" => "fourth",
        "fifth" => "fifth",
        "amber" => "amber",
        "quorum" => "quorum",
        _ => "",
    }
}

fn undead(profile: &Value) -> bool {
    let named = format!(
        "{} {}",
        raw_text(&profile["id"]),
        raw_text(&profile["name"])
    );
    let named = named.to_lowercase();
    named.contains("vampire") || named.contains("masquerade")
}

/// `form` with this rulebook's own names on it.
pub(in crate::catalogue_play) fn sheet(form: &Value, profile: &Value) -> Value {
    let mut out = form.clone();
    out["ruleset"] = profile["id"].clone();
    let kind = raw_text(&form["template"]);
    let tables = &TABLES[kind.as_str()];
    let own = |key: &str, unset: &str| {
        let list = &profile[key];
        ids(if truthy(list) { list } else { &tables[unset] })
    };
    match kind.as_str() {
        "dicebound" => dice_of(&mut out, &profile["rules"]),
        "ember" => again(&mut out, "abilities", &own("attributes", "ABILITIES")),
        "ore" => {
            let stats = own("attributes", "STATS");
            again(&mut out, "stats", &stats);
            let groups: Vec<(String, Vec<String>)> = stats
                .into_iter()
                .map(|stat| (stat.clone(), ids(&tables["SKILLS"][stat.as_str()])))
                .collect();
            under(&mut out, "skill_dice", &groups);
        }
        "pool" => {
            let rules = &profile["rules"];
            let attributes = if truthy(&rules["attributes"]) {
                ids(&rules["attributes"])
            } else {
                own("attributes", "YZ_ATTRS")
            };
            let skills = &rules["skills"];
            let skills = ids(if truthy(skills) {
                skills
            } else {
                &tables["YZ_SKILLS"]
            });
            again(&mut out, "attributes", &attributes);
            again(&mut out, "skills", &skills);
            let rows = fields(&tables["ARCHETYPES"]);
            let kept: Vec<(&String, &Value)> = rows
                .iter()
                .filter(|(_, row)| {
                    attributes.contains(&raw_text(&row[0]))
                        && ids(&row[1]).iter().all(|skill| skills.contains(skill))
                })
                .collect();
            let options: Vec<Value> = kept
                .iter()
                .map(|(name, row)| {
                    let help = format!(
                        "Key attribute {}; skills {}",
                        raw_text(&row[0]),
                        ids(&row[1]).join(", ")
                    );
                    json!({"id": name, "label": name, "help": help})
                })
                .collect();
            for field in list(part(&mut out, "identity"), "fields") {
                if field["key"] == "archetype" {
                    field["options"] = json!(options);
                }
            }
            let mut talents: Vec<String> = kept.iter().flat_map(|(_, row)| ids(&row[2])).collect();
            talents.sort();
            talents.dedup();
            part(&mut out, "talents")["options"] = json!(talents);
        }
        "quorum" => {
            let abilities = ids(&profile["rules"]["abilities"]);
            let sections = list(&mut out, "sections");
            sections.retain(|section| section["id"] != "abilities");
            if !abilities.is_empty() {
                let items: Vec<Value> = abilities
                    .iter()
                    .map(|name| json!({"name": name, "min": 0, "max": 3, "step": 1}))
                    .collect();
                let at = sections.len().saturating_sub(1);
                sections.insert(
                    at,
                    json!({"id": "abilities", "title": "Abilities", "kind": "ratings",
                        "key": "abilities", "signed": true, "items": items}),
                );
            }
        }
        "storyteller" => {
            for (id, key, heads) in [
                ("attributes", "attributes", "GROUPS"),
                ("skills", "abilities", "ABILITY_GROUPS"),
            ] {
                let heads = &tables[heads];
                let groups = under_headings(published(profile, key, grouped(heads)), heads);
                under(&mut out, id, &groups);
                let section = part(&mut out, id);
                let mut shares = rows(&section["priorities"]).to_vec();
                shares.resize(groups.len(), json!(0));
                let title = raw_text(&section["title"]);
                let title = title.split(" (").next().unwrap_or_default();
                let said: Vec<String> = shares
                    .iter()
                    .map(|share| whole(share).to_string())
                    .collect();
                section["title"] = json!(format!("{title} ({})", said.join("/")));
                section["priorities"] = json!(shares);
            }
            let undead = undead(profile);
            if undead {
                let known = published(profile, "disciplines", ids(&tables["ALL_DISCIPLINES"]));
                again(&mut out, "disciplines", &known);
            }
            let mut known = published(profile, "backgrounds", ids(&tables["BACKGROUNDS"]));
            let theirs = ids(&tables["_KINDRED_ONLY"]);
            known.retain(|name| undead || !theirs.contains(name));
            again(&mut out, "backgrounds", &known);
            let known = published(profile, "virtues", ids(&tables["VIRTUES"]));
            again(&mut out, "virtues", &known);
        }
        "written" => numbers_of(&mut out, profile),
        _ => {}
    }
    out
}

fn dice_of(out: &mut Value, rules: &Value) {
    let section = part(out, "dice");
    let ask =
        |key: &str, unset: &Value, least: i64| number_or(&rules[key], whole(unset)).max(least);
    let (dice, faces) = (
        ask("die_count", &section["dice"], 1),
        ask("die_sides", &section["faces"], 1),
    );
    let (most, budget) = (
        ask("face_cap", &section["face_max"], 1),
        ask("point_budget", &section["budget"], 0),
    );
    let mut names = ids(&rules["attributes"]);
    if names.is_empty() {
        names = ids(&section["attributes"]);
    }
    for (key, value) in [
        ("dice", dice),
        ("faces", faces),
        ("face_max", most),
        ("budget", budget),
    ] {
        section[key] = json!(value);
    }
    section["attributes"] = json!(names);
    let items: Vec<Value> = names
        .iter()
        .map(|name| json!({"key": format!("proficiency.{name}"), "label": name}))
        .collect();
    part(out, "derived")["items"] = json!(items);
    out["summary"] = json!(format!(
        "Forge {dice} d{faces} with {budget} face points (at most {most} on a face), \
         then split 25 points between Health and Sanity."
    ));
}

/// The numbers a written ruleset gives its characters.
fn numbers_of(out: &mut Value, profile: &Value) {
    let mut found = Vec::new();
    for row in rows(&profile["character"]["fields"]) {
        let name = text(&row["id"]);
        let number = row["type"].is_null() || row["type"] == "number";
        if name.is_empty() || !number {
            continue;
        }
        let low = number_or(&row["min"], 0);
        let label = if truthy(&row["label"]) {
            raw_text(&row["label"])
        } else {
            capitalised(&name.replace(['-', '_'], " ").to_lowercase())
        };
        found.push(
            json!({"key": name, "label": label, "type": "number", "min": low,
            "max": number_or(&row["max"], low),
            "placeholder": number_or(&row["initial"], low).to_string()}),
        );
    }
    let sections = list(out, "sections");
    sections.retain(|section| section["id"] != "numbers");
    if !found.is_empty() {
        let numbers =
            json!({"id": "numbers", "title": "Numbers", "kind": "fields", "fields": found});
        sections.insert(1.min(sections.len()), numbers);
    }
}

fn list<'a>(held: &'a mut Value, key: &str) -> &'a mut Vec<Value> {
    if !held[key].is_array() {
        held[key] = json!([]);
    }
    match &mut held[key] {
        Value::Array(rows) => rows,
        _ => unreachable!("just made a list"),
    }
}

/// One part of the form. A form without it gets a part that nobody reads.
fn part<'a>(form: &'a mut Value, id: &str) -> &'a mut Value {
    let at = rows(&form["sections"])
        .iter()
        .position(|section| section["id"] == id);
    match at {
        Some(at) => &mut form["sections"][at],
        None => &mut form["unused"],
    }
}

/// Write a part's rows again for these names, each like the rows it had.
fn again(form: &mut Value, id: &str, names: &[String]) {
    let section = part(form, id);
    let usual = section["items"][0].clone();
    let row = |name: &String| {
        let known = rows(&section["items"])
            .iter()
            .find(|row| row["name"] == name.as_str());
        let mut row = known.unwrap_or(&usual).clone();
        row["name"] = json!(name);
        row
    };
    let items: Vec<Value> = names.iter().map(row).collect();
    section["items"] = json!(items);
}

fn under(form: &mut Value, id: &str, groups: &[(String, Vec<String>)]) {
    let names: Vec<String> = groups.iter().flat_map(|group| group.1.clone()).collect();
    again(form, id, &names);
    let heads: Map<String, Value> = groups
        .iter()
        .map(|(head, names)| (head.clone(), json!(names)))
        .collect();
    part(form, id)["groups"] = json!(heads);
}

/// The ready-made characters, the shipped ones and then the author's: those these
/// rules accept, and what is wrong with each of the others.
pub(in crate::catalogue_play) fn ready(
    kind: &str,
    profile: &Value,
    shipped: &[Value],
) -> [Value; 2] {
    let own = rows(&profile["characters"]).iter();
    let drafts = shipped
        .iter()
        .map(|row| {
            let mut draft = row["draft"].clone();
            if row["sheet"].get("id").is_some() {
                draft["id"] = row["id"].clone();
            }
            (raw_text(&row["id"]), draft)
        })
        .chain(own.map(|row| (raw_text(&row["id"]), row.clone())));
    let (mut out, mut unfit, mut seen) = (Vec::new(), json!({}), Vec::<String>::new());
    for (id, mut draft) in drafts {
        let done = checked(kind, profile, &draft);
        drop_key(&mut draft, "id");
        let sheet = &done["sheet"];
        let mut id = either(id, slug(&raw_text(&sheet["name"])));
        while seen.contains(&id) {
            id.push_str("-2");
        }
        seen.push(id.clone());
        if !ids(&done["issues"]).is_empty() {
            unfit[id] = done["issues"].clone();
            continue;
        }
        let concept = ["concept", "occupation", "class", "playbook", "clan"]
            .iter()
            .map(|key| &sheet[*key])
            .find(|value| truthy(value));
        let name = either(raw_text(&sheet["name"]), id.clone());
        out.push(
            json!({"id": id, "name": name, "concept": concept.map_or(String::new(), raw_text),
            "draft": draft, "sheet": sheet}),
        );
    }
    [json!(out), unfit]
}

fn slug(name: &str) -> String {
    let mut out = String::new();
    for letter in name.to_lowercase().chars() {
        if letter.is_ascii_alphanumeric() {
            out.push(letter);
        } else if !out.ends_with('-') {
            out.push('-');
        }
    }
    let out: String = out.trim_matches('-').chars().take(40).collect();
    either(out, "character")
}
