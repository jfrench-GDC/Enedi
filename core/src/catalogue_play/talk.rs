//! Words typed at the table: a player's line, and a GM's narration with the
//! `@` commands written into it.

use std::collections::BTreeSet;

use serde_json::{json, Value};

use super::argue::{self, Said};
use super::desk::{for_the_table, Desk, Done, No};
use super::lines::line;
use super::speech::sentences;
use super::table::{new_id, now, refuse, Refusal, Table};
use super::value::*;
use crate::{evidence_walk, provider};

/// The words of a letter or a page, apart from the line about finding it.
fn page_of(object: &Value) -> String {
    let words = ["text", "journal"].map(|key| text(&object["data"][key]));
    let words: Vec<String> = words.into_iter().filter(|word| !word.is_empty()).collect();
    words.join(" ")
}

impl Table {
    /// Read or examined, so that its words are known to someone.
    fn page_taught(&self, object: &str) -> bool {
        let clue = format!("clue-{object}");
        rows(&self.campaign["facts"])
            .iter()
            .any(|fact| fact["id"] == clue.as_str() && truthy(&fact["known_by"]))
    }

    /// Everything the reached people, places and facts already say.
    pub(super) fn told_so_far(&self, reached: &BTreeSet<String>) -> String {
        let mut said = Vec::new();
        for entity in self.entities() {
            let id = raw_text(&entity["id"]);
            if !reached.contains(&id) {
                continue;
            }
            said.push(raw_text(&entity["name"]));
            let sealed =
                entity["kind"] == "object" && !page_of(entity).is_empty() && !self.page_taught(&id);
            for key in ["description", "text", "found", "personality", "motivations"] {
                if !(key == "text" && sealed) {
                    said.push(raw_text(&entity["data"][key]));
                }
            }
            said.extend(ids(&entity["data"]["knowledge"]));
        }
        for fact in rows(&self.campaign["facts"]) {
            if reached.contains(&raw_text(&fact["id"])) {
                said.push(raw_text(&fact["text"]));
            }
        }
        said.retain(|line| !line.is_empty());
        said.join(" ").to_lowercase()
    }

    /// Speech without the sentences that name what a player has not found.
    pub(super) fn grounded(&self, said: &str) -> String {
        let mut reached: Option<BTreeSet<String>> = None;
        for pc in self.ids_of("pc") {
            let theirs = evidence_walk::evidence_of_campaign(&self.campaign, &pc);
            let theirs: BTreeSet<String> = theirs.into_iter().collect();
            reached = Some(match reached {
                Some(reached) => reached.intersection(&theirs).cloned().collect(),
                None => theirs,
            });
        }
        let reached = reached.unwrap_or_default();
        let known = self.told_so_far(&reached);
        let mut secret = Vec::new();
        let mut hide = |phrase: String| {
            if !phrase.trim().is_empty() && !provider::phrase_in_sentence(&known, &phrase) {
                secret.push(phrase);
            }
        };
        for entity in self.entities() {
            let id = raw_text(&entity["id"]);
            let object = entity["kind"] == "object";
            if !object && entity["kind"] != "feature" {
                continue;
            }
            if !reached.contains(&id) {
                hide(raw_text(&entity["name"]));
                let id = self.spoken_id(entity);
                if id.contains(['-', ' ']) {
                    hide(id);
                }
            } else if object && !self.page_taught(&id) {
                for line in page_of(entity).lines() {
                    for sentence in provider::split_sentences(line) {
                        let sentence = sentence.trim().trim_end_matches(['.', '!', '?']);
                        if sentence.split_whitespace().count() >= 4 {
                            hide(sentence.to_string());
                        }
                    }
                }
            }
        }
        provider::ground_speech(said, &secret)
    }

    fn spoken_id(&self, entity: &Value) -> String {
        raw_text(if entity["kind"] == "feature" {
            &entity["data"]["local_id"]
        } else {
            &entity["id"]
        })
    }

    /// Keep a line that was said out loud with the campaign.
    pub fn utter(&mut self, role: &str, who: &str, said: &str) {
        let said = self.grounded(said.trim());
        if said.is_empty() {
            return;
        }
        let said: String = said.chars().take(2000).collect();
        self.push(
            "utterances",
            json!({"id": new_id("utt"), "role": role, "who": who, "text": said, "ts": now()}),
        );
        if let Some(lines) = self.campaign["utterances"].as_array_mut() {
            let old = lines.len().saturating_sub(400);
            lines.drain(..old);
        }
    }

    /// Set out who said what, and which found things they named.
    pub fn relate_speech(&mut self) {
        let lines = rows(&self.campaign["utterances"]).to_vec();
        let argued = self.debate_state().is_object();
        if lines.is_empty() && !argued {
            return;
        }
        self.clear_speech();
        let round = self.relate_debate();
        let here = self.campaign["current_location"].clone();
        let speakers: Vec<String> = self
            .entities()
            .filter(|row| {
                row["kind"] == "pc" || (row["kind"] == "npc" && row["data"]["location"] == here)
            })
            .map(|row| raw_text(&row["id"]))
            .collect();
        let reached: BTreeSet<String> = speakers
            .iter()
            .flat_map(|who| evidence_walk::evidence_of_campaign(&self.campaign, who))
            .collect();
        let found: Vec<(String, Vec<String>)> = self
            .entities()
            .filter(|row| row["kind"] == "object" || row["kind"] == "feature")
            .filter(|row| reached.contains(&raw_text(&row["id"])))
            .map(|row| {
                let mut names = vec![text(&row["name"]), self.spoken_id(row)];
                names.retain(|name| name.contains([' ', '-']));
                (raw_text(&row["id"]), names)
            })
            .collect();
        for row in lines {
            let id = raw_text(&row["id"]);
            if id.is_empty() {
                continue;
            }
            let (who, said) = (text(&row["who"]), raw_text(&row["text"]));
            let node = format!("qutt:{id}");
            let start: String = said.chars().take(60).collect();
            self.campaign["entities"][node.as_str()] = json!({
                "id": node, "kind": "utterance", "name": either(start, &id),
                "data": {"utterance_id": id, "role": raw_text(&row["role"]), "who": who,
                         "text": said, "ts": raw_text(&row["ts"]), "source": "speech"},
            });
            self.link(&who, &node, "said");
            if let Some(round) = &round {
                self.link(&node, round, "in_pulse");
            }
            for (thing, names) in &found {
                if names
                    .iter()
                    .any(|name| provider::phrase_in_sentence(&said, name))
                {
                    self.link(&node, thing, "grounds");
                }
            }
        }
        if argued {
            self.settle();
        }
    }
}

/// A GM's line as what is read aloud, and the actions typed into it.
fn commands(typed: &str, moves: &[(String, String)]) -> (String, Vec<Value>) {
    let mut told = Vec::new();
    let mut actions = Vec::new();
    for line in typed.lines().map(str::trim).filter(|line| !line.is_empty()) {
        let Some(command) = line.strip_prefix('@') else {
            told.push(line);
            continue;
        };
        let end = command.find(|ch: char| !(ch.is_alphanumeric() || ch == '_'));
        let (name, rest) = command.split_at(end.unwrap_or(command.len()));
        if name.is_empty() {
            told.push(line);
        } else if let Some((_, op)) = moves.iter().find(|(kind, _)| kind == name) {
            actions.push(argue::command(name, op, rest));
        } else {
            actions.push(command_spec(name, rest));
        }
    }
    (told.join("\n"), actions)
}

fn is_number(word: &str) -> bool {
    let digits = |part: &str| !part.is_empty() && part.bytes().all(|ch| ch.is_ascii_digit());
    let word = word.strip_prefix('-').unwrap_or(word);
    match word.split_once('.') {
        Some((whole, part)) => digits(whole) && digits(part),
        None => digits(word),
    }
}

fn command_spec(name: &str, rest: &str) -> Value {
    let rest = rest.replace('=', " ");
    let (numbers, words): (Vec<&str>, Vec<&str>) =
        rest.split_whitespace().partition(|word| is_number(word));
    let word = |at: usize, unset: &str| (*words.get(at).unwrap_or(&unset)).to_string();
    let after = |at: usize| words.get(at..).unwrap_or_default().join(" ");
    let number = numbers
        .first()
        .and_then(|number| number.parse::<f64>().ok())
        .map(|number| number as i64);
    match name {
        "kernel_action" => {
            let target = after(1);
            json!({"type": name, "action": word(0, ""),
                   "target": (!target.is_empty()).then_some(target)})
        }
        "roll" => {
            let formula: Vec<&str> = words.iter().chain(&numbers).copied().collect();
            json!({"type": name, "formula": either(formula.join(" "), "1d20")})
        }
        "check" => json!({"type": name, "actor": word(0, "pc"), "ability": word(1, "WIS"),
                          "dc": number.unwrap_or(15)}),
        "attack" => json!({"type": name, "actor": word(0, "pc"), "target": word(1, "enemy")}),
        "damage" | "heal" => {
            json!({"type": name, "target": word(0, "enemy"), "amount": number.unwrap_or(0)})
        }
        "transfer" => {
            let item = if words.len() >= 3 {
                after(2)
            } else {
                number.map(|number| number.to_string()).unwrap_or_default()
            };
            json!({"type": name, "from": word(0, "pc"), "to": word(1, "npc"), "item": item})
        }
        "objective" => {
            let done = matches!(word(0, "").as_str(), "done" | "complete" | "closed");
            let (aim, status) = if done {
                (after(1), "complete")
            } else {
                (after(0), "in_progress")
            };
            json!({"type": name, "name": either(aim, "objective"), "status": status})
        }
        "move" => json!({"type": name, "location": either(after(0), "somewhere")}),
        "round" => json!({"type": "roll_round", "actor": word(0, "pc")}),
        "use" => {
            let target = after(2);
            json!({"type": "use_ability", "actor": "pc", "item": word(0, ""),
                   "ability": word(1, ""), "target": (!target.is_empty()).then_some(target)})
        }
        "take" | "read" => json!({"type": name, "actor": "pc", "item": after(0)}),
        "react" => json!({"type": name, "actor": "pc", "reaction": word(0, "")}),
        "resolve" => json!({"type": name, "actor": "pc"}),
        _ => json!({"type": name}),
    }
}

/// A sentence that puts something away which play did not.
fn pockets_something(sentence: &str) -> bool {
    let low = sentence.to_lowercase();
    let put_away = [
        "pocket",
        "pockets",
        "pocketed",
        "tuck",
        "tucks",
        "tucked",
        "stash",
        "stashes",
        "stashed",
        "into your coat",
        "into your pocket",
        "into your pack",
        "in your hand",
    ];
    if put_away.iter().any(|words| names_word(&low, words)) {
        return true;
    }
    ["slip", "slips", "slipped"].iter().any(|slip| {
        names_word(&low, slip)
            && low.match_indices(slip).any(|(at, _)| {
                let near: String = low[at + slip.len()..]
                    .chars()
                    .take_while(|ch| *ch != '\n')
                    .take(53)
                    .collect();
                names_word(&near, "into") || names_word(&near, "in")
            })
    })
}

fn sees_nothing(sentence: &str) -> bool {
    let low = sentence.to_lowercase();
    [
        "nothing else",
        "nothing stirs",
        "holds your gaze",
        "swallowed",
        "lost to the fog",
        "cannot see",
    ]
    .iter()
    .any(|words| low.contains(words))
}

pub(super) fn performed(result: &Value) -> bool {
    truthy(&result["perform"]) || text(&result["text"]).is_empty()
}

/// The narration without sentences that what happened has overtaken.
fn aligned(told: &str, results: &[Value]) -> String {
    let is = |kind: &str| results.iter().any(|row| row["kind"] == kind);
    let answered = results
        .iter()
        .any(|row| row["kind"] == "talk" && !performed(row));
    if is("depart") || is("remain") || answered {
        return String::new();
    }
    let kept: Vec<&str> = sentences(told)
        .into_iter()
        .filter(|sentence| !sentence.trim().is_empty())
        .filter(|sentence| !(is("glance") && sees_nothing(sentence)))
        .filter(|sentence| is("take") || !pockets_something(sentence))
        .collect();
    kept.join(" ").trim().to_string()
}

/// Whether a narration already covers what the scene itself says.
pub(super) fn covers(told: &str, scene: &str) -> bool {
    if told.is_empty() || scene.is_empty() {
        return false;
    }
    const PLAIN: &[&str] = &[
        "that", "this", "with", "from", "have", "will", "your", "were", "into", "onto", "then",
        "than", "them", "they", "what", "when", "where", "which", "while",
    ];
    let low = scene.to_lowercase();
    let words: Vec<&str> = low
        .split(|ch: char| !(ch.is_ascii_alphabetic() || ch == '\''))
        .filter(|word| word.len() >= 4 && !PLAIN.contains(word))
        .collect();
    if words.is_empty() {
        return told.chars().count() > 80;
    }
    let told = told.to_lowercase();
    let different: BTreeSet<&str> = words.iter().copied().collect();
    let hits = words.iter().filter(|word| told.contains(*word)).count();
    hits >= (different.len() / 4).clamp(2, 5)
}

pub(super) fn own_words(result: &Value) -> String {
    let keys = [
        "name",
        "description",
        "note",
        "text",
        "line",
        "woke",
        "effect",
        "clock",
    ];
    let words = keys.map(|key| text(&result[key]));
    let words: Vec<String> = words.into_iter().filter(|word| !word.is_empty()).collect();
    words.join("\n")
}

/// A line on its way: what was typed, what came of it, and what is left.
pub(super) struct Turn {
    pub typed: String,
    pub told: String,
    pub actions: Vec<Value>,
    pub results: Vec<Value>,
    pub refused: Vec<Value>,
    /// A player typed it, and their line is not in the transcript yet.
    pub by_player: bool,
    /// The look, or whether to move, was heard in the words and not proposed.
    pub looked: bool,
    pub moved: bool,
}

impl Desk {
    /// Something typed at the table. Only the GM's own narration gives commands.
    pub(crate) fn turn(&mut self, body: &Value) -> Done {
        let typed = text(&body["text"]);
        if typed.is_empty() {
            return self.no(400, "say what you do");
        }
        if typed.chars().count() > 4000 {
            return self.no(400, "that message is too long");
        }
        if self.narrated() {
            return self.narrated_turn(&typed);
        }
        let who = self.seat.clone();
        let narrates = self.gm && body["as"] == "gm";
        let argued = self.table.argued_in(&typed, &who);
        if !narrates && argued.is_none() {
            self.player_says(&typed);
            return Ok(());
        }
        let moves = self.table.debate_moves();
        let (mut told, mut actions) = commands(&typed, &moves);
        for action in &mut actions {
            if matches!(raw_text(&action["actor"]).as_str(), "" | "pc") && who != "pc" {
                action["actor"] = json!(who);
            }
        }
        if let Some(Said::Move(spec) | Said::Unfinished(spec)) = argued {
            // The line is the move, so it is not also read out.
            actions.push(spec);
            told.clear();
        }
        let turn = Turn {
            typed,
            told,
            actions: actions.clone(),
            results: Vec::new(),
            refused: Vec::new(),
            by_player: !self.gm,
            looked: false,
            moved: false,
        };
        let actions = self.table.debate_order(&actions);
        self.go_on(turn, actions)
    }

    fn player_says(&mut self, said: &str) {
        let who = self.seat.clone();
        let name = self.table.name(&who);
        self.say(json!({"role": "player", "text": said, "who": name, "seat": who}));
        self.table.utter("player", &name, said);
    }

    /// The roll that stopped a turn has fallen, so the rest of it is played.
    pub(crate) fn resume(&mut self, thrown: Value) -> Done {
        let held = self.memory["last_held_turn"].take();
        let tr = &held["tr"];
        let list = |key: &str| rows(&tr[key]).to_vec();
        let mut results = list("results");
        if let Some(waited) = results
            .iter_mut()
            .find(|row| row["status"] == "waiting_roll")
        {
            *waited = thrown;
        }
        let turn = Turn {
            typed: raw_text(&held["text"]),
            told: raw_text(&tr["narration"]),
            actions: list("actions"),
            results,
            refused: list("rejections"),
            by_player: false,
            looked: truthy(&tr["injected_look"]),
            moved: truthy(&tr["injected_move"]),
        };
        self.go_on(turn, list("remaining"))
    }

    pub(super) fn go_on(&mut self, mut turn: Turn, actions: Vec<Value>) -> Done {
        if self.play_on(&mut turn, &actions)? || (self.narrated() && self.follow_up(&mut turn)?) {
            return Ok(());
        }
        self.show_turn(&turn)
    }

    /// Play what a line asks for. Returns whether it stopped at a roll.
    pub(super) fn play_on(&mut self, turn: &mut Turn, actions: &[Value]) -> Result<bool, No> {
        for (at, spec) in actions.iter().enumerate() {
            let waits = self.pending()["kind"] == "waiting_roll";
            let done = match left_out(spec, self.table.pooled()) {
                Some(field) if !waits => refuse(format!("bad action: '{field}'")),
                _ => self.run(spec),
            };
            match done {
                Ok(done) => {
                    let waits = done["status"] == "waiting_roll";
                    turn.results.push(done);
                    turn.results.append(&mut self.omens_told());
                    if waits {
                        self.hold(turn, &actions[at + 1..]);
                        return Ok(true);
                    }
                }
                Err(refusal) if refusal.missing => return Err(refusal.into()),
                Err(Refusal { reason, told, .. }) => {
                    turn.refused
                        .push(json!({"action": spec, "reason": reason, "player": told}));
                }
            }
        }
        Ok(false)
    }

    fn hold(&mut self, turn: &Turn, remaining: &[Value]) {
        if turn.by_player {
            self.player_says(&turn.typed);
        }
        self.memory["last_held_turn"] = json!({
            "text": turn.typed,
            "tr": {
                "player_text": turn.typed, "narration": turn.told, "actions": turn.actions,
                "results": turn.results, "rejections": turn.refused, "remaining": remaining,
                "injected_look": turn.looked, "injected_move": turn.moved, "parked": true,
            },
            "decision": self.table.campaign["procedure_state"]["pending"]["decision"],
        });
        self.say(json!({
            "role": "system", "text": "Waiting for the roll",
            "meta": {"kind": "waiting_roll", "status": "waiting_roll"},
        }));
    }

    fn show_turn(&mut self, turn: &Turn) -> Done {
        let who = self.seat.clone();
        let mut told = aligned(&turn.told, &turn.results);
        let argued = |row: &Value| row["kind"] == "quorum_move" && row["ok"] != false;
        if turn.results.iter().any(argued) {
            // The move is the beat. What a scripted GM says to every line is not.
            told = told
                .replace(crate::table_ai::HOLDING, "")
                .trim()
                .to_string();
        }
        self.table.places_mentioned(&who, &told);
        if turn.by_player {
            self.player_says(&turn.typed);
        }
        let moved = |row: &Value| row["kind"] == "move";
        let stopped = turn
            .refused
            .iter()
            .any(|row| row["action"]["type"] == "move");
        if stopped && !turn.results.iter().any(moved) {
            told.clear();
        }
        if self.narrated() {
            told = self.tell_turn(turn, &told);
        } else if !told.is_empty() {
            self.say(json!({"role": "gm", "text": told}));
            self.table.utter("gm", "", &told);
        }
        for result in &turn.results {
            let result = &if result["kind"] == "kernel_action" {
                for_the_table(result)
            } else {
                result.clone()
            };
            self.show_gate(result);
            if result["kind"] == "check" && truthy(&result["result"]) {
                self.memory["last_check"] = result["result"].clone();
            }
            if result["kind"] == "roll_round" {
                self.memory["last_shown"] = result["shown"].clone();
            }
            match result["kind"].as_str() {
                Some("talk") => self.spoken(result),
                Some("read" | "move" | "examine" | "glance" | "look" | "omen" | "clock") => {
                    if result["kind"] == "omen" {
                        self.remember_omen(result);
                    }
                    self.show_scene(result, &told);
                }
                _ => {
                    if !line(result).is_empty() {
                        self.tell(result);
                    }
                    let clock = text(&result["clock"]);
                    if !clock.is_empty() && !covers(&told, &clock) {
                        self.speak(&json!({
                            "kind": "clock", "line": clock, "note": clock, "name": "the place",
                        }))?;
                    }
                }
            }
        }
        for refused in &turn.refused {
            let reason = raw_text(&refused["reason"]);
            // What a model made up, or copied from its prompt, is not play.
            if reason.starts_with("Unknown action type:")
                || (reason.contains('<') && reason.contains('>'))
                || reason.contains("Ways out")
            {
                continue;
            }
            self.say(json!({
                "role": "system", "text": refused["player"],
                "meta": {"kind": "rejection", "reason": reason},
            }));
        }
        self.memory["last_callout"] = self.callout(&turn.results);
        self.notice_said(&turn.results, &told);
        Ok(())
    }

    /// What the scene says about an action, under the GM's own line or after it.
    fn show_scene(&mut self, result: &Value, told: &str) {
        let covered = !told.is_empty()
            && (matches!(result["kind"].as_str(), Some("glance" | "look"))
                || covers(told, &own_words(result)));
        let said = line(result);
        if covered {
            let last = self.memory["transcript"]
                .as_array_mut()
                .into_iter()
                .flatten()
                .rev()
                .find(|row| row["role"] == "gm" && row.get("meta").is_none());
            if let Some(row) = last {
                row["meta"] = result.clone();
                with_page(row, result);
            }
        } else if !said.is_empty() || result["kind"] == "read" {
            let mut row = json!({"role": "gm", "text": said, "meta": result});
            with_page(&mut row, result);
            self.say(row);
        }
    }

    /// The last thing a player gained or lost in these results.
    fn callout(&self, results: &[Value]) -> Value {
        let mut out = Value::Null;
        let who = &self.seat;
        let named = |id: &Value| {
            let id = raw_text(id);
            self.table
                .by_id(&id)
                .map_or(id.clone(), |row| raw_text(&row["name"]))
        };
        for result in results {
            if result["kind"] == "talk" && truthy(&result["granted"]) {
                let item = either(
                    raw_text(&result["item"]),
                    self.item_name(&result["granted"]),
                );
                out = json!({"kind": "received", "item": item, "by": result["who"]});
            } else if result["kind"] == "take" && !truthy(&result["rejected"]) {
                let item = either(raw_text(&result["name"]), self.item_name(&result["item"]));
                out = json!({"kind": "received", "item": item});
            } else if result["kind"] == "transfer" && result["ok"] != false {
                let item = self.item_name(&result["item"]);
                let own = |id: &Value| *id == "pc" || *id == who.as_str();
                if own(&result["to"]) {
                    out = json!({"kind": "received", "item": item, "by": named(&result["from"])});
                } else if own(&result["from"]) {
                    out = json!({"kind": "lost", "item": item, "by": named(&result["to"])});
                }
            }
        }
        out
    }
}

/// Set a page that was read apart from the words around it.
pub(super) fn with_page(row: &mut Value, result: &Value) {
    let page = either(text(&result["text"]), text(&result["note"]));
    if result["kind"] != "read" || page.is_empty() {
        return;
    }
    let name = either(raw_text(&result["name"]), raw_text(&result["item"]));
    row["text"] = json!(super::speech::without_page(&raw_text(&row["text"]), &page));
    row["page"] = json!(page);
    row["page_name"] = json!(either(name.trim().to_string(), "Document"));
}

/// What a model's action has to name and does not. A model may leave anything out.
/// The game of pooled dice reads its own moves for itself.
fn left_out(spec: &Value, pooled: bool) -> Option<&'static str> {
    let named: &[&str] = match text(&spec["type"]).as_str() {
        "use_ability" | "equip" | "strike" | "improvise" if pooled => &[],
        "check" | "system_check" | "opposed" | "defence" => &["actor", "ability"],
        "attack" => &["actor", "target"],
        "use_ability" => &["actor", "item", "ability"],
        "equip" | "unequip" | "improvise" => &["item"],
        "strike" => &["target"],
        "damage" | "heal" => &["target", "amount"],
        "transfer" => &["from", "to", "item"],
        "move" | "force_exit" => &["location"],
        "objective" => &["name"],
        "fact" => &["text"],
        "condition" if truthy(&spec["add"]) || truthy(&spec["remove"]) => &["target"],
        _ => &[],
    };
    named
        .iter()
        .copied()
        .find(|field| spec.get(*field).is_none())
}
