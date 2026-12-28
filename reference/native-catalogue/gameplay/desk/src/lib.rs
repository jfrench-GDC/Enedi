//! Browser bindings for desk command identity and panel markup.
//!
//! The page keeps the outstanding ids in session storage. This module decides
//! which id a retry reuses, and it writes the shared panel markup.

mod chargen;
mod families;
mod panels;

use wasm_bindgen::prelude::*;

#[wasm_bindgen]
pub fn needs_mint(path: &str, body: &str, pending: &str) -> bool {
    let body = serde_json::from_str(body).unwrap_or(serde_json::json!({}));
    let pending = serde_json::from_str(pending).unwrap_or(serde_json::json!({}));
    enedi_core::commands::needs_mint(path, &body, &pending)
}

#[wasm_bindgen]
pub fn stamp(path: &str, body: &str, pending: &str, minted: &str) -> String {
    let body = serde_json::from_str(body).unwrap_or(serde_json::json!({}));
    let pending = serde_json::from_str(pending).unwrap_or(serde_json::json!({}));
    enedi_core::commands::stamp(path, &body, &pending, minted).to_string()
}

#[wasm_bindgen]
pub fn settle(path: &str, body: &str, pending: &str) -> String {
    let body = serde_json::from_str(body).unwrap_or(serde_json::json!({}));
    let pending = serde_json::from_str(pending).unwrap_or(serde_json::json!({}));
    enedi_core::commands::settle(path, &body, &pending).to_string()
}

#[wasm_bindgen]
pub fn fingerprint(path: &str, body: &str) -> String {
    let body = serde_json::from_str(body).unwrap_or(serde_json::json!({}));
    enedi_core::commands::fingerprint(path, &body)
}

#[wasm_bindgen]
pub fn panel_esc(value: &str) -> String {
    panels::esc(value)
}

#[wasm_bindgen]
pub fn panel_signed(value: f64) -> String {
    panels::signed(value)
}

#[wasm_bindgen]
pub fn panel_track(label: &str, current: &str, max: &str, kind: &str) -> String {
    let current = serde_json::from_str(current).unwrap_or(serde_json::Value::Null);
    let max = serde_json::from_str(max).unwrap_or(serde_json::Value::Null);
    panels::track(label, &current, &max, kind)
}

#[wasm_bindgen]
pub fn panel_stat(label: &str, value: &str, note: &str) -> String {
    panels::stat(label, value, note)
}

#[wasm_bindgen]
pub fn panel_ratings(pairs: &str) -> String {
    let pairs = serde_json::from_str(pairs).unwrap_or(serde_json::json!([]));
    panels::ratings(&pairs)
}

#[wasm_bindgen]
pub fn panel_list_block(title: &str, rows: &str) -> String {
    let rows = serde_json::from_str(rows).unwrap_or(serde_json::json!([]));
    panels::list_block(title, &rows)
}

#[wasm_bindgen]
pub fn panel_section(who: &str, body: &str) -> String {
    panels::section(who, body)
}

#[wasm_bindgen]
pub fn panel_pack_cards(items: &str) -> String {
    let items = serde_json::from_str(items).unwrap_or(serde_json::json!([]));
    panels::pack_cards(&items)
}

#[wasm_bindgen]
pub fn panel_framed_pack(label: &str, items: &str, empty_html: &str, has_empty: bool) -> String {
    let items = serde_json::from_str(items).unwrap_or(serde_json::json!([]));
    panels::framed_pack(label, &items, has_empty.then_some(empty_html))
}

#[wasm_bindgen]
pub fn panel_pack_label(state: &str, fallback: &str) -> String {
    let state = serde_json::from_str(state).unwrap_or(serde_json::json!({}));
    panels::pack_label(&state, fallback)
}

#[wasm_bindgen]
pub fn panel_plays_block(chips: &str) -> String {
    panels::plays_block(chips)
}

#[wasm_bindgen]
pub fn panel_append_plays(parts: &str, html: &str, place: &str) -> String {
    let parts = serde_json::from_str(parts).unwrap_or(serde_json::json!({}));
    panels::append_plays(&parts, html, place).to_string()
}

#[wasm_bindgen]
pub fn panel_authored_play(state: &str, show_actions: bool) -> String {
    let state = serde_json::from_str(state).unwrap_or(serde_json::json!({}));
    panels::authored_play(&state, show_actions).to_string()
}

#[wasm_bindgen]
pub fn family_you_replace(id: &str) -> bool {
    families::you_replace(id)
}

#[wasm_bindgen]
pub fn family_you(id: &str, pc: &str, system: &str) -> String {
    let pc = serde_json::from_str(pc).unwrap_or(serde_json::json!({}));
    let system = serde_json::from_str(system).unwrap_or(serde_json::json!({}));
    families::you(id, &pc, &system)
}

#[wasm_bindgen]
pub fn family_pack(id: &str, items: &str, state: &str) -> String {
    let items = serde_json::from_str(items).unwrap_or(serde_json::json!([]));
    let state = serde_json::from_str(state).unwrap_or(serde_json::json!({}));
    families::pack(id, &items, &state).to_string()
}

#[wasm_bindgen]
pub fn family_hands(id: &str, state: &str) -> String {
    let state = serde_json::from_str(state).unwrap_or(serde_json::json!({}));
    families::hands(id, &state).to_string()
}

#[wasm_bindgen]
pub fn family_play(id: &str, state: &str, parts: &str) -> String {
    let state = serde_json::from_str(state).unwrap_or(serde_json::json!({}));
    let parts = serde_json::from_str(parts).unwrap_or(serde_json::json!({}));
    families::play(id, &state, &parts).to_string()
}

#[wasm_bindgen]
pub fn chargen_sheet(schema: &str, sheet: &str) -> String {
    let schema = serde_json::from_str(schema).unwrap_or(serde_json::json!({}));
    let sheet = serde_json::from_str(sheet).unwrap_or(serde_json::json!({}));
    chargen::sheet_html(&schema, &sheet)
}

#[wasm_bindgen]
pub fn chargen_details(schema: &str, pc: &str) -> String {
    let schema = serde_json::from_str(schema).unwrap_or(serde_json::json!({}));
    let pc = serde_json::from_str(pc).unwrap_or(serde_json::json!({}));
    chargen::details_html(&schema, &pc)
}
