//! Builder sheets and the premade cast. The table draws these; the rules still
//! run in [`super::check_draft`].

use super::*;
use crate::catalogues;
use serde_json::{json, Map, Value};
use std::collections::{BTreeSet, HashSet};
use std::path::Path;

fn field(key: &str, label: &str, kind: &str) -> Value {
    json!({"key": key, "label": label, "type": kind})
}

fn field_extra(key: &str, label: &str, kind: &str, extra: Value) -> Value {
    let mut row = field(key, label, kind);
    if let (Some(map), Some(extra)) = (row.as_object_mut(), extra.as_object()) {
        for (name, value) in extra {
            map.insert(name.clone(), value.clone());
        }
    }
    row
}

fn option(id: &str, label: &str, help: &str) -> Value {
    let mut row = json!({"id": id, "label": if label.is_empty() { id } else { label }});
    if !help.is_empty() {
        row["help"] = json!(help);
    }
    row
}

fn options(names: &[&str]) -> Vec<Value> {
    names.iter().map(|name| option(name, name, "")).collect()
}

fn identity(extra: Vec<Value>, noun: &str, concept: bool) -> Value {
    let mut fields = vec![field_extra(
        "name",
        "Name",
        "text",
        json!({"placeholder": format!("Your {}'s name", noun.to_lowercase())}),
    )];
    if concept {
        fields.push(field_extra(
            "concept",
            "Concept",
            "text",
            json!({"placeholder": "Who they are in a line"}),
        ));
    }
    fields.extend(extra);
    fields.push(field_extra(
        "background",
        "Background",
        "longtext",
        json!({"placeholder": "Where they come from and why they are here"}),
    ));
    fields.push(field_extra(
        "look",
        "Look",
        "longtext",
        json!({"placeholder": "What people notice first"}),
    ));
    json!({"id": "identity", "title": noun, "kind": "fields", "fields": fields})
}

fn rating_items(names: &[&str], min: i64, max: i64, step: i64) -> Vec<Value> {
    names
        .iter()
        .map(|name| json!({"name": name, "min": min, "max": max, "step": step}))
        .collect()
}

fn cost_map(scores: &[i64], cost: fn(i64) -> i64) -> Value {
    let mut map = Map::new();
    for score in scores {
        map.insert(score.to_string(), json!(cost(*score)));
    }
    Value::Object(map)
}

/// The builder's sheet for a ruleset.
pub fn schema(profile: &Value) -> Value {
    let template = catalogues::creation_template(profile);
    let mut built = match catalogues::creation_kind(profile) {
        catalogues::CreationKind::Dice => schema_dice(profile),
        catalogues::CreationKind::Percentile => schema_percentile(profile),
        catalogues::CreationKind::Ember => schema_ember(profile),
        catalogues::CreationKind::Ore => schema_ore(profile),
        catalogues::CreationKind::Fitd => schema_fitd(),
        catalogues::CreationKind::Gumshoe => schema_gumshoe(profile),
        catalogues::CreationKind::Osr => schema_osr(),
        catalogues::CreationKind::Tiny => schema_tiny(),
        catalogues::CreationKind::Icrpg => schema_icrpg(),
        catalogues::CreationKind::Gurps => schema_gurps(profile),
        catalogues::CreationKind::D20 => schema_d20(),
        catalogues::CreationKind::Fourth => schema_fourth(),
        catalogues::CreationKind::Fifth => schema_fifth(),
        catalogues::CreationKind::Fate => schema_fate(profile),
        catalogues::CreationKind::Storyteller => schema_storyteller(profile),
        catalogues::CreationKind::Amber => schema_amber(),
        catalogues::CreationKind::Quorum => schema_quorum(profile),
        catalogues::CreationKind::Pool => schema_pool(profile),
        catalogues::CreationKind::Written => schema_written(),
    };
    if built.get("template").is_none() {
        built["template"] = json!(template);
    }
    if built.get("ruleset").is_none() {
        built["ruleset"] = profile.get("id").cloned().unwrap_or(json!(""));
    }
    built["buildable"] = json!(true);
    built
}

fn schema_written() -> Value {
    json!({
        "title": "Character",
        "summary": "This ruleset plays from a written sheet: who they are, what they carry, what drives them.",
        "sections": [
            identity(vec![], "Character", true),
            {"id": "traits", "title": "Traits", "kind": "list", "key": "traits", "min": 1, "max": 6},
            {"id": "drives", "title": "Drives", "kind": "list", "key": "drives", "min": 0, "max": 3},
            {"id": "gear", "title": "Gear", "kind": "list", "key": "gear", "min": 0, "max": 12},
        ],
    })
}

fn schema_dice(profile: &Value) -> Value {
    let rules = profile_rules(profile);
    let (count, sides, cap, budget) = dice_shape(&rules);
    let attrs = allowed_attributes(&rules);
    json!({
        "title": "Bound character",
        "summary": format!("Forge {count} d{sides} with {budget} face points (at most {cap} on a face), then split 25 points between Health and Sanity."),
        "forge": true,
        "sections": [
            identity(vec![], "Character", true),
            {"id": "dice", "title": "Bound dice", "kind": "dice", "key": "dice",
             "attributes": attrs, "dice": count, "faces": sides, "face_max": cap, "budget": budget},
            {"id": "vitals", "title": "Health & Sanity", "kind": "fields", "fields": [
                field_extra("hp", "Health", "number", json!({"min": 1, "max": 24})),
                field_extra("sanity", "Sanity", "number", json!({"min": 1, "max": 24})),
            ]},
            {"id": "derived", "title": "Proficiency", "kind": "derived",
             "items": attrs.iter().map(|name| json!({"key": format!("proficiency.{name}"), "label": name})).collect::<Vec<_>>()},
            {"id": "traits", "title": "Traits", "kind": "list", "key": "traits", "min": 0, "max": 4},
        ],
    })
}

fn schema_ember(profile: &Value) -> Value {
    let abilities = {
        let named = string_list(profile.get("attributes"));
        if named.is_empty() {
            vec![
                "STR".into(),
                "DEX".into(),
                "WIS".into(),
                "INT".into(),
                "CHA".into(),
            ]
        } else {
            named
        }
    };
    json!({
        "title": "Adventurer",
        "summary": "Nine ability points (0–3 each), a weapon and armour; HP, AC and to-hit follow.",
        "sections": [
            identity(vec![field_extra("class", "Calling", "text", json!({"placeholder": "Warden, hedge-witch, scout …"}))], "Adventurer", true),
            {"id": "abilities", "title": "Abilities", "kind": "ratings", "key": "abilities", "signed": true,
             "items": abilities.iter().map(|name| json!({"name": name, "min": 0, "max": 3, "step": 1})).collect::<Vec<_>>()},
            {"id": "kit", "title": "Weapon & armour", "kind": "fields", "fields": [
                field_extra("weapon", "Weapon", "choice", json!({"options": ember_weapons().iter().map(|row| option(row.0, row.0, &format!("{} + {}", row.1, row.2))).collect::<Vec<_>>()})),
                field_extra("armour", "Armour", "choice", json!({"options": ember_armour().iter().map(|row| option(row.0, row.0, &format!("AC +{}", row.1))).collect::<Vec<_>>()})),
            ]},
            {"id": "derived", "title": "Derived", "kind": "derived", "items": [
                {"key": "max_hp", "label": "HP"}, {"key": "ac", "label": "AC"},
                {"key": "to_hit", "label": "To hit"}, {"key": "damage", "label": "Damage"},
            ]},
            {"id": "gear", "title": "Gear", "kind": "list", "key": "gear", "min": 0, "max": 10},
        ],
    })
}

fn schema_amber() -> Value {
    let attrs = ["Psyche", "Strength", "Endurance", "Warfare"];
    let powers = [
        ("Pattern Imprint", 50),
        ("Logrus Mastery", 45),
        ("Trump Artistry", 40),
        ("Shape Shifting", 35),
        ("Power Words", 10),
        ("Magic Sorcery", 15),
        ("Conjuration", 20),
    ];
    json!({
        "title": "Amberite",
        "summary": "100 points across attributes (above Amber, Amber, Chaos or Human rank), powers and items; leftover is Good Stuff.",
        "sections": [
            identity(vec![field("parentage", "Parentage", "text")], "Amberite", true),
            {"id": "ranks", "title": "Attributes (points above Amber)", "kind": "ratings", "key": "ranks",
             "items": rating_items(&attrs, 0, 100, 1)},
            {"id": "sold", "title": "Sold-down attributes", "kind": "fields", "fields": attrs.iter().map(|name| {
                field_extra(&format!("rank_{}", name.to_lowercase()), &format!("{name} rank"), "choice", json!({"options": [
                    {"id": "Amber", "label": "Amber (or above)"},
                    {"id": "Chaos", "label": "Chaos (+10 points)"},
                    {"id": "Human", "label": "Human (+25 points)"},
                ]}))
            }).collect::<Vec<_>>()},
            {"id": "powers", "title": "Powers", "kind": "picks", "key": "powers",
             "options": powers.iter().map(|row| format!("{} ({})", row.0, row.1)).collect::<Vec<_>>(), "min": 0, "max": 4},
            {"id": "items", "title": "Items, allies & shadows (cost)", "kind": "list", "key": "items", "min": 0, "max": 8,
             "help": "e.g. Personal Shadow (2), Ally: Benedict (6)"},
            {"id": "derived", "title": "Stuff", "kind": "derived", "items": [
                {"key": "stuff", "label": "Good (+) / Bad (−) Stuff"}, {"key": "points_spent", "label": "Points spent"},
            ]},
        ],
    })
}

fn schema_tiny() -> Value {
    let heritages = [
        (
            "Human",
            6,
            "",
            "Select an additional Trait from the Trait List.",
        ),
        (
            "Fey",
            6,
            "Bow Mastery",
            "Bows are Mastered and you have Advantage with them.",
        ),
        (
            "Dwarf",
            8,
            "Dark Vision",
            "See in total darkness; sudden light gives Disadvantage next turn.",
        ),
        (
            "Goblin",
            4,
            "Goblin Agility",
            "Test 1d6 when hit; on a success, evade and take no damage.",
        ),
        (
            "Karhu",
            7,
            "Powerful Claws",
            "Claw is a Mastered weapon; cannot use ranged weapons.",
        ),
        (
            "Lizardfolk",
            6,
            "Cold-Blooded",
            "Appeals to emotion against you suffer Disadvantage.",
        ),
        (
            "Treefolk",
            9,
            "Ancient Heart",
            "Healed only by direct sunlight and sleep.",
        ),
    ];
    let traits = [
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
    let groups = [
        ("Light Melee", "Dagger, Short sword, Hand axe, Club, Rapier"),
        (
            "Heavy Melee",
            "Longsword, Greatsword, Battle axe, Warhammer, Spear, Halberd",
        ),
        (
            "Ranged",
            "Shortbow, Longbow, Crossbow, Sling, Throwing knives",
        ),
    ];
    json!({
        "title": "Adventurer (TinyD6)",
        "summary": "Heritage, three traits, a weapon group and a mastered weapon, family trade and belief.",
        "sections": [
            {"id": "identity", "title": "Adventurer", "kind": "fields", "fields": [
                field("name", "Name", "text"),
                field_extra("heritage", "Heritage", "choice", json!({"options": heritages.iter().map(|row| {
                    let help = if row.2.is_empty() {
                        format!("{} HP; {}", row.1, row.3)
                    } else {
                        format!("{} HP; {}: {}", row.1, row.2, row.3)
                    };
                    option(row.0, row.0, &help)
                }).collect::<Vec<_>>()})),
                field_extra("weapon_group", "Weapon group", "choice", json!({"options": groups.iter().map(|row| option(row.0, row.0, row.1)).collect::<Vec<_>>()})),
                field("mastered", "Mastered weapon", "text"),
                field("trade", "Family trade", "text"),
                field("belief", "Belief", "longtext"),
                field("look", "Look", "longtext"),
            ]},
            {"id": "traits", "title": "Traits", "kind": "picks", "key": "traits", "options": traits.to_vec(), "min": 3, "max": 4},
            {"id": "derived", "title": "Hit points", "kind": "derived", "items": [{"key": "max_hp", "label": "HP"}]},
            {"id": "gear", "title": "Gear", "kind": "list", "key": "gear", "min": 0, "max": 10},
        ],
    })
}

fn schema_gumshoe(profile: &Value) -> Value {
    let rules = creation_rules(profile);
    let investigative = [
        (
            "Academic",
            &[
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
            ][..],
        ),
        (
            "Interpersonal",
            &[
                "Bullshit Detector",
                "Bureaucracy",
                "Cop Talk",
                "Flattery",
                "Interrogation",
                "Intimidation",
                "Reassurance",
                "Streetwise",
            ][..],
        ),
        (
            "Technical",
            &[
                "Chemistry",
                "Cryptography",
                "Data Recovery",
                "Evidence Collection",
                "Forensic Accounting",
                "Forensic Pathology",
                "Photography",
            ][..],
        ),
    ];
    let general = [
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
    json!({
        "title": "Investigator (GUMSHOE)",
        "summary": format!("{} investigative and {} general build points; Health and Stability start at 1.",
            as_int(rules.get("investigative_points"), 20), as_int(rules.get("general_points"), 60)),
        "sections": [
            identity(vec![field("occupation", "Occupation", "text"), field("drives", "Drive", "text")], "Investigator", true),
            {"id": "investigative", "title": "Investigative abilities", "kind": "ratings", "key": "investigative",
             "groups": investigative.iter().map(|row| (row.0, row.1)).collect::<std::collections::BTreeMap<_, _>>(),
             "items": investigative.iter().flat_map(|row| row.1.iter()).map(|name| json!({"name": name, "min": 0, "max": 4, "step": 1})).collect::<Vec<_>>()},
            {"id": "general", "title": "General abilities", "kind": "ratings", "key": "general",
             "items": general.iter().map(|name| {
                 let base = if *name == "Health" || *name == "Stability" { 1 } else { 0 };
                 json!({"name": name, "min": base, "max": 20, "step": 1, "base": base})
             }).collect::<Vec<_>>()},
            {"id": "derived", "title": "Pools", "kind": "derived", "items": [
                {"key": "max_hp", "label": "Health"}, {"key": "general.Stability", "label": "Stability"},
            ]},
            {"id": "gear", "title": "Kit", "kind": "list", "key": "gear", "min": 0, "max": 12},
        ],
    })
}

fn schema_quorum(profile: &Value) -> Value {
    let roles = [
        (
            "composer",
            "Composer",
            "Proposes and revises the Frame; cheap Propose once a Pulse.",
        ),
        (
            "critic",
            "Critic",
            "Challenges claims that lack a citation; cheap Challenge once a Pulse.",
        ),
        (
            "scout",
            "Scout",
            "Retrieves facts from the cache (d6 vs opacity) and cites them.",
        ),
    ];
    let mut sections = vec![
        json!({"id": "identity", "title": "Seat", "kind": "fields", "fields": [
            field("name", "Name", "text"),
            field_extra("role", "Role", "choice", json!({"options": roles.iter().map(|row| option(row.0, row.1, row.2)).collect::<Vec<_>>()})),
            field("concept", "Persona", "text"),
            field("description", "Description", "longtext"),
        ]}),
        json!({"id": "stance", "title": "Stance tags", "kind": "list", "key": "stance", "min": 2, "max": 3}),
    ];
    let abilities = string_list(profile_rules(profile).get("abilities"));
    if !abilities.is_empty() {
        sections.push(json!({"id": "abilities", "title": "Abilities", "kind": "ratings", "key": "abilities", "signed": true,
            "items": abilities.iter().map(|name| json!({"name": name, "min": 0, "max": 3, "step": 1})).collect::<Vec<_>>()}));
    }
    sections.push(json!({"id": "derived", "title": "Attention", "kind": "derived", "items": [
        {"key": "attention", "label": "Attention"}, {"key": "refresh_attention", "label": "Refresh"},
    ]}));
    json!({"title": "Seat", "summary": "Pick a role, write the stance you argue from.", "sections": sections})
}

fn schema_pool(profile: &Value) -> Value {
    let rules = creation_rules(profile);
    let profile_rules = profile_rules(profile);
    let attrs = {
        let named = string_list(profile_rules.get("attributes"));
        if !named.is_empty() {
            named
        } else {
            let named = string_list(profile.get("attributes"));
            if named.is_empty() {
                vec![
                    "Strength".into(),
                    "Agility".into(),
                    "Wits".into(),
                    "Empathy".into(),
                ]
            } else {
                named
            }
        }
    };
    let skills = {
        let named = string_list(profile_rules.get("skills"));
        if named.is_empty() {
            catalogues::creation_pool_skills()
                .iter()
                .map(|name| (*name).to_string())
                .collect()
        } else {
            named
        }
    };
    let archetypes = pool_archetypes(&rules, &attrs, &skills);
    let mut talents: BTreeSet<String> = BTreeSet::new();
    for row in archetypes.values() {
        talents.extend(row.2.iter().cloned());
    }
    json!({
        "title": "Character",
        "summary": format!("Archetype, {} attribute points (2–4, key 5), {} skill points, a talent.",
            as_int(rules.get("attribute_points"), 14), as_int(rules.get("skill_points"), 10)),
        "sections": [
            {"id": "identity", "title": "Character", "kind": "fields", "fields": [
                field("name", "Name", "text"),
                field_extra("archetype", "Archetype", "choice", json!({"options": archetypes.iter().map(|(name, row)| {
                    option(name, name, &format!("Key attribute {}; skills {}", row.0, row.1.join(", ")))
                }).collect::<Vec<_>>()})),
                field("concept", "Concept", "text"),
                field("look", "Appearance", "longtext"),
                field("friend", "Buddy", "text"),
                field("rival", "Rival", "text"),
                field("drives", "Big dream", "text"),
            ]},
            {"id": "attributes", "title": "Attributes", "kind": "ratings", "key": "attributes",
             "items": attrs.iter().map(|name| json!({"name": name, "min": 2, "max": 5, "step": 1})).collect::<Vec<_>>()},
            {"id": "skills", "title": "Skills", "kind": "ratings", "key": "skills",
             "items": skills.iter().map(|name| json!({"name": name, "min": 0, "max": 3, "step": 1})).collect::<Vec<_>>()},
            {"id": "talents", "title": "Talent", "kind": "picks", "key": "talents", "options": talents.into_iter().collect::<Vec<_>>(), "min": 1, "max": 1},
            {"id": "derived", "title": "Derived", "kind": "derived", "items": [{"key": "max_hp", "label": "Health"}]},
            {"id": "gear", "title": "Gear", "kind": "list", "key": "gear", "min": 0, "max": 10},
        ],
    })
}

fn schema_fate(profile: &Value) -> Value {
    let lattice = catalogues::creation_is_lattice(profile);
    let rules = creation_rules(profile);
    let fate_skills = [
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
    let skills = {
        let named = string_list(rules.get("skills"));
        if !named.is_empty() {
            named
        } else if lattice {
            fate_skills
                .iter()
                .map(|name| {
                    if *name == "Crafts" {
                        "Craft".into()
                    } else {
                        (*name).to_string()
                    }
                })
                .collect()
        } else {
            fate_skills.iter().map(|name| (*name).to_string()).collect()
        }
    };
    let (aspect, stunt, points) = if lattice {
        ("Binding", "Hook", "Tokens")
    } else {
        ("Aspect", "Stunt", "Fate points")
    };
    json!({
        "title": if aspect == "Aspect" { "Character (Fate)" } else { "Persona (Contextbound)" },
        "summary": format!("Five {}s, a skill pyramid (+4, +3×2, +2×3, +1×4), three {}s at refresh 3; stress and consequences follow.",
            aspect.to_lowercase(), stunt.to_lowercase()),
        "sections": [
            {"id": "identity", "title": "Character", "kind": "fields", "fields": [
                field("name", "Name", "text"), field("description", "Description", "longtext"),
            ]},
            {"id": "aspects", "title": format!("{aspect}s"), "kind": "list", "key": "aspects", "min": 5, "max": 5,
             "labels": ["High Concept", "Trouble", aspect, aspect, aspect]},
            {"id": "skills", "title": "Skills", "kind": "ratings", "key": "skills",
             "ladder": {"4": "Great", "3": "Good", "2": "Fair", "1": "Average"},
             "pyramid": {"4": 1, "3": 2, "2": 3, "1": 4},
             "items": skills.iter().map(|name| json!({"name": name, "min": 0, "max": 4, "step": 1})).collect::<Vec<_>>()},
            {"id": "stunts", "title": format!("{stunt}s"), "kind": "list", "key": "stunts", "min": 3, "max": 5,
             "help": format!("Three are free; each extra {} costs a point of refresh.", stunt.to_lowercase())},
            {"id": "derived", "title": "Stress & refresh", "kind": "derived", "items": [
                {"key": "refresh", "label": "Refresh"},
                {"key": catalogues::creation_points_key(), "label": points},
                {"key": "physical_stress", "label": "Physical stress"},
                {"key": "mental_stress", "label": "Mental stress"},
                {"key": "consequences", "label": "Consequences"},
            ]},
        ],
    })
}

fn schema_ore(profile: &Value) -> Value {
    let stats = {
        let named = string_list(profile.get("attributes"));
        if named.is_empty() {
            vec![
                "Body".into(),
                "Coordination".into(),
                "Sense".into(),
                "Knowledge".into(),
                "Command".into(),
                "Charm".into(),
            ]
        } else {
            named
        }
    };
    let skills = ore_skills();
    let mut groups = Map::new();
    let mut items = Vec::new();
    for stat in &stats {
        let names = skills.get(stat.as_str()).copied().unwrap_or(&[]);
        groups.insert(stat.clone(), json!(names));
        for name in names {
            items.push(json!({"name": name, "min": 0, "max": 5, "step": 1}));
        }
    }
    json!({
        "title": "Character (ORE)",
        "summary": "Every stat starts at 1d; spend 75 points: stat dice 5, skill dice 1, Expert 1, Master 5.",
        "sections": [
            identity(vec![], "Character", true),
            {"id": "stats", "title": "Stats", "kind": "ratings", "key": "stats", "dice": true,
             "items": stats.iter().map(|name| json!({"name": name, "min": 1, "max": 5, "step": 1, "base": 1})).collect::<Vec<_>>()},
            {"id": "skill_dice", "title": "Skills", "kind": "ratings", "key": "skill_dice", "dice": true, "groups": groups, "items": items},
            {"id": "expert", "title": "Expert & Master Dice", "kind": "list", "key": "special_dice", "min": 0, "max": 6,
             "help": "e.g. Expert Die: Fight (1) or Master Die: Dodge (5)"},
            {"id": "advantages", "title": "Advantages (cost)", "kind": "list", "key": "advantages", "min": 0, "max": 6,
             "help": "e.g. Money (2), Status (3)"},
            {"id": "skills", "title": "Pools (stat + skill)", "kind": "derived", "key": "skills"},
            {"id": "locations", "title": "Hit locations", "kind": "derived", "key": "locations"},
            {"id": "gear", "title": "Gear", "kind": "list", "key": "gear", "min": 0, "max": 12},
        ],
    })
}

fn schema_icrpg() -> Value {
    let stats = ["STR", "DEX", "CON", "INT", "WIS", "CHA"];
    let efforts = [
        ("Basic", 4),
        ("Weapons", 6),
        ("Guns", 8),
        ("Magic", 10),
        ("Ultimate", 12),
    ];
    let life_forms = [
        ("Human", vec![("INT", 1), ("CHA", 1)]),
        ("Dwarf", vec![("STR", 1), ("CON", 1)]),
        ("Elf", vec![("DEX", 1), ("CHA", 1)]),
        ("Torton", vec![("CON", 1), ("Magic", 1)]),
        ("Gerblin", vec![("DEX", 1), ("Guns", 1)]),
    ];
    let types = [
        (
            "Warrior",
            ["Slayer", "Defender", "Pit Fighter"],
            ["Weapon Gem", "Shield Glove", "Battle Standard"],
        ),
        (
            "Hunter",
            ["Quick Draw", "Dead Eye", "Trap Expert"],
            ["Crystal Scope", "Arcane Cartridge", "Trap Launcher"],
        ),
        (
            "Shadow",
            ["Assassin", "Thief", "Scout"],
            ["Dagger Kit", "Spider Claws", "Pocket Cloak"],
        ),
        (
            "Bard",
            ["Battle Hymn", "Provoker", "Thespian"],
            ["Fine Instrument", "Heirloom", "Reverse Cloak"],
        ),
        (
            "Mage",
            ["Spell Scholar", "Wild Power", "Dark Pact"],
            ["Astral Grimoire", "Memory Ring", "The Master's Skull"],
        ),
        (
            "Priest",
            ["Elemental", "Healer", "Monk"],
            ["Greenstaff", "Book of Truths", "Amber Beads"],
        ),
    ];
    let mut derived = vec![
        json!({"key": "max_hp", "label": "HP"}),
        json!({"key": "hearts", "label": "Hearts"}),
        json!({"key": "defense", "label": "Defense"}),
    ];
    derived.extend(
        stats
            .iter()
            .map(|name| json!({"key": format!("stats.{name}"), "label": name})),
    );
    derived.extend(efforts.iter().map(|row| json!({"key": format!("effort_bonus.{}", row.0), "label": format!("{} (d{})", row.0, row.1)})));
    json!({
        "title": "Hero (ICRPG)",
        "summary": "Life form and type, 6 stat points, 4 effort points, one starting ability and loot, 4 basic loot.",
        "sections": [
            {"id": "identity", "title": "Hero", "kind": "fields", "fields": [
                field("name", "Name", "text"),
                field_extra("life_form", "Life form", "choice", json!({"options": life_forms.iter().map(|row| {
                    option(row.0, row.0, &row.1.iter().map(|(name, value)| format!("+{value} {name}")).collect::<Vec<_>>().join(", "))
                }).collect::<Vec<_>>()})),
                field_extra("type", "Type", "choice", json!({"options": types.iter().map(|row| option(row.0, row.0, "")).collect::<Vec<_>>()})),
                field_extra("starting_ability", "Starting ability", "choice", json!({"options": types.iter().flat_map(|row| row.1.iter().map(|name| option(name, name, row.0))).collect::<Vec<_>>()})),
                field_extra("starting_loot", "Starting loot", "choice", json!({"options": types.iter().flat_map(|row| row.2.iter().map(|name| option(name, name, row.0))).collect::<Vec<_>>()})),
                field_extra("concept", "Story", "text", json!({"placeholder": "What just pushed you onto the road?"})),
            ]},
            {"id": "stat_points", "title": "Stats (6 points)", "kind": "ratings", "key": "stat_points", "signed": true,
             "items": rating_items(&stats, 0, 6, 1)},
            {"id": "effort_points", "title": "Effort (4 points)", "kind": "ratings", "key": "effort_points", "signed": true,
             "items": efforts.iter().filter(|row| row.0 != "Ultimate").map(|row| json!({"name": row.0, "min": 0, "max": 4, "step": 1})).collect::<Vec<_>>()},
            {"id": "loot", "title": "Basic loot", "kind": "picks", "key": "basic_loot",
             "options": icrpg_loot().iter().map(|row| row.0).collect::<Vec<_>>(), "min": 4, "max": 4},
            {"id": "derived", "title": "Hero", "kind": "derived", "items": derived},
        ],
    })
}

fn schema_fitd() -> Value {
    let playbooks = fitd_playbooks();
    let groups = catalogues::creation_fitd_groups();
    let mut group_map = Map::new();
    let mut items = Vec::new();
    for (name, actions) in groups {
        group_map.insert((*name).to_string(), json!(actions));
        for action in *actions {
            items.push(json!({"name": action, "min": 0, "max": 2, "step": 1}));
        }
    }
    let mut abilities: BTreeSet<&str> = BTreeSet::new();
    for row in &playbooks {
        abilities.extend(row.2.iter().copied());
    }
    json!({
        "title": "Scoundrel",
        "summary": "Playbook, heritage and background; four more action dots (max 2); a special ability and a vice.",
        "sections": [
            {"id": "identity", "title": "Scoundrel", "kind": "fields", "fields": [
                field("name", "Name", "text"), field("alias", "Alias", "text"),
                field_extra("playbook", "Playbook", "choice", json!({"options": playbooks.iter().map(|row| {
                    let starts = row.1.iter().map(|(name, dots)| format!("{name} {dots}")).collect::<Vec<_>>().join(", ");
                    option(row.0, row.0, &format!("{}; starts {starts}", row.3))
                }).collect::<Vec<_>>()})),
                field_extra("heritage", "Heritage", "choice", json!({"options": options(&["Akoros", "The Dagger Isles", "Iruvia", "Severos", "Skovlan", "Tycheros"])})),
                field_extra("background_choice", "Background", "choice", json!({"options": options(&["Academic", "Labor", "Law", "Trade", "Military", "Noble", "Underworld"])})),
                field("background", "Background detail", "longtext"),
                field_extra("vice", "Vice", "choice", json!({"options": options(&["Faith", "Gambling", "Luxury", "Obligation", "Pleasure", "Stupor", "Weird"])})),
                field("vice_purveyor", "Vice purveyor", "text"),
                field("friend", "Close friend", "text"), field("rival", "Rival", "text"),
                field("look", "Look", "longtext"),
            ]},
            {"id": "actions", "title": "Actions", "kind": "ratings", "key": "actions", "dots": true, "groups": group_map, "items": items},
            {"id": "special_abilities", "title": "Special ability", "kind": "picks", "key": "special_abilities",
             "options": abilities.into_iter().collect::<Vec<_>>(), "min": 1, "max": 1},
            {"id": "derived", "title": "Attributes & stress", "kind": "derived", "items": [
                {"key": format!("attributes.{}", catalogues::creation_text("insight")), "label": catalogues::creation_text("insight")},
                {"key": "attributes.Prowess", "label": "Prowess"},
                {"key": "attributes.Resolve", "label": "Resolve"},
                {"key": "max_stress", "label": "Stress max"},
                {"key": "max_trauma", "label": "Trauma max"},
            ]},
            {"id": "gear", "title": "Items", "kind": "list", "key": "gear", "min": 0, "max": 12},
        ],
    })
}

fn schema_osr() -> Value {
    let abilities = ["STR", "INT", "WIS", "DEX", "CON", "CHA"];
    let saves = ["Death", "Wands", "Paralysis", "Breath", "Spells"];
    let mut derived = vec![
        json!({"key": "max_hp", "label": "HP"}),
        json!({"key": "ac", "label": "AC"}),
        json!({"key": "thac0", "label": "THAC0"}),
        json!({"key": "to_hit", "label": "Melee bonus"}),
        json!({"key": "damage", "label": "Damage"}),
    ];
    derived.extend(
        saves
            .iter()
            .map(|name| json!({"key": format!("stats.{name}"), "label": name})),
    );
    json!({
        "title": "Adventurer (B/X)",
        "summary": "Roll 3d6 in order, choose a class you qualify for, adjust the prime requisite, roll hit points.",
        "sections": [
            {"id": "identity", "title": "Adventurer", "kind": "fields", "fields": [
                field("name", "Name", "text"),
                field_extra("class", "Class", "choice", json!({"options": osr_classes().iter().map(|row| {
                    let mut help = format!("d{}; prime {}", row.1, row.2.join(", "));
                    if !row.3.is_empty() {
                        help.push_str(&format!("; needs {}", row.3.iter().map(|(name, value)| format!("{name} {value}")).collect::<Vec<_>>().join(", ")));
                    }
                    option(row.0, row.0, &help)
                }).collect::<Vec<_>>()})),
                field_extra("alignment", "Alignment", "choice", json!({"options": options(&["Lawful", "Neutral", "Chaotic"])})),
                field("background", "Background", "longtext"), field("look", "Look", "longtext"),
            ]},
            {"id": "rolled", "title": "Rolled abilities (3d6 in order)", "kind": "ratings", "key": "rolled",
             "roll": true, "roll_label": "Roll 3d6 in order", "locked": true, "items": rating_items(&abilities, 3, 18, 1)},
            {"id": "scores", "title": "Adjusted scores", "kind": "ratings", "key": "scores",
             "help": "Lower STR, INT or WIS by 2 to raise a prime requisite by 1 (not below 9).",
             "items": rating_items(&abilities, 3, 18, 1)},
            {"id": "hp", "title": "Hit points", "kind": "fields", "roll": true, "roll_label": "Roll hit die",
             "fields": [field_extra("hp_roll", "Hit die roll", "number", json!({"min": 1, "max": 8}))]},
            {"id": "kit", "title": "Arms & armour", "kind": "fields", "fields": [
                field_extra("weapon", "Weapon", "choice", json!({"options": osr_weapons().iter().map(|row| option(row.0, row.0, row.1)).collect::<Vec<_>>()})),
                field_extra("armour", "Armour", "choice", json!({"options": [
                    option("None", "None", "AC 9"), option("Leather", "Leather", "AC 7"),
                    option("Chain mail", "Chain mail", "AC 5"), option("Plate mail", "Plate mail", "AC 3"),
                ]})),
                field_extra("shield", "Shield", "choice", json!({"options": [option("No", "No", ""), option("Yes", "Shield", "AC −1")]})),
            ]},
            {"id": "derived", "title": "Combat & saves", "kind": "derived", "items": derived},
            {"id": "skills", "title": "Thief skills", "kind": "derived", "key": "thief_skills", "when": {"class": ["Thief"]}},
            {"id": "spells", "title": "Spells", "kind": "list", "key": "spells", "min": 0, "max": 1},
            {"id": "languages", "title": "Languages", "kind": "list", "key": "languages", "min": 1, "max": 6},
            {"id": "gear", "title": "Equipment", "kind": "list", "key": "gear", "min": 0, "max": 16},
        ],
    })
}

fn schema_percentile(profile: &Value) -> Value {
    let brp = percentile_brp(profile);
    let noun = if brp { "Adventurer" } else { "Investigator" };
    json!({
        "title": noun,
        "summary": "Roll or buy characteristics, pick an occupation, spend occupation and personal-interest points on skills.",
        "sections": [
            {"id": "identity", "title": noun, "kind": "fields", "fields": [
                field("name", "Name", "text"),
                field_extra("occupation", "Occupation", "choice", json!({"options": percentile_occupations(profile).iter().map(|row| {
                    option(&row.0, &row.0, &format!("Skill points {}; Credit Rating {}–{}; {}",
                        row.1.replace('*', "×").replace('|', " or "), row.2.0, row.2.1,
                        row.3.iter().map(|token| percentile_token_label(token)).collect::<Vec<_>>().join(", ")))
                }).collect::<Vec<_>>()})),
                field_extra("age", "Age", "number", json!({"min": 15, "max": 89})),
                field("sex", "Pronouns / sex", "text"),
                field("residence", "Residence", "text"),
                field("birthplace", "Birthplace", "text"),
            ]},
            {"id": "characteristics", "title": "Characteristics", "kind": "ratings", "key": "characteristics",
             "roll": true, "roll_label": "Roll 3D6×5 / (2D6+6)×5", "method_key": "method",
             "methods": [option("rolled", "Rolled", ""), option("points", "460-point spread", "")],
             "items": percentile_chars().iter().map(|name| json!({
                 "name": name, "min": if percentile_two_d6(name) { 40 } else { 15 }, "max": 90, "step": 5
             })).collect::<Vec<_>>()},
            {"id": "luck", "title": "Luck", "kind": "fields", "roll": true, "roll_label": "Roll 3D6×5",
             "fields": [field_extra("luck", "Luck", "number", json!({"min": 15, "max": 90, "step": 5}))]},
            {"id": "derived", "title": "Derived", "kind": "derived", "items": [
                {"key": "max_hp", "label": "Hit points"}, {"key": "magic_points", "label": "Magic points"},
                {"key": "sanity", "label": "Sanity"}, {"key": "mov", "label": "MOV"},
                {"key": "build", "label": "Build"}, {"key": "damage_bonus", "label": "Damage bonus"},
            ]},
            {"id": "occupation_skills", "title": "Occupation skills", "kind": "picks", "key": "occupation_skills",
             "options": "skills", "min": 8, "max": 8,
             "help": "Eight skills from your occupation's list. Credit Rating is always an occupation skill."},
            {"id": "skills", "title": "Skills", "kind": "ratings", "key": "skills", "percent": true, "open": true,
             "open_hint": "Add a speciality, e.g. Language (French) or Science (Astronomy)",
             "items": percentile_skills().iter().filter(|row| row.0 != "Cthulhu Mythos").map(|row| {
                 json!({"name": row.0, "min": 0, "max": 99, "step": 5, "fine": true})
             }).collect::<Vec<_>>()},
            {"id": "weapons", "title": "Weapons", "kind": "table", "key": "weapons", "columns": [
                {"key": "name", "label": "Weapon"}, {"key": "skill", "label": "Skill"},
                {"key": "damage", "label": "Damage"}, {"key": "range", "label": "Range"},
                {"key": "attacks", "label": "Attacks"}, {"key": "ammo", "label": "Ammo"},
                {"key": "malf", "label": "Malf"},
            ]},
            {"id": "gear", "title": "Gear & possessions", "kind": "list", "key": "gear", "min": 0, "max": 20},
            {"id": "wealth", "title": "Cash & assets", "kind": "derived", "items": [
                {"key": "spending_level", "label": "Spending level"}, {"key": "cash", "label": "Cash"},
                {"key": "assets", "label": "Assets"},
            ]},
            {"id": "backstory", "title": "Backstory", "kind": "fields", "fields": [
                field("backstory.description", "Personal description", "longtext"),
                field("backstory.ideology", "Ideology / beliefs", "longtext"),
                field("backstory.significant_people", "Significant people", "longtext"),
                field("backstory.meaningful_locations", "Meaningful locations", "longtext"),
                field("backstory.treasured_possessions", "Treasured possessions", "longtext"),
                field("backstory.traits", "Traits", "longtext"),
            ]},
        ],
    })
}

fn schema_gurps(profile: &Value) -> Value {
    let rules = creation_rules(profile);
    json!({
        "title": "Character (GURPS)",
        "summary": format!("{} character points: attributes, secondary characteristics, advantages, disadvantages (to −50), quirks and skills.",
            as_int(rules.get("points"), 150)),
        "sections": [
            identity(vec![], "Character", true),
            {"id": "attributes", "title": "Attributes", "kind": "ratings", "key": "attributes", "items": [
                {"name": "ST", "min": 7, "max": 20, "step": 1, "base": 10, "cost": 10},
                {"name": "DX", "min": 7, "max": 20, "step": 1, "base": 10, "cost": 20},
                {"name": "IQ", "min": 7, "max": 20, "step": 1, "base": 10, "cost": 20},
                {"name": "HT", "min": 7, "max": 20, "step": 1, "base": 10, "cost": 10},
            ]},
            {"id": "secondary", "title": "Secondary adjustments", "kind": "ratings", "key": "secondary", "signed": true, "items": [
                {"name": "HP", "min": -3, "max": 5, "step": 1, "cost": 2},
                {"name": "Will", "min": -3, "max": 5, "step": 1, "cost": 5},
                {"name": "Per", "min": -3, "max": 5, "step": 1, "cost": 5},
                {"name": "FP", "min": -3, "max": 5, "step": 1, "cost": 3},
                {"name": "Basic Speed", "min": -2, "max": 4, "step": 1, "cost": 5, "help": "per ±0.25"},
                {"name": "Basic Move", "min": -2, "max": 3, "step": 1, "cost": 5},
            ]},
            {"id": "advantages", "title": "Advantages", "kind": "list", "key": "advantages", "min": 0, "max": 10,
             "help": "Name [cost], e.g. Combat Reflexes [15]"},
            {"id": "disadvantages", "title": "Disadvantages", "kind": "list", "key": "disadvantages", "min": 0, "max": 8,
             "help": "Name [cost], e.g. Code of Honour (Gentleman's) [-10]"},
            {"id": "quirks", "title": "Quirks", "kind": "list", "key": "quirks", "min": 0, "max": 5, "help": "Each is [-1]"},
            {"id": "skill_points", "title": "Skills (points)", "kind": "ratings", "key": "skill_points",
             "items": gurps_skills().iter().map(|row| json!({"name": row.0, "min": 0, "max": 24, "step": 1, "help": format!("{}/{}", row.1, row.2)})).collect::<Vec<_>>()},
            {"id": "derived", "title": "Characteristics", "kind": "derived", "items": [
                {"key": "max_hp", "label": "HP"}, {"key": "fp", "label": "FP"}, {"key": "stats.Will", "label": "Will"},
                {"key": "stats.Per", "label": "Per"}, {"key": "stats.Basic Speed", "label": "Basic Speed"},
                {"key": "stats.Basic Move", "label": "Basic Move"}, {"key": "stats.Dodge", "label": "Dodge"},
                {"key": "stats.Parry", "label": "Parry"}, {"key": "stats.Block", "label": "Block"},
                {"key": "thrust", "label": "Thrust"}, {"key": "swing", "label": "Swing"},
                {"key": "points_left", "label": "Unspent points"},
            ]},
            {"id": "skills", "title": "Skill levels", "kind": "derived", "key": "skills"},
            {"id": "gear", "title": "Equipment", "kind": "list", "key": "gear", "min": 0, "max": 16},
        ],
    })
}

fn schema_storyteller(profile: &Value) -> Value {
    let vampire = storyteller_vampire(profile);
    let nums = storyteller_numbers(vampire, &creation_rules(profile));
    let attr_groups = storyteller_bucket(
        &storyteller_names(profile, "attributes", &storyteller_attr_fallback()),
        &storyteller_attr_groups(),
    );
    let ability_groups = storyteller_bucket(
        &storyteller_names(profile, "abilities", &storyteller_ability_fallback()),
        &storyteller_ability_groups(),
    );
    let mut identity = vec![
        field("name", "Name", "text"),
        field("concept", "Concept", "text"),
        field_extra(
            "nature",
            "Nature",
            "choice",
            json!({"options": options(&storyteller_archetypes())}),
        ),
        field_extra(
            "demeanor",
            "Demeanor",
            "choice",
            json!({"options": options(&storyteller_archetypes())}),
        ),
    ];
    if vampire {
        identity.push(field_extra("clan", "Clan", "choice", json!({"options": storyteller_clan_names().iter().map(|clan| {
            let ds = storyteller_clan_disciplines(clan);
            let help = if ds.is_empty() {
                "Any three Disciplines; no clan weakness beyond Thin Blood of the clanless".to_string()
            } else {
                ds.join(", ")
            };
            option(clan, clan, &help)
        }).collect::<Vec<_>>()})));
        identity.push(field("sire", "Sire", "text"));
        identity.push(field("chronicle", "Chronicle", "text"));
    } else {
        identity.push(field("chronicle", "Chronicle", "text"));
    }
    identity.push(field("background", "Background", "longtext"));
    identity.push(field("look", "Look", "longtext"));
    let attr_priorities = storyteller_priorities(&nums.attributes, attr_groups.len());
    let ability_priorities = storyteller_priorities(&nums.abilities, ability_groups.len());
    let mut sections = vec![
        json!({"id": "identity", "title": if vampire { "Kindred" } else { "Mortal" }, "kind": "fields", "fields": identity}),
        json!({"id": "attributes", "title": format!("Attributes ({})", attr_priorities.iter().map(ToString::to_string).collect::<Vec<_>>().join("/")),
            "kind": "ratings", "key": "attributes", "dots": true,
            "groups": attr_groups.iter().map(|row| (row.0.clone(), row.1.clone())).collect::<std::collections::BTreeMap<_, _>>(),
            "priorities": attr_priorities,
            "items": attr_groups.iter().flat_map(|row| row.1.iter()).map(|name| json!({"name": name, "min": 0, "max": 5, "step": 1, "base": 1})).collect::<Vec<_>>()}),
        json!({"id": "skills", "title": format!("Abilities ({})", ability_priorities.iter().map(ToString::to_string).collect::<Vec<_>>().join("/")),
            "kind": "ratings", "key": "skills", "dots": true,
            "groups": ability_groups.iter().map(|row| (row.0.clone(), row.1.clone())).collect::<std::collections::BTreeMap<_, _>>(),
            "priorities": ability_priorities,
            "items": ability_groups.iter().flat_map(|row| row.1.iter()).map(|name| json!({"name": name, "min": 0, "max": 5, "step": 1})).collect::<Vec<_>>()}),
    ];
    if vampire {
        let disciplines = storyteller_names(profile, "disciplines", &storyteller_all_disciplines());
        sections.push(json!({"id": "disciplines", "title": format!("Disciplines ({})", nums.disciplines),
            "kind": "ratings", "key": "disciplines", "dots": true, "open": true,
            "items": disciplines.iter().map(|name| json!({"name": name, "min": 0, "max": 5, "step": 1})).collect::<Vec<_>>()}));
    }
    sections.extend([
        json!({"id": "backgrounds", "title": format!("Backgrounds ({})", nums.backgrounds), "kind": "ratings", "key": "backgrounds", "dots": true,
            "items": storyteller_backgrounds(profile, vampire).iter().map(|name| json!({"name": name, "min": 0, "max": 5, "step": 1})).collect::<Vec<_>>()}),
        json!({"id": "virtues", "title": format!("Virtues ({})", nums.virtues), "kind": "ratings", "key": "virtues", "dots": true,
            "items": [
                {"name": "Conscience", "min": 1, "max": 5, "step": 1, "base": 1},
                {"name": "Self-Control", "min": 1, "max": 5, "step": 1, "base": 1},
                {"name": "Courage", "min": 1, "max": 5, "step": 1, "base": 1},
            ]}),
        json!({"id": "bonus", "title": "Freebie extras", "kind": "fields", "fields": [
            field_extra("humanity_bonus", "Extra Humanity dots", "number", json!({"min": 0, "max": 5})),
            field_extra("willpower_bonus", "Extra Willpower dots", "number", json!({"min": 0, "max": 5})),
        ]}),
        json!({"id": "merits", "title": "Merits (cost)", "kind": "list", "key": "merits", "min": 0, "max": 6, "help": "e.g. Eidetic Memory (2)"}),
        json!({"id": "flaws", "title": "Flaws (value)", "kind": "list", "key": "flaws", "min": 0, "max": 6, "help": "e.g. Nightmares (1); up to 7 points of Flaws"}),
        {
            let mut items = vec![
                json!({"key": "pools.humanity", "label": "Humanity"}),
                json!({"key": "pools.willpower", "label": "Willpower"}),
            ];
            if vampire {
                items.extend([
                    json!({"key": "pools.blood", "label": "Blood pool"}),
                    json!({"key": "blood_per_turn", "label": "Blood per turn"}),
                    json!({"key": "generation", "label": "Generation"}),
                ]);
            }
            items.push(json!({"key": "max_hp", "label": "Health levels"}));
            items.push(json!({"key": "freebies_left", "label": "Freebies left"}));
            json!({"id": "derived", "title": "Derived", "kind": "derived", "items": items})
        },
        json!({"id": "gear", "title": "Equipment", "kind": "list", "key": "gear", "min": 0, "max": 12}),
    ]);
    json!({
        "title": if vampire { "Vampire (V20)" } else { "Mortal (World of Darkness)" },
        "summary": if vampire {
            "Prioritise Attributes and Abilities, take Disciplines, Backgrounds and Virtues, then spend freebies."
        } else {
            "Prioritise Attributes and Abilities, take Backgrounds and Virtues, then spend freebies."
        },
        "sections": sections,
    })
}

fn schema_d20() -> Value {
    let abilities = ["STR", "DEX", "CON", "INT", "WIS", "CHA"];
    json!({
        "title": "Character (3.5)",
        "summary": "25-point buy, race, class, skill ranks, feats, then arms and armour.",
        "sections": [
            identity(vec![
                field_extra("race", "Race", "choice", json!({"options": d20_races().iter().map(|row| {
                    let adj = row.adj.iter().map(|(name, value)| format!("{name} {value:+}")).collect::<Vec<_>>().join(", ");
                    let help = [adj, row.trait_text.to_string()].into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" ");
                    option(row.name, row.name, &help)
                }).collect::<Vec<_>>()})),
                field_extra("class", "Class", "choice", json!({"options": d20_classes().iter().map(|row| {
                    option(row.name, row.name, &format!("d{}, BAB +{}, good saves {}, {} + INT skill points", row.hd, row.bab, row.good.join(", "), row.skill_pts))
                }).collect::<Vec<_>>()})),
                field_extra("alignment", "Alignment", "choice", json!({"options": options(&["Lawful good", "Neutral good", "Chaotic good", "Lawful neutral", "True neutral", "Chaotic neutral", "Lawful evil", "Neutral evil", "Chaotic evil"])})),
                field("deity", "Deity", "text"),
            ], "Character", false),
            {"id": "point_buy", "title": "Ability scores (point buy, before race)", "kind": "ratings", "key": "point_buy",
             "costs": cost_map(&[8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18], d20_cost),
             "items": rating_items(&abilities, 8, 18, 1)},
            {"id": "scores", "title": "Final scores", "kind": "derived",
             "items": abilities.iter().map(|name| json!({"key": format!("scores.{name}"), "label": name, "modifier": format!("abilities.{name}")})).collect::<Vec<_>>()},
            {"id": "combat", "title": "Combat", "kind": "derived", "items": [
                {"key": "max_hp", "label": "HP"}, {"key": "ac", "label": "AC"}, {"key": "bab", "label": "Base attack"},
                {"key": "initiative", "label": "Initiative"}, {"key": "to_hit", "label": "Attack"},
                {"key": "damage", "label": "Damage"}, {"key": "speed", "label": "Speed"},
                {"key": "saves.Fortitude", "label": "Fortitude"}, {"key": "saves.Reflex", "label": "Reflex"},
                {"key": "saves.Will", "label": "Will"},
            ]},
            {"id": "skill_ranks", "title": "Skill ranks", "kind": "ratings", "key": "skill_ranks",
             "items": d20_skills().iter().map(|row| json!({"name": row.0, "min": 0, "max": 4, "step": 1, "ability": row.1})).collect::<Vec<_>>()},
            {"id": "skills", "title": "Skill totals", "kind": "derived", "key": "skills"},
            {"id": "feats", "title": "Feats", "kind": "picks", "key": "feats", "options": d20_feats(), "min": 1, "max": 3},
            {"id": "domains", "title": "Domains (clerics)", "kind": "picks", "key": "domains", "options": d20_domains(),
             "min": 0, "max": 2, "when": {"class": ["Cleric"]}},
            {"id": "kit", "title": "Arms & armour", "kind": "fields", "fields": [
                field_extra("weapon", "Weapon", "choice", json!({"options": d20_weapons().iter().map(|row| option(row.0, row.0, &format!("{} {} ({})", row.1, row.2, row.3))).collect::<Vec<_>>()})),
                field_extra("armour", "Armour", "choice", json!({"options": d20_armour().iter().map(|row| {
                    option(row.0, row.0, &format!("+{} AC, max DEX {} ({})", row.1, if row.2 < 99 { row.2.to_string() } else { "—".into() }, row.4))
                }).collect::<Vec<_>>()})),
                field_extra("shield", "Shield", "choice", json!({"options": d20_shields().iter().map(|row| option(row.0, row.0, &format!("+{} AC", row.1))).collect::<Vec<_>>()})),
            ]},
            {"id": "features", "title": "Class & race features", "kind": "derived", "key": "features"},
            {"id": "spells", "title": "Spells", "kind": "list", "key": "spells", "min": 0, "max": 12},
            {"id": "languages", "title": "Languages", "kind": "list", "key": "languages", "min": 1, "max": 6},
            {"id": "gear", "title": "Gear", "kind": "list", "key": "gear", "min": 0, "max": 16},
        ],
    })
}

fn schema_fourth() -> Value {
    let abilities = ["STR", "CON", "DEX", "INT", "WIS", "CHA"];
    let skills = catalogues::creation_fourth_skills();
    json!({
        "title": "Character (4e)",
        "summary": "Point buy, race, class, trained skills, powers and a feat; defences and surges follow.",
        "sections": [
            identity(vec![
                field_extra("race", "Race", "choice", json!({"options": fourth_races().iter().map(|row| {
                    let bonus = if row.1.is_empty() { String::new() } else { format!("+2 {}; ", row.1.join(" +2 ")) };
                    option(row.0, row.0, &format!("{bonus}{}", row.4.join(", ")))
                }).collect::<Vec<_>>()})),
                field_extra("class", "Class", "choice", json!({"options": fourth_classes().iter().map(|row| {
                    option(row.0, row.0, &format!("HP {} + CON; surges {} + CON mod; {} trained skills", row.1, row.2, row.6))
                }).collect::<Vec<_>>()})),
                field_extra("human_bonus", "Human +2 ability", "choice", json!({"options": options(&abilities), "when": {"race": ["Human"]}})),
                field_extra("alignment", "Alignment", "choice", json!({"options": options(&["Good", "Lawful good", "Unaligned", "Evil", "Chaotic evil"])})),
                field("deity", "Deity", "text"),
            ], "Character", false),
            {"id": "point_buy", "title": "Ability scores (point buy, before race)", "kind": "ratings", "key": "point_buy",
             "costs": cost_map(&[8, 9, 10, 11, 12, 13, 14, 15, 16, 17, 18], fourth_cost),
             "items": rating_items(&abilities, 8, 18, 1)},
            {"id": "scores", "title": "Ability scores", "kind": "derived",
             "items": abilities.iter().map(|name| json!({"key": format!("scores.{name}"), "label": name, "modifier": format!("abilities.{name}")})).collect::<Vec<_>>()},
            {"id": "trained", "title": "Trained skills", "kind": "picks", "key": "trained", "options": skills, "min": 3, "max": 6},
            {"id": "defences", "title": "Defences & vitals", "kind": "derived", "items": [
                {"key": "defences.AC", "label": "AC"}, {"key": "defences.Fortitude", "label": "Fortitude"},
                {"key": "defences.Reflex", "label": "Reflex"}, {"key": "defences.Will", "label": "Will"},
                {"key": "max_hp", "label": "HP"}, {"key": "bloodied", "label": "Bloodied"},
                {"key": "surge_value", "label": "Surge value"}, {"key": "max_surges", "label": "Surges/day"},
                {"key": "initiative", "label": "Initiative"}, {"key": "speed", "label": "Speed"},
            ]},
            {"id": "skills", "title": "Skills", "kind": "derived", "key": "skills"},
            {"id": "at_will", "title": "At-will attack powers", "kind": "list", "key": "at_will", "min": 2, "max": 3},
            {"id": "encounter", "title": "Encounter attack power", "kind": "list", "key": "encounter", "min": 1, "max": 1},
            {"id": "daily", "title": "Daily attack power", "kind": "list", "key": "daily", "min": 1, "max": 1},
            {"id": "feats", "title": "Feats", "kind": "list", "key": "feats", "min": 1, "max": 2},
            {"id": "kit", "title": "Arms & armour", "kind": "fields", "fields": [
                field("weapon", "Weapon or implement", "text"),
                field("weapon_damage", "Damage (e.g. 1d8)", "text"),
                field_extra("weapon_ability", "Attack ability", "choice", json!({"options": options(&abilities)})),
                field_extra("weapon_proficiency", "Proficiency bonus", "number", json!({"min": 0, "max": 3})),
                field_extra("armour", "Armour", "choice", json!({"options": [
                    option("Cloth", "Cloth", "+0 AC"), option("Leather", "Leather", "+2 AC"),
                    option("Hide", "Hide", "+3 AC"), option("Chainmail", "Chainmail", "+6 AC"),
                    option("Scale", "Scale", "+7 AC"), option("Plate", "Plate", "+8 AC"),
                ]})),
                field_extra("shield", "Shield", "choice", json!({"options": [
                    option("None", "None", "+0 AC/Reflex"), option("Light", "Light", "+1 AC/Reflex"),
                    option("Heavy", "Heavy", "+2 AC/Reflex"),
                ]})),
            ]},
            {"id": "features", "title": "Class & race features", "kind": "derived", "key": "features"},
            {"id": "gear", "title": "Gear", "kind": "list", "key": "gear", "min": 0, "max": 16},
        ],
    })
}

fn schema_fifth() -> Value {
    let abilities = ["STR", "DEX", "CON", "INT", "WIS", "CHA"];
    let skills = catalogues::creation_fifth_skills();
    json!({
        "title": "Character (5e)",
        "summary": "27-point buy, race, class and background, skill proficiencies, then equipment.",
        "sections": [
            identity(vec![
                field_extra("race", "Race", "choice", json!({"options": fifth_races().iter().map(|row| {
                    let bonus = row.1.iter().map(|(name, value)| format!("{name} +{value}")).collect::<Vec<_>>().join(", ");
                    option(row.0, row.0, &format!("{bonus}; {}", row.4.join(", ")))
                }).collect::<Vec<_>>()})),
                field_extra("class", "Class", "choice", json!({"options": fifth_classes().iter().map(|row| {
                    option(row.0, row.0, &format!("d{}; saves {}; {} skills", row.1, row.2.join(" & "), row.3))
                }).collect::<Vec<_>>()})),
                field_extra("background_choice", "Background", "choice", json!({"options": fifth_backgrounds().iter().map(|row| {
                    option(row.0, row.0, &row.1.join(" & "))
                }).collect::<Vec<_>>()})),
                field_extra("alignment", "Alignment", "choice", json!({"options": options(&["Lawful good", "Neutral good", "Chaotic good", "Lawful neutral", "Neutral", "Chaotic neutral", "Lawful evil", "Neutral evil", "Chaotic evil"])})),
            ], "Character", false),
            {"id": "point_buy", "title": "Ability scores (point buy, before race)", "kind": "ratings", "key": "point_buy",
             "costs": cost_map(&[8, 9, 10, 11, 12, 13, 14, 15], fifth_cost),
             "items": rating_items(&abilities, 8, 15, 1)},
            {"id": "asi_choice", "title": "Half-elf: +1 to two abilities", "kind": "picks", "key": "asi_choice",
             "options": abilities.iter().copied().filter(|name| *name != "CHA").collect::<Vec<_>>(), "min": 0, "max": 2, "when": {"race": ["Half-elf"]}},
            {"id": "scores", "title": "Ability scores", "kind": "derived",
             "items": abilities.iter().map(|name| json!({"key": format!("scores.{name}"), "label": name, "modifier": format!("abilities.{name}")})).collect::<Vec<_>>()},
            {"id": "class_skills", "title": "Class skills", "kind": "picks", "key": "class_skills", "options": skills, "min": 2, "max": 4},
            {"id": "extra_skills", "title": "Half-elf: two more skills", "kind": "picks", "key": "extra_skills",
             "options": skills, "min": 0, "max": 2, "when": {"race": ["Half-elf"]}},
            {"id": "expertise", "title": "Rogue: expertise", "kind": "picks", "key": "expertise",
             "options": skills.iter().copied().chain(std::iter::once("Thieves' tools")).collect::<Vec<_>>(),
             "min": 0, "max": 2, "when": {"class": ["Rogue"]}},
            {"id": "combat", "title": "Combat", "kind": "derived", "items": [
                {"key": "max_hp", "label": "HP"}, {"key": "ac", "label": "AC"},
                {"key": "initiative", "label": "Initiative"}, {"key": "speed", "label": "Speed"},
                {"key": "to_hit", "label": "Attack"}, {"key": "damage", "label": "Damage"},
                {"key": "proficiency_bonus", "label": "Proficiency"},
            ]},
            {"id": "skills", "title": "Saves & skills", "kind": "derived", "key": "skills"},
            {"id": "kit", "title": "Equipment", "kind": "fields", "fields": [
                field_extra("weapon", "Weapon", "choice", json!({"options": fifth_weapons().iter().map(|row| {
                    let extra = if row.4.is_empty() { String::new() } else { format!(", {}", row.4) };
                    option(row.0, row.0, &format!("{} {} ({}{})", row.1, row.2, row.3, extra))
                }).collect::<Vec<_>>()})),
                field_extra("armour", "Armour", "choice", json!({"options": fifth_armour().iter().map(|row| {
                    let dex = if row.4 { " + DEX" } else { "" };
                    let cap = if row.4 && row.2 == 2 { " (max 2)" } else { "" };
                    option(row.0, row.0, &format!("AC {}{dex}{cap}", row.1))
                }).collect::<Vec<_>>()})),
                field_extra("shield", "Shield", "choice", json!({"options": [option("No", "No", ""), option("Yes", "Shield", "+2 AC")]})),
            ]},
            {"id": "features", "title": "Features & traits", "kind": "derived", "key": "features"},
            {"id": "spells", "title": "Cantrips & spells", "kind": "list", "key": "spells", "min": 0, "max": 12},
            {"id": "languages", "title": "Languages", "kind": "list", "key": "languages", "min": 1, "max": 6},
            {"id": "gear", "title": "Gear", "kind": "list", "key": "gear", "min": 0, "max": 16},
            {"id": "personality", "title": "Personality", "kind": "fields", "fields": [
                field("traits_text", "Personality traits", "longtext"), field("ideals", "Ideals", "longtext"),
                field("bonds", "Bonds", "longtext"), field("flaws_text", "Flaws", "longtext"),
            ]},
        ],
    })
}

fn catalog_drafts(catalog_dir: Option<&Path>, ruleset: &str) -> Vec<Value> {
    let Some(dir) = catalog_dir else {
        return vec![];
    };
    let path = dir.join(format!("{ruleset}.json"));
    let Ok(text) = std::fs::read_to_string(path) else {
        return vec![];
    };
    serde_json::from_str::<Value>(&text)
        .ok()
        .and_then(|value| value.as_array().cloned())
        .unwrap_or_default()
        .into_iter()
        .filter(Value::is_object)
        .collect()
}

/// Premade characters for a ruleset: shipped ones, then the ruleset file's own.
pub fn premades(profile: &Value, catalog_dir: Option<&Path>) -> Vec<Value> {
    let ruleset = profile
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let mut rows = if profile.get("characters_replace").and_then(Value::as_bool) == Some(true) {
        vec![]
    } else {
        catalog_drafts(catalog_dir, &ruleset)
    };
    if let Some(own) = profile.get("characters").and_then(Value::as_array) {
        rows.extend(own.iter().filter(|row| row.is_object()).cloned());
    }
    let mut out = Vec::new();
    let mut seen = HashSet::new();
    for draft in rows {
        let checked = check_draft(profile, &draft, None).1;
        let sheet = checked.get("sheet").cloned().unwrap_or_else(|| json!({}));
        let name = sheet
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let seed = draft
            .get("id")
            .and_then(Value::as_str)
            .filter(|text| !text.is_empty())
            .map(str::to_string)
            .unwrap_or_else(|| character_slug(&name));
        let mut pid = if seed.is_empty() {
            "character".into()
        } else {
            seed
        };
        while seen.contains(&pid) {
            pid.push_str("-2");
        }
        seen.insert(pid.clone());
        let concept = ["concept", "occupation", "class", "playbook", "clan"]
            .iter()
            .find_map(|key| {
                sheet
                    .get(*key)
                    .and_then(Value::as_str)
                    .filter(|text| !text.is_empty())
            })
            .unwrap_or("")
            .to_string();
        let mut stored = draft.as_object().cloned().unwrap_or_default();
        stored.remove("id");
        out.push(json!({
            "id": pid,
            "name": if name.is_empty() { pid.clone() } else { name },
            "concept": concept,
            "draft": stored,
            "sheet": sheet,
            "issues": checked.get("issues").cloned().unwrap_or(json!([])),
            "budgets": checked.get("budgets").cloned().unwrap_or(json!([])),
        }));
    }
    out
}
