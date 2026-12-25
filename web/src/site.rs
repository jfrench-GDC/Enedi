//! Marketing site, waitlist, and the playable demo. Markup stays in the page.

#![cfg(target_arch = "wasm32")]

use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{Event, HtmlElement, KeyboardEvent};

use crate::bind::{self, by_id, set_html};
use crate::html::esc;

pub fn start() {
    start_sections();
    crate::minster::start();
    crate::waitlist_ui::start();
    start_chrome();
}

fn start_chrome() {
    let reduce = bind::window()
        .match_media("(prefers-reduced-motion: reduce)")
        .ok()
        .flatten()
        .map(|media| media.matches())
        .unwrap_or(false);
    let _ = reduce;
    if let Some(toggle) = bind::document()
        .query_selector(".nav-toggle")
        .ok()
        .flatten()
    {
        let handler = Closure::wrap(Box::new(move |_event: Event| {
            if let Some(nav) = bind::document().query_selector(".nav").ok().flatten() {
                let open = nav.class_list().toggle("is-open").unwrap_or(false);
                if let Some(button) = bind::document()
                    .query_selector(".nav-toggle")
                    .ok()
                    .flatten()
                {
                    let _ =
                        button.set_attribute("aria-expanded", if open { "true" } else { "false" });
                }
            }
        }) as Box<dyn FnMut(Event)>);
        let _ = toggle.add_event_listener_with_callback("click", handler.as_ref().unchecked_ref());
        handler.forget();
    }
}

fn start_sections() {
    let tabs = bind::document()
        .query_selector_all("#auth-tabs [role=tab]")
        .ok();
    if let Some(tabs) = tabs {
        for index in 0..tabs.length() {
            if let Some(tab) = tabs
                .item(index)
                .and_then(|node| node.dyn_into::<HtmlElement>().ok())
            {
                let pane = tab.get_attribute("data-pane").unwrap_or_default();
                let handler = Closure::wrap(Box::new(move |_event: Event| {
                    show_pane(&pane);
                }) as Box<dyn FnMut(Event)>);
                let _ =
                    tab.add_event_listener_with_callback("click", handler.as_ref().unchecked_ref());
                handler.forget();
                let pane = tab.get_attribute("data-pane").unwrap_or_default();
                let key_handler = Closure::wrap(Box::new(move |event: Event| {
                    if let Ok(key) = event.dyn_into::<KeyboardEvent>() {
                        let tabs = bind::document()
                            .query_selector_all("#auth-tabs [role=tab]")
                            .ok();
                        let Some(tabs) = tabs else { return };
                        let len = tabs.length() as i32;
                        if len == 0 {
                            return;
                        }
                        let current = (0..tabs.length())
                            .find(|i| {
                                tabs.item(*i)
                                    .and_then(|node| node.dyn_into::<HtmlElement>().ok())
                                    .and_then(|el| el.get_attribute("data-pane"))
                                    .as_deref()
                                    == Some(pane.as_str())
                            })
                            .unwrap_or(0) as i32;
                        let next = match key.key().as_str() {
                            "ArrowRight" => (current + 1) % len,
                            "ArrowLeft" => (current - 1 + len) % len,
                            "Home" => 0,
                            "End" => len - 1,
                            _ => return,
                        };
                        key.prevent_default();
                        if let Some(next_tab) = tabs
                            .item(next as u32)
                            .and_then(|node| node.dyn_into::<HtmlElement>().ok())
                        {
                            if let Some(name) = next_tab.get_attribute("data-pane") {
                                show_pane(&name);
                                let _ = next_tab.focus();
                            }
                        }
                    }
                }) as Box<dyn FnMut(Event)>);
                let _ = tab.add_event_listener_with_callback(
                    "keydown",
                    key_handler.as_ref().unchecked_ref(),
                );
                key_handler.forget();
            }
        }
    }
    if let Ok(links) = bind::document().query_selector_all("[data-show]") {
        for index in 0..links.length() {
            if let Some(link) = links
                .item(index)
                .and_then(|node| node.dyn_into::<HtmlElement>().ok())
            {
                let pane = link.get_attribute("data-show").unwrap_or_default();
                let handler = Closure::wrap(Box::new(move |event: Event| {
                    event.prevent_default();
                    show_pane(&pane);
                }) as Box<dyn FnMut(Event)>);
                let _ = link
                    .add_event_listener_with_callback("click", handler.as_ref().unchecked_ref());
                handler.forget();
            }
        }
    }
    bind_talk();
}

fn show_pane(name: &str) {
    let Ok(tabs) = bind::document().query_selector_all("#auth-tabs [role=tab]") else {
        return;
    };
    for index in 0..tabs.length() {
        if let Some(tab) = tabs
            .item(index)
            .and_then(|node| node.dyn_into::<HtmlElement>().ok())
        {
            let on = tab.get_attribute("data-pane").as_deref() == Some(name);
            let _ = tab.set_attribute("aria-selected", if on { "true" } else { "false" });
            tab.set_tab_index(if on { 0 } else { -1 });
            if let Some(id) = tab.get_attribute("aria-controls") {
                if let Some(pane) = by_id(&id) {
                    if on {
                        let _ = pane.remove_attribute("hidden");
                    } else {
                        let _ = pane.set_attribute("hidden", "");
                    }
                }
            }
        }
    }
}

fn bind_talk() {
    let replies = [
        ("wait", "He keeps a hand on the tiller. “A while longer. Not the night.”", "He will not meet your eye. “I will not stay past what I said. Get back in the skiff, or I leave without you.”"),
        ("knife", "You speak to the fear in him, and it is enough. His hand leaves the blade. He turns it and sets the handle in your palm. “Bring it back if the fog lets you.”", "His hand stays on the blade. “This is the only thing I trust in this fog. Find your own.” That is his refusal."),
        ("force", "You take the knife off his belt. The skiff kicks as he goes over the side, and the red water closes over him. The handle is in your hand. Something in you slips. (Sanity −1.)", "You wrench at the blade and he holds it, knuckles white on the handle. The knife stays on his belt. You may try again."),
        ("stay", "You tell him to go. He does not argue. When the skiff is gone the dock is quieter — and then it is not.", ""),
    ];
    if let Ok(picks) = bind::document().query_selector_all("[data-talk]") {
        for index in 0..picks.length() {
            if let Some(button) = picks
                .item(index)
                .and_then(|node| node.dyn_into::<HtmlElement>().ok())
            {
                let name = button.get_attribute("data-talk").unwrap_or_default();
                let handler = Closure::wrap(Box::new(move |_event: Event| {
                    show_talk(&name, &replies);
                }) as Box<dyn FnMut(Event)>);
                let _ = button
                    .add_event_listener_with_callback("click", handler.as_ref().unchecked_ref());
                handler.forget();
            }
        }
    }
    show_talk("wait", &replies);
}

fn show_talk(name: &str, replies: &[(&str, &str, &str)]) {
    if let Ok(picks) = bind::document().query_selector_all("[data-talk]") {
        for index in 0..picks.length() {
            if let Some(button) = picks.item(index) {
                let on = button
                    .dyn_ref::<HtmlElement>()
                    .and_then(|el| el.get_attribute("data-talk"))
                    .as_deref()
                    == Some(name);
                let _ = button
                    .unchecked_ref::<HtmlElement>()
                    .set_attribute("aria-pressed", if on { "true" } else { "false" });
            }
        }
    }
    let Some((_, ok, fail)) = replies.iter().find(|(id, _, _)| *id == name) else {
        return;
    };
    let html = if fail.is_empty() {
        format!(
            "<div class=\"branch ok\"><p class=\"branch-tag\">No check. Always</p><p>{}</p></div>",
            esc(ok)
        )
    } else {
        format!(
            "<div class=\"branch ok\"><p class=\"branch-tag\">If the check succeeds · difficulty 12</p><p>{}</p></div><div class=\"branch no\"><p class=\"branch-tag\">If it fails</p><p>{}</p></div>",
            esc(ok),
            esc(fail)
        )
    };
    set_html("talk-out", &html);
}
