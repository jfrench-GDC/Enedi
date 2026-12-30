//! Tables that a model runs. The model is told the state of the table, says what
//! happens in words, and proposes actions; the rules here decide what comes of
//! them.
//!
//! Nothing here calls a model. When the desk needs a reply that the request did
//! not bring, the answer is what to `ask`, with nothing changed. The caller asks
//! the model and sends the same request again with the reply, which plays the
//! same dice up to the next question.

mod boatman;
mod consequence;
mod context;
mod evidence;
mod intent;
mod turn;

use std::sync::LazyLock;

use regex::Regex;
use serde_json::{json, Value};

use super::desk::Desk;
use super::speech::{self, pattern, Line};
use super::table::{missing, Play};
use super::value::*;
use crate::provider;

pub(super) use context::script;

static PROMPTS: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!("../../../data/gm_prompts.json")).unwrap_or_default()
});
static SHEET_NAME: LazyLock<Regex> = LazyLock::new(|| pattern(r"(?i)\bpc('s)?\b"));

/// What was said at the table, for the model to go on from.
const HISTORY: &str = "gm_history";
/// How much of it any prompt repeats.
const REPEATED: usize = 8;
/// Where a sheet keeps what it is rated in.
const SHOWN_IN: &[&str] = &[
    "investigative",
    "general",
    "skills",
    "abilities",
    "attributes",
    "actions",
    "pools",
    "ranks",
    "stats",
    "characteristics",
    "effort",
    "modifiers",
    "proficiency",
];
const ANY_VOICE: &str =
    "Match the scenario description and setup. Do not invent a mismatched genre.";

/// A value as the prompts have always written it.
fn shown(value: &Value) -> String {
    match value {
        Value::Null => "None".into(),
        Value::Bool(true) => "True".into(),
        Value::Bool(false) => "False".into(),
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

fn shown_or(first: &Value, second: &Value) -> String {
    shown(if truthy(first) { first } else { second })
}

/// Which half of a turn the model is asked for.
#[derive(Clone, Copy, PartialEq)]
enum Phase {
    /// What the player's line does.
    Decide,
    /// How what happened is told.
    Narrate,
}

#[derive(Default)]
struct Reply {
    told: String,
    actions: Vec<Value>,
    failed: bool,
}

impl Desk {
    /// Whether a model runs this table.
    pub(super) fn narrated(&self) -> bool {
        self.around["ai"].is_object()
    }

    /// Whether a small model decides and another one narrates.
    fn routed(&self) -> bool {
        truthy(&self.around["ai"]["routed"])
    }

    /// How this game is told, and whether its scenario or its rules say so.
    fn voice(&self) -> (String, &'static str) {
        let own = text(&self.around["script"]["voice"]);
        let rules = text(&self.table.profile["voice"]);
        if !own.is_empty() {
            (own, "scenario")
        } else if !rules.is_empty() {
            (rules, "ruleset")
        } else {
            (ANY_VOICE.into(), "default")
        }
    }

    fn instructions(&self) -> String {
        let base = if self.table.campaign["ruleset"] == "coc7" {
            "percentile"
        } else {
            "play"
        };
        let (voice, from) = self.voice();
        let script = &self.around["script"];
        let mut out = vec![
            self.fitted(&raw_text(&PROMPTS[base])),
            String::new(),
            "NARRATION VOICE (authoritative — do not drift into another genre)".into(),
        ];
        for (label, key) in [("Title", "title"), ("Premise", "description")] {
            let said = text(&script[key]);
            if !said.is_empty() {
                out.push(format!("{label}: {said}"));
            }
        }
        let known = if from == "scenario" {
            "scenario overwrite"
        } else {
            from
        };
        out.push(format!("Source: {from} ({known})"));
        out.push(voice);
        out.push(
            "If a ruleset default conflicts with a scenario overwrite, obey the overwrite.".into(),
        );
        out.join("\n")
    }

    /// The prompt with a sample check that this game would roll.
    fn fitted(&self, prompt: &str) -> String {
        const SAMPLE: &str = "[check]";
        let who = self.table.leader().unwrap_or_default();
        let sheet = self.table.data(&who);
        let mut names: Vec<String> = Vec::new();
        for (name, _) in SHOWN_IN
            .iter()
            .filter_map(|section| sheet[*section].as_object())
            .flatten()
        {
            if !names.contains(name) {
                names.push(name.clone());
            }
        }
        if names.is_empty() && self.table.debate().is_none() {
            names = ids(&self.table.profile["attributes"]);
        }
        if names.is_empty() {
            // Nothing here can be checked.
            return prompt
                .split_inclusive('\n')
                .filter(|line| !line.contains(SAMPLE))
                .collect();
        }
        let medium = whole(&self.table.profile["rules"]["dc_medium"]);
        let hard = match self.table.check_spec()["receipt"].as_str() {
            Some("percentile") => r#""difficulty":"regular","#.to_string(),
            receipt if receipt == Some("check") || medium != 0 => {
                format!(r#""dc":{},"#, if medium == 0 { 15 } else { medium })
            }
            _ => String::new(),
        };
        let sample = format!(
            r#"{{"type":"check","actor":"pc","ability":"<one of: {}>",{hard}"purpose":"why"}}"#,
            names.join(", ")
        );
        prompt.replace(SAMPLE, &sample)
    }

    fn deciding(&self) -> String {
        let mut out = self.fitted(&raw_text(&PROMPTS["decide"]));
        if self.table.debate().is_some() {
            out += "\n";
            out += &raw_text(&PROMPTS["debate"]);
        }
        out
    }

    /// The model's next reply. `heard` is a line that the player said.
    fn ask(&mut self, said: &str, heard: bool, phase: Phase) -> Play<Reply> {
        let before = rows(&self.memory[HISTORY]).to_vec();
        let mut history = before.clone();
        if heard {
            history.push(json!({"role": "user", "content": said}));
        }
        let script = self.around["script"].clone();
        let state = self.table.told_of(&script)?;
        let decides = phase == Phase::Decide && self.routed();
        if self.replies.is_empty() {
            let history: Vec<Value> = history[history.len().saturating_sub(REPEATED)..]
                .iter()
                .map(|line| self.repeated(line))
                .collect();
            let system = if decides {
                self.deciding()
            } else {
                self.instructions()
            };
            let (phase, deciding) = if decides {
                ("decide", system.as_str())
            } else {
                ("narrate", "")
            };
            let messages =
                provider::assemble_messages(&system, &state, &history, said, phase, deciding);
            self.asking = json!({"messages": messages, "system": system, "phase": phase});
            return missing("the GM's reply");
        }
        let given = self.replies.remove(0);
        if truthy(&given["error"]) {
            return Ok(Reply {
                failed: true,
                ..Reply::default()
            });
        }
        let mut told = String::new();
        if !decides && !text(&given["narration"]).is_empty() {
            told = self.table.grounded(&raw_text(&given["narration"]));
        }
        if !told.trim().is_empty() {
            history.push(json!({"role": "assistant", "content": told}));
        }
        let kept = history.len().saturating_sub(REPEATED);
        self.memory[HISTORY] = json!(history[kept..]);
        Ok(Reply {
            told,
            actions: rows(&given["actions"]).to_vec(),
            failed: false,
        })
    }

    /// An earlier line without what nobody may hear any more. The player's words stay.
    fn repeated(&self, line: &Value) -> Value {
        if line["role"] != "assistant" {
            return line.clone();
        }
        let told = self.table.grounded(&raw_text(&line["content"]));
        json!({"role": "assistant", "content": told})
    }

    /// The model's telling of something the engine has settled, when it is about
    /// that and nothing else.
    pub(super) fn retold(&mut self, result: &Value) -> Play<Option<String>> {
        if !self.narrated() {
            return Ok(None);
        }
        let named = |keys: &[&str], unset: &str| {
            let found = keys.iter().map(|key| text(&result[*key]));
            either(
                found
                    .into_iter()
                    .find(|name| !name.is_empty())
                    .unwrap_or_default(),
                unset,
            )
        };
        let cue = match result["kind"].as_str().unwrap_or_default() {
            "look" => "I look harder into the fog.".into(),
            "study" => "I examine the mark.".into(),
            "recall" => "I remember where I have seen that mark.".into(),
            "glance" => "I look around.".into(),
            "examine" => format!("I examine {}.", named(&["name", "feature"], "it")),
            "read" => format!("I read {}.", named(&["name", "item"], "it")),
            "move" => format!("I go to {}.", named(&["name", "location"], "it")),
            "omen" => "Something takes hold.".into(),
            _ => "The place stirs.".to_string(),
        };
        let (voice, _) = self.voice();
        let settled = consequence::consequence(std::slice::from_ref(result), &[], &voice);
        let asked = format!("The player: {cue}\n\n{settled}");
        let reply = self.ask(&asked, false, Phase::Narrate)?;
        let told = addressed(reply.told.trim());
        let own = super::talk::own_words(result);
        Ok(super::talk::covers(&told, &own).then_some(told))
    }

    /// A telling as the scene's own words, and what the people here say in it.
    pub(super) fn heard(&self, told: &str, said: &str) -> (String, Vec<Value>) {
        let (prose, lines) = self.cast(said).split(told);
        let lines = lines
            .into_iter()
            .filter_map(|line| {
                let person = self.table.of_kind("npc").find(|row| {
                    raw_text(&row["name"]).trim().to_lowercase() == line.who.trim().to_lowercase()
                });
                let text = match person {
                    Some(row) => self.table.grounded_reply(&line.text, &raw_text(&row["id"])),
                    None => line.text,
                };
                (!text.trim().is_empty()).then_some(Line {
                    who: line.who,
                    text,
                })
            })
            .collect();
        let lines = speech::joined(lines);
        let prose = if lines.is_empty() {
            prose
        } else {
            speech::without_silence(&prose)
        };
        let lines = lines
            .into_iter()
            .map(|line| json!({"who": line.who, "text": line.text}))
            .collect();
        (prose, lines)
    }
}

/// A model that speaks the sheet's id means the player.
fn addressed(told: &str) -> String {
    SHEET_NAME
        .replace_all(told, |found: &regex::Captures<'_>| {
            if found.get(1).is_some() {
                "your"
            } else {
                "you"
            }
        })
        .into_owned()
}
