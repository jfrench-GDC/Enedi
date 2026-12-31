//! The homepage's own sections: the authoring preview, how a table looks to each
//! seat and the rulesets shelf. Nothing here is saved or sent.

use std::cell::{Cell, RefCell};

use wasm_bindgen::JsCast;
use web_sys::{
    Element, HtmlButtonElement, HtmlDetailsElement, HtmlElement, KeyboardEvent, PointerEvent,
    ScrollBehavior, ScrollIntoViewOptions, ScrollLogicalPosition, ScrollToOptions,
};

use crate::bind::{self, all, by_id, find, html_by_id, on, set_html, set_text, yes};
use crate::html::esc;
use crate::preview::{scorecard, seat_line, Door, Odds, REPLIES, STEPS};

const PHONE: &str = "(max-width: 700px)";

pub fn start() {
    start_header_height();
    start_folds();
    start_disclosures();
    start_authoring();
    start_talk();
    start_door();
    start_playtest();
    start_live_edit();
    start_table();
    start_shelf();
}

fn attr(el: &Element, name: &str) -> String {
    el.get_attribute(name).unwrap_or_default()
}

fn behaviour() -> ScrollBehavior {
    if bind::reduced_motion() {
        ScrollBehavior::Auto
    } else {
        ScrollBehavior::Smooth
    }
}

fn scroll_strip(strip: &HtmlElement, left: f64, how: ScrollBehavior) {
    let options = ScrollToOptions::new();
    options.set_left(left);
    options.set_behavior(how);
    strip.scroll_to_with_scroll_to_options(&options);
}

/// Where to scroll a strip so that `item` sits in the middle of it.
fn middle(strip: &HtmlElement, item: &HtmlElement) -> f64 {
    f64::from(item.offset_left())
        - (f64::from(strip.client_width()) - f64::from(item.offset_width())) / 2.0
}

/// The arrow keys, Home and End along a row of tabs.
fn next_tab(event: &web_sys::Event, at: usize, count: usize) -> Option<usize> {
    let key = event.dyn_ref::<KeyboardEvent>()?.key();
    let to = match key.as_str() {
        "ArrowRight" => (at + 1) % count,
        "ArrowLeft" => (at + count - 1) % count,
        "Home" => 0,
        "End" => count - 1,
        _ => return None,
    };
    event.prevent_default();
    Some(to)
}

/// The real header height, so every in-page jump lands beneath it.
fn start_header_height() {
    fn measure() {
        let root = bind::document()
            .document_element()
            .and_then(|root| root.dyn_into::<HtmlElement>().ok());
        if let (Some(root), Some(nav)) = (root, find(".nav")) {
            bind::style(&root, "--nav-real", &format!("{}px", nav.offset_height()));
        }
    }
    measure();
    on(&bind::window(), "resize", |_| measure());
    on(&bind::document().fonts(), "loadingdone", |_| measure());
}

/// On a phone the detail starts folded; the visitor's own choice sticks. Every word stays in the page.
fn start_folds() {
    const FOLDS: &str = "details.mfold, details[data-fold]";
    fn sync() {
        let phone = bind::media(PHONE);
        for fold in all(FOLDS) {
            if !phone {
                bind::flag_attr(&fold, "open", true);
            } else if !fold.has_attribute("data-touched") {
                bind::flag_attr(&fold, "open", false);
            }
        }
        // On a wide screen the plan headers are plain headings, not controls.
        for summary in all("details[data-fold] > summary") {
            if phone {
                let _ = summary.remove_attribute("tabindex");
            } else {
                let _ = summary.set_attribute("tabindex", "-1");
            }
        }
        // A strip that scrolls sideways must be reachable from the keyboard.
        for strip in all("[data-strip]") {
            if phone {
                let _ = strip.set_attribute("tabindex", "0");
            } else {
                let _ = strip.remove_attribute("tabindex");
            }
        }
    }
    for fold in all(FOLDS) {
        if let Some(summary) = bind::find_in(&fold, "summary") {
            on(&summary, "click", move |_| {
                let _ = fold.set_attribute("data-touched", "1");
            });
        }
    }
    sync();
    bind::on_media(PHONE, |_| sync());
}

/// A link to a disclosure opens it.
fn start_disclosures() {
    fn open(id: &str) {
        if let Some(target) =
            by_id(id).and_then(|target| target.dyn_into::<HtmlDetailsElement>().ok())
        {
            target.set_open(true);
        }
    }
    fn from_address() {
        let hash = bind::window().location().hash().unwrap_or_default();
        open(hash.trim_start_matches('#'));
    }
    from_address();
    on(&bind::window(), "hashchange", |_| from_address());
    for link in all("[data-open]") {
        // The Townsman's card keeps its own state in the same attribute.
        if link.tag_name() == "A" {
            on(&link, "click", {
                let id = attr(&link, "data-open");
                move |_| open(&id)
            });
        }
    }
}

// ---- the authoring preview: six views, one at a time ---------------------------------

fn start_authoring() {
    let tabs = all("#auth-tabs [role=tab]");
    let names: Vec<String> = tabs.iter().map(|tab| attr(tab, "data-pane")).collect();
    for (at, tab) in tabs.iter().enumerate() {
        let name = names[at].clone();
        on(tab, "click", move |_| show_pane(&name, false));
        let names = names.clone();
        on(tab, "keydown", move |event| {
            if let Some(to) = next_tab(&event, at, names.len()) {
                show_pane(&names[to], true);
            }
        });
    }
    // "Explore the rules" and friends open the view, land on the preview and focus its tab.
    for link in all("[data-show]") {
        let name = attr(&link, "data-show");
        on(&link, "click", move |event| {
            event.prevent_default();
            show_pane(&name, false);
            if let Some(authoring) = by_id("authoring") {
                let options = ScrollIntoViewOptions::new();
                options.set_behavior(behaviour());
                options.set_block(ScrollLogicalPosition::Start);
                authoring.scroll_into_view_with_scroll_into_view_options(&options);
            }
            if let Some(tab) = find(&format!("#auth-tabs [data-pane=\"{name}\"]")) {
                bind::focus_still(&tab);
            }
        });
    }
    // The board opens on a place the demo does not visit.
    if let Some(square) = find("#minster-map [data-place=\"the-town-square\"]") {
        square.click();
    }
}

fn show_pane(name: &str, focus: bool) {
    let strip = html_by_id("auth-tabs");
    for tab in all("#auth-tabs [role=tab]") {
        let chosen = attr(&tab, "data-pane") == name;
        let _ = tab.set_attribute("aria-selected", yes(chosen));
        tab.set_tab_index(if chosen { 0 } else { -1 });
        bind::show(&attr(&tab, "aria-controls"), chosen);
        if !chosen {
            continue;
        }
        if focus {
            bind::focus_still(&tab);
        }
        // On a phone the tabs are a strip: bring the chosen one to the middle of it.
        if let Some(strip) = strip
            .as_ref()
            .filter(|s| s.scroll_width() > s.client_width())
        {
            scroll_strip(strip, middle(strip, &tab), behaviour());
        }
    }
    if name != "sound" {
        crate::sound::silence();
    }
}

fn start_talk() {
    fn talk(name: &str) {
        let Some(reply) = REPLIES.iter().find(|reply| reply.id == name) else {
            return;
        };
        for button in all("[data-talk]") {
            let _ = button.set_attribute("aria-pressed", yes(attr(&button, "data-talk") == name));
        }
        let html: String = reply
            .branches()
            .iter()
            .map(|(kind, tag, line)| {
                format!(
                    "<div class=\"branch {kind}\"><p class=\"branch-tag\">{}</p><p>{}</p></div>",
                    esc(tag),
                    esc(line)
                )
            })
            .collect();
        set_html("talk-out", &html);
    }
    for button in all("[data-talk]") {
        let name = attr(&button, "data-talk");
        on(&button, "click", move |_| talk(&name));
    }
    talk("wait");
}

fn start_door() {
    thread_local!(static DOOR: Cell<Door> = Cell::new(Door::default()));
    fn draw() {
        let door = DOOR.get();
        set_text("r-dc", &door.difficulty.to_string());
        set_text("r-partial", &door.near_miss.to_string());
        set_text("r-cost", &door.cost.to_string());
        let bonus = if door.bonus > 0 {
            format!("+{}", door.bonus)
        } else {
            "0".into()
        };
        set_text("r-bonus", &bonus);
        set_text("r-sentence", &door.sentence());
        let faces: String = (1..=20)
            .map(|face| format!("<i class=\"{}\">{face}</i>", door.read(face).class()))
            .collect();
        set_html("r-bar", &faces);
        let label = format!(
            "d20 faces: fail {}%, near miss {}%, success {}%",
            door.percent(&[Odds::Fail]),
            door.percent(&[Odds::Partial]),
            door.percent(&[Odds::Success, Odds::Critical])
        );
        bind::set_attr("r-bar", "aria-label", &label);
        let rows: String = door
            .outcomes()
            .iter()
            .map(|(kind, name, line)| {
                format!("<li class=\"{kind}\"><b>{name}</b> {}</li>", esc(line))
            })
            .collect();
        set_html("r-outcomes", &rows);
    }
    for button in all(".stepper button") {
        let field = button
            .closest(".stepper")
            .ok()
            .flatten()
            .map(|stepper| attr(&stepper, "data-field"))
            .unwrap_or_default();
        let by = attr(&button, "data-step").parse().unwrap_or(0);
        on(&button, "click", move |_| {
            let mut door = DOOR.get();
            door.step(&field, by);
            DOOR.set(door);
            draw();
        });
    }
    draw();
}

/// A labelled replay of recorded results.
fn start_playtest() {
    // A run that was started again or reset leaves the older one's timer behind.
    thread_local!(static RUN: Cell<u32> = const { Cell::new(0) });
    fn draw(shown: usize) {
        let steps: String = STEPS
            .iter()
            .enumerate()
            .map(|(i, (verb, kind, note))| {
                let (state, note) = if i < shown {
                    ("done", *note)
                } else {
                    ("wait", "Waiting")
                };
                format!(
                    "<li class=\"{state} {kind}\"><b>{}</b><span>{}</span></li>",
                    esc(verb),
                    esc(note)
                )
            })
            .collect();
        set_html("agent-log", &steps);
        let score: String = scorecard(shown)
            .iter()
            .map(|(name, value)| format!("<div><dt>{name}</dt><dd>{value}</dd></div>"))
            .collect();
        set_html("agent-score", &score);
        let label = match shown {
            0 => "▶ Run the test",
            n if n >= STEPS.len() => "↻ Run it again",
            _ => "▶ Running…",
        };
        set_text("agent-run", label);
    }
    fn step(run: u32, shown: usize) {
        if RUN.get() != run {
            return;
        }
        draw(shown);
        if shown < STEPS.len() {
            bind::after(650, move || step(run, shown + 1));
        }
    }
    if let Some(run) = by_id("agent-run") {
        on(&run, "click", |_| {
            let run = RUN.get() + 1;
            RUN.set(run);
            let still = bind::reduced_motion();
            step(run, if still { STEPS.len() } else { 0 });
        });
    }
    if let Some(reset) = by_id("agent-reset") {
        on(&reset, "click", |_| {
            RUN.set(RUN.get() + 1);
            draw(0);
        });
    }
    draw(0);
}

fn start_live_edit() {
    let (Some(live), Some(apply)) = (by_id("live-edit"), by_id("live-apply")) else {
        return;
    };
    on(&apply, "click", move |_| {
        let after = attr(&live, "data-state") != "after";
        let _ = live.set_attribute("data-state", if after { "after" } else { "before" });
        bind::set_attr("live-apply", "aria-pressed", yes(after));
        let (label, brawn, status) = if after {
            (
                "Undo the change",
                1,
                "Saved. The table reads the new cost and the campaign carries on from where it is.",
            )
        } else {
            (
                "Save the change",
                2,
                "Back to the first version. The table is open and the campaign is where it was.",
            )
        };
        set_text("live-apply", label);
        set_text("live-cost", &format!("Brawn {brawn}"));
        set_text(
            "live-hint",
            &format!(
                "The kiosk door is locked. Shoulder it (Brawn {brawn}) or find the booth key."
            ),
        );
        set_text("live-status", status);
    });
}

// ---- who is at the table, and who is looking ------------------------------------------

fn start_table() {
    let Some(frame) = by_id("table-frame") else {
        return;
    };
    let draw = {
        let frame = frame.clone();
        move || {
            let guide = attr(&frame, "data-guide");
            set_text(
                "seat-line",
                seat_line(&attr(&frame, "data-company"), &guide),
            );
            let label = if guide == "ai" {
                "AI Game Master"
            } else {
                "Game Master"
            };
            set_text("role-gm", label);
        }
    };
    draw();
    for button in all(".seg button[data-set]") {
        let (frame, draw) = (frame.clone(), draw.clone());
        on(&button.clone(), "click", move |_| {
            let set = attr(&button, "data-set");
            let _ = frame.set_attribute(&format!("data-{set}"), &attr(&button, "data-value"));
            for peer in all(&format!(".seg button[data-set=\"{set}\"]")) {
                let _ = peer.set_attribute("aria-pressed", yes(peer == button));
            }
            draw();
        });
    }
    let tabs = all(".role-tabs [role=tab]");
    let show = {
        let tabs = tabs.clone();
        move |to: usize, focus: bool| {
            let _ = frame.set_attribute("data-view", &attr(&tabs[to], "data-view"));
            for (i, tab) in tabs.iter().enumerate() {
                let _ = tab.set_attribute("aria-selected", yes(i == to));
                tab.set_tab_index(if i == to { 0 } else { -1 });
            }
            if focus {
                let _ = tabs[to].focus();
            }
        }
    };
    let count = tabs.len();
    for (at, tab) in tabs.iter().enumerate() {
        let press = show.clone();
        on(tab, "click", move |_| press(at, false));
        let turn = show.clone();
        on(tab, "keydown", move |event| {
            if let Some(to) = next_tab(&event, at, count) {
                turn(to, true);
            }
        });
    }
}

// ---- the rulesets shelf ----------------------------------------------------------------

fn covers() -> Vec<HtmlElement> {
    all("#shelf .cover:not([hidden])")
}

/// The chosen cover's place among those on show.
fn current(open: &[HtmlElement]) -> usize {
    open.iter()
        .position(|cover| cover.class_list().contains("is-on"))
        .unwrap_or(0)
}

fn is_grid(shelf: &HtmlElement) -> bool {
    shelf.class_list().contains("is-grid")
}

fn choose(shelf: &HtmlElement, at: usize, scroll: bool) {
    let open = covers();
    let Some(chosen) = open.get(at) else { return };
    for cover in all("#shelf .cover") {
        let on = cover == *chosen;
        let _ = cover.class_list().toggle_with_force("is-on", on);
        let _ = cover.set_attribute("aria-pressed", yes(on));
    }
    set_text("cover-note", &attr(chosen, "data-note"));
    set_text("lib-count", &format!("{} / {}", at + 1, open.len()));
    for (id, off) in [("lib-back", at == 0), ("lib-fwd", at + 1 >= open.len())] {
        if let Some(button) = by_id(id).and_then(|b| b.dyn_into::<HtmlButtonElement>().ok()) {
            button.set_disabled(off);
        }
    }
    if scroll && !is_grid(shelf) {
        scroll_strip(shelf, middle(shelf, chosen), behaviour());
    }
}

fn start_shelf() {
    let Some(shelf) = html_by_id("shelf") else {
        return;
    };
    start_drag(&shelf);
    {
        let strip = shelf.clone();
        on(&shelf, "click", move |event| {
            if let Some(cover) = bind::hit(&event, ".cover") {
                if let Some(at) = covers().iter().position(|open| *open == cover) {
                    choose(&strip, at, true);
                }
            }
        });
    }
    if let Some(back) = by_id("lib-back") {
        let shelf = shelf.clone();
        on(&back, "click", move |_| {
            choose(&shelf, current(&covers()).saturating_sub(1), true);
        });
    }
    if let Some(forward) = by_id("lib-fwd") {
        let shelf = shelf.clone();
        on(&forward, "click", move |_| {
            let open = covers();
            choose(&shelf, (current(&open) + 1).min(open.len() - 1), true);
        });
    }
    for filter in all(".library-tools button") {
        let shelf = shelf.clone();
        on(&filter.clone(), "click", move |_| {
            let kind = attr(&filter, "data-filter");
            for peer in all(".library-tools button") {
                let on = peer == filter;
                let _ = peer.class_list().toggle_with_force("is-on", on);
                let _ = peer.set_attribute("aria-pressed", yes(on));
            }
            for cover in all("#shelf .cover") {
                let hide = kind != "all" && attr(&cover, "data-kind") != kind;
                bind::flag_attr(&cover, "hidden", hide);
            }
            shelf.set_scroll_left(0);
            choose(&shelf, 0, true);
        });
    }
    if let Some(view_all) = by_id("lib-all") {
        let shelf = shelf.clone();
        on(&view_all, "click", move |_| {
            let grid = shelf.class_list().toggle("is-grid").unwrap_or(false);
            bind::set_attr("lib-all", "aria-pressed", yes(grid));
            set_text(
                "lib-all",
                if grid {
                    "Show the carousel"
                } else {
                    "View all"
                },
            );
            let open = covers();
            if let Some(cover) = open.get(current(&open)).filter(|_| !grid) {
                scroll_strip(&shelf, middle(&shelf, cover), ScrollBehavior::Auto);
            }
        });
    }
    // On a phone the cover in the middle of the strip is the selected one.
    let settle = Cell::new(0);
    let strip = shelf.clone();
    bind::on_passive(&shelf, "scroll", false, move |_| {
        if !bind::media(PHONE) || is_grid(&strip) {
            return;
        }
        bind::window().clear_timeout_with_handle(settle.get());
        let strip = strip.clone();
        settle.set(bind::after(90, move || {
            let here = f64::from(strip.scroll_left());
            let open = covers();
            let far = |cover: &HtmlElement| (middle(&strip, cover) - here).abs();
            let near = (0..open.len()).min_by(|a, b| far(&open[*a]).total_cmp(&far(&open[*b])));
            if let Some(near) = near.filter(|near| *near != current(&open)) {
                choose(&strip, near, false);
            }
        }));
    });
    choose(&shelf, current(&covers()), false);
}

/// Mouse dragging, alongside the trackpad and touch.
fn start_drag(shelf: &HtmlElement) {
    struct Drag {
        x: i32,
        left: i32,
        moved: bool,
    }
    thread_local! {
        static DRAG: RefCell<Option<Drag>> = const { RefCell::new(None) };
        // The press that ends a drag is not a choice.
        static DRAGGED: Cell<bool> = const { Cell::new(false) };
    }
    let strip = shelf.clone();
    on(shelf, "pointerdown", move |event| {
        DRAGGED.set(false);
        let Some(event) = event.dyn_ref::<PointerEvent>() else {
            return;
        };
        if event.pointer_type() == "mouse" && event.button() == 0 && !is_grid(&strip) {
            DRAG.set(Some(Drag {
                x: event.client_x(),
                left: strip.scroll_left(),
                moved: false,
            }));
        }
    });
    let strip = shelf.clone();
    on(&bind::window(), "pointermove", move |event| {
        let Some(event) = event.dyn_ref::<PointerEvent>() else {
            return;
        };
        DRAG.with_borrow_mut(|drag| {
            if let Some(drag) = drag {
                let by = event.client_x() - drag.x;
                drag.moved |= by.abs() > 6;
                if drag.moved {
                    strip.set_scroll_left(drag.left - by);
                }
            }
        });
    });
    on(&bind::window(), "pointerup", |_| {
        DRAGGED.set(DRAG.take().is_some_and(|drag| drag.moved));
    });
    bind::on_passive(shelf, "click", true, |event| {
        if DRAGGED.take() {
            event.stop_propagation();
        }
    });
}
