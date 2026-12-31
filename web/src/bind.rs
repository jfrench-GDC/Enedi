//! Browser bindings. Application decisions stay in the other modules.

#![cfg(target_arch = "wasm32")]

use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{
    AddEventListenerOptions, Document, Element, Event, EventTarget, HtmlDialogElement, HtmlElement,
    HtmlInputElement, HtmlTextAreaElement, IntersectionObserver, IntersectionObserverEntry,
    IntersectionObserverInit, ResizeObserver, ScrollBehavior, ScrollToOptions, Storage, Window,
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

/// The first element that matches, inside `root`.
pub fn find_in(root: &Element, selector: &str) -> Option<HtmlElement> {
    root.query_selector(selector)
        .ok()
        .flatten()
        .and_then(|node| node.dyn_into().ok())
}

pub fn find(selector: &str) -> Option<HtmlElement> {
    document()
        .query_selector(selector)
        .ok()
        .flatten()
        .and_then(|node| node.dyn_into().ok())
}

pub fn all(selector: &str) -> Vec<HtmlElement> {
    query_all(selector)
        .into_iter()
        .filter_map(|node| node.dyn_into().ok())
        .collect()
}

pub fn html_by_id(id: &str) -> Option<HtmlElement> {
    by_id(id).and_then(|el| el.dyn_into().ok())
}

pub fn set_attr(id: &str, name: &str, value: &str) {
    if let Some(el) = by_id(id) {
        let _ = el.set_attribute(name, value);
    }
}

pub fn flag_attr(el: &Element, name: &str, on: bool) {
    let _ = el.toggle_attribute_with_force(name, on);
}

pub fn show(id: &str, on: bool) {
    if let Some(el) = by_id(id) {
        flag_attr(&el, "hidden", !on);
    }
}

pub fn is_hidden(id: &str) -> bool {
    by_id(id).is_none_or(|el| el.has_attribute("hidden"))
}

pub fn yes(on: bool) -> &'static str {
    if on {
        "true"
    } else {
        "false"
    }
}

/// Listen for as long as the page is open.
pub fn on(target: &EventTarget, kind: &str, act: impl FnMut(Event) + 'static) {
    let handler = Closure::wrap(Box::new(act) as Box<dyn FnMut(Event)>);
    let _ = target.add_event_listener_with_callback(kind, handler.as_ref().unchecked_ref());
    handler.forget();
}

/// Listen without ever holding a scroll back. With `capture`, on the way down to the target.
pub fn on_passive(
    target: &EventTarget,
    kind: &str,
    capture: bool,
    act: impl FnMut(Event) + 'static,
) {
    let handler = Closure::wrap(Box::new(act) as Box<dyn FnMut(Event)>);
    let options = AddEventListenerOptions::new();
    options.set_passive(true);
    options.set_capture(capture);
    let _ = target.add_event_listener_with_callback_and_add_event_listener_options(
        kind,
        handler.as_ref().unchecked_ref(),
        &options,
    );
    handler.forget();
}

/// The nearest element around the event that matches.
pub fn hit(event: &Event, selector: &str) -> Option<HtmlElement> {
    event
        .target()
        .and_then(|target| target.dyn_into::<Element>().ok())
        .and_then(|target| target.closest(selector).ok().flatten())
        .and_then(|node| node.dyn_into().ok())
}

pub fn after(ms: i32, act: impl FnOnce() + 'static) -> i32 {
    window()
        .set_timeout_with_callback_and_timeout_and_arguments_0(
            Closure::once_into_js(act).unchecked_ref(),
            ms,
        )
        .unwrap_or(0)
}

pub fn media(query: &str) -> bool {
    window()
        .match_media(query)
        .ok()
        .flatten()
        .is_some_and(|media| media.matches())
}

pub fn on_media(query: &str, act: impl FnMut(Event) + 'static) {
    if let Some(media) = window().match_media(query).ok().flatten() {
        on(&media, "change", act);
    }
}

pub fn reduced_motion() -> bool {
    media("(prefers-reduced-motion: reduce)")
}

/// Watch when an element comes into view and leaves it.
pub fn watch_view(
    targets: &[HtmlElement],
    threshold: f64,
    margin: &str,
    mut act: impl FnMut(IntersectionObserverEntry, &IntersectionObserver) + 'static,
) -> Option<IntersectionObserver> {
    let handler = Closure::wrap(Box::new(
        move |entries: js_sys::Array, observer: IntersectionObserver| {
            for entry in entries.iter() {
                act(entry.unchecked_into(), &observer);
            }
        },
    ) as Box<dyn FnMut(js_sys::Array, IntersectionObserver)>);
    let options = IntersectionObserverInit::new();
    options.set_threshold(&JsValue::from_f64(threshold));
    options.set_root_margin(margin);
    let observer =
        IntersectionObserver::new_with_options(handler.as_ref().unchecked_ref(), &options).ok()?;
    handler.forget();
    for target in targets {
        observer.observe(target);
    }
    Some(observer)
}

pub fn watch_size(target: &Element, mut act: impl FnMut() + 'static) {
    let handler = Closure::wrap(Box::new(move |_: JsValue| act()) as Box<dyn FnMut(JsValue)>);
    if let Ok(observer) = ResizeObserver::new(handler.as_ref().unchecked_ref()) {
        observer.observe(target);
    }
    handler.forget();
}

pub fn view_width() -> f64 {
    window()
        .inner_width()
        .ok()
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0)
}

pub fn view_height() -> f64 {
    window()
        .inner_height()
        .ok()
        .and_then(|v| v.as_f64())
        .unwrap_or(0.0)
}

pub fn style(el: &HtmlElement, name: &str, value: &str) {
    let _ = el.style().set_property(name, value);
}

/// Focus without moving the page.
pub fn focus_still(el: &HtmlElement) {
    let options = js_sys::Object::new();
    let _ = js_sys::Reflect::set(&options, &"preventScroll".into(), &JsValue::TRUE);
    if let Ok(focus) = js_sys::Reflect::get(el, &"focus".into()) {
        if let Ok(focus) = focus.dyn_into::<js_sys::Function>() {
            let _ = focus.call1(el, &options);
        }
    }
}

/// Move the page. `smooth` is for a move the visitor asked for.
pub fn scroll_by(by: f64, smooth: bool) {
    let options = ScrollToOptions::new();
    options.set_top(by);
    options.set_behavior(if smooth {
        ScrollBehavior::Smooth
    } else {
        ScrollBehavior::Auto
    });
    window().scroll_by_with_scroll_to_options(&options);
}

/// A promise whose failure needs no answer, such as a player that may not start.
pub fn settle(promise: Result<js_sys::Promise, JsValue>) {
    if let Ok(promise) = promise {
        let quiet = Closure::wrap(Box::new(|_: JsValue| {}) as Box<dyn FnMut(JsValue)>);
        let _ = promise.catch(&quiet);
        quiet.forget();
    }
}
