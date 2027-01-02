//! The model a native table asks to narrate, and the turn that asks it.
//!
//! The settings come from Studio. They arrive in the environment, so the key is never on a command line, and
//! nothing here prints it. A table with no provider, or with `DM_TABLE_MANUAL`
//! set, is run by a person. The `scripted` provider answers without a model.

use std::sync::OnceLock;
use std::time::Duration;

use serde_json::{json, Value};

use crate::gm_context::{self, Outcome};
use crate::local_model;
use crate::native_host::NativeHost;
use crate::scenario_play::{self, Authority};
use crate::table_facts;
use crate::typed_line::{self, Choice};

const SCRIPTED: &str = "scripted";
/// How long a table waits for one reply.
const REPLY_LIMIT: Duration = Duration::from_secs(120);
/// The small model that decides what a line does at a routed table, when the
/// settings ask for one and name none. Studio does not ask for one by itself.
const DECIDER: &str = "hf.co/LiquidAI/LFM2.5-230M-GGUF:Q4_K_M";
/// What a scripted GM says to every line. What the line did is told by the table.
pub(crate) const HOLDING: &str =
    "The moment hangs. The group waits, and the world holds its breath.";
/// How many steps one typed line may ask for, such as going somewhere and then
/// asking something there.
const MOST_STEPS: usize = 3;
/// How many changes one reply may ask for.
const MOST_COMMANDS: usize = 8;

#[derive(Clone)]
pub struct TableAi {
    kind: &'static str,
    /// Empty when nobody named one, and the usual local model is asked.
    model: String,
    /// The usual local model, once one was found to be installed.
    usual: OnceLock<&'static str>,
    /// A second model, which decides what a line does.
    decider: Option<String>,
    base_url: String,
    key: String,
    /// Nobody chose this model by name, so a table without it is run by a person.
    optional: bool,
}

impl TableAi {
    pub fn from_env() -> Option<Self> {
        Self::from_settings(|name| std::env::var(name).ok())
    }

    pub fn from_settings(read: impl Fn(&str) -> Option<String>) -> Option<Self> {
        let set = |name: &str| read(name).filter(|value| !value.trim().is_empty());
        if set("DM_TABLE_MANUAL").is_some() {
            return None;
        }
        let first = |names: &[&str], fallback: &str| {
            names
                .iter()
                .find_map(|name| set(name))
                .unwrap_or_else(|| fallback.to_string())
        };
        let provider = set("DM_PROVIDER")?.to_ascii_lowercase();
        match provider.as_str() {
            // A routed table splits deciding from narrating.
            "ollama" | "local" | "auto" | "routed" | "split" => Some(Self {
                kind: "ollama",
                // `DM_MODEL` names one model for everything.
                model: first(&["DM_NARRATOR_MODEL", "DM_MODEL"], ""),
                usual: OnceLock::new(),
                decider: matches!(provider.as_str(), "routed" | "split")
                    .then(|| first(&["DM_DECIDER_MODEL"], DECIDER)),
                base_url: first(&["DM_OLLAMA_URL"], "http://localhost:11434"),
                key: String::new(),
                optional: provider == "auto",
            }),
            "openai" => Some(Self {
                kind: "openai",
                model: first(&["DM_OPENAI_MODEL"], "gpt-4o-mini"),
                usual: OnceLock::new(),
                decider: None,
                base_url: first(&["DM_OPENAI_URL"], "https://api.openai.com/v1"),
                key: first(&["DM_OPENAI_KEY"], ""),
                optional: false,
            }),
            "scripted" | "offline" => Some(Self {
                kind: SCRIPTED,
                model: String::new(),
                usual: OnceLock::new(),
                decider: None,
                base_url: String::new(),
                key: String::new(),
                optional: false,
            }),
            _ => None,
        }
    }

    /// False only for a model nobody chose that is not running.
    pub fn answers(&self) -> bool {
        !self.optional || crate::provider::provider_available(&self.base_url)
    }

    /// The model that narrates. Which usual one is installed is looked up until
    /// one is found, so Ollama may start after the table.
    fn narrator(&self) -> &str {
        if self.kind != "ollama" || !self.model.is_empty() {
            return &self.model;
        }
        if let Some(found) = self.usual.get() {
            return found;
        }
        let memory = local_model::memory_at(&self.base_url);
        let installed = crate::provider::installed_models(&self.base_url).unwrap_or_default();
        match local_model::usual(&installed, memory) {
            Some(found) => self.usual.get_or_init(|| found),
            None => local_model::wanted(memory),
        }
    }

    /// Free the memory of a local model that has grown too large. It is called
    /// when a turn is over, so that no reply waits for it.
    fn rest(&self) {
        if self.kind != "ollama" {
            return;
        }
        let memory = local_model::memory_at(&self.base_url);
        if let Some(limit) = local_model::limit(self.narrator(), memory) {
            crate::provider::unload_above(&self.base_url, self.narrator(), limit);
        }
    }

    /// What a built-in game is told about its GM.
    pub fn described(&self) -> Value {
        let routed = self.decider.is_some();
        json!({
            "name": if routed { "routed" } else { self.kind }, "model": self.narrator(),
            "routed": routed,
        })
    }

    /// One reply to what a built-in game asks. It borrows nothing, so that the
    /// table can stop waiting for it.
    pub fn telling(&self, question: &Value) -> impl FnOnce() -> Value + Send + 'static {
        let messages = question["messages"].as_array().cloned().unwrap_or_default();
        let narrator = self.request(&messages);
        let decider = self
            .decider
            .as_ref()
            .filter(|_| question["phase"] == "decide")
            .map(|model| {
                let mut request = narrator.clone();
                request["model"] = json!(model);
                request["format"] = json!("json");
                request
            });
        move || {
            let Some(decider) = decider else {
                return reply(&narrator);
            };
            let decided = crate::provider::http_chat(&decider);
            let empty = |key: &str| match &decided[key] {
                Value::String(text) => text.is_empty(),
                Value::Array(rows) => rows.is_empty(),
                other => other.is_null(),
            };
            if empty("error") && !(empty("actions") && empty("raw")) {
                return decided;
            }
            // The small model did not manage, so the narrator decides.
            let mut second = narrator;
            second["format"] = json!("json");
            crate::provider::http_chat(&second)
        }
    }

    fn request(&self, messages: &[Value]) -> Value {
        json!({
            "kind": self.kind,
            "model": self.narrator(),
            "base_url": self.base_url,
            "api_key": self.key,
            "messages": messages,
            "timeout": REPLY_LIMIT.as_secs(),
            "retries": 0,
        })
    }

    /// What a line is asked to mean, from the model that decides. A second
    /// request, to the narrator, follows when a small decider does not manage.
    fn deciding(&self, messages: &[Value], form: Value) -> impl FnOnce() -> Value + Send + 'static {
        let mut request = self.request(messages);
        request["format"] = form;
        request["temperature"] = json!(0.0);
        let decider = self.decider.as_ref().map(|model| {
            let mut request = request.clone();
            request["model"] = json!(model);
            request
        });
        move || {
            if let Some(decider) = decider {
                let decided = crate::provider::http_chat(&decider);
                let raw = decided["raw"].as_str().unwrap_or("");
                if decided["error"].is_null() && raw.contains('{') {
                    return decided;
                }
            }
            crate::provider::http_chat(&request)
        }
    }

    /// Whether a pick is what the player asked for. The narrator is asked, since
    /// a small decider agrees with nearly every pick of its own.
    fn checking(&self, messages: &[Value]) -> Value {
        let mut request = self.request(messages);
        request["format"] = typed_line::check_form();
        request["temperature"] = json!(0.0);
        request
    }

    /// What to tell the table when a reply did not come. The provider's own
    /// message can quote the request, so it is not passed on.
    fn unavailable(&self) -> String {
        let model = self.narrator();
        let missing = self.kind == "ollama"
            && crate::provider::installed_models(&self.base_url)
                .is_some_and(|installed| !local_model::has(&installed, model));
        if missing {
            return format!(
                "{model} isn't installed in Ollama, so nothing was narrated. Your line is saved. Install {model}, or pick another model on Studio's Account page, then try again."
            );
        }
        format!(
            "{} did not answer, so nothing was narrated. Your line is saved. Check the model in Studio's settings, then try again.",
            model
        )
    }
}

/// One reply to a request, from the model it names or from the script.
fn reply(request: &Value) -> Value {
    if request["kind"] == SCRIPTED {
        return json!({"narration": HOLDING, "actions": [], "raw": "", "error": null});
    }
    crate::provider::http_chat(request)
}

/// How a player's line ended.
pub enum Turn {
    /// The line is saved, and so is the reply when a model runs this table.
    Done,
    /// The GM is still answering an earlier line. Nothing was saved.
    Busy,
    /// The table did not take the line. Nothing was saved.
    Refused(String),
    /// Someone stopped the GM. The line is saved and nothing was narrated.
    Stopped,
    /// The line is saved and there is no reply.
    Unanswered(String),
}

/// Say one line at a table. The state is not held while the model writes, so
/// the other seats go on playing, and the reply is checked against the table as
/// it stands when it arrives.
pub fn turn(
    host: &NativeHost,
    connection_id: &str,
    connection_token: &str,
    seat: &str,
    line: &str,
) -> Turn {
    let model = host.table_ai();
    let _pending = match model.map(|_| host.begin_turn()) {
        Some(None) => return Turn::Busy,
        Some(guard) => guard,
        None => None,
    };
    let _rest = model.map(Resting);
    let before = host.table();
    let mut spoken = transcript(&before);
    // The desk puts an unanswered line back in the box, so the same words sent
    // again are that line, not a second one.
    let again = model.is_some()
        && spoken.last().is_some_and(|row| {
            row.get("text").and_then(Value::as_str) == Some(line)
                && row.get("connection_id").and_then(Value::as_str) == Some(connection_id)
                && row.get("role").is_none()
        });
    if again {
        spoken.pop();
    } else {
        let noted = host.client_request(json!({
            "op": "transcript",
            "connection_id": connection_id,
            "connection_token": connection_token,
            "text": line,
        }));
        if let Err(message) = accepted(noted) {
            return Turn::Refused(message);
        }
    }
    let Some(model) = model.filter(|model| model.answers()) else {
        return Turn::Done;
    };
    let said_by = Speaker {
        connection_id,
        connection_token,
        seat,
        line,
    };
    let (person, outcome) = match play_line(host, model, &said_by) {
        Ok(played) => played,
        Err(turn) => return turn,
    };
    // What was played stands, whatever becomes of the words about it.
    let played = !outcome.played.is_empty();
    let unanswered = |message: String| {
        if !played {
            return Turn::Unanswered(message);
        }
        let note = format!("{message} What you did was played.");
        match say_as_table(host, connection_id, &note) {
            Ok(()) => Turn::Done,
            Err(message) => Turn::Unanswered(message),
        }
    };
    let now = host.world();
    let prompt =
        gm_context::prompt_to(&now, &spoken, seat, line, person.as_deref(), Some(&outcome));
    let mut messages = prompt.messages.clone();
    let told: Vec<&str> = spoken
        .iter()
        .rev()
        .filter(|row| row["role"] == "gm")
        .filter_map(|row| row["text"].as_str())
        .take(6)
        .collect();
    // Someone who asks to hear it again is not told that it was said.
    let recalls = typed_line::asks_to_hear_again(line);
    let read: &[String] = if recalls { &[] } else { &outcome.read };
    // What the first try would have said again. It is read out after all when the
    // second try has nothing better: a repeat may be the right answer.
    let mut repeat = String::new();
    for again in [false, true] {
        let request = model.request(&messages);
        let Some(reply) = host.wait_for_reply(seat, move || reply(&request)) else {
            return Turn::Stopped;
        };
        let proposal = gm_context::proposal(&host.world(), &reply);
        if proposal.error.is_some() {
            return unanswered(model.unavailable());
        }
        let narrator = match Narrator::join(host) {
            Ok(narrator) => narrator,
            Err(message) => return unanswered(message),
        };
        let asked_to_move = !played
            && reply
                .get("actions")
                .and_then(Value::as_array)
                .is_some_and(|rows| rows.iter().any(is_move));
        // A line the table has played is not played a second time.
        let commands: Vec<Value> = proposal
            .commands
            .into_iter()
            .filter(|command| !(played && is_move(command)))
            .take(MOST_COMMANDS)
            .collect();
        if asked_to_move && !would_move(host.world().campaign, &commands) {
            // The prose describes an arrival that cannot happen, so it is not read
            // out, and nothing else it proposed changes unseen.
            return Turn::Unanswered(
                "The GM described a move this table does not allow. Nobody moved, nothing else changed, and your line is saved.".into(),
            );
        }
        let mut moved = false;
        for command in commands {
            let moves = is_move(&command);
            moved |= narrator.change(command).is_ok() && moves;
        }
        if asked_to_move && !moved {
            // Another seat changed the table while these were being applied.
            return Turn::Unanswered(
                "The table changed before the GM's move. Nobody moved, and your line is saved."
                    .into(),
            );
        }
        // The words are checked after the changes, since a move can teach a name.
        let now = host.world();
        let words = gm_context::proposal(&now, &reply).narration;
        let raw = reply["narration"].as_str().unwrap_or("");
        let words = if model.kind == SCRIPTED {
            words
        } else {
            gm_context::grounded(&now, &spoken, line, raw, person.as_deref(), &prompt, read)
        };
        // A small model can send an earlier reply again, word for word.
        // What was played has to be told even so, unless the author's words did.
        let same = !recalls && told.contains(&words.as_str());
        let speech = !recalls && says_again(&words, &told);
        let free = !moved && outcome.read.is_empty();
        let parrots = !again && model.kind != SCRIPTED && ((same && !played) || (speech && free));
        let old = words.is_empty() || same || speech;
        let words = if again && old && !repeat.is_empty() {
            std::mem::take(&mut repeat)
        } else {
            words
        };
        if !words.is_empty() && !parrots {
            return match narrator.say(&words) {
                Ok(()) => Turn::Done,
                Err(message) => Turn::Unanswered(message),
            };
        }
        // The party arrived, or the author's own words have answered already.
        if moved || !outcome.read.is_empty() {
            return Turn::Done;
        }
        if !again {
            messages.push(json!({"role": "assistant", "content": raw}));
            let why = match (parrots, same) {
                (true, true) => SAME,
                (true, false) => SPEECH,
                _ => AGAIN,
            };
            messages.push(json!({"role": "user", "content": why}));
            repeat = words;
        }
    }
    unanswered(
        "The reply had nothing the table may hear, so it was not read out. Your line is saved. Try again."
            .into(),
    )
}

/// What the model is told when none of its reply could be read out.
const AGAIN: &str = "[That reply told things that are not in GAME STATE, or spoke for someone who may not speak now, so it was not read out. Answer the player again, shorter, and only with what GAME STATE holds.]";

const SAME: &str = "[You have said that already, word for word, so it was not read out. Answer what the player has just said.]";

const SPEECH: &str = "[A speech in that reply was given before, word for word, so it was not read out. Answer again, with other words for what is said, or with no speech at all.]";

/// Whether a reply has somebody give a speech that an earlier one held. A few
/// words, such as "Stay back!", may well be said twice.
fn says_again(words: &str, told: &[&str]) -> bool {
    let even = words.replace(['“', '”'], "\"");
    let mut speeches = even.split('"').skip(1).step_by(2);
    speeches.any(|speech| {
        speech.split_whitespace().count() > 4
            && told
                .iter()
                .any(|old| old.replace(['“', '”'], "\"").contains(speech.trim()))
    })
}

/// Lets the model rest when a turn ends, however it ends.
pub(crate) struct Resting<'a>(pub(crate) &'a TableAi);

impl Drop for Resting<'_> {
    fn drop(&mut self) {
        self.0.rest();
    }
}

/// Who said a line, and the words.
struct Speaker<'a> {
    connection_id: &'a str,
    connection_token: &'a str,
    seat: &'a str,
    line: &'a str,
}

/// Play what a line asks for, step by step, as presses of the seat that said
/// it. Returns whom the player speaks to, and what came of the line.
fn play_line(
    host: &NativeHost,
    model: &TableAi,
    said: &Speaker,
) -> Result<(Option<String>, Outcome), Turn> {
    let mut outcome = Outcome::default();
    let mut person = None;
    if model.kind == SCRIPTED {
        return Ok((person, outcome));
    }
    // What these words have played, by the number it was offered under.
    let mut tried: Vec<(usize, Choice)> = Vec::new();
    // One line does not go somewhere and come straight back.
    let mut been: Vec<Value> = Vec::new();
    // The one pick a second look turned down. The model is asked once more
    // without it, since the right choice may be beside it.
    let mut misread: Option<Value> = None;
    for _ in 0..MOST_STEPS {
        let world = host.world();
        let now = &world.campaign;
        let mut choices = typed_line::choices(&world, said.seat, said.line);
        // A step already taken keeps its number, so that a model which gives the
        // same answer twice does not press whatever has moved up in its place.
        been.push(now["current_location"].clone());
        choices.retain(|choice| {
            Some(&choice.command) != misread.as_ref()
                && !tried.iter().any(|(_, done)| done.command == choice.command)
                && !(typed_line::is_way(choice) && been.contains(&choice.command["location"]))
        });
        for (at, done) in &tried {
            choices.insert((*at).min(choices.len()), done.clone());
        }
        let people = typed_line::people(&world.graph);
        let everyone = typed_line::everyone(&world.graph);
        if choices.is_empty() && people.is_empty() {
            break;
        }
        let last = typed_line::last_spoken_to(now);
        let messages = typed_line::question(
            now,
            said.seat,
            said.line,
            &choices,
            &people,
            last.as_deref(),
            &outcome.played,
        );
        let ask = model.deciding(&messages, typed_line::form(choices.len(), people.len()));
        let reply = host.wait_for_reply(said.seat, ask).ok_or(Turn::Stopped)?;
        if !reply["error"].is_null() {
            if outcome.played.is_empty() {
                return Err(Turn::Unanswered(model.unavailable()));
            }
            break;
        }
        let raw = reply["raw"].as_str().unwrap_or("");
        let reading = typed_line::reading(raw, choices.len(), &people);
        // A name in the line is surer than the model's own count.
        person = typed_line::addressed(&people, said.line)
            .or(reading.to)
            .or_else(|| typed_line::you(now, &people, said.line))
            .filter(|_| {
                !typed_line::asks_how_it_stands(said.line)
                    || typed_line::called(&people, said.line).is_some()
            });
        let done: Vec<&Choice> = tried.iter().map(|(_, done)| done).collect();
        let mut picked = reading.choice;
        // The words name another thing than the pick strikes with.
        let named =
            picked.and_then(|at| typed_line::with_the_thing_named(now, said.line, at, &choices));
        picked = named.or(picked);
        if let Some(choice) = picked.map(|at| &choices[at]) {
            let known = choice.blocked == typed_line::DONE
                || typed_line::asks_another(said.line, choice)
                || typed_line::leaves_unasked(now, &everyone, said.line, choice);
            // Taking a thing in hand strikes nobody, so it needs no second look.
            let in_hand = named.is_some() && !choice.command["target"].is_string();
            let mut meant = !known && (in_hand || typed_line::plainly(said.line, choice, &done));
            // A second look, so that no press comes of a misread line. A later
            // step that goes somewhere has to be in the words themselves.
            // A second guess, after one was turned down, is more often wrong. It
            // may not spend a person's topic on a check alone.
            let guess = misread.is_some() && typed_line::is_topic(now, choice);
            if !(known || meant || guess || (typed_line::is_way(choice) && !done.is_empty())) {
                let look = typed_line::check(said.line, choice);
                let check = model.checking(&look);
                let ask = move || crate::provider::http_chat(&check);
                let reply = host.wait_for_reply(said.seat, ask).ok_or(Turn::Stopped)?;
                meant = typed_line::agreed(reply["raw"].as_str().unwrap_or(""));
            }
            picked = picked.filter(|_| meant);
        }
        let picked = picked.or_else(|| {
            let first = done.is_empty();
            first
                .then(|| typed_line::named_outright(said.line, &choices))?
                .filter(|at| !typed_line::leaves_unasked(now, &everyone, said.line, &choices[*at]))
        });
        if let (None, None, Some(at)) = (picked, &misread, reading.choice) {
            if done.is_empty() {
                misread = Some(choices[at].command.clone());
                continue;
            }
        }
        let Some((at, choice)) = picked.map(|at| (at, choices[at].clone())) else {
            break;
        };
        let refused = |why: &str| Some(format!("{}. {why}.", choice.label));
        if !choice.blocked.is_empty() {
            // After a step that was played, only what the words name was tried.
            if done.is_empty() || typed_line::plainly(said.line, &choice, &done) {
                outcome.refused = refused(&choice.blocked);
            }
            break;
        }
        let done = Choice {
            blocked: typed_line::DONE.into(),
            ..choice.clone()
        };
        let place = tried.partition_point(|(other, _)| *other < at);
        tried.insert(place, (at, done));
        let mut command = choice.command.clone();
        command["id"] = json!(crate::native_desk::fresh_id("cmd"));
        let deeds = table_facts::lately(now).count();
        let last_deed = table_facts::lately(now).last().cloned();
        let pressed = accepted(host.client_request(json!({
            "op": choice.op,
            "connection_id": said.connection_id,
            "connection_token": said.connection_token,
            "command": command,
            "typed": true,
        })));
        if let Err(why) = pressed {
            outcome.refused = refused(&why);
            break;
        }
        let after = host.world().campaign;
        let mut told = false;
        for entry in table_facts::newer(&after, deeds, last_deed.as_ref()) {
            outcome.played.push(table_facts::happened(entry));
            outcome.read.extend(table_facts::said(entry));
            told = true;
            let with = entry["with"].as_str().unwrap_or("");
            if !with.is_empty() {
                person = Some(with.to_string());
            }
        }
        if !told {
            outcome.played.push(format!("{}.", choice.label));
        }
        if scenario_play::over(&after) {
            break;
        }
    }
    Ok((person, outcome))
}

/// Whether one of these commands moves the party, each played on what the ones
/// before it leave. The table itself is not touched.
fn would_move(mut campaign: Value, commands: &[Value]) -> bool {
    let mut moved = false;
    for command in commands {
        if let Ok(next) = scenario_play::apply(&campaign, command, Authority::Ai) {
            moved |= is_move(command);
            campaign = next;
        }
    }
    moved
}

fn is_move(row: &Value) -> bool {
    row.get("type").and_then(Value::as_str) == Some("move")
}

/// Add a line in the GM's voice. Only the host can: a client's `role` is
/// dropped before its request is read.
pub fn narrate(host: &NativeHost, connection_id: &str, words: &str) -> Result<(), String> {
    accepted(host.request(json!({
        "op": "transcript",
        "connection_id": connection_id,
        "role": "gm",
        "text": words,
    })))
}

/// Add a note from the table itself.
fn say_as_table(host: &NativeHost, connection_id: &str, words: &str) -> Result<(), String> {
    accepted(host.request(json!({
        "op": "transcript",
        "connection_id": connection_id,
        "role": "system",
        "text": words,
    })))
}

/// Run `then` on a connection the host opens for itself and closes after.
pub fn hosted<T>(
    host: &NativeHost,
    then: impl FnOnce(&str, &str) -> Result<T, String>,
) -> Result<T, String> {
    let own = Narrator::join(host)?;
    then(&own.connection_id, &own.connection_token)
}

/// The host's own connection for one reply. It leaves the table when dropped.
struct Narrator<'a> {
    host: &'a NativeHost,
    connection_id: String,
    connection_token: String,
}

impl<'a> Narrator<'a> {
    fn join(host: &'a NativeHost) -> Result<Self, String> {
        let mut narrator = Self {
            host,
            connection_id: crate::native_desk::fresh_id("table-ai"),
            connection_token: String::new(),
        };
        let joined = host.request(json!({
            "op": "authenticate",
            "connection_id": narrator.connection_id,
            "token": host.host_token(),
        }))?;
        if let Some(token) = joined.get("connection_token").and_then(Value::as_str) {
            narrator.connection_token = token.into();
        }
        accepted(Ok(joined))?;
        accepted(host.request(json!({
            "op": "attach",
            "connection_id": narrator.connection_id,
            "campaign_id": host.campaign_id,
        })))?;
        Ok(narrator)
    }

    fn change(&self, mut command: Value) -> Result<(), String> {
        command["id"] = json!(crate::native_desk::fresh_id("cmd"));
        accepted(self.host.request(json!({
            "op": "scenario",
            "connection_id": self.connection_id,
            "command": command,
        })))
    }

    fn say(&self, words: &str) -> Result<(), String> {
        narrate(self.host, &self.connection_id, words)
    }
}

impl Drop for Narrator<'_> {
    fn drop(&mut self) {
        let _ = self.host.request(json!({
            "op": "detach",
            "connection_id": self.connection_id,
        }));
    }
}

fn accepted(reply: Result<Value, String>) -> Result<(), String> {
    let reply = reply?;
    if reply.get("ok") == Some(&json!(true)) {
        return Ok(());
    }
    Err(reply
        .get("message")
        .and_then(Value::as_str)
        .unwrap_or("the table refused that line")
        .to_string())
}

fn transcript(snapshot: &Value) -> Vec<Value> {
    snapshot
        .get("transcript")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(rows: &'static [(&str, &str)]) -> impl Fn(&str) -> Option<String> {
        move |name| {
            rows.iter()
                .find(|(key, _)| *key == name)
                .map(|(_, value)| value.to_string())
        }
    }

    #[test]
    fn a_table_asks_the_model_studio_chose() {
        let api = TableAi::from_settings(read(&[
            ("DM_PROVIDER", "openai"),
            ("DM_OPENAI_MODEL", "house-model"),
            ("DM_OPENAI_URL", "http://models.test/v1"),
            ("DM_OPENAI_KEY", "k"),
        ]))
        .unwrap();
        assert_eq!(
            (api.kind, api.model.as_str(), api.base_url.as_str()),
            ("openai", "house-model", "http://models.test/v1")
        );
        let routed = TableAi::from_settings(read(&[
            ("DM_PROVIDER", "routed"),
            ("DM_NARRATOR_MODEL", "teller"),
            ("DM_DECIDER_MODEL", "judge"),
        ]))
        .unwrap();
        assert_eq!((routed.kind, routed.model.as_str()), ("ollama", "teller"));
        assert_eq!(routed.decider.as_deref(), Some("judge"));
        // The decider does not judge its own picks.
        assert_eq!(routed.checking(&[])["model"], "teller");
    }

    /// An Ollama that lists these models and answers nothing else.
    fn listing(names: &[&str]) -> String {
        use std::io::{Read, Write};
        let rows: Vec<Value> = names.iter().map(|name| json!({"name": name})).collect();
        let body = json!({"models": rows}).to_string();
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}", server.local_addr().unwrap());
        std::thread::spawn(move || {
            for stream in server.incoming() {
                let mut stream = stream.unwrap();
                let _ = stream.read(&mut [0; 2048]);
                let size = body.len();
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Length: {size}\r\nConnection: close\r\n\r\n{body}"
                );
            }
        });
        url
    }

    #[test]
    fn a_table_nobody_chose_a_model_for_asks_one_that_is_installed() {
        let at = |url: &str, model: &str| {
            let set = |name: &str| match name {
                "DM_PROVIDER" => Some("ollama".to_string()),
                "DM_OLLAMA_URL" => Some(url.to_string()),
                "DM_MODEL" => Some(model.to_string()),
                _ => None,
            };
            TableAi::from_settings(set).unwrap()
        };
        let url = listing(&["nuextract3:latest", "qwen3:14b"]);
        assert_eq!(at(&url, "").narrator(), "qwen3:14b");
        // A model someone chose is never swapped for another.
        let chosen = at(&url, "house:1b");
        assert_eq!(chosen.narrator(), "house:1b");
        let told = chosen.unavailable();
        assert!(told.starts_with("house:1b isn't installed"), "{told}");
        let none = at(&listing(&["nuextract3:latest"]), "");
        let told = none.unavailable();
        assert!(told.contains("isn't installed in Ollama"), "{told}");
        // With nothing listening, it is the model that did not answer.
        let told = at("http://127.0.0.1:9", "").unavailable();
        assert!(told.contains("did not answer"), "{told}");
    }

    #[test]
    fn a_person_runs_a_table_with_no_model() {
        assert!(TableAi::from_settings(read(&[])).is_none());
        assert!(TableAi::from_settings(read(&[
            ("DM_PROVIDER", "ollama"),
            ("DM_TABLE_MANUAL", "1")
        ]))
        .is_none());
    }

    #[test]
    fn a_scripted_gm_answers_without_a_model() {
        let gm = TableAi::from_settings(read(&[("DM_PROVIDER", "scripted")])).unwrap();
        assert!(gm.answers());
        assert_eq!(gm.described()["name"], "scripted");
        let told = gm.telling(&json!({"messages": [], "phase": "decide"}))();
        assert_eq!(told["narration"], HOLDING);
        assert_eq!(told["actions"], json!([]));
    }
}
