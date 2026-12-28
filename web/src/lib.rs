//! Browser desk, demo, and site application logic.
//!
//! Semantic markup and stylesheets stay in the HTML pages. This crate owns
//! command identity, protocol checks, and the behaviour those pages used to
//! keep in first-party JavaScript. DOM, fetch, and storage live in [`bind`].

pub mod commands;
pub mod desk_load;
pub mod dice;
mod dice_icons;
pub mod gm;
pub mod html;
pub mod panels;
pub mod story;
pub mod theater;
pub mod ui;
pub mod voice;
pub mod waitlist;

#[cfg(target_arch = "wasm32")]
mod bind;
#[cfg(target_arch = "wasm32")]
mod chargen;
#[cfg(target_arch = "wasm32")]
mod design;
#[cfg(target_arch = "wasm32")]
mod desk;
#[cfg(target_arch = "wasm32")]
mod mic;
#[cfg(target_arch = "wasm32")]
mod minster;
#[cfg(target_arch = "wasm32")]
mod qr;
#[cfg(target_arch = "wasm32")]
mod recording;
#[cfg(target_arch = "wasm32")]
mod site;
#[cfg(target_arch = "wasm32")]
mod waitlist_ui;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen(start)]
pub fn start() {
    let path = bind::window()
        .location()
        .pathname()
        .unwrap_or_else(|_| "/".into());
    let page = bind::document()
        .document_element()
        .and_then(|el| el.get_attribute("data-enedi-page"))
        .unwrap_or_default();
    match page.as_str() {
        "player" => desk::start_player(),
        "gm" => desk::start_gm(),
        "join" => desk::start_join(),
        "site" => site::start(),
        _ if path.ends_with("gm.html") || path == "/gm" => desk::start_gm(),
        _ if path.ends_with("join.html") || path == "/join" => desk::start_join(),
        _ if path.ends_with("index.html") || path == "/" || path == "/play" => {
            if bind::document()
                .body()
                .map(|body| body.class_list().contains("press"))
                .unwrap_or(false)
            {
                site::start();
            } else {
                desk::start_player();
            }
        }
        _ => {}
    }
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub fn stamp_command(path: &str, body: &str) -> String {
    let value = serde_json::from_str(body).unwrap_or(serde_json::json!({}));
    bind::stamp(path, &value).to_string()
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub fn settle_command(path: &str, body: &str) {
    let value = serde_json::from_str(body).unwrap_or(serde_json::json!({}));
    bind::settle(path, &value);
}

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen]
pub fn fingerprint_command(path: &str, body: &str) -> String {
    let value = serde_json::from_str(body).unwrap_or(serde_json::json!({}));
    commands::fingerprint(path, &value)
}
