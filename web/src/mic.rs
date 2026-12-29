//! The player's Voice button. The page records, the host writes the words down,
//! and they wait in the composer for the player to read before anything is sent.

use std::cell::RefCell;

use serde_json::Value;
use wasm_bindgen::prelude::*;
use wasm_bindgen_futures::{spawn_local, JsFuture};

use crate::bind::{self, by_id, fetch_json, set_input, set_text};
use crate::recording::Recording;
use crate::voice;

const POLL_MS: i32 = 200;

#[derive(Default)]
struct Mic {
    ready: bool,
    sending: bool,
    open: Option<Recording>,
}

thread_local! {
    static MIC: RefCell<Mic> = RefCell::default();
}

pub async fn load() {
    let status = match fetch_json("/api/voice", "GET", None).await {
        Ok((code, data)) if code < 400 => data,
        _ => voice::unreachable_voice(),
    };
    MIC.with(|mic| mic.borrow_mut().ready = voice::voice_ready(&status));
    note(&voice::voice_note(&status, can_record()));
    bind_controls();
    show();
}

fn can_record() -> bool {
    bind::window().is_secure_context() && bind::window().navigator().media_devices().is_ok()
}

fn note(text: &str) {
    set_text("mic-note", text);
}

fn button() -> Option<web_sys::HtmlButtonElement> {
    by_id("mic")?.dyn_into().ok()
}

fn show() {
    let Some(button) = button() else { return };
    let (off, open) = MIC.with(|mic| {
        let mic = mic.borrow();
        (mic.sending || !mic.ready, mic.open.is_some())
    });
    button.set_disabled(off);
    button.set_text_content(Some(if open { "Stop" } else { "Voice" }));
    let _ = button.class_list().toggle_with_force("recording", open);
}

fn bind_controls() {
    let press = Closure::<dyn FnMut()>::new(toggle);
    if let Some(button) = button() {
        button.set_onclick(Some(press.as_ref().unchecked_ref()));
    }
    press.forget();
    let chosen = Closure::<dyn FnMut()>::new(|| {
        let Some(input) =
            by_id("mic-file").and_then(|el| el.dyn_into::<web_sys::HtmlInputElement>().ok())
        else {
            return;
        };
        let file = input.files().and_then(|files| files.get(0));
        input.set_value("");
        if let Some(file) = file {
            spawn_local(async move { send(&file, &file.type_()).await });
        }
    });
    if let Some(input) = by_id("mic-file").and_then(|el| el.dyn_into::<web_sys::HtmlElement>().ok())
    {
        input.set_onchange(Some(chosen.as_ref().unchecked_ref()));
    }
    chosen.forget();
    let escape =
        Closure::<dyn FnMut(web_sys::KeyboardEvent)>::new(|event: web_sys::KeyboardEvent| {
            if event.key() == "Escape" && MIC.with(|mic| mic.borrow_mut().open.take()).is_some() {
                event.prevent_default();
                note("Recording cancelled.");
                show();
            }
        });
    let _ = bind::document()
        .add_event_listener_with_callback("keydown", escape.as_ref().unchecked_ref());
    escape.forget();
    let tick = Closure::<dyn FnMut()>::new(watch);
    let _ = bind::window().set_interval_with_callback_and_timeout_and_arguments_0(
        tick.as_ref().unchecked_ref(),
        POLL_MS,
    );
    tick.forget();
}

fn toggle() {
    if MIC.with(|mic| mic.borrow().open.is_some()) {
        finish();
        return;
    }
    if !can_record() {
        if let Some(input) =
            by_id("mic-file").and_then(|el| el.dyn_into::<web_sys::HtmlElement>().ok())
        {
            input.click();
        }
        return;
    }
    match Recording::start() {
        Ok(recording) => {
            MIC.with(|mic| mic.borrow_mut().open = Some(recording));
            note("Waiting for the microphone. Allow it if the browser asks. Esc cancels.");
        }
        Err(error) => note(&error),
    }
    show();
}

/// The browser answers in its own time, and a recording has a longest length.
fn watch() {
    let state = MIC.with(|mic| {
        mic.borrow()
            .open
            .as_ref()
            .map(|open| (open.asking(), open.finished()))
    });
    match state {
        Some((_, true)) => finish(),
        Some((false, false)) => note("Listening. Tap Stop when you are done, or Esc to cancel."),
        _ => {}
    }
}

fn finish() {
    let Some(recording) = MIC.with(|mic| mic.borrow_mut().open.take()) else {
        return;
    };
    show();
    match recording.stop() {
        Ok(wav) => spawn_local(async move {
            send(&js_sys::Uint8Array::from(wav.as_slice()), "audio/wav").await;
        }),
        Err(error) => note(&error),
    }
}

async fn send(body: &JsValue, kind: &str) {
    MIC.with(|mic| mic.borrow_mut().sending = true);
    show();
    note("The host is writing down what you said…");
    let reply = transcribe(body, kind).await;
    match reply.and_then(|reply| voice::heard(&bind::input_value("input"), &reply)) {
        Ok((draft, said)) => {
            set_input("input", &draft);
            if let Some(input) =
                by_id("input").and_then(|el| el.dyn_into::<web_sys::HtmlElement>().ok())
            {
                let _ = input.focus();
            }
            note(&said);
        }
        Err(error) => note(&format!(
            "{error} Tap Voice to try again, or type your line."
        )),
    }
    MIC.with(|mic| mic.borrow_mut().sending = false);
    show();
}

async fn transcribe(body: &JsValue, kind: &str) -> Result<Value, String> {
    let unreachable = |_| "The host could not be reached.".to_string();
    let options = web_sys::RequestInit::new();
    options.set_method("POST");
    options.set_credentials(web_sys::RequestCredentials::SameOrigin);
    options.set_body(body);
    let request = web_sys::Request::new_with_str_and_init("/api/transcribe", &options)
        .map_err(unreachable)?;
    let kind = if kind.is_empty() {
        "application/octet-stream"
    } else {
        kind
    };
    request
        .headers()
        .set("Content-Type", kind)
        .map_err(unreachable)?;
    let response = JsFuture::from(bind::window().fetch_with_request(&request))
        .await
        .map_err(unreachable)?;
    let response: web_sys::Response = response.dyn_into().map_err(unreachable)?;
    let text = JsFuture::from(response.text().map_err(unreachable)?)
        .await
        .map_err(unreachable)?;
    serde_json::from_str(&text.as_string().unwrap_or_default())
        .map_err(|_| "The host sent a reply this page could not read.".into())
}
