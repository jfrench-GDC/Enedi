//! AI provider adapters and the fenced-JSON action protocol.
//!
//! A model may propose narration and a list of engine actions. This module
//! parses that proposal. It never writes campaign state. The session still
//! sends every action through the engine, and a refused action leaves the
//! campaign unchanged.
//!
//! Scripted and offline providers need no model. A missing local server
//! degrades to the scripted provider when `auto_local` is set. A cancelled
//! or failed call returns an error and no actions.

use serde_json::{json, Map, Value};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

/// Action types the Keeper may emit. A missing or unknown type is not an action.
pub const KNOWN_ACTION_TYPES: &[&str] = &[
    "roll",
    "check",
    "opposed",
    "attack",
    "defence",
    "damage_bonus",
    "insanity",
    "skill_tick",
    "chase",
    "stress",
    "absorb",
    "consequence",
    "concede",
    "taken_out",
    "aspects",
    "damage",
    "heal",
    "roll_round",
    "use_ability",
    "depart",
    "remain",
    "look",
    "glance",
    "study",
    "recall",
    "examine",
    "read",
    "talk",
    "take",
    "set_dice",
    "accept_dice",
    "react",
    "resolve",
    "transfer",
    "objective",
    "move",
    "force_exit",
    "condition",
    "fact",
    "spend_face",
    "quilp_bargain",
    "extinguish",
    "relight",
    "advance_turn",
    "propose",
    "challenge",
    "cite",
    "revise",
    "retrieve",
    "seal",
    "pass",
];

static CANCELLED: AtomicBool = AtomicBool::new(false);
static CANCEL_SEQ: AtomicU64 = AtomicU64::new(0);

pub fn request_cancel() {
    CANCEL_SEQ.fetch_add(1, Ordering::SeqCst);
    CANCELLED.store(true, Ordering::SeqCst);
}

pub fn clear_cancel() {
    CANCELLED.store(false, Ordering::SeqCst);
}

pub fn is_cancelled() -> bool {
    CANCELLED.load(Ordering::SeqCst)
}

fn cancel_seq() -> u64 {
    CANCEL_SEQ.load(Ordering::SeqCst)
}

fn cancelled_since(seq: u64) -> bool {
    is_cancelled() || cancel_seq() != seq
}

pub fn known_action(kind: &str) -> bool {
    KNOWN_ACTION_TYPES.contains(&kind)
}

/// Keep only actions the engine can be asked to run. Provider output is a
/// proposal. Direct state fields are not actions.
pub fn gate_actions(actions: &[Value]) -> Vec<Value> {
    actions
        .iter()
        .filter_map(|action| {
            let obj = action.as_object()?;
            let kind = obj.get("type")?.as_str()?;
            if !known_action(kind) {
                return None;
            }
            if obj.contains_key("campaign")
                || obj.contains_key("state")
                || obj.contains_key("hp_set")
                || obj.get("authoritative") == Some(&Value::Bool(true))
            {
                return None;
            }
            Some(action.clone())
        })
        .collect()
}

pub fn parse_actions(text: &str) -> (String, Vec<Value>) {
    let raw = text;
    let (actions, cut) = extract_actions(raw);
    let body = match cut {
        Some(index) => &raw[..index],
        None => raw,
    };
    (clean_gm_text(body), gate_actions(&actions))
}

pub fn clean_gm_text(text: &str) -> String {
    let mut body = strip_think(text);
    body = remove_action_blobs(&body);
    body = strip_emphasis(&body);
    let mut cleaned = String::new();
    for line in body.split('\n') {
        cleaned.push_str(line.trim_end_matches([' ', '\t']));
        cleaned.push('\n');
    }
    while cleaned.contains("\n\n\n") {
        cleaned = cleaned.replace("\n\n\n", "\n\n");
    }
    cleaned.trim().to_string()
}

pub fn player_wants_to_look(text: &str) -> bool {
    has_intent(
        text,
        &[
            "look",
            "looking",
            "looked",
            "peer",
            "peering",
            "peered",
            "squint",
            "squinting",
            "squinted",
            "scan",
            "scanning",
            "scanned",
            "gaze",
            "gazing",
            "gazed",
            "stare",
            "staring",
            "stared",
            "search",
            "searching",
            "searched",
        ],
    )
}

pub fn player_wants_to_glance(text: &str) -> bool {
    has_intent(text, &["look around", "look about", "see what"])
        || has_intent(text, &["glance", "glanced", "glances", "glancing"])
}

pub fn player_wants_to_search(text: &str) -> bool {
    has_intent(
        text,
        &[
            "search",
            "searching",
            "searched",
            "harder",
            "carefully",
            "hidden",
            "peer",
            "peering",
            "peered",
            "squint",
            "squinting",
            "squinted",
        ],
    ) || has_intent(text, &["into the fog", "make out"])
}

pub fn player_wants_to_take(text: &str) -> bool {
    has_intent(
        text,
        &[
            "take", "takes", "taking", "took", "grab", "grabs", "grabbing", "grabbed", "pick",
            "pocket", "snatch", "seize",
        ],
    ) || has_intent(text, &["pick up"])
}

pub fn player_wants_to_move(text: &str) -> bool {
    has_intent(
        text,
        &[
            "go",
            "goes",
            "going",
            "got",
            "move",
            "moves",
            "moved",
            "moving",
            "walk",
            "walks",
            "walked",
            "walking",
            "head",
            "heads",
            "headed",
            "heading",
            "enter",
            "enters",
            "entered",
            "entering",
            "approach",
            "approaches",
            "approached",
            "approaching",
            "climb",
            "climbs",
            "climbed",
            "climbing",
            "descend",
            "descends",
            "descended",
            "descending",
            "return",
            "returns",
            "returned",
            "returning",
            "come",
            "comes",
            "coming",
            "step",
            "steps",
            "stepped",
            "stepping",
            "cross",
            "crosses",
            "crossed",
            "crossing",
            "leave",
            "venture",
            "ventures",
            "ventured",
            "venturing",
            "sneak",
            "sneaks",
            "sneaked",
            "sneaking",
            "travel",
            "travels",
            "traveled",
            "traveling",
            "journey",
            "journeys",
            "journeyed",
            "journeying",
            "proceed",
            "proceeds",
            "proceeded",
            "proceeding",
            "advance",
            "advances",
            "advanced",
            "advancing",
            "upstairs",
            "downstairs",
            "toward",
            "towards",
        ],
    ) || has_intent(
        text,
        &[
            "make my way",
            "make for",
            "go back",
            "return to",
            "back to",
            "over to",
        ],
    )
}

/// Whether the words only look, read, study, talk or wait, and go nowhere. A line
/// that says neither is left to the model to read.
pub fn player_stays_put(text: &str) -> bool {
    const STAYING: &[&str] = &[
        "read",
        "reads",
        "reading",
        "study",
        "studies",
        "studying",
        "examine",
        "examines",
        "examining",
        "inspect",
        "inspects",
        "inspecting",
        "listen",
        "listens",
        "listening",
        "wait",
        "waits",
        "waiting",
        "stay",
        "stays",
        "staying",
        "ask",
        "asks",
        "asking",
        "tell",
        "tells",
        "say",
        "says",
        "speak",
        "talk",
        "greet",
        "thank",
    ];
    const SETTING_OFF: &[&str] = &[
        "run",
        "runs",
        "running",
        "ran",
        "rush",
        "hurry",
        "dash",
        "sprint",
        "race",
        "flee",
        "fleeing",
        "escape",
        "follow",
        "follows",
        "following",
        "chase",
        "exit",
        "jump",
        "leap",
        "crawl",
        "swim",
        "row",
        "sail",
        "ride",
        "drive",
        "slip",
        "squeeze",
        "shoulder",
        "force",
        "break",
        "smash",
        "kick",
        "push",
        "wander",
        "stroll",
        "march",
        "explore",
        "exploring",
        "visit",
        "depart",
        "aboard",
        "onward",
        "onwards",
        "away",
        "continue",
        "carry on",
        "set off",
        "set out",
        "cast off",
        "out of here",
        "get out",
        "get to",
        "take me",
        "take us",
        "lead me",
        "lead us",
        "bring me",
        "bring us",
        "lead the way",
    ];
    let still = player_wants_to_look(text)
        || player_wants_to_glance(text)
        || player_wants_to_search(text)
        || has_intent(text, STAYING);
    still && !player_wants_to_move(text) && !has_intent(text, SETTING_OFF)
}

pub fn text_names_item(text: &str, item_id: &str, item_name: &str) -> bool {
    let low = text.to_ascii_lowercase();
    if low.is_empty() {
        return false;
    }
    let ident = item_id.replace('-', " ").trim().to_ascii_lowercase();
    if !ident.is_empty() && low.contains(&ident) {
        return true;
    }
    for word in item_name
        .to_ascii_lowercase()
        .split(|c: char| !c.is_ascii_alphanumeric())
    {
        if word.len() >= 4 && has_intent(text, &[word]) {
            return true;
        }
    }
    false
}

/// How much of what was said and done goes with a line.
pub(crate) const HISTORY: usize = 8;

/// Assemble the GM prompt from authoritative context. History is already
/// grounded by the caller. This function does not invent a fact.
pub fn assemble_messages(
    system: &str,
    context: &str,
    history: &[Value],
    player_text: &str,
    phase: &str,
    decision_system: &str,
) -> Vec<Value> {
    let mut msgs = Vec::new();
    if phase == "decide" && !decision_system.is_empty() {
        msgs.push(json!({
            "role": "system",
            "content": format!("{decision_system}\n\nGAME STATE\n{context}"),
        }));
        let window = history.len().saturating_sub(3);
        for item in &history[window..] {
            msgs.push(item.clone());
        }
    } else {
        msgs.push(json!({"role": "system", "content": system}));
        msgs.push(json!({
            "role": "system",
            "content": format!("GAME STATE\n{context}"),
        }));
        let window = history.len().saturating_sub(HISTORY);
        for item in &history[window..] {
            msgs.push(item.clone());
        }
    }
    msgs.push(json!({"role": "user", "content": player_text}));
    msgs
}

/// Drop sentences that name a forbidden phrase. Speech and narration share
/// this ceiling. The function does not add a fact.
///
/// A phrase matches on word boundaries. Spaces and hyphens inside the phrase
/// are interchangeable, so `harbour-chart` and `Harbour Chart` are the same
/// name. A single ordinary word such as `iron` is not banned by this matcher
/// unless the caller listed that exact phrase.
pub fn ground_speech(text: &str, forbidden: &[String]) -> String {
    if text.trim().is_empty() {
        return text.to_string();
    }
    let phrases: Vec<String> = forbidden
        .iter()
        .map(|phrase| phrase.trim().to_string())
        .filter(|phrase| !phrase.is_empty())
        .collect();
    let mut out_lines = Vec::new();
    for line in text.split('\n') {
        let mut kept = Vec::new();
        for sentence in split_sentences(line) {
            if sentence.trim().is_empty() {
                continue;
            }
            if phrases
                .iter()
                .any(|phrase| phrase_in_sentence(&sentence, phrase))
            {
                continue;
            }
            kept.push(sentence);
        }
        let joined = kept.join("");
        let collapsed = collapse_spaces(&joined);
        out_lines.push(collapsed.trim().to_string());
    }
    let mut text = out_lines.join("\n");
    while text.contains("\n\n\n") {
        text = text.replace("\n\n\n", "\n\n");
    }
    text.trim().to_string()
}

fn collapse_spaces(text: &str) -> String {
    let mut out = String::new();
    let mut gap = 0;
    for ch in text.chars() {
        if ch == ' ' || ch == '\t' {
            gap += 1;
            continue;
        }
        if gap > 0 {
            out.push(' ');
            gap = 0;
        }
        out.push(ch);
    }
    out
}

fn phrase_parts(phrase: &str) -> Vec<String> {
    phrase
        .to_ascii_lowercase()
        .split(|c: char| c.is_whitespace() || c == '-')
        .filter(|part| !part.is_empty())
        .map(|part| part.to_string())
        .collect()
}

pub(crate) fn phrase_in_sentence(sentence: &str, phrase: &str) -> bool {
    let parts = phrase_parts(phrase);
    if parts.is_empty() {
        return false;
    }
    let hay = sentence.to_ascii_lowercase();
    let bytes = hay.as_bytes();
    let mut start = 0;
    while start < hay.len() {
        if !hay.is_char_boundary(start) {
            start += 1;
            continue;
        }
        if let Some(end) = match_phrase_at(&hay, start, &parts) {
            let before = start == 0 || !bytes[start - 1].is_ascii_alphanumeric();
            let after = end == hay.len() || !bytes[end].is_ascii_alphanumeric();
            if before && after {
                return true;
            }
        }
        start += 1;
    }
    false
}

fn match_phrase_at(hay: &str, start: usize, parts: &[String]) -> Option<usize> {
    if !hay[start..].starts_with(&parts[0]) {
        return None;
    }
    let mut at = start + parts[0].len();
    for part in &parts[1..] {
        let rest = hay.get(at..)?;
        let sep = rest
            .chars()
            .take_while(|c| c.is_whitespace() || *c == '-')
            .map(char::len_utf8)
            .sum::<usize>();
        if sep == 0 {
            return None;
        }
        at += sep;
        if !hay.get(at..)?.starts_with(part) {
            return None;
        }
        at += part.len();
    }
    Some(at)
}

pub fn scripted_chat(queue: &mut Vec<Value>, fallback: &str, raw: &str) -> Value {
    if is_cancelled() {
        return response("", &[], raw, Some("cancelled"));
    }
    if queue.is_empty() {
        return response(fallback, &[], "", None);
    }
    let item = queue.remove(0);
    match item {
        Value::String(text) => {
            let (narration, actions) = parse_actions(&text);
            json!({
                "narration": narration,
                "actions": actions,
                "raw": text,
                "error": Value::Null,
            })
        }
        Value::Object(map) => {
            if map.contains_key("narration") || map.contains_key("actions") {
                let narration = map
                    .get("narration")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string();
                let actions = map
                    .get("actions")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                json!({
                    "narration": narration,
                    "actions": gate_actions(&actions),
                    "raw": Value::Object(map).to_string(),
                    "error": Value::Null,
                })
            } else {
                response(fallback, &[], "", None)
            }
        }
        _ => response(fallback, &[], "", None),
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn http_chat(request: &Value) -> Value {
    let seq = cancel_seq();
    if is_cancelled() {
        return response("", &[], "", Some("cancelled"));
    }
    let kind = request
        .get("kind")
        .and_then(Value::as_str)
        .unwrap_or("ollama");
    let retries = request
        .get("retries")
        .and_then(Value::as_u64)
        .unwrap_or(2)
        .min(5) as u32;
    let mut last_error = String::from("provider failed");
    for attempt in 0..=retries {
        if cancelled_since(seq) {
            return response("", &[], "", Some("cancelled"));
        }
        match http_once(kind, request) {
            Ok(content) => {
                if cancelled_since(seq) {
                    return response("", &[], "", Some("cancelled"));
                }
                let (narration, actions) = parse_actions(&content);
                return json!({
                    "narration": narration,
                    "actions": actions,
                    "raw": content,
                    "error": Value::Null,
                    "attempts": attempt + 1,
                });
            }
            Err(error) => {
                if cancelled_since(seq) {
                    return response("", &[], "", Some("cancelled"));
                }
                last_error = error;
            }
        }
    }
    json!({
        "narration": "",
        "actions": [],
        "raw": "",
        "error": last_error,
        "attempts": retries + 1,
    })
}

#[cfg(not(target_arch = "wasm32"))]
pub fn provider_available(base_url: &str) -> bool {
    let url = format!("{}/api/tags", base_url.trim_end_matches('/'));
    ureq::get(&url)
        .timeout(Duration::from_secs(3))
        .call()
        .is_ok()
}

#[cfg(not(target_arch = "wasm32"))]
pub fn build_provider(request: &Value) -> Value {
    let name = request
        .get("name")
        .and_then(Value::as_str)
        .unwrap_or("auto")
        .to_ascii_lowercase();
    let auto_local = request
        .get("auto_local")
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let ollama_url = request
        .get("ollama_url")
        .and_then(Value::as_str)
        .unwrap_or("http://localhost:11434");
    let model = request
        .get("model")
        .and_then(Value::as_str)
        .unwrap_or("qwen3:8b");
    match name.as_str() {
        "scripted" | "offline" => json!({"ok": true, "name": "scripted", "offline": true}),
        "ollama" | "local" => {
            if provider_available(ollama_url) {
                json!({"ok": true, "name": "ollama", "model": model, "base_url": ollama_url})
            } else if auto_local {
                json!({"ok": true, "name": "scripted", "offline": true, "degraded": true})
            } else {
                json!({"ok": false, "error": format!("Ollama not reachable at {ollama_url}")})
            }
        }
        "openai" => json!({
            "ok": true,
            "name": "openai",
            "model": request.get("model").and_then(Value::as_str).unwrap_or("gpt-4o-mini"),
        }),
        "routed" | "split" => {
            if provider_available(ollama_url) {
                json!({"ok": true, "name": "routed", "model": model, "base_url": ollama_url})
            } else if auto_local {
                json!({"ok": true, "name": "scripted", "offline": true, "degraded": true})
            } else {
                json!({"ok": false, "error": "routed provider needs a reachable decider and narrator"})
            }
        }
        "auto" => {
            if provider_available(ollama_url) {
                json!({"ok": true, "name": "ollama", "model": model, "base_url": ollama_url})
            } else {
                json!({"ok": true, "name": "scripted", "offline": true, "degraded": true})
            }
        }
        other => json!({"ok": false, "error": format!("unknown provider: {other:?}")}),
    }
}

pub fn parse_report(text: &str) -> String {
    let (narration, actions) = parse_actions(text);
    json!({"narration": narration, "actions": actions}).to_string()
}

pub fn gate_report(actions_json: &str) -> String {
    let parsed: Value = serde_json::from_str(actions_json).unwrap_or(Value::Array(vec![]));
    let actions = parsed.as_array().cloned().unwrap_or_default();
    json!({"actions": gate_actions(&actions)}).to_string()
}

pub fn assemble_report(request: &str) -> String {
    let value: Value = serde_json::from_str(request).unwrap_or(json!({}));
    let history = value
        .get("history")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let msgs = assemble_messages(
        value.get("system").and_then(Value::as_str).unwrap_or(""),
        value.get("context").and_then(Value::as_str).unwrap_or(""),
        &history,
        value
            .get("player_text")
            .and_then(Value::as_str)
            .unwrap_or(""),
        value
            .get("phase")
            .and_then(Value::as_str)
            .unwrap_or("narrate"),
        value
            .get("decision_system")
            .and_then(Value::as_str)
            .unwrap_or(""),
    );
    json!({"messages": msgs}).to_string()
}

pub fn ground_report(request: &str) -> String {
    let value: Value = serde_json::from_str(request).unwrap_or(json!({}));
    let text = value.get("text").and_then(Value::as_str).unwrap_or("");
    let forbidden = value
        .get("forbidden")
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect::<Vec<_>>()
        })
        .unwrap_or_default();
    json!({"text": ground_speech(text, &forbidden)}).to_string()
}

pub fn intent_report(request: &str) -> String {
    let value: Value = serde_json::from_str(request).unwrap_or(json!({}));
    let text = value.get("text").and_then(Value::as_str).unwrap_or("");
    json!({
        "look": player_wants_to_look(text),
        "glance": player_wants_to_glance(text),
        "search": player_wants_to_search(text),
        "take": player_wants_to_take(text),
        "move": player_wants_to_move(text),
        "stay": player_stays_put(text),
        "names_item": text_names_item(
            text,
            value.get("item_id").and_then(Value::as_str).unwrap_or(""),
            value.get("item_name").and_then(Value::as_str).unwrap_or(""),
        ),
    })
    .to_string()
}

fn response(narration: &str, actions: &[Value], raw: &str, error: Option<&str>) -> Value {
    json!({
        "narration": narration,
        "actions": actions,
        "raw": raw,
        "error": error,
    })
}

#[cfg(not(target_arch = "wasm32"))]
fn http_once(kind: &str, request: &Value) -> Result<String, String> {
    let timeout = request
        .get("timeout")
        .and_then(Value::as_f64)
        .unwrap_or(60.0);
    let messages = request
        .get("messages")
        .cloned()
        .unwrap_or(Value::Array(vec![]));
    let system = request.get("system").and_then(Value::as_str);
    let model = request
        .get("model")
        .and_then(Value::as_str)
        .unwrap_or("qwen3:8b");
    let mut msgs = messages.as_array().cloned().unwrap_or_default();
    if let Some(system) = system {
        msgs.insert(0, json!({"role": "system", "content": system}));
    }
    if kind == "openai" {
        let base = request
            .get("base_url")
            .and_then(Value::as_str)
            .unwrap_or("https://api.openai.com/v1")
            .trim_end_matches('/');
        let url = if base.ends_with("/v1") {
            format!("{base}/chat/completions")
        } else {
            format!("{base}/v1/chat/completions")
        };
        let payload = json!({
            "model": model,
            "messages": msgs,
        });
        let mut call = ureq::post(&url)
            .timeout(Duration::from_secs_f64(timeout.max(1.0)))
            .set("Content-Type", "application/json");
        if let Some(key) = request.get("api_key").and_then(Value::as_str) {
            if !key.is_empty() {
                call = call.set("Authorization", &format!("Bearer {key}"));
            }
        }
        let body = call
            .send_string(&payload.to_string())
            .map_err(|e| e.to_string())?
            .into_string()
            .map_err(|e| e.to_string())?;
        let data: Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
        let content = data
            .pointer("/choices/0/message/content")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        return Ok(content);
    }
    let base = request
        .get("base_url")
        .and_then(Value::as_str)
        .unwrap_or("http://localhost:11434")
        .trim_end_matches('/');
    let mut payload = Map::new();
    payload.insert("model".into(), json!(model));
    payload.insert("messages".into(), json!(msgs));
    payload.insert("stream".into(), json!(false));
    payload.insert(
        "options".into(),
        json!({"temperature": request.get("temperature").and_then(Value::as_f64).unwrap_or(0.7)}),
    );
    payload.insert(
        "think".into(),
        json!(request
            .get("think")
            .and_then(Value::as_bool)
            .unwrap_or(false)),
    );
    if let Some(fmt) = request.get("format") {
        payload.insert("format".into(), fmt.clone());
    }
    let send = |payload: &Map<String, Value>| {
        ureq::post(&format!("{base}/api/chat"))
            .timeout(Duration::from_secs_f64(timeout.max(1.0)))
            .set("Content-Type", "application/json")
            .send_string(&Value::Object(payload.clone()).to_string())
            .map_err(Box::new)
    };
    let mut answer = send(&payload);
    // Ollama cannot hold every model to a form, and refuses the whole request
    // then. The words still ask for the form, so the model is asked without it.
    // A model that broke down is not asked twice.
    let refused = answer
        .as_ref()
        .is_err_and(|error| matches!(**error, ureq::Error::Status(400 | 422 | 501, _)));
    if refused && payload.remove("format").is_some() {
        answer = send(&payload);
    }
    let body = answer
        .map_err(|e| e.to_string())?
        .into_string()
        .map_err(|e| e.to_string())?;
    let data: Value = serde_json::from_str(&body).map_err(|e| e.to_string())?;
    if let Some(error) = data.get("error").and_then(Value::as_str) {
        return Err(error.to_string());
    }
    let content = data
        .pointer("/message/content")
        .and_then(Value::as_str)
        .unwrap_or("");
    let thinking = data
        .pointer("/message/thinking")
        .and_then(Value::as_str)
        .unwrap_or("");
    if content.trim().is_empty() && !thinking.trim().is_empty() {
        Ok(thinking.to_string())
    } else {
        Ok(content.to_string())
    }
}

fn strip_think(text: &str) -> String {
    let mut body = text.to_string();
    loop {
        let low = body.to_ascii_lowercase();
        let Some(start) = low.find("<think>") else {
            break;
        };
        if let Some(rel) = low[start + 7..].find("</think>") {
            let end = start + 7 + rel + 8;
            body.replace_range(start..end, "");
        } else {
            break;
        }
    }
    let low = body.to_ascii_lowercase();
    if let Some(index) = low.rfind("</think>") {
        // A model told not to think can write its reply, then a stray closing
        // tag and a full stop. The reply is what came before the tag then.
        let after = &body[index + 8..];
        let bare = !after.chars().any(char::is_alphanumeric);
        body = if bare { &body[..index] } else { after }.to_string();
    }
    body.replace("<think>", "")
        .replace("</think>", "")
        .replace("<THINK>", "")
        .replace("</THINK>", "")
}

fn strip_emphasis(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '*' {
            let mut j = i;
            while j < chars.len() && chars[j] == '*' {
                j += 1;
            }
            if let Some(close) = chars[j..].iter().position(|c| *c == '*') {
                let inner: String = chars[j..j + close].iter().collect();
                if !inner.is_empty() && !inner.contains('*') {
                    out.push_str(&inner);
                    let mut k = j + close;
                    while k < chars.len() && chars[k] == '*' {
                        k += 1;
                    }
                    i = k;
                    continue;
                }
            }
        }
        out.push(chars[i]);
        i += 1;
    }
    out
}

fn brace_end(text: &str, start: usize) -> Option<usize> {
    let bytes = text.as_bytes();
    if start >= bytes.len() || bytes[start] != b'{' {
        return None;
    }
    let mut depth = 0;
    let mut in_str = false;
    let mut esc = false;
    for (i, ch) in bytes.iter().enumerate().skip(start) {
        if in_str {
            if esc {
                esc = false;
            } else if *ch == b'\\' {
                esc = true;
            } else if *ch == b'"' {
                in_str = false;
            }
            continue;
        }
        if *ch == b'"' {
            in_str = true;
        } else if *ch == b'{' {
            depth += 1;
        } else if *ch == b'}' {
            depth -= 1;
            if depth == 0 {
                return Some(i + 1);
            }
        }
    }
    None
}

fn backtick_inside_json_string(text: &str, start: usize, at: usize) -> bool {
    let bytes = text.as_bytes();
    let mut in_str = false;
    let mut esc = false;
    for ch in bytes.iter().take(at).skip(start) {
        if in_str {
            if esc {
                esc = false;
            } else if *ch == b'\\' {
                esc = true;
            } else if *ch == b'"' {
                in_str = false;
            }
            continue;
        }
        if *ch == b'"' {
            in_str = true;
        }
    }
    in_str
}

fn fence_close(text: &str, after: usize) -> Option<usize> {
    let brace = text[after..].find('{').map(|n| after + n);
    let close = text[after..].find("```").map(|n| after + n)?;
    if brace.is_none_or(|brace| close < brace) {
        return Some(close);
    }
    let brace = brace?;
    if backtick_inside_json_string(text, brace, close) {
        if let Some(end) = brace_end(text, brace) {
            return text[end..].find("```").map(|n| end + n);
        }
    }
    Some(close)
}

fn extract_actions(text: &str) -> (Vec<Value>, Option<usize>) {
    let mut actions = Vec::new();
    let mut spans: Vec<(usize, usize)> = Vec::new();

    let mut i = 0;
    while let Some(rel) = find_fence(text, i) {
        let fence_at = rel;
        let after = fence_at + fence_len(text, fence_at);
        if let Some(close) = fence_close(text, after) {
            if let Some(brace) = text[after..close].find('{').map(|n| after + n) {
                if let Some(end) = brace_end(text, brace) {
                    if end <= close && take_actions(&text[brace..end], &mut actions) {
                        spans.push((fence_at, close + 3));
                    }
                }
            }
            i = close + 3;
            continue;
        }
        i = after;
    }

    let mut i = 0;
    while let Some(rel) = text[i..].find("\"actions\"") {
        let k = i + rel;
        if spans.iter().any(|(s, e)| *s <= k && k < *e) {
            i = k + 9;
            continue;
        }
        if let Some(start) = text[..k].rfind('{') {
            if let Some(end) = brace_end(text, start) {
                if end > k
                    && !spans.iter().any(|(s, e)| *s <= start && start < *e)
                    && take_actions(&text[start..end], &mut actions)
                {
                    spans.push((start, end));
                    i = end;
                    continue;
                }
            }
        }
        i = k + 9;
    }

    if spans.is_empty() {
        let mut i = 0;
        while let Some(rel) = text[i..].find('{') {
            let brace = i + rel;
            let Some(end) = brace_end(text, brace) else {
                break;
            };
            if let Ok(Value::Object(obj)) = serde_json::from_str::<Value>(&text[brace..end]) {
                if obj
                    .get("type")
                    .and_then(Value::as_str)
                    .is_some_and(known_action)
                {
                    actions.push(Value::Object(obj));
                    spans.push((brace, end));
                    i = end;
                    continue;
                }
            }
            i = brace + 1;
        }
    }

    let cut = spans.iter().map(|(s, _)| *s).min();
    (actions, cut)
}

fn take_actions(blob: &str, actions: &mut Vec<Value>) -> bool {
    let Ok(Value::Object(block)) = serde_json::from_str::<Value>(blob) else {
        return false;
    };
    let Some(Value::Array(raw)) = block.get("actions") else {
        return false;
    };
    for action in raw {
        if let Some(kind) = action.get("type").and_then(Value::as_str) {
            if known_action(kind) {
                actions.push(action.clone());
            }
        }
    }
    true
}

fn remove_action_blobs(text: &str) -> String {
    let (_, _) = extract_actions(text);
    let mut spans: Vec<(usize, usize)> = Vec::new();
    let mut i = 0;
    while let Some(fence_at) = find_fence(text, i) {
        let after = fence_at + fence_len(text, fence_at);
        if let Some(close) = fence_close(text, after) {
            spans.push((fence_at, close + 3));
            i = close + 3;
            continue;
        }
        i = after;
    }
    let mut i = 0;
    while let Some(rel) = text[i..].find("\"actions\"") {
        let k = i + rel;
        if spans.iter().any(|(s, e)| *s <= k && k < *e) {
            i = k + 9;
            continue;
        }
        if let Some(start) = text[..k].rfind('{') {
            if let Some(end) = brace_end(text, start) {
                if end > k && !spans.iter().any(|(s, e)| *s <= start && start < *e) {
                    spans.push((start, end));
                    i = end;
                    continue;
                }
            }
        }
        i = k + 9;
    }
    if spans.is_empty() {
        return text.to_string();
    }
    spans.sort_unstable();
    let mut out = String::new();
    let mut cursor = 0;
    for (start, end) in spans {
        if start < cursor {
            continue;
        }
        out.push_str(&text[cursor..start]);
        cursor = end;
    }
    out.push_str(&text[cursor..]);
    out
}

fn find_fence(text: &str, from: usize) -> Option<usize> {
    text[from..].find("```").map(|n| from + n)
}

fn fence_len(text: &str, at: usize) -> usize {
    let rest = &text[at + 3..];
    let trimmed = rest.trim_start();
    let skipped = rest.len() - trimmed.len();
    if trimmed.to_ascii_lowercase().starts_with("json") {
        3 + skipped + 4
    } else {
        3 + skipped
    }
}

fn has_intent(text: &str, words: &[&str]) -> bool {
    let low = text.to_ascii_lowercase();
    for word in words {
        let mut start = 0;
        while let Some(rel) = low[start..].find(word) {
            let at = start + rel;
            let before = at == 0 || !low.as_bytes()[at - 1].is_ascii_alphanumeric();
            let end = at + word.len();
            let after = end == low.len() || !low.as_bytes()[end].is_ascii_alphanumeric();
            if before && after {
                return true;
            }
            start = at + 1;
        }
    }
    false
}

pub(crate) fn split_sentences(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = String::new();
    for ch in line.chars() {
        current.push(ch);
        if matches!(ch, '.' | '!' | '?') {
            out.push(std::mem::take(&mut current));
        }
    }
    if !current.is_empty() {
        out.push(current);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_stray_closing_tag_does_not_swallow_the_reply() {
        assert_eq!(strip_think("He waits.\n</think>\n.").trim(), "He waits.");
        assert_eq!(strip_think("draft</think>He waits."), "He waits.");
    }

    #[test]
    fn parse_keeps_the_scene_and_drops_the_guess() {
        let raw = "a private draft of the whole dock</think>\n\nYou stand on the dock. The barrel is there.\n\n```json\n{\"actions\": [{\"type\": \"look\", \"actor\": \"pc\"}]}\n```\n\nThe fog does not part. You see everything.";
        let (narration, actions) = parse_actions(raw);
        assert_eq!(actions[0]["type"], "look");
        assert!(narration.contains("barrel"));
        assert!(!narration.contains("does not part"));
        assert!(!narration.contains("```"));
        assert!(!narration.to_ascii_lowercase().contains("think"));
    }

    #[test]
    fn catalog_action_types_from_main_survive_parse_and_gate() {
        let raw = "The contest starts.\n```json\n{\"actions\": [{\"type\": \"opposed\", \"actor\": \"pc\", \"target\": \"halven\", \"ability\": \"Spot Hidden\"}, {\"type\": \"defence\", \"actor\": \"pc\", \"ability\": \"Dodge\"}, {\"type\": \"stress\", \"actor\": \"pc\"}]}\n```";
        let (narration, actions) = parse_actions(raw);
        assert_eq!(
            actions
                .iter()
                .map(|action| action["type"].as_str().unwrap())
                .collect::<Vec<_>>(),
            ["opposed", "defence", "stress"]
        );
        assert!(narration.contains("contest starts"));
        let kept = gate_actions(&actions);
        assert_eq!(kept.len(), 3);
        assert!(known_action("damage_bonus"));
        assert!(known_action("insanity"));
        assert!(known_action("skill_tick"));
        assert!(known_action("chase"));
        assert!(known_action("absorb"));
        assert!(known_action("consequence"));
        assert!(known_action("concede"));
        assert!(known_action("taken_out"));
        assert!(known_action("aspects"));
    }

    #[test]
    fn a_typeless_action_is_not_an_action() {
        let (narration, actions) = parse_actions(
            "He waits.\n{\"actions\": [{}, {\"type\": null}, {\"dc\": 12}, {\"type\": \"talk\", \"topic\": \"knife\"}]}",
        );
        assert_eq!(actions.len(), 1);
        assert_eq!(actions[0]["type"], "talk");
        assert!(narration.contains("waits"));
    }

    #[test]
    fn a_non_action_fence_does_not_cut_later_narration() {
        let (narration, actions) = parse_actions(
            "The lamp holds.\n```json\n{\"note\": \"not an action list\"}\n```\nThe door stays shut.",
        );
        assert!(actions.is_empty());
        assert!(narration.contains("lamp holds"));
        assert!(narration.contains("door stays shut"));
        let (broken, none) =
            parse_actions("The lamp holds.\n```json\n{not json}\n```\nThe door stays shut.");
        assert!(none.is_empty());
        assert!(broken.contains("door stays shut"));
        let (listed, _) =
            parse_actions("The lamp holds.\n{\"actions\": \"look\"}\nThe door stays shut.");
        assert!(listed.contains("door stays shut"));
        let (between, later) = parse_actions(
            "The lamp holds.\n```json\n{\"note\": \"not an action list\"}\n```\nThe door stays shut.\n```json\n{\"actions\": [{\"type\": \"look\", \"actor\": \"pc\"}]}\n```\nThe fog does not part.",
        );
        assert_eq!(later[0]["type"], "look");
        assert!(between.contains("lamp holds"));
        assert!(between.contains("door stays shut"));
        assert!(!between.contains("does not part"));
        assert!(!between.contains("```"));
        let (prose, later_look) = parse_actions(
            "The lamp holds.\n```\njust prose\n```\nThe door stays shut.\n```json\n{\"actions\": [{\"type\": \"look\", \"actor\": \"pc\"}]}\n```\nThe fog does not part.",
        );
        assert_eq!(later_look[0]["type"], "look");
        assert!(prose.contains("lamp holds"));
        assert!(prose.contains("door stays shut"));
        assert!(!prose.contains("does not part"));
        assert!(!prose.contains("```"));
        let (quoted, quoted_actions) = parse_actions(
            "The lamp holds.\n```json\n{\"actions\": [{\"type\": \"look\", \"actor\": \"pc\", \"note\": \"see ``` here\"}]}\n```\nThe fog does not part.",
        );
        assert_eq!(quoted_actions[0]["type"], "look");
        assert!(quoted.contains("lamp holds"));
        assert!(!quoted.contains("does not part"));
        assert!(!quoted.contains("```"));
        let (later_key, later_actions) = parse_actions(
            "The lamp holds.\n```json\n{\"note\": \"see ``` here\", \"actions\": [{\"type\": \"look\", \"actor\": \"pc\"}]}\n```\nThe fog does not part.",
        );
        assert_eq!(later_actions[0]["type"], "look");
        assert!(later_key.contains("lamp holds"));
        assert!(!later_key.contains("does not part"));
        assert!(!later_key.contains("```"));
        let (unclosed, unclosed_actions) = parse_actions(
            "The lamp holds.\n```json\n{not json\n```\nThe door stays shut.\n```json\n{\"actions\": [{\"type\": \"look\", \"actor\": \"pc\"}]}\n```\nThe fog does not part.",
        );
        assert_eq!(unclosed_actions[0]["type"], "look");
        assert!(unclosed.contains("lamp holds"));
        assert!(unclosed.contains("door stays shut"));
        assert!(!unclosed.contains("does not part"));
        assert!(!unclosed.contains("```"));
        let (late_brace, late_actions) = parse_actions(
            "The lamp holds.\n```json\n{\"note\": \"oops\"\n```\nThe door stays shut.\n```json\n{\"actions\": [{\"type\": \"look\", \"actor\": \"pc\"}]}\n```\nThe fog does not part.",
        );
        assert_eq!(late_actions[0]["type"], "look");
        assert!(late_brace.contains("lamp holds"));
        assert!(late_brace.contains("door stays shut"));
        assert!(!late_brace.contains("does not part"));
        assert!(!late_brace.contains("```"));
    }

    #[test]
    fn provider_output_cannot_author_state() {
        let gated = gate_actions(&[
            json!({"type": "look", "actor": "pc"}),
            json!({"type": "look", "campaign": {"hp": 0}}),
            json!({"hp": 0, "authoritative": true}),
            json!({"type": "invent_world"}),
        ]);
        assert_eq!(gated.len(), 1);
        assert_eq!(gated[0]["type"], "look");
        assert!(gated[0].get("campaign").is_none());
    }

    #[test]
    fn intent_phrases_need_word_boundaries() {
        assert!(player_wants_to_glance("see what"));
        assert!(player_wants_to_glance("I look around."));
        assert!(!player_wants_to_glance("see whatever"));
        assert!(player_wants_to_search("into the fog"));
        assert!(player_wants_to_search("I look into the fog."));
        assert!(!player_wants_to_search("into the fogbank"));
        assert!(!player_wants_to_search("make outstanding progress"));
        assert!(player_wants_to_take("pick up the lamp"));
        assert!(!player_wants_to_take("unpick up the lamp"));
        assert!(player_wants_to_move("go back"));
        assert!(player_wants_to_move("return today"));
        assert!(!player_wants_to_move("ago backward"));
    }

    #[test]
    fn looking_reading_and_talking_go_nowhere() {
        for still in [
            "I look around",
            "I look at the causeway.",
            "I search the bin",
            "I read the letter",
            "I ask him about the kiosk",
            "I wait",
        ] {
            assert!(player_stays_put(still), "{still}");
        }
        for going in [
            "I look around, then walk to the causeway",
            "I run for it and look for cover",
            "I ask the captain to take me to the causeway",
            "I follow him and listen",
            // Neither is said, so the model's reading stands.
            "The causeway, then.",
            "Up, then.",
            "",
        ] {
            assert!(!player_stays_put(going), "{going}");
        }
    }

    fn cancel_test_lock() -> std::sync::MutexGuard<'static, ()> {
        static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
        LOCK.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    #[test]
    fn cancelled_scripted_chat_returns_no_actions() {
        let _guard = cancel_test_lock();
        clear_cancel();
        request_cancel();
        let mut queue = vec![json!("You take the ring.")];
        let reply = scripted_chat(&mut queue, "fallback", "");
        assert_eq!(reply["error"], "cancelled");
        assert_eq!(reply["actions"].as_array().unwrap().len(), 0);
        clear_cancel();
        assert_eq!(queue.len(), 1);
    }

    #[test]
    fn assemble_messages_puts_game_state_before_the_player_line() {
        let msgs = assemble_messages(
            "You are the GM.",
            "Current location: Dock",
            &[json!({"role": "assistant", "content": "The fog holds."})],
            "I look around.",
            "narrate",
            "",
        );
        assert_eq!(msgs[1]["content"], "GAME STATE\nCurrent location: Dock");
        assert_eq!(msgs.last().unwrap()["content"], "I look around.");
    }

    #[test]
    fn ground_speech_drops_a_forbidden_name() {
        let said = ground_speech(
            "The barrel is sealed. The Harbour Chart is under it.",
            &["Harbour Chart".into()],
        );
        assert!(said.contains("barrel"));
        assert!(!said.contains("Harbour Chart"));
        let kept = ground_speech("The iron die comes up blank.", &["Harbour Chart".into()]);
        assert_eq!(kept, "The iron die comes up blank.");
        let hyphen = ground_speech("The harbour-chart is folded.", &["Harbour Chart".into()]);
        assert!(!hyphen.contains("harbour-chart"));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn missing_ollama_degrades_to_scripted_when_auto_local() {
        let report = build_provider(&json!({
            "name": "ollama",
            "ollama_url": "http://127.0.0.1:9",
            "auto_local": true,
        }));
        assert_eq!(report["name"], "scripted");
        assert_eq!(report["offline"], true);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn http_retries_then_reports_provider_failure() {
        let _guard = cancel_test_lock();
        clear_cancel();
        let reply = http_chat(&json!({
            "kind": "ollama",
            "base_url": "http://127.0.0.1:9",
            "model": "none",
            "messages": [{"role": "user", "content": "hello"}],
            "retries": 1,
            "timeout": 1.0,
        }));
        assert!(!reply["error"].as_str().unwrap().is_empty());
        assert_eq!(reply["actions"].as_array().unwrap().len(), 0);
        assert_eq!(reply["attempts"], 2);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn http_chat_honours_cancel_during_a_successful_request() {
        use std::io::{Read, Write};
        use std::net::TcpListener;
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Arc;
        use std::thread;
        use std::time::{Duration, Instant};

        let _guard = cancel_test_lock();
        clear_cancel();
        let seq = cancel_seq();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let started = Arc::new(AtomicBool::new(false));
        let started_server = started.clone();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 4096];
            let _ = stream.read(&mut buf);
            started_server.store(true, Ordering::SeqCst);
            let deadline = Instant::now() + Duration::from_secs(2);
            while cancel_seq() == seq && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(5));
            }
            let body = r#"{"message":{"content":"You take the ring."}}"#;
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(response.as_bytes());
        });
        let started_cancel = started.clone();
        let canceller = thread::spawn(move || {
            while !started_cancel.load(Ordering::SeqCst) {
                thread::sleep(Duration::from_millis(5));
            }
            request_cancel();
        });
        let reply = http_chat(&json!({
            "kind": "ollama",
            "base_url": format!("http://{addr}"),
            "model": "none",
            "messages": [{"role": "user", "content": "hello"}],
            "retries": 0,
            "timeout": 2.0,
        }));
        canceller.join().unwrap();
        server.join().unwrap();
        clear_cancel();
        assert_eq!(reply["error"], "cancelled", "{reply}");
        assert_eq!(reply["actions"].as_array().unwrap().len(), 0);
        assert_eq!(reply["narration"], "");
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_model_that_takes_no_form_is_asked_without_one() {
        use std::io::{Read, Write};
        use std::net::TcpListener;

        let _guard = cancel_test_lock();
        clear_cancel();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = std::thread::spawn(move || {
            [
                ("501 Not Implemented", r#"{"error":"no structured output"}"#),
                ("200 OK", r#"{"message":{"content":"{\"choice\": 2}"}}"#),
            ]
            .map(|(status, body)| {
                let (mut stream, _) = listener.accept().unwrap();
                let mut heard = String::new();
                let mut buf = [0u8; 4096];
                while !heard.ends_with('}') {
                    let read = stream.read(&mut buf).unwrap();
                    heard.push_str(&String::from_utf8_lossy(&buf[..read]));
                }
                write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                )
                .unwrap();
                heard.contains("\"format\"")
            })
        });
        let reply = http_chat(&json!({
            "kind": "ollama",
            "base_url": format!("http://{addr}"),
            "model": "none",
            "messages": [{"role": "user", "content": "hello"}],
            "format": "json",
            "retries": 0,
        }));
        assert_eq!(server.join().unwrap(), [true, false]);
        assert_eq!(reply["raw"], "{\"choice\": 2}", "{reply}");
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn http_chat_keeps_an_in_flight_cancel_after_the_flag_is_cleared() {
        use std::io::{Read, Write};
        use std::net::TcpListener;
        use std::sync::atomic::{AtomicBool, Ordering};
        use std::sync::Arc;
        use std::thread;
        use std::time::{Duration, Instant};

        let _guard = cancel_test_lock();
        clear_cancel();
        let seq = cancel_seq();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let started = Arc::new(AtomicBool::new(false));
        let started_server = started.clone();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut buf = [0u8; 4096];
            let _ = stream.read(&mut buf);
            started_server.store(true, Ordering::SeqCst);
            let deadline = Instant::now() + Duration::from_secs(2);
            while (cancel_seq() == seq || is_cancelled()) && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(5));
            }
            let body = r#"{"message":{"content":"You take the ring."}}"#;
            let response = format!(
                "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",
                body.len(),
                body
            );
            let _ = stream.write_all(response.as_bytes());
        });
        let started_cancel = started.clone();
        let canceller = thread::spawn(move || {
            while !started_cancel.load(Ordering::SeqCst) {
                thread::sleep(Duration::from_millis(5));
            }
            request_cancel();
            clear_cancel();
        });
        let reply = http_chat(&json!({
            "kind": "ollama",
            "base_url": format!("http://{addr}"),
            "model": "none",
            "messages": [{"role": "user", "content": "hello"}],
            "retries": 0,
            "timeout": 2.0,
        }));
        canceller.join().unwrap();
        server.join().unwrap();
        clear_cancel();
        assert_eq!(reply["error"], "cancelled", "{reply}");
        assert_eq!(reply["actions"].as_array().unwrap().len(), 0);
        assert_eq!(reply["narration"], "");
    }
}
