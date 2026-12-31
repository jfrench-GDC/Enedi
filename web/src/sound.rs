//! The scene mixer, the demo's ambience and the Studio film. Nothing plays
//! until the visitor asks, and nothing keeps playing out of sight.

use std::cell::RefCell;

use wasm_bindgen::prelude::*;
use web_sys::{HtmlAudioElement, HtmlDialogElement, HtmlInputElement, HtmlVideoElement};

use crate::bind::{self, by_id, html_by_id, yes};
use crate::html::esc;

const AUDIO: &str = "assets/enedi/audio/";

struct Layer {
    audio: HtmlAudioElement,
    slider: HtmlInputElement,
    start: i64,
}

thread_local! {
    static MIXER: RefCell<Vec<Layer>> = const { RefCell::new(Vec::new()) };
    static AMBIENCE: RefCell<Vec<HtmlAudioElement>> = const { RefCell::new(Vec::new()) };
}

/// `tracks` is each sound file of the scene and how loud its author set it.
pub fn start(tracks: &[(String, f64)]) {
    start_mixer(tracks);
    start_ambience(tracks);
    start_film();
    bind::on(&bind::document(), "visibilitychange", |_| {
        if bind::document().hidden() {
            silence();
            mute_dock();
            if let Some(video) = film_video() {
                let _ = video.pause();
            }
        }
    });
}

fn load(file: &str, volume: f64) -> Option<HtmlAudioElement> {
    let audio = HtmlAudioElement::new().ok()?;
    audio.set_loop(true);
    audio.set_preload("none");
    audio.set_src(&format!("{AUDIO}{file}"));
    audio.set_volume(volume.min(1.0));
    Some(audio)
}

fn title(file: &str) -> String {
    let name = file.trim_end_matches(".mp3").replace('-', " ");
    let mut chars = name.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

fn set_level(layer: &Layer, percent: i64) {
    let shown = format!("{percent}%");
    bind::style(&layer.slider, "--fill", &shown);
    if let Some(level) = layer
        .slider
        .previous_element_sibling()
        .and_then(|label| bind::find_in(&label, "output"))
    {
        level.set_text_content(Some(&shown));
    }
    layer.audio.set_volume((percent as f64 / 200.0).min(1.0));
}

fn start_mixer(tracks: &[(String, f64)]) {
    let rows: String = tracks
        .iter()
        .map(|(file, gain)| {
            let start = (gain.min(1.0) * 100.0).round();
            let name = esc(&title(file));
            format!("<div class=\"mix-row\"><label><span>{name}</span><output>{start}%</output></label><input type=\"range\" min=\"0\" max=\"100\" value=\"{start}\" aria-label=\"{name} volume\"></div>")
        })
        .collect();
    bind::set_html("tracks", &rows);
    let mut mixer = Vec::new();
    for ((file, gain), slider) in tracks.iter().zip(bind::all("#tracks input")) {
        let (Some(audio), Ok(slider)) = (load(file, 0.0), slider.dyn_into::<HtmlInputElement>())
        else {
            continue;
        };
        let layer = Layer {
            audio,
            slider,
            start: (gain.min(1.0) * 100.0).round() as i64,
        };
        set_level(&layer, layer.start);
        let at = mixer.len();
        bind::on(&layer.slider, "input", move |_| {
            MIXER.with_borrow(|mixer| {
                let layer = &mixer[at];
                set_level(layer, layer.slider.value().parse().unwrap_or(0));
            });
        });
        mixer.push(layer);
    }
    MIXER.set(mixer);

    if let Some(play) = by_id("mix-play") {
        bind::on(&play, "click", |_| {
            if is_on("mix-play") {
                return silence();
            }
            mute_dock();
            label_mixer(true, "❚❚ Pause scene");
            let layers = MIXER.with_borrow(|mixer| {
                mixer
                    .iter()
                    .filter(|layer| layer.slider.value() != "0")
                    .map(|layer| layer.audio.clone())
                    .collect::<Vec<_>>()
            });
            play_all(&layers, || {
                silence();
                bind::set_text("mix-play", "Retry sound");
            });
        });
    }
    if let Some(reset) = by_id("mix-reset") {
        bind::on(&reset, "click", |_| {
            MIXER.with_borrow(|mixer| {
                for layer in mixer {
                    layer.slider.set_value(&layer.start.to_string());
                    set_level(layer, layer.start);
                }
            });
        });
    }
    if let Some(tracks) = html_by_id("tracks") {
        bind::watch_view(&[tracks], 0.0, "0px", |entry, _| {
            if !entry.is_intersecting() {
                silence();
            }
        });
    }
}

fn is_on(id: &str) -> bool {
    by_id(id).is_some_and(|el| el.get_attribute("aria-pressed").as_deref() == Some("true"))
}

fn label_mixer(on: bool, text: &str) {
    bind::set_attr("mix-play", "aria-pressed", yes(on));
    bind::set_text("mix-play", text);
}

/// Stop the mixer.
pub fn silence() {
    MIXER.with_borrow(|mixer| {
        for layer in mixer {
            let _ = layer.audio.pause();
        }
    });
    label_mixer(false, "▶ Play scene");
}

/// Play every layer. `refused` runs when the browser lets none of them start.
fn play_all(layers: &[HtmlAudioElement], refused: impl FnOnce() + 'static) {
    let started = js_sys::Array::new();
    for layer in layers {
        if let Ok(promise) = layer.play() {
            started.push(&promise);
        }
    }
    if started.length() == 0 {
        return;
    }
    let mut refused = Some(refused);
    let check = Closure::wrap(Box::new(move |results: JsValue| {
        let all = js_sys::Array::from(&results).iter().all(|result| {
            js_sys::Reflect::get(&result, &"status".into()).is_ok_and(|status| status == "rejected")
        });
        if all {
            if let Some(refused) = refused.take() {
                refused();
            }
        }
    }) as Box<dyn FnMut(JsValue)>);
    let _ = js_sys::Promise::all_settled(&started).then(&check);
    check.forget();
}

fn start_ambience(tracks: &[(String, f64)]) {
    AMBIENCE.set(
        tracks
            .iter()
            .filter_map(|(file, gain)| load(file, gain * 0.28))
            .collect(),
    );
    let Some(sound) = by_id("dock-sound") else {
        return;
    };
    bind::on(&sound, "click", |_| {
        if is_on("dock-sound") {
            return mute_dock();
        }
        silence();
        label_dock(true, "Sound on");
        let layers = AMBIENCE.with_borrow(Clone::clone);
        play_all(&layers, || {
            if is_on("dock-sound") {
                mute_dock();
                label_dock(false, "Retry sound");
            }
        });
    });
    if let Some(play) = html_by_id("play") {
        bind::watch_view(&[play], 0.0, "0px", |entry, _| {
            if !entry.is_intersecting() {
                mute_dock();
            }
        });
    }
}

fn label_dock(on: bool, text: &str) {
    let Some(sound) = by_id("dock-sound") else {
        return;
    };
    let _ = sound.set_attribute("aria-pressed", yes(on));
    if let Some(label) = bind::find_in(&sound, "span") {
        label.set_text_content(Some(text));
    }
}

fn mute_dock() {
    AMBIENCE.with_borrow(|layers| {
        for layer in layers {
            let _ = layer.pause();
        }
    });
    label_dock(false, "Sound off");
}

fn film_video() -> Option<HtmlVideoElement> {
    bind::find("#walkthrough video").and_then(|video| video.dyn_into().ok())
}

fn start_film() {
    for button in bind::query_all("[data-film]") {
        bind::on(&button, "click", |_| {
            silence();
            mute_dock();
            let Some(video) = film_video() else { return };
            if !video.has_attribute("src") {
                let (wide, tall) = (bind::view_width(), bind::view_height());
                let sharp = wide.max(tall) * bind::window().device_pixel_ratio() >= 2400.0;
                let name = if sharp && wide >= 1100.0 {
                    "data-src-uhd"
                } else {
                    "data-src-hd"
                };
                if let Some(src) = video.get_attribute(name) {
                    video.set_src(&src);
                }
            }
            bind::show_dialog("walkthrough");
            // The native controls are there if it may not start by itself.
            bind::settle(video.play());
        });
    }
    if let Some(film) =
        by_id("walkthrough").and_then(|film| film.dyn_into::<HtmlDialogElement>().ok())
    {
        bind::on(&film, "close", |_| {
            if let Some(video) = film_video() {
                let _ = video.pause();
            }
        });
    }
}
