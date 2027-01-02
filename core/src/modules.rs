//! Modules: parts of a game that a table plays with or leaves in the box.
//!
//! An author lists them in `setup.modules`. Each can need others, shut others
//! out, be for some numbers of players, and bring cards of its own into a pile.
//! `setup.groups` names kinds of module, such as a scenario, and how many of each
//! a table takes. An adventure names the ones it is played with in `modules`.
//!
//! A choice that does not fit is refused before anything is dealt. Opening deals
//! can be for one module, and a rule reads `module.<id>` as 1 or 0.

use std::collections::BTreeSet;

use serde_json::Value;

pub const KEYS: [&str; 9] = [
    "id", "label", "group", "needs", "against", "least", "most", "pile", "into",
];
pub const GROUP_KEYS: [&str; 4] = ["id", "label", "least", "most"];
/// More choices than this are too many to try one by one while an author writes.
const TRIED: usize = 10;

fn rows<'a>(node: &'a Value, key: &str) -> impl Iterator<Item = &'a Value> {
    node[key].as_array().into_iter().flatten()
}

fn ids<'a>(row: &'a Value, key: &str) -> impl Iterator<Item = &'a str> {
    rows(row, key).filter_map(Value::as_str)
}

fn id(row: &Value) -> &str {
    row["id"].as_str().unwrap_or("")
}

fn named(row: &Value) -> &str {
    let label = row["label"].as_str().filter(|text| !text.trim().is_empty());
    label.unwrap_or(id(row))
}

fn listed<'a>(document: &'a Value, key: &str) -> Vec<&'a Value> {
    rows(&document["setup"], key).collect()
}

fn pairs(rows: Vec<&Value>) -> Vec<(String, String)> {
    let pair = |row: &Value| (id(row).to_string(), named(row).to_string());
    rows.into_iter().map(pair).collect()
}

/// Each module with its name.
pub fn names(document: &Value) -> Vec<(String, String)> {
    pairs(listed(document, "modules"))
}

/// Each group of modules with its name.
pub fn groups(document: &Value) -> Vec<(String, String)> {
    pairs(listed(document, "groups"))
}

/// What a rule can read: whether the table plays with each module.
pub fn refs(document: &Value) -> Vec<(String, String)> {
    let named = names(document).into_iter();
    named
        .map(|(id, name)| {
            (
                format!("module.{id}"),
                format!("Plays with {name} (1 or 0)"),
            )
        })
        .collect()
}

/// Read one of [`refs`]: `listed` are the modules of the book, and `held` names
/// the ones this table plays with.
pub fn read(listed: &Value, held: &Value, name: &str) -> Option<i64> {
    let wanted = name.strip_prefix("module.")?;
    let mut all = listed.as_array().into_iter().flatten();
    let known = all.any(|row| id(row) == wanted);
    known.then(|| ids(held, "modules").any(|held| held == wanted).into())
}

/// The modules that an adventure or a table names.
pub fn chosen(held: &Value) -> Vec<String> {
    ids(held, "modules").map(str::to_string).collect()
}

/// The piles that go into another one before the first shuffle.
pub(crate) fn brings<'a>(
    document: &'a Value,
    chosen: &'a [String],
) -> impl Iterator<Item = (&'a str, &'a str)> {
    rows(&document["setup"], "modules")
        .filter(|row| chosen.iter().any(|held| held == id(row)))
        .filter_map(|row| Some((row["pile"].as_str()?, row["into"].as_str()?)))
}

fn limits(row: &Value) -> (u64, u64) {
    let number = |key: &str| row[key].as_u64();
    (
        number("least").unwrap_or(0),
        number("most").unwrap_or(u64::MAX),
    )
}

/// Why these modules cannot be played together by this many players, if they
/// cannot.
pub fn refuses(document: &Value, count: u64, chosen: &[String]) -> Option<String> {
    let all = listed(document, "modules");
    let here = |wanted: &str| chosen.iter().any(|held| held == wanted);
    let name = |wanted: &str| {
        let found = all.iter().find(|row| id(row) == wanted);
        found.map_or(wanted, |row| named(row)).to_string()
    };
    if let Some(gone) = chosen
        .iter()
        .find(|held| !all.iter().any(|row| id(row) == *held))
    {
        return Some(format!(
            "The rules have no module \"{gone}\". Choose another one."
        ));
    }
    for row in all.iter().filter(|row| here(id(row))) {
        if let Some(other) = ids(row, "needs").find(|other| !here(other)) {
            return Some(format!("{} needs {} as well.", named(row), name(other)));
        }
        if let Some(other) = ids(row, "against").find(|other| here(other)) {
            return Some(format!(
                "{} and {} cannot be played together.",
                named(row),
                name(other)
            ));
        }
        let (least, most) = limits(row);
        if !(least..=most).contains(&count) {
            let range = match (least, most) {
                (_, u64::MAX) => format!("{least} or more"),
                (0, _) => format!("at most {most}"),
                (a, b) if a == b => format!("{a}"),
                _ => format!("{least} to {most}"),
            };
            return Some(format!(
                "{} is for {range} players, and this table has {count}.",
                named(row)
            ));
        }
    }
    for group in listed(document, "groups") {
        let of = |row: &&&Value| row["group"] == group["id"];
        let held = all.iter().filter(of).filter(|row| here(id(row))).count() as u64;
        let (least, most) = limits(group);
        let word = if held < least {
            format!("at least {least}")
        } else if held > most {
            format!("at most {most}")
        } else {
            continue;
        };
        let choices: Vec<&str> = all.iter().filter(of).map(|row| named(row)).collect();
        return Some(format!(
            "{}: choose {word} of {}. This table has {held}.",
            named(group),
            choices.join(", ")
        ));
    }
    None
}

/// What is wrong with the modules an author wrote, and where. `fits` says why a
/// choice of modules runs out of cards, if it does.
pub(crate) fn faults(
    document: &Value,
    counts: impl Iterator<Item = u64>,
    any: bool,
    fits: impl Fn(u64, &[String]) -> Option<String>,
) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let (all, kinds) = (listed(document, "modules"), listed(document, "groups"));
    for (key, list, keys) in [
        ("modules", &all, &KEYS[..]),
        ("groups", &kinds, &GROUP_KEYS[..]),
    ] {
        let mut seen = BTreeSet::new();
        for (at, row) in list.iter().enumerate() {
            let mut fault = |part: &str, text: &str| {
                out.push((format!("setup.{key}.{at}.{part}"), text.to_string()));
            };
            if id(row).trim().is_empty() || !seen.insert(id(row)) {
                fault("id", "each one needs an id of its own");
            }
            for name in row.as_object().into_iter().flatten().map(|(name, _)| name) {
                if !keys.contains(&name.as_str()) {
                    fault(name, "this page has no such field");
                }
            }
            for name in ["least", "most"] {
                if !row[name].is_null() && row[name].as_u64().is_none() {
                    fault(name, "choose a whole number");
                }
            }
            let (least, most) = limits(row);
            if least > most {
                fault("most", "the most is less than the least");
            }
        }
    }
    let known = |wanted: &str| all.iter().any(|row| id(row) == wanted);
    for (at, row) in all.iter().enumerate() {
        let mut fault = |part: &str, text: &str| {
            out.push((format!("setup.modules.{at}.{part}"), text.to_string()));
        };
        for part in ["needs", "against"] {
            if !(row[part].is_null() || row[part].is_array())
                || rows(row, part).count() != ids(row, part).count()
                || ids(row, part).any(|other| !known(other) || other == id(row))
            {
                fault(part, "choose another module of this game");
            }
        }
        let group = &row["group"];
        if !group.is_null() && !kinds.iter().any(|kind| &kind["id"] == group) {
            fault("group", "choose a group this game has");
        }
        let shared = |part: &str| {
            let zone = row[part].as_str().map(|id| (id, document));
            zone.is_some_and(|(id, document)| {
                crate::piles::zone_meta(document, id).is_some_and(|zone| {
                    !crate::piles::personal(zone) && !crate::piles::of_team(zone)
                })
            })
        };
        let empty = row["pile"].is_null() && row["into"].is_null();
        if !empty && (!shared("pile") || !shared("into") || row["pile"] == row["into"]) {
            fault(
                "pile",
                "choose two piles on the table, one to take its cards from and one to put them in",
            );
        }
    }
    if !out.is_empty() || all.is_empty() || all.len() > TRIED {
        return out;
    }
    // Each number of players needs one choice of modules that can be played.
    let choices: Vec<Vec<String>> = (0..1usize << all.len())
        .map(|picks| {
            let held = all
                .iter()
                .enumerate()
                .filter(|(at, _)| picks >> at & 1 == 1);
            held.map(|(_, row)| id(row).to_string()).collect()
        })
        .collect();
    let mut stuck = None;
    for count in counts {
        let mut why = None;
        let works = choices.iter().any(|held| {
            match refuses(document, count, held).or_else(|| fits(count, held)) {
                None => true,
                Some(text) => {
                    why.get_or_insert(text);
                    false
                }
            }
        });
        if works && any {
            return out;
        }
        if !works && stuck.is_none() {
            stuck = Some((count, why.unwrap_or_default()));
        }
    }
    if let Some((count, why)) = stuck {
        out.push((
            "setup.modules".into(),
            format!("no choice of modules can be played by {count}: {why}"),
        ));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn book() -> Value {
        json!({"setup": {
            "groups": [{"id": "story", "label": "Story", "least": 1, "most": 1}],
            "modules": [
                {"id": "storm", "label": "Storm", "group": "story", "needs": ["boats"]},
                {"id": "calm", "label": "Calm", "group": "story", "against": ["wind"]},
                {"id": "boats", "label": "Boats", "least": 2, "most": 3},
                {"id": "wind"}]}})
    }

    fn said(count: u64, held: &[&str]) -> String {
        let held: Vec<String> = held.iter().map(|id| id.to_string()).collect();
        refuses(&book(), count, &held).unwrap_or_default()
    }

    #[test]
    fn a_choice_says_which_piece_is_missing() {
        assert_eq!(
            said(2, &[]),
            "Story: choose at least 1 of Storm, Calm. This table has 0."
        );
        assert_eq!(said(2, &["storm"]), "Storm needs Boats as well.");
        assert_eq!(said(2, &["storm", "boats"]), "");
        assert_eq!(
            said(4, &["storm", "boats"]),
            "Boats is for 2 to 3 players, and this table has 4."
        );
        assert_eq!(
            said(2, &["calm", "wind"]),
            "Calm and wind cannot be played together."
        );
        assert!(said(2, &["calm", "storm", "boats"]).contains("at most 1"));
        assert!(said(2, &["fog"]).contains("no module \"fog\""));
    }

    #[test]
    fn mistakes_are_named_and_every_number_of_players_has_a_choice() {
        let wrong = |change: &dyn Fn(&mut Value)| {
            let mut book = book();
            change(&mut book["setup"]);
            let found = faults(&book, 1..=4, false, |_, _| None);
            found.into_iter().map(|(at, _)| at).collect::<Vec<_>>()
        };
        assert!(wrong(&|_| ()).is_empty());
        assert_eq!(
            wrong(&|setup| setup["modules"][0]["needs"] = json!(["fog"])),
            ["setup.modules.0.needs"]
        );
        assert_eq!(
            wrong(&|setup| setup["modules"][1]["group"] = json!("fog")),
            ["setup.modules.1.group"]
        );
        assert_eq!(
            wrong(&|setup| setup["modules"][3]["id"] = json!("boats"))[..1],
            ["setup.modules.3.id"]
        );
        assert_eq!(
            wrong(&|setup| setup["modules"][3]["pile"] = json!("box")),
            ["setup.modules.3.pile"]
        );
        // With four players only the calm story is left, and now that needs boats.
        assert_eq!(
            wrong(&|setup| setup["modules"][1]["needs"] = json!(["boats"])),
            ["setup.modules"]
        );
    }

    #[test]
    fn a_rule_reads_what_the_table_plays_with() {
        let journey = json!({"modules": ["wind"]});
        assert_eq!(
            read(&book()["setup"]["modules"], &journey, "module.wind"),
            Some(1)
        );
        assert_eq!(
            read(&book()["setup"]["modules"], &journey, "module.calm"),
            Some(0)
        );
        assert_eq!(
            read(&book()["setup"]["modules"], &journey, "module.fog"),
            None
        );
    }
}
