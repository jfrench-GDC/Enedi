//! One line typed at a table that a model runs: what the model proposes, what
//! the rules make of it, and how it is then told.

use std::sync::LazyLock;

use regex::Regex;
use serde_json::{json, Value};

use super::{addressed, boatman, consequence, Phase};
use crate::catalogue_play::argue::Said;
use crate::catalogue_play::desk::{Desk, Done, No};
use crate::catalogue_play::speech::{self, pattern};
use crate::catalogue_play::table::Table;
use crate::catalogue_play::talk::{performed, Turn};
use crate::catalogue_play::value::*;
use crate::provider;

static SPOKEN_LINE: LazyLock<Regex> = LazyLock::new(|| {
    pattern(r#"(?m)^(\s*)([A-Z][\w.'\-]+(?:\s+[A-Z][\w.'\-]+){0,3})\s*:\s*["“](.+?)["”]\s*$"#)
});
/// What a model is always asked to tell once it has been settled.
const TOLD: &[&str] = &[
    "check", "look", "examine", "read", "glance", "move", "omen", "clock",
];

impl Table {
    /// A telling whose every reply stays within what its speaker knows.
    fn replies_grounded(&self, told: &str) -> String {
        let told = self.grounded(told);
        let mut out = String::new();
        let mut at = 0;
        for found in SPOKEN_LINE.captures_iter(&told) {
            let Some(line) = found.get(0) else { continue };
            out += &told[at..line.start()];
            at = line.end();
            let wanted = found[2].trim().to_lowercase();
            let speaker = self.of_kind("npc").find(|row| {
                let name = raw_text(&row["name"]).trim().to_lowercase();
                let last = name.split_whitespace().last().unwrap_or_default();
                !last.is_empty() && (wanted == name || wanted.contains(last))
            });
            let said = match speaker {
                Some(row) => self.grounded_reply(&found[3], &raw_text(&row["id"])),
                None => found[3].to_string(),
            };
            if !said.trim().is_empty() {
                out += &format!("{}{}: \"{said}\"", &found[1], &found[2]);
            }
        }
        out += &told[at..];
        out.trim().to_string()
    }
}

impl Desk {
    /// A player's line, or the host's, at a table the model runs.
    pub(in crate::catalogue_play) fn narrated_turn(&mut self, typed: &str) -> Done {
        let who = self.seat.clone();
        let reply = self.ask(typed, true, Phase::Decide)?;
        if reply.failed {
            let model = either(raw_text(&self.around["ai"]["model"]), "The model");
            return Err(No::Status(
                502,
                format!(
                    "{model} did not answer, so nothing happened. Check the model in Studio's \
                     settings, then try again."
                ),
            ));
        }
        let mut actions = provider::gate_actions(&reply.actions);
        for action in &mut actions {
            if matches!(raw_text(&action["actor"]).as_str(), "" | "pc") && who != "pc" {
                action["actor"] = json!(who);
            }
        }
        if !actions
            .iter()
            .any(|action| self.table.debates_with(&raw_text(&action["type"])))
        {
            let argued = self.table.argued_in(typed, &who);
            if let Some(Said::Move(spec) | Said::Unfinished(spec)) = argued {
                actions.push(spec);
            }
        }
        let meant = self.table.meant(typed, &who, actions);
        let turn = Turn {
            typed: typed.to_string(),
            told: reply.told,
            actions: meant.actions.clone(),
            results: Vec::new(),
            refused: Vec::new(),
            by_player: true,
            looked: meant.looked,
            moved: meant.moved,
        };
        let actions = self.table.debate_order(&meant.actions);
        self.go_on(turn, actions)
    }

    /// Have what came of a line told. Returns whether it stopped at a roll.
    pub(in crate::catalogue_play) fn follow_up(&mut self, turn: &mut Turn) -> Result<bool, No> {
        let any = |test: &dyn Fn(&Value) -> bool| turn.results.iter().any(test);
        let kind = |row: &Value| raw_text(&row["kind"]);
        let looked = any(&|row| kind(row) == "look");
        let talks: Vec<&Value> = turn
            .results
            .iter()
            .filter(|row| row["kind"] == "talk")
            .collect();
        let performs = !talks.is_empty() && talks.into_iter().all(performed);
        let silent = turn.told.trim().is_empty() && any(&|row| truthy(&row["ok"]));
        let asks = self.routed()
            || performs
            || silent
            || turn.moved
            || any(&|row| TOLD.contains(&kind(row).as_str()))
            || any(&|row| kind(row) == "roll_round" && !text(&row["clock"]).is_empty())
            || turn
                .refused
                .iter()
                .any(|row| row["action"]["type"] == "look");
        if !asks {
            return Ok(false);
        }
        let (voice, _) = self.voice();
        let settled = consequence::consequence(&turn.results, &turn.refused, &voice);
        let reply = self.ask(&settled, false, Phase::Narrate)?;
        // What was said before a look, a move or an answer was settled was a guess.
        let guess = (looked && turn.looked) || (!looked && (turn.moved || performs));
        let before = if guess { "" } else { turn.told.as_str() };
        if guess || !reply.told.is_empty() {
            let parts = [before, reply.told.as_str()];
            let parts: Vec<&str> = parts.into_iter().filter(|part| !part.is_empty()).collect();
            turn.told = parts.join("\n\n").trim().to_string();
        }
        if performs && !turn.told.trim().is_empty() {
            turn.told = self.table.replies_grounded(&turn.told);
        }
        turn.actions.extend(reply.actions.iter().cloned());
        let mut parting = reply.actions;
        parting.retain(|action| matches!(action["type"].as_str(), Some("depart" | "remain")));
        boatman::asked_to_part(&turn.typed, &mut parting);
        self.play_on(turn, &parting)
    }

    /// Read out what the model told of a turn. Returns the words as they were heard.
    pub(in crate::catalogue_play) fn tell_turn(&mut self, turn: &Turn, told: &str) -> String {
        let mut told = addressed(told);
        if told.is_empty() {
            if turn.results.is_empty() && turn.refused.is_empty() {
                self.say(json!({
                    "role": "system",
                    "text": "The GM did not answer. Is Ollama still running on the PC?",
                }));
            }
            return told;
        }
        // A page and a place's clock are ink, and nobody speaks in them.
        let ink = !turn.results.is_empty()
            && turn
                .results
                .iter()
                .all(|row| matches!(row["kind"].as_str(), Some("read" | "clock")));
        let mut row = json!({"role": "gm"});
        if ink {
            told = speech::unspoken(&told, &ids(&self.around["people"]));
            row["text"] = json!(told);
            row["meta"] = match turn.results.as_slice() {
                [only] => only.clone(),
                more => json!({"kind": more[0]["kind"]}),
            };
        } else {
            let (prose, lines) = self.heard(&told, &turn.typed);
            row["text"] = json!(prose);
            row["bubbles"] = json!(lines);
        }
        let page = turn.results.iter().find(|row| row["kind"] == "read");
        if let Some(page) = page {
            crate::catalogue_play::talk::with_page(&mut row, page);
        }
        let heard = raw_text(&row["text"]);
        self.say(row);
        self.table.utter("gm", "", &heard);
        told
    }
}
