//! The Bell's Red Requiem on the homepage: draws the demo and handles its
//! presses. What a press does and the words for it are in `demo`.
//!
//! The page is one layout in every state. Top: progress and sound. Upper: the
//! picture (or, in the fight, the Townsman's card). Middle: what is happening.
//! Lower: what Charles can do, with what it costs. Bottom: Charles.

use std::cell::{Cell, OnceCell, RefCell};
use std::collections::HashSet;
use std::rc::Rc;

use serde_json::Value;
use wasm_bindgen::prelude::*;
use web_sys::{
    Element, Event, HtmlDetailsElement, HtmlDialogElement, HtmlElement, HtmlImageElement,
    KeyboardEvent, MouseEvent, PointerEvent, ScrollIntoViewOptions, ScrollLogicalPosition,
};

use crate::bind::{
    self, all, by_id, find, focus_still, html_by_id, on, set_attr, set_html, set_text, show, yes,
};
use crate::demo::{self, curly, Ending, Game, Mode, Node, Press, Row, Run};
use crate::dice;
use crate::html::esc;

const ART: &str = "assets/enedi/dice/";
const PLAY: &str = "assets/enedi/play/";
const MARKS: [&str; 5] = ["brawn", "finesse", "vision", "insight", "empty"];

/// Each picture of the upper slot, with its caption.
const PRINTS: [(&str, &str); 6] = [
    ("slipway", "The Slipway"),
    ("skiffman", "The skiffman"),
    ("barrel", "The sealed barrel"),
    ("seal", "The crimson seal"),
    ("empty", "The Slipway, the fog thinning"),
    ("townsman", "The Red Townsman"),
];

const NARROW: &str = "(max-width: 900px)";
/// The first floor carries the headroom the fight will need: its tallest beat, a
/// failed counter that lands the blow, is up to about 460px over the first beat.
const HEADROOM: f64 = 480.0;
/// Pixels a die climbs in its throw.
const RISE: f64 = 22.0;

/// What the page itself remembers, apart from the game.
#[derive(Default)]
struct Page {
    /// The skiffman's own words.
    speech: String,
    letter: String,
    /// The visitor opened or folded the Townsman's card, and the part of the round it was for.
    foe_open: Option<bool>,
    foe_reacting: Option<bool>,
    /// The journal: entries drawn, those opened, the newest, and whether one is still unread.
    drawn: Option<Vec<&'static str>>,
    opened: HashSet<String>,
    newest: &'static str,
    unread: bool,
    /// The engine section's example, the turn it shows and whether it is on screen.
    example: Vec<String>,
    turn_shown: Option<u32>,
    engine_seen: bool,
    tip_gone: bool,
    /// The tallest the demo and its pinned column have been.
    floor: f64,
    column_floor: f64,
    width: f64,
    echo: i32,
}

thread_local! {
    static RUN: OnceCell<Rc<Run>> = const { OnceCell::new() };
    static GAME: RefCell<Option<Game>> = const { RefCell::new(None) };
    static PAGE: RefCell<Page> = RefCell::new(Page::default());
    static BUSY: Cell<bool> = const { Cell::new(false) };
}

fn run() -> Rc<Run> {
    RUN.with(|run| run.get().cloned())
        .expect("the run is read at the start")
}

/// A copy, so that nothing holds the game while the page calls back into it.
fn game() -> Game {
    GAME.with_borrow(Clone::clone)
        .expect("a game is begun at the start")
}

fn change<T>(act: impl FnOnce(&mut Game, &Run) -> T) -> T {
    let run = run();
    GAME.with_borrow_mut(|game| act(game.as_mut().expect("a game is begun at the start"), &run))
}

fn data() -> Option<Value> {
    let text = js_sys::eval("typeof minster === 'object' ? JSON.stringify(minster) : ''")
        .ok()?
        .as_string()?;
    serde_json::from_str(&text).ok()
}

pub fn start() {
    let Some(data) = data() else { return };
    fill_copy(&data);
    start_map(&data);
    let tracks: Vec<(String, f64)> = data["tracks"]
        .as_object()
        .into_iter()
        .flatten()
        .map(|(file, gain)| (file.clone(), gain.as_f64().unwrap_or(0.0)))
        .collect();
    crate::sound::start(&tracks);
    if let Some(run) = Run::read(&data) {
        start_run(run, &data);
    }
}

fn word(value: &Value) -> &str {
    value.as_str().unwrap_or_default()
}

fn words(value: &Value) -> Vec<&str> {
    value.as_array().into_iter().flatten().map(word).collect()
}

fn fill_copy(data: &Value) {
    let put = |selector: &str, text: &str| {
        for el in all(selector) {
            el.set_text_content(Some(text));
        }
    };
    put("[data-adventure]", &curly(word(&data["title"])));
    put("[data-player]", word(&data["player"]));
    put("[data-speaker], #speaker", word(&data["speaker"]));
    set_text(
        "skiffman-line",
        &demo::quoted(&curly(word(&data["dialogue"]))),
    );
    let clock: String = data["clock"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|beat| {
            format!(
                "<li>Round {} · {}</li>",
                beat["round"],
                esc(word(&beat["text"]))
            )
        })
        .collect();
    set_html("dock-clock", &clock);
    one_real_turn(data);
}

/// The page's example of a turn, from the demo's own record.
fn one_real_turn(data: &Value) {
    let (Some(add), Some(against)) = (data["proficiency"].as_i64(), data["difficulty"].as_i64())
    else {
        return;
    };
    const FACE: i64 = 16; // inside the engine's success band for this check
    let sum = format!("{FACE} + {add} = {}", FACE + add);
    for el in all("[data-resolved]") {
        el.set_inner_html(&format!("{sum}, against {against}. <b>Success.</b>"));
    }
    let won = data["run"]["rec"]
        .as_array()
        .into_iter()
        .flatten()
        .find(|rec| rec["k"] == "s" && word(&rec["x"]).contains("impression"));
    if let Some(won) = won {
        for el in all("[data-performed], [data-narration]") {
            el.set_text_content(Some(&demo::clip(word(&won["x"]))));
        }
    }
    for el in all("[data-engine-chip]") {
        el.set_text_content(Some(&format!(
            "Engine result · Examine the seal · {sum} against {against} · Success"
        )));
    }
    let entry = &data["journal"]["dock-barrel"]["title"];
    if entry.is_string() {
        for el in all("[data-recorded]") {
            el.set_text_content(Some(&format!(
                "1 Vision spent. The sigil discovered: {}.",
                curly(word(entry))
            )));
        }
    }
}

// ---- the board of places -------------------------------------------------------------

fn start_map(data: &Value) {
    let places = Rc::new(data["places"].clone());
    let inspect = {
        let places = places.clone();
        move |node: &HtmlElement| {
            for other in all("#minster-map button") {
                let _ = other.set_attribute("aria-pressed", yes(other == *node));
            }
            let place = &places[node.get_attribute("data-place").unwrap_or_default()];
            set_text("place-name", word(&place["name"]));
            set_text(
                "place-light",
                &format!("Minster-on-Sea · {}", word(&place["environment"])),
            );
            set_text("place-description", word(&place["description"]));
            set_text("place-features", &words(&place["features"]).join(" · "));
            set_text("place-exits", &words(&place["exits"]).join(" · "));
            set_text("place-lock", &words(&place["hints"]).join(" "));
        }
    };
    let nodes = all("#minster-map button");
    for node in &nodes {
        let place = &places[node.get_attribute("data-place").unwrap_or_default()];
        if let Some(name) = bind::find_in(node, "span") {
            name.set_text_content(Some(word(&place["name"])));
        }
        let (inspect, pressed) = (inspect.clone(), node.clone());
        on(node, "click", move |_| inspect(&pressed));
    }
    if let Some(first) = nodes.first() {
        inspect(first);
    }
}

// ---- starting --------------------------------------------------------------------------

fn start_run(run: Run, data: &Value) {
    set_text("objective", &run.objective);
    // The Red Die's own colours, as the scenario's rules set them.
    if let Some(omen) = html_by_id("turn-omen") {
        for (key, name) in [
            ("fill", "--omen-fill"),
            ("rim", "--omen-rim"),
            ("ink", "--omen-ink"),
        ] {
            if let Some(color) = data["run"]["dice"]["omen"][key].as_str() {
                bind::style(&omen, name, color);
            }
        }
    }
    GAME.set(Some(Game::new(&run)));
    RUN.with(|cell| {
        let _ = cell.set(Rc::new(run));
    });
    PAGE.with_borrow_mut(|page| {
        page.speech = by_id("skiffman-line")
            .and_then(|el| el.text_content())
            .unwrap_or_default();
        page.letter = curly(&demo::unwrap_lines(word(&data["letter"])));
        page.example = stage_texts().iter().map(|el| el.inner_html()).collect();
        page.width = bind::view_width();
    });
    for (id, player) in [("action-die", true), ("foe-die", false)] {
        if let Some(host) = by_id(id) {
            let _ = host.class_list().add_1("dsolid");
            host.set_inner_html(&dice::svg(&look(player, 1.0)));
        }
    }
    start_symbols();
    start_presses();
    start_floors();
    start_navigation();
    render();
    expose_handle();
    if let Some(engine) = html_by_id("engine") {
        bind::watch_view(&[engine], 0.15, "0px", |entry, _| {
            let seen = entry.is_intersecting();
            PAGE.with_borrow_mut(|page| page.engine_seen = seen);
            set_attr("turn-label", "aria-live", live(seen));
        });
    }
    // The first four dice are thrown once the pool can be seen.
    if let Some(pool) = html_by_id("pool") {
        bind::watch_view(&[pool], 0.8, "0px", |entry, observer| {
            if entry.intersection_ratio() < 0.8 {
                return;
            }
            observer.disconnect();
            if game().last().is_none() && !BUSY.get() {
                opening_roll();
            }
        });
    }
    bind::on_media("(prefers-reduced-motion: reduce)", |_| {
        if bind::reduced_motion() {
            land();
        }
    });
}

fn live(on: bool) -> &'static str {
    if on {
        "polite"
    } else {
        "off"
    }
}

fn start_presses() {
    let press = |id: &str, act: fn()| {
        if let Some(button) = by_id(id) {
            on(&button, "click", move |_| act());
        }
    };
    if let Some(actions) = by_id("actions") {
        on(&actions, "click", |event| {
            let Some(row) = bind::hit(&event, ".act") else {
                return;
            };
            // The first dice roll by themselves and grey nothing out, so a press then puts them down and counts.
            if row.get_attribute("aria-disabled").as_deref() != Some("true") {
                land();
            }
            if let Some(id) = row.get_attribute("data-id") {
                if matches!(id.as_str(), "letter" | "ask") {
                    read(&id);
                } else {
                    perform(&id, None);
                }
            } else if let Some(view) = row.get_attribute("data-go") {
                go(&view);
            } else {
                close_book();
            }
        });
    }
    if let Some(examples) = by_id("example-buttons") {
        on(&examples, "click", |event| {
            let code = bind::hit(&event, "[data-outcome]")
                .and_then(|button| button.get_attribute("data-outcome"))
                .and_then(|code| code.chars().next());
            if let Some(code) = code {
                again(code);
            }
        });
    }
    press("foe-toggle", || {
        let open = by_id("foe-card")
            .is_some_and(|card| card.get_attribute("data-open").as_deref() == Some("true"));
        PAGE.with_borrow_mut(|page| page.foe_open = Some(!open));
        let (run, game) = (run(), game());
        draw_foe(&run, game.node(&run), game.picked_attack(&run));
    });
    press("first-tip-close", || {
        // Kept in memory only: nothing is written to the visitor's browser.
        PAGE.with_borrow_mut(|page| page.tip_gone = true);
        show("first-tip", false);
        focus_first_action();
    });
    press("char-fold", || {
        let open = by_id("char-fold")
            .is_some_and(|fold| fold.get_attribute("aria-expanded").as_deref() == Some("true"));
        fold(!open);
    });
    press("play-again", restart);
    press("roll-echo", || {
        echo_off();
        // The visitor asked: this is navigation.
        if let Some(story) = find("#run .narr") {
            let top = story.get_bounding_client_rect().top();
            instant(|| bind::scroll_by(top - top_edge() - 16.0, false));
        }
    });
    if let Some(evidence) = by_id("evidence") {
        on(&evidence, "close", |_| {
            if game().ended().is_none() {
                focus_first_action();
            }
        });
    }
    if let Some(journal) = by_id("journal-box") {
        // Opening the journal is reading what is new in it.
        let book = journal.clone();
        on(&journal, "toggle", move |_| {
            if !book.has_attribute("open") {
                return;
            }
            PAGE.with_borrow_mut(|page| page.unread = false);
            show("journal-new", false);
            for part in all("#journal-list [data-fresh]") {
                let _ = part.remove_attribute("data-fresh");
            }
        });
    }
    if let Some(list) = by_id("journal-list") {
        bind::on_passive(&list, "toggle", true, |event| {
            let Some(part) = bind::hit(&event, "details") else {
                return;
            };
            let id = part.get_attribute("data-id").unwrap_or_default();
            PAGE.with_borrow_mut(|page| {
                if part.has_attribute("open") {
                    page.opened.insert(id);
                } else {
                    page.opened.remove(&id);
                }
            });
        });
    }
}

/// A handle for tests and for anyone curious: the same game the buttons play.
fn expose_handle() {
    let handle = js_sys::Object::new();
    let put = |name: &str, value: JsValue| {
        let _ = js_sys::Reflect::set(&handle, &name.into(), &value);
    };
    let parse = |value: &Value| js_sys::JSON::parse(&value.to_string()).unwrap_or(JsValue::NULL);
    put(
        "perform",
        Closure::<dyn FnMut(String, Option<String>) -> bool>::new(
            |id: String, code: Option<String>| perform(&id, code.and_then(|c| c.chars().next())),
        )
        .into_js_value(),
    );
    put(
        "read",
        Closure::<dyn FnMut(String) -> bool>::new(|id: String| read(&id)).into_js_value(),
    );
    put(
        "go",
        Closure::<dyn FnMut(String) -> bool>::new(|view: String| go(&view)).into_js_value(),
    );
    put(
        "close",
        Closure::<dyn FnMut() -> bool>::new(close_book).into_js_value(),
    );
    put(
        "allowed",
        Closure::<dyn FnMut(String) -> bool>::new(|id: String| game().allowed(&run(), &id))
            .into_js_value(),
    );
    put(
        "phase",
        Closure::<dyn FnMut() -> String>::new(|| game().phase_name(&run()).to_string())
            .into_js_value(),
    );
    put(
        "lock",
        Closure::<dyn FnMut() -> JsValue>::new(move || parse(game().lock(&run()))).into_js_value(),
    );
    put(
        "mode",
        Closure::<dyn FnMut() -> String>::new(|| game().mode(&run()).name().to_string())
            .into_js_value(),
    );
    put(
        "state",
        Closure::<dyn FnMut() -> JsValue>::new(move || parse(&game().report())).into_js_value(),
    );
    let _ = js_sys::Reflect::set(&bind::window(), &"DMRun".into(), &handle);
}

// ---- drawing the position ---------------------------------------------------------------

fn render() {
    let (run, game) = (run(), game());
    let mode = game.mode(&run);
    let node = game.node(&run);
    for id in ["stage", "run"] {
        set_attr(id, "data-mode", mode.name());
    }
    if let Some(story) = find("#run .narr") {
        let _ = story.class_list().remove_1("rolling");
    }
    let fight = game.fighting(&run);
    set_attr("run", "data-phase", if fight { "fight" } else { "free" });
    draw_strip(game.beat(&run));
    draw_vitals(&run, &game);
    draw_stage(&run, &game);
    draw_foe(&run, node, game.picked_attack(&run));
    draw_story(&run, &game);
    draw_rolls(&run, &game);
    draw_pool(&run, &game);
    draw_actions(&run, &game);
    draw_checks(&run, &game);
    draw_earlier(&game);
    draw_journal(&run, &game);
    draw_seats(&game);
    let tip_gone = PAGE.with_borrow(|page| page.tip_gone);
    show(
        "first-tip",
        !tip_gone && game.round() == 1 && game.ended().is_none(),
    );
    draw_end(&run, &game);
    draw_engine(&run, &game);
    if SYMBOL.with_borrow(|shown| shown.as_ref().is_some_and(|(el, _)| !el.is_connected())) {
        hide_symbol();
    }
}

fn draw_strip(now: usize) {
    // Beats not yet reached are not read out: their names would tell what is coming.
    let beats: String = demo::BEATS
        .iter()
        .enumerate()
        .map(|(i, name)| match i.cmp(&now) {
            std::cmp::Ordering::Less => format!("<li class=\"done\">{name}</li>"),
            std::cmp::Ordering::Equal => {
                format!("<li class=\"now\" aria-current=\"step\">{name}</li>")
            }
            std::cmp::Ordering::Greater => format!("<li aria-hidden=\"true\">{name}</li>"),
        })
        .collect();
    set_html("run-strip", &beats);
    set_text(
        "run-where",
        &format!("Beat {} of {}", now + 1, demo::BEATS.len()),
    );
    let label = format!("Progress through the opening: {}", demo::BEATS[now]);
    set_attr("run-strip", "aria-label", &label);
}

fn draw_vitals(run: &Run, game: &Game) {
    set_text("v-body", &format!("{} / {}", game.body(), run.body));
    set_text("v-san", &format!("{} / {}", game.sanity(), run.sanity));
    if let Some(vitals) = by_id("vitals") {
        let _ = vitals
            .class_list()
            .toggle_with_force("low", game.body() <= 5);
    }
}

fn draw_stage(run: &Run, game: &Game) {
    let shows = game.stage(run);
    // The picture is always there; the card is the Townsman's sheet beside it.
    let card = shows == "card";
    let print = if card { "townsman" } else { shows };
    show("scene", true);
    show("foe-card", card);
    for (name, caption) in PRINTS {
        let Some(image) = by_id(&format!("print-{name}")) else {
            continue;
        };
        let _ = image.set_attribute("aria-hidden", yes(name != print));
        // A picture that would give away what is coming has no description until it is on show.
        if let Some(alt) = image.get_attribute("data-alt") {
            let _ = image.set_attribute("alt", if name == print { &alt } else { "" });
        }
        if name == print {
            set_text("scene-caption", caption);
        }
    }
    set_attr("stage", "data-shows", shows);
}

/// The Townsman's card. On Charles's turn it is whole; under a blow it folds to a strip.
fn draw_foe(run: &Run, node: &Node, picked: Option<usize>) {
    if bind::is_hidden("foe-card") {
        return;
    }
    let foe = &run.foe;
    let left = node.foe.unwrap_or(0);
    let reacting = node.blow.is_some();
    let open = PAGE.with_borrow_mut(|page| {
        if page.foe_reacting.replace(reacting) != Some(reacting) {
            page.foe_open = None;
        }
        page.foe_open.unwrap_or(!reacting)
    });
    set_attr("foe-card", "data-open", yes(open));
    set_attr("foe-toggle", "aria-expanded", yes(open));
    let label = if open {
        "Collapse the enemy card"
    } else {
        "Expand the enemy card"
    };
    set_text("foe-toggle-text", label);
    set_text("foe-name", &foe.name);
    set_text("foe-tier", &foe.tier);
    set_text(
        "foe-mini",
        &format!("HP {left}/{} · Armour {}", foe.hp, foe.armour),
    );
    set_attr("foe-art", "alt", &format!("{}. {}", foe.name, foe.journal));
    let pips: String = (0..foe.hp)
        .map(|i| {
            if i < left {
                "<li></li>"
            } else {
                "<li class=\"lost\"></li>"
            }
        })
        .collect();
    set_html("foe-pips", &pips);
    set_html("foe-pips-mini", &pips);
    let mut stats = vec![
        format!("HP {left}/{}", foe.hp),
        format!("Armour {}", foe.armour),
        format!("Hit {}", demo::signed(foe.hit)),
    ];
    for (kind, amount) in &foe.resist {
        stats.push(format!("{kind} resist {amount}"));
    }
    let stats: String = stats
        .iter()
        .map(|stat| format!("<span>{}</span>", esc(stat)))
        .collect();
    set_html("foe-stats", &stats);
    set_text("foe-die-label", &foe.die.to_uppercase());
    // The row his die picked lights up as the blow resolves.
    let rows: String = foe
        .attacks
        .iter()
        .enumerate()
        .map(|(i, attack)| {
            let range = if attack.from == attack.to {
                attack.from.to_string()
            } else {
                format!("{}–{}", attack.from, attack.to)
            };
            let (class, used) = if picked == Some(i) {
                (
                    " class=\"picked\"",
                    "<span class=\"sr-only\"> (the one he used)</span>",
                )
            } else {
                ("", "")
            };
            format!(
                "<tr{class}><th scope=\"row\">{range}</th><td><i>{}</i>{used}</td><td>{}</td></tr>",
                esc(&attack.name),
                esc(&attack.damage)
            )
        })
        .collect();
    set_html("foe-rows", &rows);
}

/// Set a line and show it, or empty and hide it when there is none.
fn line(id: &str, text: Option<&str>) {
    set_text(id, text.unwrap_or_default());
    show(id, text.is_some());
}

fn some(text: &str) -> Option<&str> {
    (!text.is_empty()).then_some(text)
}

fn draw_story(run: &Run, game: &Game) {
    let mode = game.mode(run);
    let node = game.node(run);
    let fight = game.fighting(run);
    let reacting = fight && node.blow.is_some();
    set_text("turn-kicker", &game.kicker(run));
    let speech = PAGE.with_borrow(|page| page.speech.clone());
    let (heading, text) = game.story(run, &speech);
    line("turn-heading", heading.as_deref());
    line("turn-text", text.as_deref());
    if let Some(text) = by_id("turn-text") {
        text.set_class_name(if mode == Mode::Ask { "quote" } else { "" });
    }
    line("scene-line", some(&game.clock_line(run)));
    let waited = game.waited(run);
    if let Some((head, steps)) = &waited {
        set_text("wait-head", head);
        let steps: String = steps
            .iter()
            .map(|(round, line)| format!("<li><b>Round {round}</b> · {}</li>", esc(line)))
            .collect();
        set_html("wait-steps", &steps);
    }
    show("wait-run", waited.is_some());
    let facts: String = game
        .facts(run)
        .iter()
        .map(|fact| format!("<li>{}</li>", esc(fact)))
        .collect();
    set_html("turn-facts", &facts);
    let omen = game.omen(run);
    if let Some(omen) = omen {
        set_text("omen-face", &omen.die.to_string());
        let tier = if omen.tier.is_empty() {
            String::new()
        } else {
            format!(" · {}", omen.tier)
        };
        set_text("omen-kick", &format!("Red Die {}{tier}", omen.die));
        set_text("omen-name", &curly(&omen.name));
        set_text("omen-line", &curly(&omen.line));
    }
    show("turn-omen", omen.is_some());
    let entries = game.journal_note(run);
    set_text("journal-row-title", &entries);
    show("journal-row", !entries.is_empty());
    // The label over the action rows is always there, so nothing below it moves.
    show("counters", true);
    let label = if game.ended().is_some() {
        "Onward"
    } else if reacting {
        "Reactions"
    } else {
        "Actions"
    };
    if let Some(counters) = find("#counters > span") {
        counters.set_text_content(Some(label));
    }
    set_attr(
        "counters",
        "data-kind",
        if reacting { "reactions" } else { "actions" },
    );
    let quiet = !fight && game.ended().is_none();
    show(
        "run-objective",
        matches!(mode, Mode::Place | Mode::Found) || (mode == Mode::Recap && quiet),
    );
    set_text("task", &game.task(run));
    line("run-now", game.staged_line(run).as_deref());
}

fn die_file(kind: &str, face: i64) -> String {
    format!("{ART}d20/{kind}-{face}.svg")
}

fn draw_rolls(run: &Run, game: &Game) {
    let (mine, his) = (game.my_roll(run), game.his_roll(run));
    show("rolls", mine.is_some() || his.is_some());
    for (roll, figure, flying, image, sum, sub, kind) in [
        (
            mine, "roll-fig", "die-box", "die-img", "roll-eq", "roll-sub", "bone",
        ),
        (
            his, "foe-fig", "foe-box", "foe-img", "foe-eq", "foe-sub", "obsidian",
        ),
    ] {
        show(figure, roll.is_some());
        set_attr(flying, "data-flying", "false");
        if let Some((face, total, against)) = roll {
            if let Some(image) =
                by_id(image).and_then(|image| image.dyn_into::<HtmlImageElement>().ok())
            {
                image.set_src(&die_file(kind, face));
            }
            set_text(sum, &total);
            set_text(sub, &against);
        }
    }
}

/// Four d4 a round: each lands on one face, so the pool is the faces that carry a
/// point, and the rest are blank. Spent points are struck.
fn draw_pool(run: &Run, game: &Game) {
    // After the last blow the pool stays as Charles left it, so the panel does not change size.
    if game.ended() == Some(Ending::Won) {
        return;
    }
    let node = game.node(run);
    // Each symbol is a button: tap, hover or focus it and it says what it is.
    let die = |mark: &str, used: bool, blank: bool, label: &str, state: &str| {
        let used_class = if used { " used" } else { "" };
        let class = if blank { "blank" } else { used_class.trim() };
        let label = esc(label);
        format!(
            "<figure class=\"{class}\"><button type=\"button\" class=\"sym\" data-sym=\"{label}\"><span class=\"pdie{used_class}\"><img src=\"{ART}{mark}.svg\" alt=\"\" width=\"37\" height=\"37\"></span><span class=\"cap\">{label}<span class=\"sr-only\"> {state}</span></span></button></figure>"
        )
    };
    let mut html = String::new();
    for (i, name) in run.pool.iter().enumerate() {
        for k in 0..node.rolled[i] {
            let used = k >= node.left[i];
            let state = if used { "spent" } else { "ready" };
            html.push_str(&die(MARKS[i], used, false, name, state));
        }
    }
    for _ in 0..game.blanks(run) {
        let state = "face, nothing to spend";
        html.push_str(&die(MARKS[4], false, true, "Blank", state));
    }
    set_html("pool", &html);
    set_attr("pool", "aria-label", &game.pool_label(run));
}

fn row_html(run: &Run, row: &Row) -> String {
    let press = match &row.press {
        Press::Verb(id) => format!(" data-id=\"{}\"", esc(id)),
        Press::Go(view) => format!(" data-go=\"{}\"", view.name()),
        Press::Close => String::new(),
    };
    let (class, icon) = row.icon.map_or(("", String::new()), |icon| {
        (
            " has-ico",
            format!("<span class=\"ico\" aria-hidden=\"true\"><img alt=\"\" src=\"{PLAY}{icon}\"></span>"),
        )
    });
    let note = some(&row.note).map_or(String::new(), |note| {
        format!("<span class=\"meta\">{}</span>", esc(note))
    });
    let cost: String = row
        .cost
        .iter()
        .enumerate()
        .filter(|(_, n)| **n != 0)
        .map(|(i, n)| {
            format!(
                "<span><img alt=\"\" width=\"28\" height=\"28\" src=\"{ART}{}.svg\">{n} {}</span>",
                MARKS[i],
                esc(&run.pool[i])
            )
        })
        .collect();
    let cost = some(&cost).map_or(String::new(), |cost| {
        format!("<span class=\"cost\">{cost}</span>")
    });
    format!(
        "<button type=\"button\" class=\"{}{class}\"{press}>{icon}<span class=\"name\">{}</span>{note}{cost}</button>",
        row.class,
        esc(&row.text)
    )
}

fn draw_actions(run: &Run, game: &Game) {
    let Some(actions) = html_by_id("actions") else {
        return;
    };
    let rows: String = game
        .rows(run)
        .iter()
        .map(|row| row_html(run, row))
        .collect();
    actions.set_inner_html(&if game.closed() {
        String::new()
    } else {
        format!("<div class=\"choices\">{rows}</div>")
    });
    // What the engine shuts out is not offered; the reason is the group's description, not printed.
    let why = game.shut_out(run);
    actions.set_title(&why);
    if why.is_empty() {
        let _ = actions.remove_attribute("aria-description");
    } else {
        let _ = actions.set_attribute("aria-description", &why);
    }
}

fn draw_checks(run: &Run, game: &Game) {
    show("aux", game.ended().is_none() && game.mode(run) != Mode::Ask);
    show("thresholds", true);
    set_text("threshold-copy", &game.thresholds(run));
    let others = game.other_outcomes(run);
    show("turn-examples", !others.is_empty());
    show("aux-more", !others.is_empty());
    if others.is_empty() {
        return;
    }
    let buttons: String = others
        .iter()
        .map(|(code, now)| {
            format!(
                "<button type=\"button\" data-outcome=\"{code}\" aria-pressed=\"{}\">{}</button>",
                yes(*now),
                demo::outcome(*code)
            )
        })
        .collect();
    set_html("example-buttons", &buttons);
}

fn draw_earlier(game: &Game) {
    let past = game.earlier();
    show("earlier", !past.is_empty());
    set_text("earlier-count", &format!("Earlier beats ({})", past.len()));
    let beats: String = past
        .iter()
        .map(|(title, text)| format!("<li><b>{}</b> {}</li>", esc(title), esc(text)))
        .collect();
    set_html("earlier-list", &beats);
}

fn draw_journal(run: &Run, game: &Game) {
    let ids = game.entries(run);
    let reading = by_id("journal-box").is_some_and(|book| book.has_attribute("open"));
    let (added, redraw, unread, opened) = PAGE.with_borrow_mut(|page| {
        let before = page.drawn.take();
        let had = before.as_deref().unwrap_or_default();
        let added: Vec<&str> = ids.iter().filter(|id| !had.contains(id)).copied().collect();
        let redraw = before.as_ref() != Some(&ids);
        if let Some(newest) = added.last() {
            page.newest = newest;
            // A new entry never opens the journal or moves the page: the control says "Updated".
            page.unread |= !reading;
        }
        page.drawn = Some(ids.clone());
        (added, redraw, page.unread, page.opened.clone())
    });
    let blank = ids.is_empty();
    set_attr(
        "journal",
        "data-state",
        if blank { "blank" } else { "open" },
    );
    let state = if blank {
        "No entries yet".into()
    } else {
        demo::entry_count(ids.len())
    };
    set_text("journal-state", &state);
    show("journal-new", unread && !blank);
    show("journal-empty", blank);
    show("journal-list", !blank);
    // Drawn again only when the entries changed, so a row the visitor has opened stays open.
    if !redraw {
        return;
    }
    let rows: String = ids
        .iter()
        .map(|id| {
            let (title, text) = run.entry(id);
            let open = if opened.contains(*id) { " open" } else { "" };
            let fresh = if added.contains(id) {
                " data-fresh=\"true\""
            } else {
                ""
            };
            format!(
                "<li><details class=\"jr-entry\" data-id=\"{id}\"{open}{fresh}><summary>{}</summary><p>{}</p></details></li>",
                esc(&title),
                esc(&text)
            )
        })
        .collect();
    set_html("journal-list", &rows);
}

/// The Studio panels beside this section follow Charles.
fn draw_seats(game: &Game) {
    set_text("inventory", game.carrying());
    set_text("player-clue", game.clue());
    show("player-letter", game.read_letter());
    show("player-skiffman", game.asked());
}

/// The epilogue: a page of its own once the last blow has been read and put away.
fn draw_end(run: &Run, game: &Game) {
    let closed = game.closed();
    if let Some(columns) = find("#theater .cols") {
        bind::flag_attr(&columns, "hidden", closed);
    }
    show("epilogue", closed);
    show("run-mark", closed);
    show("run-where", !closed);
    show("run-strip", !closed);
    show("journal-back", closed);
    let Some(ending) = game.ended().filter(|_| closed) else {
        if let Some(theater) = by_id("theater") {
            let _ = theater.remove_attribute("data-end");
        }
        return;
    };
    let dead = ending == Ending::Dead;
    set_attr("theater", "data-end", ending.name());
    set_attr("epilogue", "data-ending", ending.name());
    show("ep-art-won", !dead);
    show("ep-art-dead", dead);
    let (again, state, heading) = if dead {
        (
            "Try again ↻",
            "The campaign is lost",
            "Charles dies on the Slipway.",
        )
    } else {
        ("Play again ↻", "Epilogue", "The Red Townsman is down.")
    };
    set_text("play-again", again);
    set_text("ep-state", state);
    set_text("end-heading", heading);
    set_text("end-text", &game.end_line(run));
    set_text("end-close", game.end_close(run));
    let count = game.entries(run).len();
    set_text("ep-body", &format!("{}/{}", game.body(), run.body));
    set_text("ep-san", &format!("{}/{}", game.sanity(), run.sanity));
    set_text("ep-rounds", &game.round().to_string());
    set_text("ep-journal", &count.to_string());
    set_text("ep-count", &format!(" · {}", demo::entry_count(count)));
}

fn stage_texts() -> Vec<HtmlElement> {
    all("#engine-turn .stage-text")
}

/// The engine section shows the visitor's own last turn, or the page's example before any.
fn draw_engine(run: &Run, game: &Game) {
    let turn = game.last().map(|last| last.turn);
    let (same, seen) = PAGE.with_borrow_mut(|page| {
        let same = std::mem::replace(&mut page.turn_shown, turn) == turn;
        (same, page.engine_seen)
    });
    let texts = stage_texts();
    if same || texts.len() < 4 {
        return;
    }
    if let Some(stages) = game.stages(run) {
        texts[0].set_text_content(Some(&stages.spoken));
        texts[1].set_inner_html(&format!(
            "{}<b>{}</b>",
            esc(&stages.resolved),
            esc(&stages.verdict)
        ));
        texts[2].set_text_content(Some(&stages.performed));
        texts[3].set_text_content(Some(&stages.recorded));
    } else {
        let example = PAGE.with_borrow(|page| page.example.clone());
        for (el, html) in texts.iter().zip(example) {
            el.set_inner_html(&html);
        }
    }
    // The label is the only live region, so a turn is never read out twice or from far away.
    let own = turn.is_some();
    let label = if own {
        "Your last turn."
    } else {
        "An example turn."
    };
    set_text("turn-label-text", label);
    show("turn-label-note", !own);
    show("turn-label-link", own);
    if let Some(label) = by_id("turn-label") {
        bind::flag_attr(&label, "data-live", own);
        let _ = label.set_attribute("aria-live", live(seen));
    }
}

// ---- what a symbol is: one popover for the pool's dice and blank faces ------------------

#[derive(Clone, Copy, PartialEq)]
enum Shown {
    Hover,
    Focus,
    Click,
}

thread_local! {
    static SYMBOL: RefCell<Option<(HtmlElement, Shown)>> = const { RefCell::new(None) };
}

fn is_shown(symbol: &HtmlElement) -> Option<Shown> {
    SYMBOL.with_borrow(|shown| {
        shown
            .as_ref()
            .filter(|(el, _)| el == symbol)
            .map(|(_, how)| *how)
    })
}

fn show_symbol(symbol: &HtmlElement, how: Shown) {
    let Some(tip) = html_by_id("sym-tip") else {
        return;
    };
    let name = symbol.get_attribute("data-sym").unwrap_or_default();
    let (title, text) = game().symbol(&run(), &name);
    tip.set_inner_html(&format!("<b>{}</b>{}", esc(&title), esc(&text)));
    show("sym-tip", true);
    let at = symbol.get_bounding_client_rect();
    let (wide, tall) = (bind::view_width(), bind::view_height());
    let width = f64::from(tip.offset_width()).min(wide - 16.0);
    let height = f64::from(tip.offset_height());
    let left = (at.left() + at.width() / 2.0 - width / 2.0)
        .min(wide - width - 8.0)
        .max(8.0);
    let above = at.top() - height - 8.0;
    let top = if above >= 8.0 {
        above
    } else {
        (at.bottom() + 8.0).min(tall - height - 8.0)
    };
    bind::style(&tip, "left", &format!("{left}px"));
    bind::style(&tip, "top", &format!("{top}px"));
    let old = SYMBOL.replace(Some((symbol.clone(), how)));
    if let Some((old, _)) = old {
        let _ = old.remove_attribute("aria-describedby");
    }
    let _ = symbol.set_attribute("aria-describedby", "sym-tip");
}

fn hide_symbol() {
    if let Some((old, _)) = SYMBOL.take() {
        let _ = old.remove_attribute("aria-describedby");
    }
    show("sym-tip", false);
}

fn start_symbols() {
    let document = bind::document();
    if let (Ok(tip), Some(body)) = (document.create_element("div"), document.body()) {
        tip.set_id("sym-tip");
        let _ = tip.set_attribute("role", "tooltip");
        let _ = tip.set_attribute("hidden", "");
        let _ = body.append_child(&tip);
    }
    let symbol = |event: &Event| bind::hit(event, "[data-sym]");
    on(&document, "pointerover", move |event| {
        let mouse = event
            .dyn_ref::<PointerEvent>()
            .is_some_and(|event| event.pointer_type() == "mouse");
        if let Some(symbol) = symbol(&event).filter(|s| mouse && is_shown(s).is_none()) {
            show_symbol(&symbol, Shown::Hover);
        }
    });
    on(&document, "pointerout", move |event| {
        let Some(symbol) = symbol(&event).filter(|s| is_shown(s) == Some(Shown::Hover)) else {
            return;
        };
        let to = event
            .dyn_ref::<MouseEvent>()
            .and_then(MouseEvent::related_target)
            .and_then(|to| to.dyn_into::<web_sys::Node>().ok());
        if !symbol.contains(to.as_ref()) {
            hide_symbol();
        }
    });
    on(&document, "focusin", move |event| {
        if let Some(symbol) = symbol(&event) {
            if symbol.matches(":focus-visible").unwrap_or(false) && is_shown(&symbol).is_none() {
                show_symbol(&symbol, Shown::Focus);
            }
        }
    });
    on(&document, "focusout", move |event| {
        if symbol(&event).is_some_and(|s| is_shown(&s) == Some(Shown::Focus)) {
            hide_symbol();
        }
    });
    on(&document, "click", move |event| match symbol(&event) {
        Some(symbol) if is_shown(&symbol) != Some(Shown::Click) => {
            show_symbol(&symbol, Shown::Click);
        }
        _ => hide_symbol(),
    });
    on(&document, "keydown", |event| {
        if event
            .dyn_ref::<KeyboardEvent>()
            .is_some_and(|event| event.key() == "Escape")
        {
            hide_symbol();
        }
    });
    let window = bind::window();
    bind::on_passive(&window, "scroll", false, |_| {
        if SYMBOL.with_borrow(|shown| shown.as_ref().is_some_and(|(_, how)| *how != Shown::Focus)) {
            hide_symbol();
        }
    });
    on(&window, "resize", |_| hide_symbol());
}

// ---- dice in flight ------------------------------------------------------------------------

enum Thrown {
    /// A d20: Charles's or the Townsman's, and the face it lands on.
    Die(HtmlElement, bool, i64),
    /// One of the pool's four dice.
    Token(HtmlElement),
}

impl Thrown {
    fn element(&self) -> &HtmlElement {
        match self {
            Thrown::Die(el, ..) | Thrown::Token(el) => el,
        }
    }
}

struct Flight {
    dice: Vec<Thrown>,
    began: f64,
    frame: i32,
    done: Box<dyn FnOnce()>,
}

thread_local! {
    static FLIGHT: RefCell<Option<Flight>> = const { RefCell::new(None) };
    static TICK: Closure<dyn FnMut(f64)> = Closure::new(tick);
}

/// How long a throw takes, in seconds.
const THROW: f64 = 1.5;
const TUMBLE: [&str; 20] = [
    "·", "17", "4", "20", "11", "8", "15", "2", "19", "6", "13", "9", "16", "3", "18", "7", "14",
    "1", "12", "5",
];

/// The two d20s in flight are drawn in the material they rest in: Charles's bone and the Townsman's obsidian.
fn look(player: bool, plant: f64) -> dice::Draw {
    let (fill, rim, pattern) = if player {
        (dice::BONE, dice::INK, "bone")
    } else {
        (dice::INK, dice::BONE, "obsidian")
    };
    dice::Draw {
        sides: 20,
        fill: fill.into(),
        rim: rim.into(),
        rim_width: 1.6,
        plant,
        pattern: pattern.into(),
        ink: rim.into(),
        content: Some("·".into()),
        ..dice::Draw::default()
    }
}

/// Studio's roll: hold, impact, a dying bounce.
fn energy(t: f64) -> f64 {
    if t < 0.22 {
        return 1.0;
    }
    let u = (t - 0.22) / 0.78;
    let fall = if u < 0.12 {
        1.0 - 0.78 * (u / 0.12).powf(1.6)
    } else {
        0.22 * ((1.0 - u) / 0.88).powi(2)
    };
    let bounce = ((t - 0.72) / 0.28).max(0.0);
    fall + 0.55 * (1.0 - bounce) * (bounce * std::f64::consts::PI * 3.4).sin().abs()
}

fn next_frame() -> i32 {
    TICK.with(|tick| {
        bind::window()
            .request_animation_frame(tick.as_ref().unchecked_ref())
            .unwrap_or(0)
    })
}

fn throw(dice: Vec<Thrown>, done: impl FnOnce() + 'static) {
    if bind::reduced_motion() || dice.is_empty() {
        return done();
    }
    for die in &dice {
        let _ = die.element().class_list().add_1("in-flight");
    }
    FLIGHT.set(Some(Flight {
        dice,
        began: bind::window()
            .performance()
            .map_or(0.0, |clock| clock.now()),
        frame: next_frame(),
        done: Box::new(done),
    }));
}

/// Put every die down now, and settle the throw.
fn land() {
    let Some(flight) = FLIGHT.take() else { return };
    let _ = bind::window().cancel_animation_frame(flight.frame);
    for die in &flight.dice {
        let el = die.element();
        let _ = el.style().remove_property("transform");
        let _ = el.class_list().remove_1("in-flight");
    }
    (flight.done)();
}

fn tick(now: f64) {
    let landed = FLIGHT.with_borrow_mut(|flight| {
        let Some(flight) = flight else { return false };
        let elapsed = (now - flight.began) / 1000.0;
        if elapsed >= THROW {
            return true;
        }
        for (i, die) in flight.dice.iter().enumerate() {
            let delay = i as f64 * 0.11;
            if elapsed >= delay {
                tumble(die, i, elapsed, energy((elapsed - delay) / (THROW - delay)));
            }
        }
        flight.frame = next_frame();
        false
    });
    if landed {
        land();
    }
}

fn tumble(die: &Thrown, i: usize, elapsed: f64, energy: f64) {
    let plant = (1.0 - energy).powi(2);
    let side = if i % 2 == 1 { 1.0 } else { -1.0 };
    let turn = side * energy * (1.0 - plant);
    let wobble = (elapsed * 26.0 + i as f64 * 1.9).sin();
    let spin = (elapsed * 19.0 + i as f64 * 2.4).cos();
    let rise = match die {
        Thrown::Die(..) => RISE,
        Thrown::Token(_) => 14.0,
    };
    let motion = format!(
        "translate({}px, {}px) rotate({}rad) scale({})",
        turn * (10.0 + 8.0 * wobble),
        -energy * rise,
        turn * (8.6 + 1.8 * spin),
        1.0 + energy * 0.3 * (1.0 - plant)
    );
    bind::style(die.element(), "transform", &motion);
    match die {
        Thrown::Die(host, player, face) => {
            let shown = if elapsed < 1.1 {
                TUMBLE[((elapsed * 14.0 + i as f64) as usize) % TUMBLE.len()].to_string()
            } else {
                face.to_string()
            };
            turn_die(host, *player, plant, Some(&shown));
        }
        Thrown::Token(host) if energy > 0.14 => {
            let src = format!(
                "{ART}{}.svg",
                MARKS[((elapsed * 12.0) as usize + i * 3) % MARKS.len()]
            );
            if let Some(image) = bind::find_in(host, "img") {
                if image.get_attribute("src").as_deref() != Some(&src) {
                    let _ = image.set_attribute("src", &src);
                }
            }
        }
        Thrown::Token(_) => {}
    }
}

/// Redraw a d20's solid, and keep the text element it has.
fn turn_die(host: &Element, player: bool, plant: f64, face: Option<&str>) {
    let (shape, reading) = dice::shape(&look(player, plant));
    if let Ok(Some(solid)) = host.query_selector(".dsolid-shape") {
        solid.set_inner_html(&shape);
    }
    if let Ok(Some(text)) = host.query_selector("text.face") {
        let _ = text.set_attribute("x", &format!("{:.2}", reading[0]));
        let _ = text.set_attribute("y", &format!("{:.2}", reading[1]));
        if let Some(face) = face {
            text.set_text_content(Some(face));
        }
    }
}

// ---- doing things ----------------------------------------------------------------------------

fn focus_first_action() {
    if let Some(first) = find("#actions .act") {
        focus_still(&first);
    }
}

fn go(view: &str) -> bool {
    let view = match view {
        "place" => Mode::Place,
        "found" => Mode::Found,
        _ => return false,
    };
    if BUSY.get() || !change(|game, _| game.go(view)) {
        return false;
    }
    render();
    focus_first_action();
    true
}

/// Put the last result away and turn to the epilogue.
fn close_book() -> bool {
    if BUSY.get() || !change(|game, _| game.close()) {
        return false;
    }
    render();
    frame_demo();
    if let Some(heading) = html_by_id("end-heading") {
        focus_still(&heading);
    }
    true
}

fn read(id: &str) -> bool {
    if BUSY.get() || !change(|game, run| game.read(run, id)) {
        return false;
    }
    if id != "letter" {
        // The skiffman talks in the page: his picture, his words, and the ways on from them.
        render();
        focus_first_action();
        return true;
    }
    set_text("evidence-heading", "Jamerson’s letter");
    set_text(
        "evidence-copy",
        &PAGE.with_borrow(|page| page.letter.clone()),
    );
    let (title, _) = run().entry("jamerson-letter");
    set_text("evidence-note", &format!("In Charles’s journal · {title}"));
    if let Some(evidence) = by_id("evidence").and_then(|el| el.dyn_into::<HtmlDialogElement>().ok())
    {
        evidence.set_return_value("");
        let _ = evidence.show_modal();
        evidence.set_scroll_top(0);
    }
    render();
    true
}

/// Make a choice. The state decides, not the buttons: a verb of the other phase is refused here.
fn perform(id: &str, wanted: Option<char>) -> bool {
    let (run, game) = (run(), game());
    if BUSY.get() {
        return false;
    }
    let Some(choice) = game.ready(&run, id).cloned() else {
        return false;
    };
    let rolls = !choice.spec.is_empty();
    let face = if rolls {
        demo::roll_face(&choice, wanted, js_sys::Math::random())
    } else {
        0
    };
    BUSY.set(true);
    for button in all("#actions button, #turn-examples button") {
        let _ = button.set_attribute("aria-disabled", "true");
    }
    // The layout of the throw is the layout of the landing, from the first frame: what sits above
    // or beside the die is set before it leaves the hand, so nothing moves when it lands.
    let story = |heading: &str, figure: &str, other: &str, flying: &str, sum: &str, sub: &str| {
        if let Some(story) = find("#run .narr") {
            let _ = story.class_list().add_1("rolling");
        }
        line("turn-heading", Some(heading));
        show("rolls", true);
        show(figure, true);
        show(other, false);
        set_attr(flying, "data-flying", "true");
        set_text(sum, "");
        set_text(sub, "Rolling…");
    };
    let mut dice = Vec::new();
    let mut framed = None;
    if rolls {
        if let Some(die) = html_by_id("action-die") {
            dice.push(Thrown::Die(die, true, face));
        }
        story(
            &run.title(id),
            "roll-fig",
            "foe-fig",
            "die-box",
            "roll-eq",
            "roll-sub",
        );
        framed = Some(("die-box", "roll-fig"));
    } else if matches!(id, "end" | "wait") {
        dice = all("#pool figure").into_iter().map(Thrown::Token).collect();
        framed = Some(("pool", "pool"));
        let next = game.next_node(&run, &choice);
        if let Some((next, blow)) = next.and_then(|next| Some((next, next.blow.as_ref()?))) {
            draw_foe(&run, next, None);
            if let Some(die) = html_by_id("foe-die") {
                turn_die(&die, false, 1.0, None);
                dice.push(Thrown::Die(die, false, blow.d20));
            }
            story(
                "The blow comes…",
                "foe-fig",
                "roll-fig",
                "foe-box",
                "foe-eq",
                "foe-sub",
            );
            framed = Some(("foe-box", "foe-fig"));
        }
    }
    // A wide screen never moves the page for a throw.
    if let Some((die, figure)) = framed.filter(|_| bind::media(NARROW)) {
        frame_roll(die, figure);
    }
    throw(dice, move || {
        BUSY.set(false);
        change(|game, run| game.finish(run, &choice, face));
        render();
        focus_first_action();
        echo_roll();
    });
    true
}

/// See another outcome of the last check.
fn again(code: char) {
    if BUSY.get() {
        return;
    }
    if let Some(id) = change(|game, _| game.undo(code)) {
        perform(&id, Some(code));
    }
}

fn fold(open: bool) {
    if let Some(card) = by_id("char") {
        bind::flag_attr(&card, "data-folded", !open);
    }
    set_attr("char-fold", "aria-expanded", yes(open));
    let label = if open {
        "Collapse Charles’s card"
    } else {
        "Expand Charles’s card"
    };
    set_attr("char-fold", "aria-label", label);
}

fn restart() {
    land();
    echo_off();
    drop_floor();
    BUSY.set(false);
    fold(true);
    let run = run();
    GAME.set(Some(Game::new(&run)));
    PAGE.with_borrow_mut(|page| {
        page.drawn = None;
        page.opened.clear();
        page.newest = "";
        page.unread = false;
        page.foe_open = None;
        page.foe_reacting = None;
    });
    if let Some(book) = by_id("journal-box") {
        bind::flag_attr(&book, "open", false);
    }
    render();
    opening_roll();
    if let Some(theater) = html_by_id("theater") {
        focus_still(&theater);
    }
    frame_demo();
}

fn opening_roll() {
    BUSY.set(true);
    let dice = all("#pool figure").into_iter().map(Thrown::Token).collect();
    throw(dice, || {
        BUSY.set(false);
        render();
    });
}

// ---- where the page is -------------------------------------------------------------------------
// Nothing else on this page scrolls it. A press, a heading or a result never recentres anything. The
// page moves in two cases only, and always before anything is thrown: a throw on a phone that is not
// wholly in view is brought into view once, and the epilogue and a new run begin at the top of the demo.

fn instant(act: impl FnOnce()) {
    let root = bind::document()
        .document_element()
        .and_then(|root| root.dyn_into::<HtmlElement>().ok());
    let Some(root) = root else { return };
    let was = root
        .style()
        .get_property_value("scroll-behavior")
        .unwrap_or_default();
    bind::style(&root, "scroll-behavior", "auto");
    act();
    bind::style(&root, "scroll-behavior", &was);
}

fn header_bottom() -> f64 {
    find(".nav").map_or(0.0, |nav| nav.get_bounding_client_rect().bottom())
}

/// The bottom edge of what is stuck to the top of the screen: the site's header and the run's own bar.
fn top_edge() -> f64 {
    let mut edge = header_bottom();
    if let Some(bar) = find("#theater .run-bar") {
        let style = bind::window().get_computed_style(&bar).ok().flatten();
        let read = |name: &str| {
            style
                .as_ref()
                .and_then(|style| style.get_property_value(name).ok())
                .unwrap_or_default()
        };
        let height = bar.get_bounding_client_rect().height();
        if height > 0.0 && read("position") == "sticky" {
            let top: f64 = read("top").trim_end_matches("px").parse().unwrap_or(0.0);
            edge = edge.max(top + height);
        }
    }
    edge.max(0.0)
}

fn visible_height() -> f64 {
    bind::window()
        .visual_viewport()
        .map_or_else(bind::view_height, |view| view.height())
}

fn frame_roll(die: &str, figure: &str) {
    let (Some(die), Some(figure), Some(kicker)) = (by_id(die), by_id(figure), by_id("turn-kicker"))
    else {
        return;
    };
    let die = die.get_bounding_client_rect();
    if die.height() == 0.0 {
        return;
    }
    let top = top_edge() + 8.0;
    let bottom = visible_height() - 8.0;
    let reach = die.height() * 0.36; // scale and spin carry a die past its box
    let from = die.top() - RISE - reach;
    let to = figure
        .get_bounding_client_rect()
        .bottom()
        .max(die.bottom() + reach);
    if from >= top && to <= bottom {
        return;
    }
    // Show the whole result, title and die, if it fits under the bars; if not, the die first.
    let title = kicker.get_bounding_client_rect().top();
    let at = if to - title <= bottom - top {
        title
    } else {
        from
    };
    instant(|| bind::scroll_by(at - top, false));
}

fn frame_demo() {
    if let Some(theater) = by_id("theater") {
        let options = ScrollIntoViewOptions::new();
        options.set_block(ScrollLogicalPosition::Start);
        instant(|| theater.scroll_into_view_with_scroll_into_view_options(&options));
    }
}

fn column() -> Option<HtmlElement> {
    find("#theater .col-l")
}

fn drop_floor() {
    PAGE.with_borrow_mut(|page| {
        page.floor = 0.0;
        page.column_floor = 0.0;
    });
    for el in [find("#theater .cols"), column()].into_iter().flatten() {
        let _ = el.style().remove_property("min-height");
    }
}

/// The demo keeps the tallest height it has been on a wide screen. The investigator and the actions are
/// pinned beside the story, and a block that shrank under them would push up what the visitor is pressing.
fn start_floors() {
    let (Some(columns), Some(column)) = (find("#theater .cols"), column()) else {
        return;
    };
    let height = |el: &HtmlElement| el.get_bounding_client_rect().height().ceil();
    let raise = |el: &HtmlElement, floor: &mut f64, to: f64| {
        if to > *floor {
            *floor = to;
            bind::style(el, "min-height", &format!("{to}px"));
        }
    };
    let flat = |columns: &HtmlElement| bind::media(NARROW) || columns.has_attribute("hidden");
    {
        let (columns, column) = (columns.clone(), column.clone());
        bind::watch_size(&columns.clone(), move || {
            if flat(&columns) {
                let raised = PAGE.with_borrow(|page| page.floor > 0.0 || page.column_floor > 0.0);
                if raised {
                    drop_floor();
                }
                return;
            }
            PAGE.with_borrow_mut(|page| {
                let first = if page.floor > 0.0 { 0.0 } else { HEADROOM };
                raise(&columns, &mut page.floor, height(&columns) + first);
                let first = if page.column_floor > 0.0 { 0.0 } else { 40.0 };
                raise(&column, &mut page.column_floor, height(&column) + first);
            });
        });
    }
    bind::watch_size(&column.clone(), move || {
        if flat(&columns) {
            return;
        }
        PAGE.with_borrow_mut(|page| {
            if page.column_floor > 0.0 {
                raise(&column, &mut page.column_floor, height(&column));
            }
        });
    });
    on(&bind::window(), "resize", |_| {
        let width = bind::view_width();
        if PAGE.with_borrow_mut(|page| std::mem::replace(&mut page.width, width)) != width {
            drop_floor();
        }
    });
}

fn echo_off() {
    bind::window().clear_timeout_with_handle(PAGE.with_borrow(|page| page.echo));
    show("roll-echo", false);
}

/// On a wide screen, if the story is out of view when a throw lands, say so quietly.
fn echo_roll() {
    echo_off();
    if bind::media(NARROW) || game().closed() {
        return;
    }
    let Some(story) = find("#run .narr") else {
        return;
    };
    let at = story.get_bounding_client_rect();
    if at.bottom() > top_edge() + 24.0 && at.top() < visible_height() - 24.0 {
        return;
    }
    let text = |id: &str| {
        by_id(id)
            .filter(|_| !bind::is_hidden(id))
            .and_then(|el| el.text_content())
            .unwrap_or_default()
    };
    let mut said = vec![text("turn-heading")];
    if !bind::is_hidden("rolls") {
        said.push(if !bind::is_hidden("roll-fig") {
            format!("{} · {}", text("roll-eq"), text("roll-sub"))
        } else {
            text("foe-eq")
        });
    }
    said.retain(|part| !part.is_empty());
    if said.is_empty() {
        return;
    }
    set_text("roll-echo-text", &said.join(": "));
    show("roll-echo", true);
    let timer = bind::after(9000, echo_off);
    PAGE.with_borrow_mut(|page| page.echo = timer);
}

// ---- navigation the visitor asks for: links and the address bar -----------------------------------

thread_local! {
    /// The visitor has moved the page themselves since the last jump.
    static TAKEN: Cell<bool> = const { Cell::new(false) };
}

fn start_navigation() {
    let window = bind::window();
    for kind in ["wheel", "touchstart", "keydown", "pointerdown"] {
        bind::on_passive(&window, kind, false, |_| TAKEN.set(true));
    }
    if let Some(back) = by_id("journal-back-btn") {
        on(&back, "click", |_| {
            if let Some(epilogue) = by_id("epilogue") {
                let top = epilogue.get_bounding_client_rect().top();
                bind::scroll_by(top - header_bottom(), !bind::reduced_motion());
            }
            if let Some(heading) = html_by_id("end-heading") {
                focus_still(&heading);
            }
        });
    }
    on(&bind::document(), "click", |event| {
        let Some(link) = bind::hit(&event, "a[href]") else {
            return;
        };
        let plain = event.dyn_ref::<MouseEvent>().is_none_or(|event| {
            event.button() == 0 && !event.meta_key() && !event.ctrl_key() && !event.shift_key()
        });
        if event.default_prevented() || !plain {
            return;
        }
        let href = link.get_attribute("href").unwrap_or_default();
        let to: fn() = match href.as_str() {
            "#play" => show_theatre,
            "#journal" => show_journal,
            _ => return,
        };
        event.prevent_default();
        if let Ok(history) = bind::window().history() {
            let _ = history.replace_state_with_url(&JsValue::NULL, "", Some(&href));
        }
        to();
    });
    on(&window, "hashchange", |_| {
        from_address();
    });
    // Opening the page at #play or #journal does the same. Late images and fonts may move the page
    // after the first jump; settle once more, then leave it alone.
    let arrive = || {
        if from_address() {
            bind::after(700, || {
                if address() == "#play" && theatre_offset().abs() > 2.0 {
                    show_theatre();
                }
            });
        }
    };
    if bind::document().ready_state() == "complete" {
        // The game is drawn first.
        bind::after(0, arrive);
    } else {
        on(&window, "load", move |_| arrive());
    }
}

fn address() -> String {
    bind::window().location().hash().unwrap_or_default()
}

fn from_address() -> bool {
    match address().as_str() {
        "#play" => show_theatre(),
        "#journal" => show_journal(),
        _ => return false,
    }
    true
}

fn theatre_offset() -> f64 {
    by_id("theater").map_or(0.0, |theater| {
        theater.get_bounding_client_rect().top() - header_bottom()
    })
}

/// Put the whole theatre on screen, just beneath the site's header, and focus it.
fn show_theatre() {
    let by = theatre_offset();
    let smooth = !bind::reduced_motion() && by.abs() > 1.0;
    if by.abs() > 1.0 {
        bind::scroll_by(by, smooth);
    }
    if let Some(theater) = html_by_id("theater") {
        focus_still(&theater);
    }
    // Pictures further up may finish loading while a smooth scroll runs. When it ends, look once more
    // and correct with a jump, unless the visitor has taken the wheel themselves.
    TAKEN.set(false);
    bind::after(if smooth { 900 } else { 350 }, || {
        let off = theatre_offset();
        if !TAKEN.get() && off.abs() > 2.0 {
            instant(|| bind::scroll_by(off, false));
        }
    });
}

/// The journal at its newest entry. With none there is nothing to read, so the visitor lands at the theatre.
fn show_journal() {
    let newest = PAGE.with_borrow(|page| page.newest);
    if game().entries(&run()).is_empty() {
        return show_theatre();
    }
    for part in [
        by_id("journal-box"),
        by_id("journal-list")
            .and_then(|list| list.query_selector(&format!("[data-id=\"{newest}\"]")).ok())
            .flatten(),
    ]
    .into_iter()
    .flatten()
    {
        if let Ok(part) = part.dyn_into::<HtmlDetailsElement>() {
            part.set_open(true);
        }
    }
    if let Some(journal) = html_by_id("journal") {
        let top = journal.get_bounding_client_rect().top();
        bind::scroll_by(top - header_bottom() - 12.0, !bind::reduced_motion());
        focus_still(&journal);
    }
}
