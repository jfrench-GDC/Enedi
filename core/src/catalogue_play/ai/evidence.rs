//! What a person at the table can reach, in words for the GM's model, and what
//! the people here may say of it. Nothing unreached is named.

use std::collections::{BTreeSet, HashSet};
use std::sync::LazyLock;

use regex::Regex;
use serde_json::Value;

use super::shown;
use crate::catalogue_play::speech::pattern;
use crate::catalogue_play::table::Table;
use crate::catalogue_play::value::*;
use crate::{evidence_walk, provider};

/// How many moves and lines of a debate the model is reminded of.
const LATEST: usize = 10;
/// How many changes a person here is said to have noticed.
const NOTICED: usize = 5;

/// Keys of an event that name who or what it was about.
const ABOUT: &[&str] = &[
    "actor", "entity", "target", "item", "from", "to", "npc", "location", "captain",
];

/// Words that open a sentence, or are said on any dock.
const ORDINARY: &[&str] = &[
    "The", "A", "An", "And", "But", "Or", "If", "When", "Then", "You", "Your", "He", "She", "They",
    "His", "Her", "Their", "I", "We", "It", "Its", "This", "That", "There", "Here", "What", "Why",
    "How", "Where", "Who", "Aye", "Yes", "No", "Sir", "Captain", "Fog",
];

/// Lines written for an outcome, which nobody says in an ordinary answer.
static OUTCOME: LazyLock<Regex> = LazyLock::new(|| {
    pattern(r"^(?:stay|plea_|knife_|wait_)|_(?:success|fail|again|hold|resolve|finesse|dc|sfx)$")
});
static SPOKEN: LazyLock<Regex> = LazyLock::new(|| pattern(r#"["“]([^"“”]+)(?:["”]|$)"#));
static NAMES: LazyLock<Regex> = LazyLock::new(|| pattern(r"\b([A-Z][a-zA-Z0-9'\-]{2,})\b"));
static SHORTENED: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?i)'(?:d|ll|re|ve|s|m)$"));
static WORDS: LazyLock<Regex> = LazyLock::new(|| pattern("[A-Za-z0-9']+"));

/// How someone talks, from the lines their scenario wrote for them.
pub(super) fn sample_lines(data: &Value, outcomes: bool) -> Vec<String> {
    let mut out = Vec::new();
    for (key, line) in data["lines"].as_object().into_iter().flatten() {
        let Some(line) = line.as_str() else { continue };
        if key.ends_with("_dc") || key.ends_with("_sfx") || (!outcomes && OUTCOME.is_match(key)) {
            continue;
        }
        let mut said = line.trim().to_string();
        if !outcomes {
            let spoken: Vec<&str> = SPOKEN
                .captures_iter(&said)
                .filter_map(|found| found.get(1))
                .map(|quote| quote.as_str().trim())
                .collect();
            if !spoken.is_empty() {
                let spoken: Vec<&str> = spoken.into_iter().filter(|row| !row.is_empty()).collect();
                said = spoken.join(" ");
            }
        }
        if said.chars().count() >= 24 {
            out.push(said);
        }
    }
    out
}

/// Whether a line names someone or something that `known` does not.
fn invents_a_name(line: &str, known: &str) -> bool {
    NAMES.captures_iter(line).any(|found| {
        let word = &found[1];
        let short = SHORTENED.replace(word, "");
        let base = if short.is_empty() { word } else { &short };
        !ORDINARY.contains(&word)
            && !ORDINARY.contains(&base)
            && !known.contains(&word.to_lowercase())
            && !known.contains(&base.to_lowercase())
    })
}

fn described(place: &Value) -> String {
    let told = text(&place["data"]["description"]);
    let gap = if told.is_empty() { "" } else { " " };
    format!("Place: {}.{gap}{told}", raw_text(&place["name"]))
}

fn with_text(name: String, told: &str) -> String {
    if told.is_empty() {
        name
    } else {
        format!("{name}: {told}")
    }
}

fn feature_line(feature: &Value) -> String {
    let id = either(
        raw_text(&feature["data"]["local_id"]),
        raw_text(&feature["id"]),
    );
    let name = format!("{id} ({})", raw_text(&feature["name"]));
    with_text(name, &text(&feature["data"]["text"]))
}

fn thing(object: &Value) -> String {
    format!(
        "{} ({})",
        raw_text(&object["id"]),
        raw_text(&object["name"])
    )
}

impl Table {
    pub(super) fn reach(&self, who: &str) -> BTreeSet<String> {
        evidence_walk::evidence_of_campaign(&self.campaign, who)
            .into_iter()
            .collect()
    }

    fn edges(&self) -> &[Value] {
        rows(&self.campaign["edges"])
    }

    fn targets(&self, from: &str) -> Vec<String> {
        self.edges()
            .iter()
            .filter(|edge| edge["src"] == from && edge["relation"] == "targets")
            .map(|edge| raw_text(&edge["dst"]))
            .collect()
    }

    /// The table as `who` has made it out, line by line.
    pub(super) fn described_to(&self, who: &str) -> Vec<String> {
        let reached = self.reach(who);
        let here = self.here();
        let mut out = vec!["Evidence (name only what this walk reaches):".to_string()];
        let place = self.by_id(&here);
        if let Some(place) = place.filter(|_| reached.contains(&here)) {
            out.push(described(place));
        }
        let features: Vec<&Value> = self
            .edges()
            .iter()
            .filter(|edge| {
                place.is_some() && edge["src"] == here.as_str() && edge["relation"] == "has_feature"
            })
            .filter_map(|edge| self.by_id(edge["dst"].as_str()?))
            .collect();
        let (seen, hidden): (Vec<&Value>, Vec<&Value>) = features
            .into_iter()
            .partition(|row| reached.contains(&raw_text(&row["id"])));
        if !seen.is_empty() {
            out.push("Places in sight:".into());
            out.extend(
                seen.into_iter()
                    .map(|row| format!("  - {}", feature_line(row))),
            );
        }
        if !hidden.is_empty() {
            out.push(format!(
                "{} places here are still unseen. Do not name them or what they hide.",
                hidden.len()
            ));
        }
        self.things_described(who, &reached, &mut out);
        let learned: Vec<String> = rows(&self.campaign["facts"])
            .iter()
            .filter(|fact| reached.contains(&raw_text(&fact["id"])))
            .map(|fact| text(&fact["text"]))
            .filter(|told| !told.is_empty())
            .collect();
        if !learned.is_empty() {
            out.push("Facts this person has learned:".into());
            out.extend(learned.into_iter().map(|told| format!("  - {told}")));
        }
        if !here.is_empty() {
            for other in self.of_kind("npc") {
                if other["data"]["location"] == here.as_str() {
                    self.person_described(other, &mut out);
                }
            }
        }
        self.debate_described(who, &reached, &mut out);
        out
    }

    fn things_described(&self, who: &str, reached: &BTreeSet<String>, out: &mut Vec<String>) {
        let here = self.here();
        let mut found: Vec<&Value> = Vec::new();
        let mut carried: Vec<&Value> = Vec::new();
        let mut shut = 0;
        let known = |id: &Value| reached.contains(&raw_text(id));
        for edge in self.edges() {
            let (from, to) = (&edge["src"], &edge["dst"]);
            if edge["relation"] == "located_at" && *to == here.as_str() {
                match self.by_id(&raw_text(from)) {
                    Some(object) if known(&object["id"]) => found.push(object),
                    Some(_) => shut += 1,
                    None => {}
                }
            } else if edge["relation"] == "holds" && known(from) && known(to) {
                let object = self.by_id(&raw_text(to));
                carried.extend(object.filter(|object| object["kind"] == "object"));
            }
        }
        if !found.is_empty() {
            out.push("Things already found:".into());
            out.extend(found.iter().map(|row| format!("  - {}", thing(row))));
        }
        if !carried.is_empty() {
            out.push("Carried where it can be seen:".into());
            let mut seen: Vec<&Value> = found.iter().map(|row| &row["id"]).collect();
            for object in carried {
                if seen.contains(&&object["id"]) {
                    continue;
                }
                seen.push(&object["id"]);
                let holder = self
                    .edges()
                    .iter()
                    .find(|edge| edge["dst"] == object["id"] && edge["relation"] == "holds")
                    .and_then(|edge| self.by_id(&raw_text(&edge["src"])))
                    .filter(|holder| holder["id"] != who)
                    .map(|holder| format!(" — on {}", raw_text(&holder["name"])));
                out.push(format!(
                    "  - {}{}",
                    thing(object),
                    holder.unwrap_or_default()
                ));
            }
        }
        if shut > 0 {
            out.push(format!(
                "{shut} things here are still shut or unnoticed. Do not name them."
            ));
        }
    }

    /// What someone here perceives, and what they know and may say.
    fn person_described(&self, person: &Value, out: &mut Vec<String>) {
        let (id, name) = (raw_text(&person["id"]), raw_text(&person["name"]));
        let seen = self.surroundings(&id);
        if !seen.is_empty() {
            out.push(format!(
                "What {name} perceives here (live — updates as the place changes; react in character):"
            ));
            for line in seen {
                let mark = if line.starts_with("Recent changes here:") || line.starts_with("  - ") {
                    "  "
                } else {
                    "  - "
                };
                out.push(format!("{mark}{line}"));
            }
        }
        let known = self.may_say(&id);
        if !known.is_empty() {
            out.push(format!(
                "What {name} knows and may say (HARD CEILING — invent nothing beyond this):"
            ));
            out.extend(known.into_iter().map(|line| format!("  - {line}")));
        } else if let Some(sample) = sample_lines(&person["data"], false).first() {
            out.push(format!(
                "How {name} talks (voice sample only — do not reuse its words; answer what the player just said):"
            ));
            out.push(format!("  - {sample}"));
        }
    }

    fn surroundings(&self, who: &str) -> Vec<String> {
        let here = raw_text(&self.data(who)["location"]);
        if here.is_empty() || here == "gone" {
            return Vec::new();
        }
        let reached = self.reach(who);
        let mut out = Vec::new();
        let place = self.by_id(&here);
        out.extend(place.filter(|_| reached.contains(&here)).map(described));
        let held = |person: &Value| -> String {
            let held: Vec<String> = self
                .edges()
                .iter()
                .filter(|edge| edge["relation"] == "holds" && edge["src"] == person["id"])
                .map(|edge| raw_text(&edge["dst"]))
                .filter(|id| reached.contains(id))
                .filter_map(|id| self.by_id(&id))
                .map(|item| raw_text(&item["name"]))
                .collect();
            if held.is_empty() {
                raw_text(&person["name"])
            } else {
                format!(
                    "{} (holding {})",
                    raw_text(&person["name"]),
                    held.join(", ")
                )
            }
        };
        let mut listed = |title: &str, found: Vec<String>| {
            if !found.is_empty() {
                out.push(format!("{title}: {}", found.join("; ")));
            }
        };
        let met = |id: &String| self.by_id(id);
        listed(
            "People in sight",
            reached
                .iter()
                .filter_map(met)
                .filter(|other| other["id"] != who)
                .filter(|other| match other["kind"].as_str() {
                    Some("npc") => other["data"]["location"] == here.as_str(),
                    Some("pc") => self.here() == here,
                    _ => false,
                })
                .map(held)
                .collect(),
        );
        let near = |relation: &'static str, own: &'static str, far: &'static str| {
            self.edges()
                .iter()
                .filter(|_| place.is_some() || relation == "located_at")
                .filter(move |edge| edge["relation"] == relation)
                .filter(|edge| edge[own] == here.as_str())
                .filter_map(|edge| self.by_id(&raw_text(&edge[far])))
                .filter(|row| reached.contains(&raw_text(&row["id"])))
                .collect::<Vec<_>>()
        };
        let features = near("has_feature", "src", "dst");
        listed(
            "Places in sight",
            features.into_iter().map(feature_line).collect(),
        );
        let things = near("located_at", "dst", "src");
        listed("Things in sight", things.into_iter().map(thing).collect());
        listed(
            "Threat in sight",
            reached
                .iter()
                .filter_map(met)
                .filter(|foe| foe["kind"] == "enemy" && Self::alive(foe))
                .map(|foe| raw_text(&foe["name"]))
                .collect(),
        );
        let changes = self.changes_at(&here);
        if !changes.is_empty() {
            out.push("Recent changes here:".into());
            out.extend(changes.into_iter().map(|line| format!("  - {line}")));
        }
        out
    }

    /// The latest things that happened at a place or to anyone in it.
    fn changes_at(&self, place: &str) -> Vec<String> {
        const QUIET: &[&str] = &[
            "glance",
            "look",
            "roll_round",
            "face_point_spent",
            "face_points_earned",
            "dice_forged",
            "dice_kept",
            "vitals_chosen",
            "level_up",
            "journal",
            "journal_review",
            "quorum_move",
        ];
        let mut here: HashSet<String> = HashSet::from([place.to_string()]);
        for row in self.entities() {
            let there = match row["kind"].as_str() {
                Some("npc" | "enemy") => row["data"]["location"] == place,
                Some("pc") => self.here() == place,
                _ => false,
            };
            if there {
                here.insert(raw_text(&row["id"]));
            }
        }
        for edge in self.edges() {
            if edge["relation"] == "located_at" && edge["dst"] == place {
                here.insert(raw_text(&edge["src"]));
            } else if edge["relation"] == "holds" && here.contains(&raw_text(&edge["src"])) {
                here.insert(raw_text(&edge["dst"]));
            }
        }
        let mut out: Vec<String> = Vec::new();
        for event in rows(&self.campaign["event_log"]).iter().rev() {
            if out.len() >= NOTICED {
                break;
            }
            let kind = raw_text(&event["type"]);
            let told = &event["payload"];
            let came = (kind == "move" && told["to"] == place)
                || (kind == "arrive" && told["location"] == place);
            let near = || {
                ABOUT
                    .iter()
                    .filter_map(|key| told[*key].as_str())
                    .any(|id| here.contains(id))
            };
            if QUIET.contains(&kind.as_str()) || !told.is_object() || !(came || near()) {
                continue;
            }
            let line = self.change(&kind, told);
            if !line.is_empty() && !out.contains(&line) {
                out.push(line);
            }
        }
        out
    }

    fn change(&self, kind: &str, told: &Value) -> String {
        let first = |keys: &[&str]| -> Value {
            let found = keys.iter().map(|key| &told[*key]).find(|row| truthy(row));
            found.cloned().unwrap_or_default()
        };
        let called = |id: &Value| {
            let id = raw_text(id);
            match self.by_id(&id) {
                Some(row) => raw_text(&row["name"]),
                None => either(id, "someone"),
            }
        };
        let named = |keys: &[&str]| called(&first(keys));
        let actor = named(&["actor", "entity", "from"]);
        let about = |keys: &[&str]| Some(first(keys)).filter(truthy).map(|id| called(&id));
        match kind {
            "take" => format!("{actor} took {}.", named(&["item"])),
            "item_transfer" => {
                format!(
                    "{} moved from {actor} to {}.",
                    named(&["item"]),
                    named(&["to"])
                )
            }
            "examine" => match about(&["target", "feature", "item"]) {
                Some(target) => format!("{actor} examined {target}."),
                None => format!("{actor} examined something here."),
            },
            "read" => format!("{actor} read {}.", named(&["item", "target"])),
            "arrive" | "move" => match about(&["to", "location"]) {
                Some(place) => format!("{actor} arrived at {place}."),
                None => format!("{actor} moved."),
            },
            "depart" => format!("{actor} left this place."),
            "remain" if told["captain"] == "left" => "The skiffman cast off and left.".into(),
            "remain" if truthy(&told["threat"]) => "Threat rose here.".into(),
            "strike" => format!("{actor} struck {}.", named(&["target"])),
            "damage" => format!("{} took damage.", named(&["target"])),
            "death" => format!("{} fell.", named(&["entity", "target"])),
            "talk" => match about(&["npc", "to", "target"]) {
                Some(other) => format!("{actor} spoke with {other}."),
                None => format!("{actor} spoke here."),
            },
            "improvised" => format!("{actor} improvised with {}.", named(&["item"])),
            _ => String::new(),
        }
    }

    /// Everything this person knows, which is all they may tell.
    fn may_say(&self, who: &str) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let mut keep = |line: String| {
            if !line.is_empty() && !out.contains(&line) {
                out.push(line);
            }
        };
        if self.by_id(who).is_none() {
            return Vec::new();
        }
        for line in rows(&self.data(who)["knowledge"]) {
            keep(text(line));
        }
        let reached = self.reach(who);
        for fact in rows(&self.campaign["facts"]) {
            if reached.contains(&raw_text(&fact["id"])) {
                keep(text(&fact["text"]));
            }
        }
        out
    }

    /// Runs of words from what others know and this person does not.
    fn secrets_from(&self, who: &str, own: &str) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let mut hide = |told: &str| {
            if told.split_whitespace().count() < 4 {
                return;
            }
            let low = told.trim().to_lowercase();
            let words: Vec<&str> = WORDS.find_iter(&low).map(|word| word.as_str()).collect();
            let span = [6, 5, 4]
                .iter()
                .flat_map(|width| words.windows(*width))
                .map(|span| span.join(" "))
                .find(|span| !out.contains(span) && !own.contains(span.as_str()));
            out.extend(span);
        };
        for other in self.of_kind("npc") {
            let id = raw_text(&other["id"]);
            if id != who {
                self.may_say(&id).iter().for_each(|line| hide(line));
            }
        }
        let reached = self.reach(who);
        for fact in rows(&self.campaign["facts"]) {
            if !reached.contains(&raw_text(&fact["id"])) {
                hide(&raw_text(&fact["text"]));
            }
        }
        out
    }

    /// One person's words without what they cannot know.
    pub(in crate::catalogue_play) fn grounded_reply(&self, said: &str, who: &str) -> String {
        let said = self.grounded(said);
        if said.trim().is_empty() {
            return String::new();
        }
        let data = self.data(who);
        let known = self.may_say(who).join(" ").to_lowercase();
        let name = self.name(who).to_lowercase();
        let lines = sample_lines(data, true).join(" ").to_lowercase();
        let own: Vec<String> = ["personality", "motivations", "name"]
            .iter()
            .map(|key| raw_text(&data[*key]).to_lowercase())
            .filter(|row| !row.is_empty())
            .collect();
        let mut own_words = known.clone();
        for more in own.iter().chain([&name, &lines]) {
            own_words = format!("{own_words} {more}");
        }
        let secrets = self.secrets_from(who, &own_words);
        let here = self.campaign["current_location"].clone();
        let scene: BTreeSet<String> = self
            .entities()
            .filter(|row| {
                row["kind"] == "pc" || (row["kind"] == "npc" && row["data"]["location"] == here)
            })
            .flat_map(|row| self.reach(&raw_text(&row["id"])))
            .collect();
        let known = format!("{known} {} {name} {lines}", self.told_so_far(&scene));
        let kept: Vec<String> = said
            .lines()
            .flat_map(provider::split_sentences)
            .map(|sentence| sentence.trim().to_string())
            .filter(|sentence| !sentence.trim_matches(['.', '!', '?']).is_empty())
            .filter(|sentence| {
                !secrets
                    .iter()
                    .any(|span| provider::phrase_in_sentence(sentence, span))
                    && !invents_a_name(sentence, &known)
            })
            .collect();
        kept.join(" ").trim().to_string()
    }

    // -- a debate -------------------------------------------------------------

    fn debate_described(&self, who: &str, reached: &BTreeSet<String>, out: &mut Vec<String>) {
        let state = self.debate_state();
        let mut section = |title: String, lines: Vec<String>| {
            if !lines.is_empty() {
                out.push(title);
                out.extend(lines.into_iter().map(|line| format!("  - {line}")));
            }
        };
        let standing: BTreeSet<String> = self
            .edges()
            .iter()
            .filter(|edge| {
                state.is_object() && edge["relation"] == "on_frame" && edge["src"] == "__quorum__"
            })
            .map(|edge| raw_text(&edge["dst"]))
            .filter(|id| self.by_id(id).is_some_and(|row| row["kind"] == "warrant"))
            .collect();
        let mut cited: BTreeSet<String> = BTreeSet::new();
        let mut warrants = Vec::new();
        for id in &standing {
            let data = self.data(id);
            let mut cites: Vec<String> = rows(&data["cites"]).iter().map(text).collect();
            cites.retain(|cite| !cite.is_empty());
            cited.extend(cites.iter().map(|cite| {
                if cite.starts_with("qledger:") {
                    cite.clone()
                } else {
                    format!("qledger:{cite}")
                }
            }));
            let ground = if !cites.is_empty() {
                format!(" cites=[{}]", cites.join(", "))
            } else if truthy(&data["gap"]) {
                " gap".into()
            } else {
                String::new()
            };
            warrants.push(format!("{id}: {}{ground}", text(&data["text"])));
        }
        section("Quorum Frame (current warrants only):".into(), warrants);
        let facts = cited.iter().filter_map(|id| {
            let told = match self.by_id(id) {
                Some(row) if row["kind"] == "ledger_fact" => text(&row["data"]["text"]),
                _ => {
                    let own = id.split_once(':').map_or(id.as_str(), |(_, own)| own);
                    let ledger = rows(&state["ledger"]);
                    let row = ledger.iter().find(|row| shown(&row["id"]) == own)?;
                    text(&row["text"])
                }
            };
            (!told.is_empty()).then(|| format!("{id}: {told}"))
        });
        section(
            "Cite closure (Ledger facts cited by Frame):".into(),
            facts.collect(),
        );
        let mut seals: Vec<String> = Vec::new();
        for edge in self
            .edges()
            .iter()
            .filter(|edge| edge["relation"] == "sealed")
        {
            let sum = raw_text(&edge["dst"]);
            let digest = either(raw_text(&self.data(&sum)["digest"]), sum);
            let line = format!("{} sealed → {digest}", raw_text(&edge["src"]));
            if !seals.contains(&line) {
                seals.push(line);
            }
        }
        section("Seals:".into(), seals);
        let open = rows(&state["challenges"]).iter().filter_map(|row| {
            let id = text(&row["warrant"]);
            if id.is_empty()
                || !(standing.contains(&format!("qwarrant:{id}")) || standing.contains(&id))
            {
                return None;
            }
            let due = match whole(&row["due_pulse"]) {
                0 => String::new(),
                due => format!(" due_pulse={due}"),
            };
            let by = either(raw_text(&row["by"]), "?");
            Some(format!("warrant {id} by {by}{due}"))
        });
        section("Open challenges:".into(), open.collect());

        let mut near: BTreeSet<String> = reached.union(&standing).cloned().collect();
        near.append(&mut cited);
        near.extend(self.of_kind("frame_digest").map(|row| raw_text(&row["id"])));
        let round = whole(&state["pulse"]);
        if round != 0 {
            near.insert(format!("qpulse:{round}"));
        }
        let moves: Vec<String> = rows(&self.campaign["event_log"])
            .iter()
            .filter(|event| event["type"] == "quorum_move")
            .filter_map(|event| self.by_id(&format!("qev:{}", text(&event["id"]))))
            .filter_map(|row| {
                let data = &row["data"];
                let targets = self.targets(&raw_text(&row["id"]));
                let linked = data["actor"] == who
                    || (round != 0 && whole(&data["pulse"]) == round)
                    || targets.is_empty()
                    || targets.iter().any(|id| near.contains(id));
                let actor = text(&data["actor"]);
                let by = if actor.is_empty() {
                    String::new()
                } else {
                    format!(" by {actor}")
                };
                let at = if targets.is_empty() {
                    String::new()
                } else {
                    format!(" → {}", targets.join(", "))
                };
                let kind = either(text(&data["move"]), raw_text(&data["type"]));
                linked.then(|| format!("{kind}{by}{at}"))
            })
            .collect();
        let latest = |lines: Vec<String>| lines[lines.len().saturating_sub(LATEST)..].to_vec();
        let moves = latest(moves);
        section(
            format!("Recent protocol events (last {}):", moves.len()),
            moves,
        );
        let said: Vec<String> = rows(&self.campaign["utterances"])
            .iter()
            .filter_map(|line| self.by_id(&format!("qutt:{}", text(&line["id"]))))
            .map(|row| {
                let (by, said) = (text(&row["data"]["who"]), text(&row["data"]["text"]));
                match (by.is_empty(), said.is_empty()) {
                    (_, true) => raw_text(&row["id"]),
                    (true, _) => said,
                    _ => format!("{by}: {said}"),
                }
            })
            .collect();
        let said = latest(said);
        section(format!("Recent utterances (last {}):", said.len()), said);
    }
}
