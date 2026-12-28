//! Player voice status. The host owns transcription; the desk only reports it.

use serde_json::Value;

pub fn voice_note(status: &Value, can_record: bool) -> String {
    if !voice_ready(status) {
        return status
            .get("detail")
            .and_then(Value::as_str)
            .filter(|detail| !detail.is_empty())
            .unwrap_or("Voice is unavailable.")
            .to_string();
    }
    if !can_record {
        return "This page cannot open the microphone. Tap Voice to send a recording, or use the keyboard's dictation.".into();
    }
    "Tap Voice, talk, then tap Stop.".into()
}

pub fn voice_ready(status: &Value) -> bool {
    status.get("ok").and_then(Value::as_bool).unwrap_or(false)
}

/// What the composer holds once the host has heard a recording. The words join
/// a line already begun, and nothing is sent.
pub fn heard(draft: &str, reply: &Value) -> Result<(String, String), String> {
    let text = reply["text"].as_str().unwrap_or("").trim();
    if !voice_ready(reply) || text.is_empty() {
        return Err(reply["error"]
            .as_str()
            .unwrap_or("The host could not make out any words.")
            .into());
    }
    let draft = [draft.trim(), text].join(" ").trim().to_string();
    let took = reply["ms"].as_f64().unwrap_or(0.0) / 1000.0;
    let note = if took > 0.0 {
        format!("Heard in {took:.1}s. Tap Voice to add more.")
    } else {
        "Tap Voice to add more.".into()
    };
    Ok((draft, note))
}

pub fn unreachable_voice() -> Value {
    serde_json::json!({
        "ok": false,
        "detail": "The host's voice service is unreachable."
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn a_fresh_desk_does_not_keep_the_checking_placeholder() {
        let waiting =
            json!({"ok": false, "detail": "Parakeet Unified English 0.6B is not downloaded yet."});
        let note = voice_note(&waiting, true);
        assert_eq!(note, "Parakeet Unified English 0.6B is not downloaded yet.");
        assert!(!note.contains("Checking the host's voice"));
        assert!(!voice_ready(&waiting));
    }

    #[test]
    fn an_unreachable_host_replaces_the_checking_placeholder() {
        let note = voice_note(&unreachable_voice(), true);
        assert_eq!(note, "The host's voice service is unreachable.");
    }

    #[test]
    fn a_ready_host_offers_the_microphone_or_a_file() {
        let ready = json!({"ok": true, "detail": "ready"});
        assert!(voice_note(&ready, true).contains("tap Stop"));
        assert!(voice_note(&ready, false).contains("send a recording"));
    }

    #[test]
    fn heard_words_join_the_draft_and_silence_leaves_it() {
        let reply = json!({"ok": true, "text": " I knock twice. ", "ms": 1240});
        let (draft, note) = heard("Quietly, ", &reply).unwrap();
        assert_eq!(draft, "Quietly, I knock twice.");
        assert!(note.starts_with("Heard in 1.2s."));
        assert_eq!(heard("", &reply).unwrap().0, "I knock twice.");
        assert!(heard("Quietly", &json!({"ok": true, "text": ""})).is_err());
        let refused = json!({"error": "Dictation is not installed."});
        assert_eq!(
            heard("", &refused).unwrap_err(),
            "Dictation is not installed."
        );
    }
}
