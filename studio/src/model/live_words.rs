//! Dictated words shown in the composer while the person is still speaking.
//!
//! The speech so far is decoded again every half second or so, and the words in
//! the box are replaced each time, so a word can still change as more is heard.
//! After a pause the phrase before it is settled, which keeps each decode short.
//! When the person stops, the whole recording is decoded once more, and those
//! words take the place of these.
//!
//! An edit to the box is never undone. The text becomes the person's own, and
//! only what is said after the words they saw is added to it.

use rune::TextEdit;
use std::sync::mpsc::{Receiver, TryRecvError};

/// The words in one reply. None when the model was busy with another clip.
pub type Heard = Result<Option<String>, String>;

/// Speech between two decodes, in seconds.
const STEP: f32 = 0.5;
/// Speech before the first decode of a phrase, in seconds. In less than this the
/// model hears words that nobody said.
const FIRST: f32 = 0.8;
/// A phrase this long, in seconds, is settled at its last pause.
const LONG: usize = 8;

struct Ask {
    /// The sample where the clip ended.
    end: usize,
    settles: bool,
    begun: web_time::Instant,
    receive: Receiver<Heard>,
}

pub struct LiveWords {
    /// What the box held before the words below.
    draft: String,
    shown: String,
    /// The words of the phrases that are over.
    settled: String,
    /// The sample where the words after the draft begin.
    start: usize,
    /// The sample where the phrase being spoken begins.
    phrase: usize,
    /// The sample up to which the shown words were heard.
    heard: usize,
    /// The sample up to which a decode was last asked for.
    asked: usize,
    /// How long the last decode took, in seconds.
    took: f32,
    waiting: Option<Ask>,
    off: bool,
}

fn join(before: &str, words: &str) -> String {
    match (before.trim_end(), words) {
        (_, "") => before.into(),
        ("", words) => words.into(),
        (before, words) => format!("{before} {words}"),
    }
}

/// Put text in the box. A caret the person left inside the line stays there.
fn write(line: &mut TextEdit, text: &str) {
    let (anchor, focus) = (line.anchor, line.focus);
    let at_end = anchor == line.text.len() && focus == line.text.len();
    line.replace_text(text);
    if !at_end && text.is_char_boundary(anchor) && text.is_char_boundary(focus) {
        line.set_selection(anchor, focus);
    }
}

impl LiveWords {
    pub fn new(line: &TextEdit) -> Self {
        Self {
            draft: line.text.clone(),
            shown: String::new(),
            settled: String::new(),
            start: 0,
            phrase: 0,
            heard: 0,
            asked: 0,
            took: 0.0,
            waiting: None,
            off: false,
        }
    }

    fn text(&self) -> String {
        join(&self.draft, &self.shown)
    }

    /// The sample from which the finished recording is decoded.
    pub fn start(&self) -> usize {
        self.start
    }

    /// Whether any spoken words have reached the box.
    pub fn any(&self) -> bool {
        self.heard > 0
    }

    /// Make an edited line the person's own, with the words they saw in it.
    pub fn keep_edits(&mut self, line: &TextEdit) {
        if line.text == self.text() {
            return;
        }
        self.draft = line.text.clone();
        self.shown.clear();
        self.settled.clear();
        self.start = self.heard;
        self.phrase = self.heard;
        self.asked = self.heard;
        self.waiting = None;
    }

    /// Put newly heard words in the box. True when it changed.
    pub fn take(&mut self, line: &mut TextEdit) -> bool {
        self.keep_edits(line);
        let Some(ask) = self.waiting.as_ref() else {
            return false;
        };
        // An input method is in the middle of a word. The reply can wait.
        if line.is_composing() {
            return false;
        }
        let reply = match ask.receive.try_recv() {
            Ok(reply) => reply,
            Err(TryRecvError::Empty) => return false,
            Err(TryRecvError::Disconnected) => Err(String::new()),
        };
        self.took = ask.begun.elapsed().as_secs_f32();
        let (end, settles) = (ask.end, ask.settles);
        self.waiting = None;
        let words = match reply {
            Ok(Some(words)) => words,
            Ok(None) => return false,
            // The whole recording is still decoded at the end, which says what is wrong.
            Err(_) => {
                self.off = true;
                return false;
            }
        };
        if settles {
            // The words after the pause come with the next reply.
            self.settled = join(&self.settled, &words);
            self.phrase = end;
            self.asked = end;
            return false;
        }
        self.heard = end;
        self.shown = join(&self.settled, &words);
        let text = self.text();
        if line.text == text {
            return false;
        }
        write(line, &text);
        true
    }

    /// Where the speech to decode next begins, when it is time for another decode.
    /// A slow computer rests between decodes for as long as one takes.
    pub fn due(&self, rate: u32, length: usize) -> Option<usize> {
        let samples = |seconds: f32| ((seconds * rate as f32) as usize).max(1);
        let next = (self.asked + samples(self.took.max(STEP))).max(self.phrase + samples(FIRST));
        (!self.off && self.waiting.is_none() && length >= next).then_some(self.phrase)
    }

    /// Ask for the words in `speech`, which begins where `due` said.
    pub fn ask(
        &mut self,
        rate: u32,
        mut speech: Vec<i16>,
        send: impl FnOnce(Vec<u8>) -> Receiver<Heard>,
    ) {
        let long = speech.len() >= rate as usize * LONG;
        let pause = if long {
            enedi_core::wav::last_pause(rate, &speech)
        } else {
            None
        };
        if let Some(pause) = pause {
            speech.truncate(pause);
        }
        self.asked = self.phrase + speech.len();
        self.waiting = Some(Ask {
            end: self.asked,
            settles: pause.is_some(),
            begun: web_time::Instant::now(),
            receive: send(enedi_core::wav::encode(rate, &speech)),
        });
    }

    /// Put the words of the finished recording in place of the shown ones.
    /// False when the person has changed those words, and the line was left alone.
    pub fn finish(self, line: &mut TextEdit, words: &str) -> bool {
        let text = if line.text == self.text() {
            join(&self.draft, words)
        } else if self.shown.is_empty() {
            join(&line.text, words)
        } else if let Some(at) = line.text.rfind(&self.shown) {
            let after = &line.text[at + self.shown.len()..];
            format!("{}{words}{after}", &line.text[..at])
        } else {
            return false;
        };
        write(line, &text);
        true
    }

    /// Take the shown words out again, unless the person has changed the line.
    pub fn cancel(self, line: &mut TextEdit) {
        if !self.shown.is_empty() && line.text == self.text() {
            write(line, &self.draft);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::channel;

    const RATE: u32 = 16_000;

    fn reply(live: &mut LiveWords, line: &mut TextEdit, speech: Vec<i16>, heard: Heard) -> bool {
        let (send, receive) = channel();
        live.ask(RATE, speech, |_| receive);
        send.send(heard).unwrap();
        live.took = 0.0;
        live.take(line)
    }

    fn says(live: &mut LiveWords, line: &mut TextEdit, seconds: usize, words: &str) -> bool {
        let speech = vec![9000; RATE as usize * seconds];
        reply(live, line, speech, Ok(Some(words.into())))
    }

    #[test]
    fn words_grow_and_change_after_the_draft_until_the_last_decode() {
        let mut line = TextEdit::new("Quietly,");
        line.focused = true;
        let mut live = LiveWords::new(&line);
        assert_eq!(live.due(RATE, 12_000), None);
        assert_eq!(live.due(RATE, 12_800), Some(0));
        assert!(!says(&mut live, &mut line, 1, ""));
        assert_eq!(line.text, "Quietly,");
        assert!(says(&mut live, &mut line, 2, "I owe"));
        assert_eq!(line.text, "Quietly, I owe");
        assert!(says(&mut live, &mut line, 3, "I open the"));
        assert_eq!(line.text, "Quietly, I open the");
        assert!(line.focused && line.focus == line.text.len());
        assert!(live.finish(&mut line, "I open the door."));
        assert_eq!(line.text, "Quietly, I open the door.");
    }

    #[test]
    fn a_long_phrase_settles_at_its_pause_and_the_next_one_follows_it() {
        let mut line = TextEdit::new("");
        let mut live = LiveWords::new(&line);
        says(&mut live, &mut line, 7, "I open the door. And then");
        let mut speech = vec![9000; RATE as usize * 6];
        speech.extend(vec![0; RATE as usize]);
        speech.extend(vec![9000; RATE as usize * 2]);
        let heard = Ok(Some("I open the door.".into()));
        assert!(!reply(&mut live, &mut line, speech, heard));
        assert_eq!(line.text, "I open the door. And then", "nothing flickers");
        let pause = RATE as usize * 13 / 2;
        assert_eq!(live.due(RATE, RATE as usize * 9), Some(pause));
        says(&mut live, &mut line, 3, "And then I run.");
        assert_eq!(line.text, "I open the door. And then I run.");
        assert_eq!(live.start(), 0, "the last decode still hears everything");
    }

    #[test]
    fn an_edit_is_kept_and_only_later_speech_is_added() {
        let mut line = TextEdit::new("");
        let mut live = LiveWords::new(&line);
        says(&mut live, &mut line, 2, "I open the store");
        let (_send, receive) = channel();
        live.ask(RATE, vec![9000; RATE as usize * 3], |_| receive);
        write(&mut line, "I open the door");
        assert!(!live.take(&mut line));
        assert_eq!(live.start(), RATE as usize * 2);
        assert_eq!(live.due(RATE, RATE as usize * 3), Some(RATE as usize * 2));
        says(&mut live, &mut line, 1, "slowly");
        assert_eq!(line.text, "I open the door slowly");
        live.cancel(&mut line);
        assert_eq!(line.text, "I open the door");
    }

    #[test]
    fn the_last_words_go_where_the_shown_ones_still_stand() {
        let shown = || {
            let mut line = TextEdit::new("");
            let mut live = LiveWords::new(&line);
            says(&mut live, &mut line, 2, "open the");
            (live, line)
        };
        let (live, mut line) = shown();
        write(&mut line, "I open the, please");
        assert!(live.finish(&mut line, "open the door"));
        assert_eq!(line.text, "I open the door, please");
        let (live, mut line) = shown();
        write(&mut line, "shut it");
        assert!(!live.finish(&mut line, "open the door"));
        assert_eq!(line.text, "shut it");
        let (live, mut line) = shown();
        live.cancel(&mut line);
        assert_eq!(line.text, "");
        let mut line = TextEdit::new("");
        let live = LiveWords::new(&line);
        write(&mut line, "typed meanwhile");
        assert!(live.finish(&mut line, "and said"));
        assert_eq!(line.text, "typed meanwhile and said");
    }

    #[test]
    fn a_busy_model_is_asked_again_and_a_failed_one_is_left_alone() {
        let mut line = TextEdit::new("");
        let mut live = LiveWords::new(&line);
        let speech = || vec![9000; RATE as usize];
        assert!(!reply(&mut live, &mut line, speech(), Ok(None)));
        assert!(live.due(RATE, RATE as usize * 2).is_some());
        live.took = 3.0;
        assert!(live.due(RATE, RATE as usize * 2).is_none(), "it rests");
        assert!(!reply(&mut live, &mut line, speech(), Err("gone".into())));
        assert_eq!(live.due(RATE, RATE as usize * 60), None);
        assert!(!live.any());
    }

    #[test]
    fn a_caret_inside_the_line_stays_where_it_was() {
        let mut line = TextEdit::new("I run");
        let mut live = LiveWords::new(&line);
        line.set_caret(1);
        says(&mut live, &mut line, 2, "away");
        assert_eq!((line.text.as_str(), line.focus), ("I run away", 1));
    }
}
