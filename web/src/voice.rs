//! Player voice status. The host owns transcription; the desk only reports it.

use serde_json::Value;

pub fn voice_note(status: &Value, can_record: bool, recorder_wired: bool) -> String {
    let ok = status.get("ok").and_then(Value::as_bool).unwrap_or(false);
    if !ok {
        return status
            .get("detail")
            .and_then(Value::as_str)
            .filter(|detail| !detail.is_empty())
            .unwrap_or("Voice is unavailable.")
            .to_string();
    }
    if !can_record {
        return "Plain HTTP blocks the browser mic — tap Voice to upload a recording, or use the keyboard's dictation.".into();
    }
    if !recorder_wired {
        return "Voice is ready. Type the turn, or use the keyboard's dictation.".into();
    }
    "Tap Voice, talk, then tap Stop.".into()
}

pub fn voice_mic_enabled(status: &Value, can_record: bool, recorder_wired: bool) -> bool {
    status.get("ok").and_then(Value::as_bool).unwrap_or(false) && can_record && recorder_wired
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
        let note = voice_note(&waiting, true, false);
        assert_eq!(note, "Parakeet Unified English 0.6B is not downloaded yet.");
        assert!(!note.contains("Checking the host's voice"));
        assert!(!voice_mic_enabled(&waiting, true, false));
    }

    #[test]
    fn an_unreachable_host_replaces_the_checking_placeholder() {
        let note = voice_note(&unreachable_voice(), true, false);
        assert_eq!(note, "The host's voice service is unreachable.");
    }

    #[test]
    fn a_ready_host_without_a_recorder_does_not_invite_a_dead_voice_tap() {
        let ready = json!({"ok": true, "detail": "ready"});
        let note = voice_note(&ready, true, false);
        assert!(note.contains("Type the turn"), "{note}");
        assert!(!voice_mic_enabled(&ready, true, false));
        assert!(voice_mic_enabled(&ready, true, true));
    }
}
