//! Microphone capture in the browser, for a reviewed composer draft. The
//! player's desk and Studio's browser build share it.
//!
//! The browser asks the person first, so a recording begins by waiting. The
//! desk polls it, and a refusal ends it with words that say what to do next.

use std::cell::RefCell;
use std::rc::Rc;

use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::JsFuture;

const SECONDS: u32 = 60;

enum Phase {
    Asking,
    Listening(Capture),
    Failed(String),
    Stopped,
}

struct Shared {
    phase: Phase,
    samples: Vec<i16>,
    rate: u32,
}

/// The open microphone. Dropping it turns the browser's recording light off.
struct Capture {
    stream: web_sys::MediaStream,
    context: web_sys::AudioContext,
    tap: web_sys::ScriptProcessorNode,
    _hear: Closure<dyn FnMut(web_sys::AudioProcessingEvent)>,
}

impl Drop for Capture {
    fn drop(&mut self) {
        self.tap.set_onaudioprocess(None);
        let _ = self.tap.disconnect();
        release(&self.stream);
        let _ = self.context.close();
    }
}

pub struct Recording {
    shared: Rc<RefCell<Shared>>,
}

impl Drop for Recording {
    fn drop(&mut self) {
        // A permission granted after a cancel finds this and lets the microphone go.
        self.shared.borrow_mut().phase = Phase::Stopped;
    }
}

impl Recording {
    pub fn start() -> Result<Self, String> {
        let window = web_sys::window().ok_or("No browser window.")?;
        if !window.is_secure_context() {
            return Err(INSECURE.into());
        }
        let devices = window.navigator().media_devices().map_err(|_| INSECURE)?;
        let wants = web_sys::MediaStreamConstraints::new();
        wants.set_audio(&JsValue::TRUE);
        let asked = devices
            .get_user_media_with_constraints(&wants)
            .map_err(|error| refusal(&error))?;
        // Opened while the person's press still counts, or it may stay silent.
        let context = web_sys::AudioContext::new().map_err(|error| refusal(&error))?;
        let shared = Rc::new(RefCell::new(Shared {
            phase: Phase::Asking,
            samples: Vec::new(),
            rate: 0,
        }));
        let held = Rc::clone(&shared);
        wasm_bindgen_futures::spawn_local(async move {
            let answer = JsFuture::from(asked).await;
            let stream: Result<web_sys::MediaStream, JsValue> =
                answer.and_then(|stream| stream.dyn_into());
            if matches!(held.borrow().phase, Phase::Stopped) {
                if let Ok(stream) = stream {
                    release(&stream);
                }
                let _ = context.close();
                return;
            }
            let next = match stream {
                Ok(stream) => match listen(&stream, &context, &held) {
                    Ok((tap, hear)) => Phase::Listening(Capture {
                        stream,
                        context,
                        tap,
                        _hear: hear,
                    }),
                    Err(error) => {
                        release(&stream);
                        let _ = context.close();
                        Phase::Failed(refusal(&error))
                    }
                },
                Err(error) => {
                    let _ = context.close();
                    Phase::Failed(refusal(&error))
                }
            };
            held.borrow_mut().phase = next;
        });
        Ok(Self { shared })
    }

    /// Whether nothing is heard yet: the person has not allowed the microphone,
    /// or it is still warming up and would miss the first words.
    pub fn asking(&self) -> bool {
        let shared = self.shared.borrow();
        match shared.phase {
            Phase::Asking => true,
            Phase::Listening(_) => shared.samples.is_empty(),
            Phase::Failed(_) | Phase::Stopped => false,
        }
    }

    pub fn finished(&self) -> bool {
        let shared = self.shared.borrow();
        match &shared.phase {
            Phase::Asking => false,
            Phase::Listening(capture) => {
                shared.samples.len() >= (shared.rate * SECONDS) as usize || !capture.stream.active()
            }
            Phase::Failed(_) | Phase::Stopped => true,
        }
    }

    pub fn rate(&self) -> u32 {
        self.shared.borrow().rate
    }

    /// How many samples have been heard.
    pub fn length(&self) -> usize {
        self.shared.borrow().samples.len()
    }

    /// What was heard from a sample on, while the recording goes on.
    pub fn heard(&self, from: usize) -> Vec<i16> {
        let shared = self.shared.borrow();
        shared.samples.get(from..).unwrap_or_default().to_vec()
    }

    /// End the recording and give the sound from a sample on.
    pub fn stop(self, from: usize) -> Result<Vec<u8>, String> {
        let mut shared = self.shared.borrow_mut();
        match std::mem::replace(&mut shared.phase, Phase::Stopped) {
            Phase::Failed(error) => return Err(error),
            Phase::Asking => return Err("Dictation was stopped before it began.".into()),
            Phase::Listening(_) | Phase::Stopped => {}
        }
        let samples = shared.samples.get(from..).unwrap_or_default();
        if samples.is_empty() {
            return Err("No audio was captured. Check the microphone and try again.".into());
        }
        Ok(enedi_core::wav::encode(shared.rate, samples))
    }
}

const INSECURE: &str =
    "The browser allows the microphone only on a secure page. You can still type your line.";

type Tap = (
    web_sys::ScriptProcessorNode,
    Closure<dyn FnMut(web_sys::AudioProcessingEvent)>,
);

fn listen(
    stream: &web_sys::MediaStream,
    context: &web_sys::AudioContext,
    shared: &Rc<RefCell<Shared>>,
) -> Result<Tap, JsValue> {
    let source = context.create_media_stream_source(stream)?;
    let tap = context.create_script_processor_with_buffer_size_and_number_of_input_channels_and_number_of_output_channels(4096, 1, 1)?;
    let rate = context.sample_rate() as u32;
    shared.borrow_mut().rate = rate;
    let limit = (rate * SECONDS) as usize;
    let into = Rc::clone(shared);
    let hear = Closure::new(move |event: web_sys::AudioProcessingEvent| {
        let Ok(heard) = event
            .input_buffer()
            .and_then(|buffer| buffer.get_channel_data(0))
        else {
            return;
        };
        let mut shared = into.borrow_mut();
        let room = limit.saturating_sub(shared.samples.len());
        shared.samples.extend(
            heard
                .iter()
                .take(room)
                .map(|sample| (sample.clamp(-1.0, 1.0) * f32::from(i16::MAX)) as i16),
        );
    });
    tap.set_onaudioprocess(Some(hear.as_ref().unchecked_ref()));
    source.connect_with_audio_node(&tap)?;
    // The tap runs only while it is connected. It writes silence.
    tap.connect_with_audio_node(&context.destination())?;
    let _ = context.resume();
    Ok((tap, hear))
}

fn release(stream: &web_sys::MediaStream) {
    for track in stream.get_tracks().iter() {
        if let Ok(track) = track.dyn_into::<web_sys::MediaStreamTrack>() {
            track.stop();
        }
    }
}

fn refusal(error: &JsValue) -> String {
    let name = error
        .dyn_ref::<web_sys::DomException>()
        .map(web_sys::DomException::name)
        .unwrap_or_default();
    match name.as_str() {
        "NotAllowedError" => {
            "The microphone is blocked for this page. Allow it in the browser's site settings, or type your line."
        }
        "NotFoundError" => "No microphone was found. You can still type your line.",
        "NotReadableError" => {
            "Another program is using the microphone. Close it and try again, or type your line."
        }
        "SecurityError" => INSECURE,
        _ => "The browser could not open the microphone. You can still type your line.",
    }
    .into()
}
