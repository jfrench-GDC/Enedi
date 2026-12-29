//! Speaking a line to the desk instead of typing it.

use super::*;

impl Studio {
    /// Puts a line in the composer. Family chips suggest speech; they do not fire a check.
    pub fn desk_prompt(&mut self, text: &str) {
        self.desk_line = TextEdit::new(text);
    }

    pub fn toggle_recording(&mut self) {
        if self.desk_recording.is_some() {
            self.finish_recording();
            return;
        }
        if self.desk_transcription.is_some() {
            return;
        }
        let Some(desk) = self.desk.as_ref() else {
            return;
        };
        let Some(campaign) = self
            .table_state
            .as_ref()
            .and_then(|state| state.get("campaign_id"))
            .cloned()
        else {
            return;
        };
        match crate::recording::Recording::start() {
            Ok(recording) => {
                self.desk_voice_note = if recording.asking() {
                    VOICE_ASKING
                } else {
                    VOICE_LISTENING
                }
                .into();
                self.desk_recording = Some((desk.port, campaign, recording));
            }
            Err(error) => self.desk_voice_note = error,
        }
    }

    pub fn cancel_recording(&mut self) {
        self.desk_recording = None;
        self.desk_transcription = None;
        self.desk_voice_note.clear();
    }

    pub(super) fn recording_at(&self, port: u16, campaign: &serde_json::Value) -> bool {
        self.surface == Surface::Desk
            && !self.editor_open
            && self.desk.as_ref().is_some_and(|desk| desk.port == port)
            && self.table_state.as_ref().is_some_and(|state| {
                state.get("campaign_id") == Some(campaign)
                    && state.get("seated") != Some(&serde_json::Value::Bool(false))
                    && crate::desk::campaign_ending(state).is_none()
            })
    }

    pub(super) fn finish_recording(&mut self) {
        let Some((port, campaign, recording)) = self.desk_recording.take() else {
            return;
        };
        if !self.recording_at(port, &campaign) {
            self.cancel_recording();
            return;
        }
        let token = self.desk.as_ref().unwrap().token().to_string();
        match recording.stop() {
            Ok(wav) => {
                let receive = crate::table::transcribe_later(port, token, wav);
                self.desk_transcription = Some((port, campaign, self.desk_face, receive));
                self.desk_voice_note = "Transcribing…".into();
            }
            Err(error) => self.desk_voice_note = error,
        }
    }

    pub fn poll_recording(&mut self) -> bool {
        let Some((port, campaign, recording)) = self.desk_recording.as_ref() else {
            return false;
        };
        if !self.recording_at(*port, campaign) {
            self.cancel_recording();
            true
        } else if self.desk_voice_note == VOICE_ASKING && !recording.asking() {
            self.desk_voice_note = VOICE_LISTENING.into();
            true
        } else if recording.finished() {
            // Auto-finish like a dictate session that hit the limit.
            self.finish_recording();
            true
        } else {
            false
        }
    }

    pub fn take_transcription(&mut self) -> bool {
        let Some((port, campaign, face, receive)) = self.desk_transcription.as_ref() else {
            return false;
        };
        let result = match receive.try_recv() {
            Ok(result) => result,
            Err(std::sync::mpsc::TryRecvError::Empty) => return false,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                Err("Transcription stopped unexpectedly.".into())
            }
        };
        let still_here = self.desk_face == *face && self.recording_at(*port, campaign);
        self.desk_transcription = None;
        if !still_here {
            self.desk_voice_note.clear();
            return true;
        }
        match result {
            Ok(text) => {
                let draft = self.desk_line.text.trim_end();
                // Dictate appends with a space, not a hard line break.
                self.desk_line = TextEdit::new(&if draft.is_empty() {
                    text
                } else {
                    format!("{draft} {text}")
                });
                self.desk_voice_note.clear();
            }
            Err(error) => self.desk_voice_note = error,
        }
        true
    }
}
