//! AI provider adapters. A reply may propose narration and actions. It cannot
//! author campaign state or bypass validation. A missing model, an offline
//! host, a cancel, or a provider failure returns an error and no actions.
//! Scripted replies keep a human-led or offline game playable without a model.

use serde_json::{json, Value};

const KNOWN_ACTION_TYPES: &[&str] = &[
    "roll",
    "check",
    "attack",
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

/// Split a model reply into narration and proposed actions.
pub fn parse_actions(text: &str) -> String {
    let (narration, actions) = split_reply(text);
    json!({ "narration": narration, "actions": actions }).to_string()
}

/// Prose a player can read: no thinking, no action protocol, no emphasis marks.
pub fn clean_gm_text(text: &str) -> String {
    clean_text(text)
}

/// Run one provider turn. `request` is JSON:
/// `{ "provider", "messages", "system"?, "model"?, "base_url"?, "api_key"?,
///    "responses"?, "cancel"?, "retries"?, "timeout_secs"? }`.
/// The report never contains a campaign write.
pub fn chat(request: &str) -> String {
    match serde_json::from_str::<Value>(request) {
        Ok(value) => chat_value(&value).to_string(),
        Err(err) => failed(&format!("could not read this provider request: {err}")).to_string(),
    }
}

fn chat_value(request: &Value) -> Value {
    if request.get("cancel") == Some(&json!(true)) {
        return failed("this provider turn was cancelled. Nothing was applied.");
    }
    let provider = request
        .get("provider")
        .and_then(Value::as_str)
        .unwrap_or("scripted")
        .trim()
        .to_ascii_lowercase();
    match provider.as_str() {
        "scripted" | "offline" | "" => scripted(request),
        "ollama" | "local" => http_chat(request, HttpKind::Ollama),
        "openai" => http_chat(request, HttpKind::OpenAi),
        other => failed(&format!("unknown provider: {other}")),
    }
}

fn scripted(request: &Value) -> Value {
    let fallback = request
        .get("fallback")
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        .unwrap_or("The moment hangs. The group waits, and the world holds its breath.");
    if let Some(item) = request
        .get("responses")
        .and_then(Value::as_array)
        .and_then(|rows| rows.first())
    {
        if let Some(raw) = item.as_str() {
            let (narration, actions) = split_reply(raw);
            return reply(&narration, actions, raw, None);
        }
        if let Some(object) = item.as_object() {
            let narration = object
                .get("narration")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            let actions = object
                .get("actions")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            return reply(&narration, actions, &item.to_string(), None);
        }
    }
    reply(fallback, Vec::new(), "", None)
}

#[derive(Clone, Copy)]
enum HttpKind {
    Ollama,
    OpenAi,
}

fn http_chat(request: &Value, kind: HttpKind) -> Value {
    let model = request
        .get("model")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if model.is_empty() {
        return failed(
            "missing model. Name the model this provider should call. Nothing was applied.",
        );
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = kind;
        return failed("this provider needs a native host. Nothing was applied.");
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        native_http_chat(request, kind, model)
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn native_http_chat(request: &Value, kind: HttpKind, model: &str) -> Value {
    let timeout = request
        .get("timeout_secs")
        .and_then(Value::as_u64)
        .unwrap_or(60);
    let retries = request.get("retries").and_then(Value::as_u64).unwrap_or(0);
    let (url, payload) = match http_payload(request, kind, model) {
        Ok(pair) => pair,
        Err(message) => return failed(&message),
    };
    let mut last = String::new();
    for attempt in 0..=retries {
        if request.get("cancel") == Some(&json!(true)) {
            return failed("this provider turn was cancelled. Nothing was applied.");
        }
        match post_json(&url, request, &payload, timeout) {
            Ok(body) => return content_reply(kind, &body),
            Err(err) => {
                last = err;
                if attempt == retries {
                    break;
                }
            }
        }
    }
    failed(&format!("{last} Nothing was applied."))
}

#[cfg(not(target_arch = "wasm32"))]
fn http_payload(request: &Value, kind: HttpKind, model: &str) -> Result<(String, Value), String> {
    let mut messages = request
        .get("messages")
        .cloned()
        .unwrap_or_else(|| json!([]));
    if let Some(system) = request.get("system").and_then(Value::as_str) {
        if let Some(rows) = messages.as_array_mut() {
            rows.insert(0, json!({"role": "system", "content": system}));
        }
    }
    match kind {
        HttpKind::Ollama => {
            let base = request
                .get("base_url")
                .and_then(Value::as_str)
                .unwrap_or("http://localhost:11434")
                .trim_end_matches('/');
            let mut payload = json!({
                "model": model,
                "messages": messages,
                "stream": false,
                "think": request.get("think").and_then(Value::as_bool).unwrap_or(false),
                "options": { "temperature": request.get("temperature").cloned().unwrap_or(json!(0.7)) },
            });
            if let Some(format) = request.get("format") {
                payload["format"] = format.clone();
            }
            Ok((format!("{base}/api/chat"), payload))
        }
        HttpKind::OpenAi => {
            let mut base = request
                .get("base_url")
                .and_then(Value::as_str)
                .unwrap_or("https://api.openai.com/v1")
                .trim_end_matches('/')
                .to_string();
            if !base.ends_with("/v1") {
                base.push_str("/v1");
            }
            Ok((
                format!("{base}/chat/completions"),
                json!({
                    "model": model,
                    "messages": messages,
                    "temperature": request.get("temperature").cloned().unwrap_or(json!(0.7)),
                }),
            ))
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn post_json(url: &str, request: &Value, payload: &Value, timeout: u64) -> Result<Value, String> {
    let agent = ureq::AgentBuilder::new()
        .timeout(std::time::Duration::from_secs(timeout.max(1)))
        .build();
    let mut call = agent.post(url).set("Content-Type", "application/json");
    if let Some(key) = request.get("api_key").and_then(Value::as_str) {
        if !key.is_empty() {
            call = call.set("Authorization", &format!("Bearer {key}"));
        }
    }
    match call.send_string(&payload.to_string()) {
        Ok(response) => {
            let body = response
                .into_string()
                .map_err(|err| format!("provider reply could not be read: {err}"))?;
            serde_json::from_str(&body).map_err(|err| format!("provider reply was not JSON: {err}"))
        }
        Err(ureq::Error::Status(code, response)) => {
            let detail = response.into_string().unwrap_or_default();
            Err(format!("provider failed ({code}): {detail}"))
        }
        Err(err) => Err(format!("provider unreachable: {err}")),
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn content_reply(kind: HttpKind, body: &Value) -> Value {
    if let Some(error) = body.get("error").and_then(Value::as_str) {
        return failed(error);
    }
    let content = match kind {
        HttpKind::Ollama => {
            let message = body.get("message").cloned().unwrap_or(json!({}));
            let content = message.get("content").and_then(Value::as_str).unwrap_or("");
            if content.trim().is_empty() {
                message
                    .get("thinking")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_string()
            } else {
                content.to_string()
            }
        }
        HttpKind::OpenAi => body
            .get("choices")
            .and_then(Value::as_array)
            .and_then(|rows| rows.first())
            .and_then(|row| row.get("message"))
            .and_then(|message| message.get("content"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
    };
    let (narration, actions) = split_reply(&content);
    reply(&narration, actions, &content, None)
}

fn split_reply(text: &str) -> (String, Vec<Value>) {
    let raw = text;
    let (actions, cut) = extract_actions(raw);
    let body = match cut {
        Some(index) => &raw[..index],
        None => raw,
    };
    (clean_text(body), actions)
}

fn extract_actions(text: &str) -> (Vec<Value>, Option<usize>) {
    let mut actions = Vec::new();
    let mut spans: Vec<(usize, usize)> = Vec::new();
    let mut i = 0;
    while let Some(rel) = find_fence(&text[i..]) {
        let start = i + rel;
        let after = start + fence_len(&text[start..]);
        if let Some(brace) = text[after..].find('{').map(|n| after + n) {
            if let Some(end) = brace_end(text, brace) {
                if let Some(close) = text[end..].find("```").map(|n| end + n) {
                    take_actions(&text[brace..end], &mut actions);
                    spans.push((start, close + 3));
                    i = close + 3;
                    continue;
                }
            }
        }
        i = after;
    }
    i = 0;
    while let Some(rel) = text[i..].find("\"actions\"") {
        let k = i + rel;
        if spans.iter().any(|(start, end)| *start <= k && k < *end) {
            i = k + 9;
            continue;
        }
        if let Some(start) = text[..k].rfind('{') {
            if let Some(end) = brace_end(text, start) {
                if end > k && !spans.iter().any(|(s, e)| *s <= start && start < *e) {
                    take_actions(&text[start..end], &mut actions);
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
            if let Ok(Value::Object(object)) = serde_json::from_str::<Value>(&text[brace..end]) {
                if object
                    .get("type")
                    .and_then(Value::as_str)
                    .is_some_and(known_type)
                {
                    actions.push(Value::Object(object));
                    spans.push((brace, end));
                    i = end;
                    continue;
                }
            }
            i = brace + 1;
        }
    }
    let cut = spans.iter().map(|(start, _)| *start).min();
    (actions, cut)
}

fn take_actions(blob: &str, actions: &mut Vec<Value>) {
    let Ok(Value::Object(block)) = serde_json::from_str::<Value>(blob) else {
        return;
    };
    let Some(rows) = block.get("actions").and_then(Value::as_array) else {
        return;
    };
    for row in rows {
        if known_action(row) {
            actions.push(row.clone());
        }
    }
}

fn known_action(value: &Value) -> bool {
    value
        .get("type")
        .and_then(Value::as_str)
        .is_some_and(known_type)
}

fn known_type(name: &str) -> bool {
    KNOWN_ACTION_TYPES.contains(&name)
}

fn clean_text(text: &str) -> String {
    let mut body = strip_think(text);
    body = remove_action_blobs(&body);
    body = strip_emphasis(&body);
    let mut cleaned = String::new();
    for line in body.lines() {
        cleaned.push_str(line.trim_end_matches([' ', '\t']));
        cleaned.push('\n');
    }
    while cleaned.contains("\n\n\n") {
        cleaned = cleaned.replace("\n\n\n", "\n\n");
    }
    cleaned.trim().to_string()
}

fn strip_think(text: &str) -> String {
    let mut body = text.to_string();
    while let Some(start) = find_ignore_ascii(&body, "<think>") {
        if let Some(end) = find_ignore_ascii(&body[start..], "</think>") {
            body.replace_range(start..start + end + 8, "");
        } else {
            break;
        }
    }
    if let Some(end) = rfind_ignore_ascii(&body, "</think>") {
        body = body[end + 8..].to_string();
    }
    body.replace("<think>", "")
        .replace("</think>", "")
        .replace("<THINK>", "")
        .replace("</THINK>", "")
}

fn remove_action_blobs(text: &str) -> String {
    let (_, _) = extract_actions(text);
    let mut spans: Vec<(usize, usize)> = Vec::new();
    let mut i = 0;
    while let Some(rel) = find_fence(&text[i..]) {
        let start = i + rel;
        let after = start + fence_len(&text[start..]);
        if let Some(brace) = text[after..].find('{').map(|n| after + n) {
            if let Some(end) = brace_end(text, brace) {
                if let Some(close) = text[end..].find("```").map(|n| end + n) {
                    spans.push((start, close + 3));
                    i = close + 3;
                    continue;
                }
            }
        }
        i = after;
    }
    i = 0;
    while let Some(rel) = text[i..].find("\"actions\"") {
        let k = i + rel;
        if spans.iter().any(|(start, end)| *start <= k && k < *end) {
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

fn strip_emphasis(text: &str) -> String {
    let mut out = String::new();
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '*' {
            let mut j = i;
            while j < chars.len() && chars[j] == '*' {
                j += 1;
            }
            if let Some(close) = chars[j..].iter().position(|ch| *ch == '*') {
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
    for (i, byte) in bytes.iter().enumerate().skip(start) {
        if in_str {
            if esc {
                esc = false;
            } else if *byte == b'\\' {
                esc = true;
            } else if *byte == b'"' {
                in_str = false;
            }
            continue;
        }
        match byte {
            b'"' => in_str = true,
            b'{' => depth += 1,
            b'}' => {
                depth -= 1;
                if depth == 0 {
                    return Some(i + 1);
                }
            }
            _ => {}
        }
    }
    None
}

fn find_fence(text: &str) -> Option<usize> {
    text.find("```")
}

fn fence_len(text: &str) -> usize {
    if text.to_ascii_lowercase().starts_with("```json") {
        7
    } else {
        3
    }
}

fn find_ignore_ascii(text: &str, needle: &str) -> Option<usize> {
    text.to_ascii_lowercase().find(&needle.to_ascii_lowercase())
}

fn rfind_ignore_ascii(text: &str, needle: &str) -> Option<usize> {
    text.to_ascii_lowercase()
        .rfind(&needle.to_ascii_lowercase())
}

fn reply(narration: &str, actions: Vec<Value>, raw: &str, error: Option<&str>) -> Value {
    json!({
        "ok": error.is_none(),
        "narration": narration,
        "actions": actions,
        "raw": raw,
        "error": error,
        "applied": false,
    })
}

fn failed(message: &str) -> Value {
    json!({
        "ok": false,
        "narration": "",
        "actions": [],
        "raw": "",
        "error": message,
        "applied": false,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_keeps_the_scene_and_drops_the_guess() {
        let raw = "a private draft of the whole dock</think>\n\nYou stand on the dock. The barrel is there.\n\n```json\n{\"actions\": [{\"type\": \"look\", \"actor\": \"pc\"}]}\n```\n\nThe fog does not part. You see everything.";
        let report: Value = serde_json::from_str(&parse_actions(raw)).unwrap();
        assert_eq!(report["actions"][0]["type"], "look");
        let narration = report["narration"].as_str().unwrap();
        assert!(narration.contains("barrel"), "{narration}");
        assert!(!narration.contains("does not part"), "{narration}");
        assert!(!narration.contains("```"), "{narration}");
        assert!(
            !narration.to_ascii_lowercase().contains("think"),
            "{narration}"
        );
    }

    #[test]
    fn a_typeless_action_is_not_an_action() {
        let report: Value = serde_json::from_str(&parse_actions(
            "He waits.\n{\"actions\": [{}, {\"type\": null}, {\"dc\": 12}, {\"type\": \"talk\", \"topic\": \"knife\"}]}",
        ))
        .unwrap();
        assert_eq!(report["actions"].as_array().unwrap().len(), 1);
        assert_eq!(report["actions"][0]["type"], "talk");
    }

    #[test]
    fn provider_output_does_not_apply_state() {
        let report: Value = serde_json::from_str(&chat(
            &json!({
                "provider": "scripted",
                "responses": ["You look around.\n```json\n{\"actions\": [{\"type\": \"look\"}]}\n```"]
            })
            .to_string(),
        ))
        .unwrap();
        assert_eq!(report["ok"], true, "{report}");
        assert_eq!(report["applied"], false, "{report}");
        assert_eq!(report["actions"][0]["type"], "look");
    }

    #[test]
    fn missing_model_offline_cancel_and_failure_apply_nothing() {
        let missing: Value = serde_json::from_str(&chat(
            &json!({"provider": "ollama", "messages": []}).to_string(),
        ))
        .unwrap();
        assert_eq!(missing["ok"], false, "{missing}");
        assert_eq!(missing["actions"], json!([]));
        assert_eq!(missing["applied"], false);

        let cancelled: Value = serde_json::from_str(&chat(
            &json!({"provider": "scripted", "cancel": true, "responses": ["Hello"]}).to_string(),
        ))
        .unwrap();
        assert_eq!(cancelled["ok"], false, "{cancelled}");
        assert_eq!(cancelled["actions"], json!([]));

        let offline: Value = serde_json::from_str(&chat(
            &json!({
                "provider": "ollama",
                "model": "local-model",
                "base_url": "http://127.0.0.1:9",
                "timeout_secs": 1,
                "messages": [{"role": "user", "content": "Look"}]
            })
            .to_string(),
        ))
        .unwrap();
        assert_eq!(offline["ok"], false, "{offline}");
        assert_eq!(offline["actions"], json!([]));
        assert_eq!(offline["applied"], false);
        assert!(offline["error"]
            .as_str()
            .unwrap()
            .contains("Nothing was applied"));
    }

    #[test]
    fn scripted_offline_game_needs_no_model() {
        let report: Value = serde_json::from_str(&chat(
            &json!({"provider": "offline", "messages": [{"role": "user", "content": "Wait"}]})
                .to_string(),
        ))
        .unwrap();
        assert_eq!(report["ok"], true, "{report}");
        assert_eq!(report["applied"], false);
        assert!(report["narration"]
            .as_str()
            .unwrap()
            .contains("world holds"));
    }
}
