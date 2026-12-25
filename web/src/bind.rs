//! Browser bindings. Application decisions stay in the other modules.

#![cfg(target_arch = "wasm32")]

use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::JsFuture;
use web_sys::{
    Document, Element, HtmlDialogElement, HtmlInputElement, HtmlTextAreaElement, Request,
    RequestCredentials, RequestInit, RequestMode, Response, Storage, Window,
};

use crate::commands::{self, CommandStore};

pub fn window() -> Window {
    web_sys::window().expect("window")
}

pub fn document() -> Document {
    window().document().expect("document")
}

pub fn by_id(id: &str) -> Option<Element> {
    document().get_element_by_id(id)
}

pub fn set_text(id: &str, text: &str) {
    if let Some(el) = by_id(id) {
        el.set_text_content(Some(text));
    }
}

pub fn set_html(id: &str, html: &str) {
    if let Some(el) = by_id(id) {
        el.set_inner_html(html);
    }
}

pub fn set_hidden(id: &str, hidden: bool) {
    if let Some(el) = by_id(id) {
        if hidden {
            let _ = el.set_attribute("hidden", "");
            let _ = el.class_list().add_1("hidden");
        } else {
            let _ = el.remove_attribute("hidden");
            let _ = el.class_list().remove_1("hidden");
        }
    }
}

pub fn input_value(id: &str) -> String {
    by_id(id)
        .and_then(|el| el.dyn_into::<HtmlInputElement>().ok())
        .map(|el| el.value())
        .or_else(|| {
            by_id(id)
                .and_then(|el| el.dyn_into::<HtmlTextAreaElement>().ok())
                .map(|el| el.value())
        })
        .unwrap_or_default()
}

pub fn set_input(id: &str, value: &str) {
    if let Some(el) = by_id(id).and_then(|el| el.dyn_into::<HtmlInputElement>().ok()) {
        el.set_value(value);
    }
    if let Some(el) = by_id(id).and_then(|el| el.dyn_into::<HtmlTextAreaElement>().ok()) {
        el.set_value(value);
    }
}

pub fn session() -> Option<Storage> {
    window().session_storage().ok().flatten()
}

pub struct BrowserStore;

impl CommandStore for BrowserStore {
    fn get(&self, key: &str) -> Option<String> {
        session()?.get_item(key).ok().flatten()
    }
    fn set(&self, key: &str, value: &str) {
        if let Some(storage) = session() {
            let _ = storage.set_item(key, value);
        }
    }
    fn remove(&self, key: &str) {
        if let Some(storage) = session() {
            let _ = storage.remove_item(key);
        }
    }
    fn mint(&self) -> String {
        if let Ok(crypto) = window().crypto() {
            let id = crypto.random_uuid();
            if !id.is_empty() {
                return id;
            }
        }
        let now = js_sys::Date::now() as u64;
        format!("cmd-{now:x}")
    }
}

pub fn stamp(path: &str, body: &serde_json::Value) -> serde_json::Value {
    commands::stamp(&BrowserStore, path, body)
}

pub fn settle(path: &str, body: &serde_json::Value) {
    commands::settle(&BrowserStore, path, body);
}

pub async fn fetch_json(
    path: &str,
    method: &str,
    body: Option<&serde_json::Value>,
) -> Result<(u16, serde_json::Value), String> {
    let opts = RequestInit::new();
    opts.set_method(method);
    opts.set_mode(RequestMode::SameOrigin);
    opts.set_credentials(RequestCredentials::SameOrigin);
    if let Some(body) = body {
        opts.set_body(&JsValue::from_str(&body.to_string()));
    }
    let request = Request::new_with_str_and_init(path, &opts).map_err(js_error)?;
    request
        .headers()
        .set("Content-Type", "application/json")
        .map_err(js_error)?;
    request
        .headers()
        .set(
            enedi_core::protocol::CLIENT_HEADER,
            &enedi_core::protocol::CLIENT_PROTOCOL.to_string(),
        )
        .map_err(js_error)?;
    let response = JsFuture::from(window().fetch_with_request(&request))
        .await
        .map_err(|_| "Can't reach the table.".to_string())?;
    let response: Response = response.dyn_into().map_err(js_error)?;
    let status = response.status();
    let text = JsFuture::from(response.text().map_err(js_error)?)
        .await
        .map_err(js_error)?;
    let text = text.as_string().unwrap_or_default();
    let data = if text.is_empty() {
        serde_json::json!({})
    } else {
        serde_json::from_str(&text).unwrap_or_else(|_| {
            serde_json::json!({ "error": "The table sent a reply this client could not read." })
        })
    };
    Ok((status, data))
}

pub fn show_dialog(id: &str) {
    if let Some(dialog) = by_id(id).and_then(|el| el.dyn_into::<HtmlDialogElement>().ok()) {
        let _ = dialog.show_modal();
    }
}

pub fn close_dialog(id: &str) {
    if let Some(dialog) = by_id(id).and_then(|el| el.dyn_into::<HtmlDialogElement>().ok()) {
        dialog.close();
    }
}

pub fn js_error(value: JsValue) -> String {
    value
        .as_string()
        .or_else(|| {
            js_sys::JSON::stringify(&value)
                .ok()
                .and_then(|s| s.as_string())
        })
        .unwrap_or_else(|| "browser error".into())
}

pub fn query_param(name: &str) -> Option<String> {
    let search = window().location().search().ok()?;
    let params = web_sys::UrlSearchParams::new_with_str(&search).ok()?;
    params.get(name)
}

pub fn query_all(selector: &str) -> Vec<Element> {
    let Ok(list) = document().query_selector_all(selector) else {
        return Vec::new();
    };
    (0..list.length())
        .filter_map(|index| {
            list.item(index)
                .and_then(|node| node.dyn_into::<Element>().ok())
        })
        .collect()
}

pub fn motion_ok() -> bool {
    window()
        .match_media("(prefers-reduced-motion: reduce)")
        .ok()
        .flatten()
        .map(|media| !media.matches())
        .unwrap_or(true)
}

pub fn session_get(key: &str) -> Option<String> {
    session()?.get_item(key).ok().flatten()
}

pub fn session_set(key: &str, value: &str) {
    if let Some(storage) = session() {
        let _ = storage.set_item(key, value);
    }
}

pub fn confirm(message: &str) -> bool {
    window().confirm_with_message(message).unwrap_or(false)
}

pub fn control_value(el: &Element) -> String {
    if let Ok(input) = el.clone().dyn_into::<HtmlInputElement>() {
        if input.type_() == "checkbox" {
            return if input.checked() { "true" } else { "false" }.into();
        }
        return input.value();
    }
    if let Ok(area) = el.clone().dyn_into::<HtmlTextAreaElement>() {
        return area.value();
    }
    if let Ok(select) = el.clone().dyn_into::<web_sys::HtmlSelectElement>() {
        return select.value();
    }
    String::new()
}

pub fn set_control(el: &Element, value: &str) {
    if let Ok(input) = el.clone().dyn_into::<HtmlInputElement>() {
        if input.type_() == "checkbox" {
            input.set_checked(value == "true" || value == "on");
        } else {
            input.set_value(value);
        }
        return;
    }
    if let Ok(area) = el.clone().dyn_into::<HtmlTextAreaElement>() {
        area.set_value(value);
        return;
    }
    if let Ok(select) = el.clone().dyn_into::<web_sys::HtmlSelectElement>() {
        select.set_value(value);
    }
}

pub fn checked(el: &Element) -> bool {
    el.clone()
        .dyn_into::<HtmlInputElement>()
        .map(|input| input.checked())
        .unwrap_or(false)
}

pub fn request_frame(callback: &Closure<dyn FnMut()>) {
    let _ = window().request_animation_frame(callback.as_ref().unchecked_ref());
}

pub fn set_timeout(callback: &Closure<dyn FnMut()>, ms: i32) -> i32 {
    window()
        .set_timeout_with_callback_and_timeout_and_arguments_0(
            callback.as_ref().unchecked_ref(),
            ms,
        )
        .unwrap_or(0)
}

pub fn clear_timeout(id: i32) {
    window().clear_timeout_with_handle(id);
}
