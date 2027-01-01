//! Speaking a line to the desk instead of typing it.

use super::live_words::LiveWords;
use super::*;
use enedi_core::voice::HEARD_NOTHING;

impl Studio {
    /// Puts a line in the composer. Family chips suggest speech; they do not fire a check.
    pub fn desk_prompt(&mut self, text: &str) {
        self.desk_line = TextEdit::new(text);
    }

    pub fn toggle_recording(&mut self) {
        if self.desk_recording.is_some() {
            self.finish_recording();
            // Pressing the mic took the focus. Return sends the line from here.
            self.desk_line.focused = true;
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
                // The box keeps its caret in view only while it has the focus, and the
                // newest words are at the end of the line.
                self.desk_line.focused = true;
                self.desk_live = Some(LiveWords::new(&self.desk_line));
            }
            Err(error) => self.desk_voice_note = error,
        }
    }

    pub fn cancel_recording(&mut self) {
        self.desk_recording = None;
        self.desk_transcription = None;
        if let Some(live) = self.desk_live.take() {
            live.cancel(&mut self.desk_line);
        }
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
        let from = self.desk_live.as_mut().map_or(0, |live| {
            live.keep_edits(&self.desk_line);
            live.start()
        });
        if from > 0 && recording.length() <= from {
            // The person made every word their own, and nothing was said since.
            self.cancel_recording();
            return;
        }
        match recording.stop(from) {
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
            self.poll_live_words()
        }
    }

    /// Show the words heard so far, and ask for the next ones.
    fn poll_live_words(&mut self) -> bool {
        let (Some((port, _, recording)), Some(live), Some(desk)) = (
            self.desk_recording.as_ref(),
            self.desk_live.as_mut(),
            self.desk.as_ref(),
        ) else {
            return false;
        };
        let changed = live.take(&mut self.desk_line);
        let rate = recording.rate();
        if let Some(from) = live.due(rate, recording.length()) {
            live.ask(rate, recording.heard(from), |wav| {
                crate::table::live_words_later(*port, desk.token().to_string(), wav)
            });
        }
        changed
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
        if !still_here {
            self.cancel_recording();
            return true;
        }
        self.desk_transcription = None;
        let live = self
            .desk_live
            .take()
            .unwrap_or_else(|| LiveWords::new(&self.desk_line));
        match result {
            Ok(text) => {
                self.desk_voice_note.clear();
                if !live.finish(&mut self.desk_line, &text) {
                    self.desk_voice_note = VOICE_EDITED.into();
                }
            }
            // The pause after the person's own last edit held no words.
            Err(error) if live.start() > 0 && error.contains(HEARD_NOTHING) => {
                self.desk_voice_note.clear();
            }
            Err(error) => self.desk_voice_note = error,
        }
        true
    }
}
