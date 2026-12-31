//! Browser bindings. Application decisions stay in the other modules.

#![cfg(target_arch = "wasm32")]

use wasm_bindgen::JsCast;
use web_sys::{
    Document, Element, HtmlDialogElement, HtmlInputElement, HtmlTextAreaElement, Storage, Window,
};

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

pub fn session() -> Option<Storage> {
    window().session_storage().ok().flatten()
}

/// A new id for this browser session.
pub fn mint_id() -> String {
    if let Ok(crypto) = window().crypto() {
        let id = crypto.random_uuid();
        if !id.is_empty() {
            return id;
        }
    }
    format!("id-{:x}", js_sys::Date::now() as u64)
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

pub fn session_get(key: &str) -> Option<String> {
    session()?.get_item(key).ok().flatten()
}

pub fn session_set(key: &str, value: &str) {
    if let Some(storage) = session() {
        let _ = storage.set_item(key, value);
    }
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
