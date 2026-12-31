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

/// A property of a browser object, if this browser has it.
fn member(of: &JsValue, name: &str) -> Option<JsValue> {
    js_sys::Reflect::get(of, &name.into())
        .ok()
        .filter(|value| !value.is_undefined() && !value.is_null())
}

/// A new random id. A page that is not served securely has no `randomUUID`.
pub fn mint_id() -> String {
    if let Ok(crypto) = window().crypto() {
        if member(&crypto, "randomUUID").is_some() {
            return crypto.random_uuid();
        }
    }
    (0..32)
        .map(|_| format!("{:x}", (js_sys::Math::random() * 16.0) as u8))
        .collect()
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
        input.set_value(value);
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

/// Run one of the two once the promise ends.
fn when_settled(
    promise: &js_sys::Promise,
    kept: impl FnOnce(JsValue) + 'static,
    broken: impl FnOnce(JsValue) + 'static,
) {
    // Taken by hand: only one of the two ever runs, and the browser drops both.
    let kept = Closure::once_into_js(kept);
    let broken = Closure::once_into_js(broken);
    if let Some(then) = member(promise, "then") {
        if let Ok(then) = then.dyn_into::<js_sys::Function>() {
            let _ = then.call2(promise, &kept, &broken);
        }
    }
}

/// Copy to the clipboard and say whether the browser allowed it.
pub fn copy_text(text: &str, done: impl Fn(bool) + Clone + 'static) {
    let navigator = window().navigator();
    if member(&navigator, "clipboard").is_none() {
        return done(false);
    }
    let refused = done.clone();
    when_settled(
        &navigator.clipboard().write_text(text),
        move |_| done(true),
        move |_| refused(false),
    );
}

/// Hand the visitor a file made in the page.
pub fn save_file(name: &str, kind: &str, text: &str) -> Result<(), JsValue> {
    let options = web_sys::BlobPropertyBag::new();
    options.set_type(kind);
    let parts = js_sys::Array::of1(&text.into());
    let blob = web_sys::Blob::new_with_str_sequence_and_options(&parts, &options)?;
    let url = web_sys::Url::create_object_url_with_blob(&blob)?;
    let link: web_sys::HtmlAnchorElement = document().create_element("a")?.dyn_into()?;
    link.set_href(&url);
    link.set_download(name);
    if let Some(body) = document().body() {
        body.append_child(&link)?;
    }
    link.click();
    link.remove();
    after(1000, move || {
        let _ = web_sys::Url::revoke_object_url(&url);
    });
    Ok(())
}

/// Post a JSON document with no cookies and no referrer. `done` hears nothing more than whether
/// the server took it, or the name of what went wrong ("AbortError" after `timeout_ms`).
pub fn post_json(
    url: &str,
    body: &str,
    timeout_ms: i32,
    done: impl FnOnce(Result<(), String>) + 'static,
) {
    let init = web_sys::RequestInit::new();
    init.set_method("POST");
    init.set_body(&body.into());
    init.set_credentials(web_sys::RequestCredentials::Omit);
    init.set_referrer_policy(web_sys::ReferrerPolicy::NoReferrer);
    let headers = js_sys::Object::new();
    let _ = js_sys::Reflect::set(&headers, &"Content-Type".into(), &"application/json".into());
    init.set_headers(&headers);
    let mut timer = 0;
    if let Ok(stop) = web_sys::AbortController::new() {
        init.set_signal(Some(&stop.signal()));
        timer = after(timeout_ms, move || stop.abort());
    }
    let done = std::rc::Rc::new(std::cell::Cell::new(Some(done)));
    let finish = move |answer| {
        window().clear_timeout_with_handle(timer);
        if let Some(done) = done.take() {
            done(answer);
        }
    };
    let failed = finish.clone();
    when_settled(
        &window().fetch_with_str_and_init(url, &init),
        move |response| {
            let ok = member(&response, "ok").is_some_and(|ok| ok.is_truthy());
            finish(if ok { Ok(()) } else { Err("refused".into()) });
        },
        move |error| {
            let name = member(&error, "name").and_then(|name| name.as_string());
            failed(Err(name.unwrap_or_default()));
        },
    );
}
