//! The Bell's Red Requiem demo. Outcomes come from the recorded run in minster-data.js.

#![cfg(target_arch = "wasm32")]

use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use web_sys::{Event, HtmlDialogElement, HtmlElement};

use crate::bind::{self, by_id, query_all, set_html, set_text};
use crate::html::esc;

const ART: &str = "assets/enedi/dice/";
const PLAY: &str = "assets/enedi/play/";
const MARKS: [&str; 5] = ["brawn", "finesse", "vision", "insight", "empty"];

thread_local! {
    static RUN: std::cell::RefCell<Demo> = std::cell::RefCell::new(Demo::default());
}

#[derive(Default)]
struct Demo {
    n: usize,
    round: i64,
    hp: i64,
    fp: i64,
    san: i64,
    jr: Vec<String>,
    log: Vec<(String, String)>,
    studied: String,
    knife: bool,
    ended: String,
    view: String,
    last_code: String,
    last_face: i64,
    last_oid: String,
    letter: bool,
    ask: bool,
    busy: bool,
}

fn data() -> Option<JsValue> {
    js_sys::eval("typeof minster === 'object' ? minster : null")
        .ok()
        .filter(|value| !value.is_undefined() && !value.is_null())
}

fn field(value: &JsValue, key: &str) -> JsValue {
    js_sys::Reflect::get(value, &JsValue::from_str(key)).unwrap_or(JsValue::UNDEFINED)
}

fn text(value: &JsValue, key: &str) -> String {
    field(value, key).as_string().unwrap_or_default()
}

fn number(value: &JsValue, key: &str) -> i64 {
    field(value, key).as_f64().unwrap_or(0.0) as i64
}

fn curly(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let mut out = String::new();
    for (i, ch) in chars.iter().enumerate() {
        if *ch == '\''
            && i > 0
            && i + 1 < chars.len()
            && chars[i - 1].is_alphanumeric()
            && chars[i + 1].is_alphanumeric()
        {
            out.push('’');
        } else {
            out.push(*ch);
        }
    }
    out
}

pub fn start() {
    let Some(minster) = data() else { return };
    fill_copy(&minster);
    inspect_map(&minster);
    start_mixer(&minster);
    start_film();
    mount_dice();
    start_run(&minster);
}

fn start_film() {
    let Some(film) = by_id("walkthrough").and_then(|el| el.dyn_into::<HtmlDialogElement>().ok())
    else {
        return;
    };
    for button in query_all("[data-film]") {
        let handler = Closure::wrap(Box::new(move |_event: Event| {
            let Some(dialog) =
                by_id("walkthrough").and_then(|el| el.dyn_into::<HtmlDialogElement>().ok())
            else {
                return;
            };
            if let Some(video) = dialog
                .query_selector("video")
                .ok()
                .flatten()
                .and_then(|node| node.dyn_into::<web_sys::HtmlVideoElement>().ok())
            {
                if video.get_attribute("src").unwrap_or_default().is_empty() {
                    let wide = bind::window()
                        .inner_width()
                        .ok()
                        .and_then(|v| v.as_f64())
                        .unwrap_or(0.0)
                        >= 1100.0;
                    let src = if wide {
                        video.get_attribute("data-src-uhd")
                    } else {
                        video.get_attribute("data-src-hd")
                    }
                    .or_else(|| video.get_attribute("data-src-hd"))
                    .unwrap_or_default();
                    if !src.is_empty() {
                        video.set_src(&src);
                    }
                }
                let _ = video.play();
            }
            let _ = dialog.show_modal();
        }) as Box<dyn FnMut(Event)>);
        let _ = button.add_event_listener_with_callback("click", handler.as_ref().unchecked_ref());
        handler.forget();
    }
    let close = Closure::wrap(Box::new(move |_event: Event| {
        if let Some(video) = by_id("walkthrough")
            .and_then(|el| el.query_selector("video").ok().flatten())
            .and_then(|node| node.dyn_into::<web_sys::HtmlVideoElement>().ok())
        {
            let _ = video.pause();
        }
    }) as Box<dyn FnMut(Event)>);
    let _ = film.add_event_listener_with_callback("close", close.as_ref().unchecked_ref());
    close.forget();
}

fn mount_dice() {
    paint_die("action-die", "·", true);
    paint_die("foe-die", "·", false);
}

fn paint_die(id: &str, face: &str, player: bool) {
    let Some(host) = by_id(id) else { return };
    let draw = crate::dice::Draw {
        sides: 20,
        fill: if player {
            crate::dice::BONE.into()
        } else {
            crate::dice::INK.into()
        },
        rim: if player {
            crate::dice::INK.into()
        } else {
            crate::dice::BONE.into()
        },
        ink: if player {
            crate::dice::INK.into()
        } else {
            crate::dice::BONE.into()
        },
        pattern: if player {
            "bone".into()
        } else {
            "obsidian".into()
        },
        content: Some(crate::dice::FaceContent::Text {
            text: face.to_string(),
        }),
        ..crate::dice::Draw::default()
    };
    host.set_inner_html(&crate::dice::svg(&draw));
}

fn fill_copy(minster: &JsValue) {
    let title = curly(&text(minster, "title"));
    for el in query_all("[data-adventure]") {
        el.set_text_content(Some(&title));
    }
    let player = text(minster, "player");
    for el in query_all("[data-player]") {
        el.set_text_content(Some(&player));
    }
    let speaker = text(minster, "speaker");
    for el in query_all("[data-speaker], #speaker") {
        el.set_text_content(Some(&speaker));
    }
    if let Some(inventory) = field(minster, "inventory").dyn_into::<js_sys::Array>().ok() {
        let names = inventory
            .iter()
            .filter_map(|row| row.as_string())
            .collect::<Vec<_>>()
            .join(", ");
        set_text("inventory", &format!("Carrying: {names}"));
    }
    let dialogue = curly(&text(minster, "dialogue"));
    set_text("skiffman-line", &dialogue);
    if let Some(clock) = field(minster, "clock").dyn_into::<js_sys::Array>().ok() {
        if let Some(host) = by_id("dock-clock") {
            for event in clock.iter() {
                if let Ok(li) = bind::document().create_element("li") {
                    li.set_text_content(Some(&format!(
                        "Round {} · {}",
                        number(&event, "round"),
                        text(&event, "text")
                    )));
                    let _ = host.append_child(&li);
                }
            }
        }
    }
}

fn inspect_map(minster: &JsValue) {
    let places = field(minster, "places");
    for node in query_all("#minster-map button") {
        let place = node.get_attribute("data-place").unwrap_or_default();
        let info = field(&places, &place);
        if let Some(span) = node.query_selector("span").ok().flatten() {
            span.set_text_content(Some(&text(&info, "name")));
        }
        let handler = Closure::wrap(Box::new(move |event: Event| {
            if let Some(target) = event
                .current_target()
                .and_then(|t| t.dyn_into::<HtmlElement>().ok())
            {
                inspect_place(&target);
            }
        }) as Box<dyn FnMut(Event)>);
        let _ = node.add_event_listener_with_callback("click", handler.as_ref().unchecked_ref());
        handler.forget();
    }
    if let Some(first) = query_all("#minster-map button").into_iter().next() {
        if let Ok(el) = first.dyn_into::<HtmlElement>() {
            inspect_place(&el);
        }
    }
}

fn inspect_place(node: &HtmlElement) {
    let Some(minster) = data() else { return };
    for other in query_all("#minster-map button") {
        let pressed = other == node.clone().into();
        let _ = other.set_attribute("aria-pressed", if pressed { "true" } else { "false" });
    }
    let place = node.get_attribute("data-place").unwrap_or_default();
    let info = field(&field(&minster, "places"), &place);
    set_text("place-name", &text(&info, "name"));
    set_text(
        "place-light",
        &format!("Minster-on-Sea · {}", text(&info, "environment")),
    );
    set_text("place-description", &text(&info, "description"));
    let list = |key: &str| {
        field(&info, key)
            .dyn_into::<js_sys::Array>()
            .ok()
            .map(|rows| {
                rows.iter()
                    .filter_map(|row| row.as_string())
                    .collect::<Vec<_>>()
                    .join(" · ")
            })
            .unwrap_or_default()
    };
    set_text("place-features", &list("features"));
    set_text("place-exits", &list("exits"));
    set_text("place-lock", &list("hints").replace(" · ", " "));
}

fn start_mixer(minster: &JsValue) {
    let _ = MARKS;
    let _ = ART;
    let _ = PLAY;
    if let Some(play) = by_id("mix-play") {
        let handler = Closure::wrap(Box::new(move |_event: Event| {
            if let Some(button) = by_id("mix-play") {
                let on = button.get_attribute("aria-pressed").as_deref() == Some("true");
                let _ = button.set_attribute("aria-pressed", if on { "false" } else { "true" });
                button.set_text_content(Some(if on {
                    "▶ Play scene"
                } else {
                    "❚❚ Pause scene"
                }));
            }
        }) as Box<dyn FnMut(Event)>);
        let _ = play.add_event_listener_with_callback("click", handler.as_ref().unchecked_ref());
        handler.forget();
    }
    let _ = minster;
}

fn start_run(minster: &JsValue) {
    let run = field(minster, "run");
    RUN.with(|demo| {
        let mut demo = demo.borrow_mut();
        demo.round = 1;
        demo.hp = number(&run, "hp");
        demo.san = number(&run, "san");
        demo.view = "place".into();
    });
    if let Some(objective) = by_id("objective") {
        objective.set_text_content(Some(&curly(&text(&field(&run, "objective"), "line"))));
    }
    render_run();
}

fn run_value() -> Option<JsValue> {
    data().map(|minster| field(&minster, "run"))
}

fn node_at(run: &JsValue, index: usize) -> JsValue {
    field(run, "n")
        .dyn_into::<js_sys::Array>()
        .ok()
        .and_then(|rows| rows.get(index as u32).into())
        .unwrap_or(JsValue::UNDEFINED)
}

fn opt(run: &JsValue, id: &str) -> JsValue {
    field(&field(run, "opt"), id)
}

fn bands(spec: &str) -> Vec<(char, i64)> {
    let mut out = Vec::new();
    let chars: Vec<char> = spec.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i].is_ascii_alphabetic() {
            let code = chars[i];
            i += 1;
            let start = i;
            while i < chars.len() && chars[i].is_ascii_digit() {
                i += 1;
            }
            if start < i {
                let from: i64 = chars[start..i]
                    .iter()
                    .collect::<String>()
                    .parse()
                    .unwrap_or(1);
                out.push((code, from));
            }
        } else {
            i += 1;
        }
    }
    out
}

fn class_of(spec: &str, face: i64) -> char {
    bands(spec)
        .into_iter()
        .filter(|(_, from)| *from <= face)
        .last()
        .map(|(code, _)| code)
        .unwrap_or('f')
}

fn render_run() {
    let Some(run) = run_value() else { return };
    let demo = RUN.with(|demo| demo.borrow().clone_state());
    let node = node_at(&run, demo.n);
    set_text("v-body", &demo.hp.to_string());
    set_text("v-san", &demo.san.to_string());
    set_text(
        "run-where",
        if demo.ended.is_empty() {
            "The Slipway"
        } else {
            "Resolved"
        },
    );
    let actions = field(&node, "a")
        .dyn_into::<js_sys::Array>()
        .ok()
        .map(|rows| {
            rows.iter()
                .filter_map(|row| {
                    let option = row.dyn_into::<js_sys::Array>().ok()?;
                    let id = option.get(0).as_string()?;
                    let label = text(&opt(&run, &id), "t");
                    let label = if label.is_empty() {
                        id.clone()
                    } else {
                        curly(&label)
                    };
                    Some(format!(
                        "<button type=\"button\" class=\"act\" data-verb=\"{}\">{}</button>",
                        esc(&id),
                        esc(&label)
                    ))
                })
                .collect::<String>()
        })
        .unwrap_or_default();
    set_html("actions", &actions);
    if !demo.last_oid.is_empty() {
        set_text(
            "turn-heading",
            &format!("{} · d20 {}", demo.last_oid, demo.last_face),
        );
        set_text("turn-text", &demo.last_code);
    }
    let journal = demo
        .jr
        .iter()
        .map(|id| format!("<li>{}</li>", esc(id)))
        .collect::<String>();
    set_html("journal-list", &journal);
    bind_verbs();
    if !demo.ended.is_empty() {
        set_text(
            "end-heading",
            if demo.ended == "won" {
                "The case is closed"
            } else {
                "Charles is down"
            },
        );
        if let Some(end) = by_id("epilogue") {
            let _ = end.remove_attribute("hidden");
        }
    }
}

impl Demo {
    fn clone_state(&self) -> Demo {
        Demo {
            n: self.n,
            round: self.round,
            hp: self.hp,
            fp: self.fp,
            san: self.san,
            jr: self.jr.clone(),
            log: self.log.clone(),
            studied: self.studied.clone(),
            knife: self.knife,
            ended: self.ended.clone(),
            view: self.view.clone(),
            last_code: self.last_code.clone(),
            last_face: self.last_face,
            last_oid: self.last_oid.clone(),
            letter: self.letter,
            ask: self.ask,
            busy: self.busy,
        }
    }
}

fn bind_verbs() {
    for button in query_all("#actions [data-verb]") {
        let id = button.get_attribute("data-verb").unwrap_or_default();
        let handler = Closure::wrap(Box::new(move |_event: Event| {
            perform(&id);
        }) as Box<dyn FnMut(Event)>);
        let _ = button.add_event_listener_with_callback("click", handler.as_ref().unchecked_ref());
        handler.forget();
    }
}

fn perform(oid: &str) {
    let Some(run) = run_value() else { return };
    if RUN.with(|demo| demo.borrow().busy || !demo.borrow().ended.is_empty()) {
        return;
    }
    if oid == "letter" {
        RUN.with(|demo| demo.borrow_mut().letter = true);
        if let Some(dialog) =
            by_id("evidence").and_then(|el| el.dyn_into::<HtmlDialogElement>().ok())
        {
            let _ = dialog.show_modal();
        }
        render_run();
        return;
    }
    if oid == "ask" {
        RUN.with(|demo| demo.borrow_mut().ask = true);
        render_run();
        return;
    }
    let node = RUN.with(|demo| node_at(&run, demo.borrow().n));
    let options = field(&node, "a").dyn_into::<js_sys::Array>().ok();
    let Some(options) = options else { return };
    let mut chosen = None;
    for row in options.iter() {
        if let Ok(option) = row.dyn_into::<js_sys::Array>() {
            if option.get(0).as_string().as_deref() == Some(oid) {
                chosen = Some(option);
                break;
            }
        }
    }
    let Some(option) = chosen else { return };
    let spec = option.get(1).as_string().unwrap_or_default();
    let face = if spec.is_empty() {
        0
    } else {
        1 + (js_sys::Math::random() * 20.0).floor() as i64
    };
    let code = if spec.is_empty() {
        'd'
    } else {
        class_of(&spec, face)
    };
    let outs = option.get(4).dyn_into::<js_sys::Array>().ok();
    let Some(outs) = outs else { return };
    let mut rec_id = 0usize;
    let mut to = RUN.with(|demo| demo.borrow().n);
    for out in outs.iter() {
        if let Ok(row) = out.dyn_into::<js_sys::Array>() {
            if row
                .get(0)
                .as_string()
                .and_then(|value| value.chars().next())
                == Some(code)
                || row.get(0).as_string().as_deref() == Some(&code.to_string())
            {
                rec_id = row.get(1).as_f64().unwrap_or(0.0) as usize;
                to = row.get(2).as_f64().unwrap_or(to as f64) as usize;
                break;
            }
        }
    }
    let recs = field(&run, "rec").dyn_into::<js_sys::Array>().ok();
    let rec = recs
        .map(|rows| rows.get(rec_id as u32))
        .unwrap_or(JsValue::UNDEFINED);
    RUN.with(|demo| {
        let mut demo = demo.borrow_mut();
        demo.hp += number(&rec, "h");
        demo.fp += number(&rec, "p");
        demo.san += number(&rec, "s");
        if let Ok(journal) = field(&rec, "j").dyn_into::<js_sys::Array>() {
            for id in journal.iter().filter_map(|row| row.as_string()) {
                if !demo.jr.contains(&id) {
                    demo.jr.push(id);
                }
            }
        }
        if oid == "study" {
            demo.studied = if code == 's' || code == 'c' {
                "seen".into()
            } else if code == 'p' {
                "partial".into()
            } else {
                "tried".into()
            };
        }
        if (oid == "knife" || oid == "force") && (code == 's' || code == 'c') {
            demo.knife = true;
        }
        demo.n = to;
        demo.last_oid = oid.to_string();
        demo.last_code = code.to_string();
        demo.last_face = face;
        paint_die("action-die", &face.to_string(), true);
        let title = format!("Round {} · {oid}", demo.round);
        demo.log.push((title, curly(&text(&rec, "x"))));
        if oid == "end" || oid == "wait" {
            demo.round += 1;
        }
        let next = node_at(&run, demo.n);
        if demo.hp <= 0 {
            demo.ended = "dead".into();
        } else if text(&next, "e") == "won" {
            demo.ended = "won".into();
        }
        if let Some(copy) = by_id("turn-text") {
            copy.set_text_content(Some(&curly(&text(&rec, "x"))));
        }
    });
    render_run();
}
