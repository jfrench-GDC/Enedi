//! The application logic of the Enedi website.
//!
//! Semantic markup and stylesheets stay in the HTML pages. DOM and storage live
//! in [`bind`].

pub mod demo;
pub mod dice;
pub mod html;
pub mod preview;
pub mod waitlist;
pub mod waitlist_questions;

#[cfg(target_arch = "wasm32")]
mod bind;
#[cfg(target_arch = "wasm32")]
mod minster;
#[cfg(target_arch = "wasm32")]
mod sections;
#[cfg(target_arch = "wasm32")]
mod site;
#[cfg(target_arch = "wasm32")]
mod sound;
#[cfg(target_arch = "wasm32")]
mod waitlist_ui;

#[cfg(target_arch = "wasm32")]
#[wasm_bindgen::prelude::wasm_bindgen(start)]
pub fn start() {
    site::start();
}
