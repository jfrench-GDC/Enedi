//! The page around the demo: its header, its progress line, the headings that
//! appear as they come into view, and the phone menu.

use std::cell::RefCell;
use std::rc::Rc;

use web_sys::IntersectionObserver;

use crate::bind::{self, all, find, yes};

pub fn start() {
    // The headings wait for nothing: a fault further down must not leave them hidden.
    reveal();
    start_chrome();
    crate::minster::start();
    crate::sections::start();
    crate::waitlist_ui::start();
}

fn reveal() {
    bind::watch_view(&all(".reveal"), 0.18, "0px", |entry, observer| {
        if entry.is_intersecting() {
            let _ = entry.target().class_list().add_1("in");
            observer.unobserve(&entry.target());
        }
    });
}

fn start_chrome() {
    follow_scroll();
    bind::on_passive(&bind::window(), "scroll", false, |_| follow_scroll());
    watch_hero();
    watch_sections();
    if let Some(toggle) = find(".nav-toggle") {
        bind::on(&toggle, "click", |_| {
            let open = find(".nav").is_some_and(|nav| !nav.class_list().contains("is-open"));
            open_menu(open);
        });
    }
    for link in all(".nav-links a") {
        bind::on(&link, "click", |_| open_menu(false));
    }
}

fn open_menu(open: bool) {
    if let Some(nav) = find(".nav") {
        let _ = nav.class_list().toggle_with_force("is-open", open);
    }
    if let Some(toggle) = find(".nav-toggle") {
        let _ = toggle.set_attribute("aria-expanded", yes(open));
        if let Some(label) = bind::find_in(&toggle, ".sr-only") {
            label.set_text_content(Some(if open { "Close" } else { "Menu" }));
        }
    }
}

fn follow_scroll() {
    let down = bind::window().scroll_y().unwrap_or(0.0);
    if let Some(nav) = find(".nav") {
        let _ = nav
            .class_list()
            .toggle_with_force("is-scrolled", down > 8.0);
    }
    let page = bind::document()
        .document_element()
        .map_or(0.0, |root| f64::from(root.scroll_height()));
    let room = page - bind::view_height();
    let part = if room > 0.0 { down / room } else { 0.0 };
    if let Some(progress) = find(".progress") {
        bind::style(&progress, "transform", &format!("scaleX({part})"));
    }
}

/// The hero carries the big wordmark; the header adds its own once the hero has scrolled away.
fn watch_hero() {
    let watching: Rc<RefCell<Option<IntersectionObserver>>> = Rc::default();
    let watch = move || {
        let (Some(hero), Some(nav)) = (find(".hero"), find(".nav")) else {
            return;
        };
        let height = f64::from(nav.offset_height());
        let observer = bind::watch_view(
            &[hero],
            0.0,
            &format!("-{height}px 0px 0px 0px"),
            move |entry, _| {
                let gone =
                    !entry.is_intersecting() && entry.bounding_client_rect().bottom() <= height;
                let _ = nav.class_list().toggle_with_force("has-word", gone);
            },
        );
        if let Some(old) = watching.replace(observer) {
            old.disconnect();
        }
    };
    watch();
    bind::on(&bind::window(), "resize", move |_| watch());
}

/// Mark the link of the section in the middle of the window.
fn watch_sections() {
    let sections: Vec<_> = all(".nav-links a")
        .iter()
        .filter_map(|link| find(&link.get_attribute("href")?))
        .collect();
    bind::watch_view(&sections, 0.0, "-45% 0px -45% 0px", |entry, _| {
        if !entry.is_intersecting() {
            return;
        }
        let here = format!("#{}", entry.target().id());
        for link in all(".nav-links a") {
            let on = link.get_attribute("href").as_deref() == Some(here.as_str());
            let _ = link.class_list().toggle_with_force("is-on", on);
        }
    });
}
