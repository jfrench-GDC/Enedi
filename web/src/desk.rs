//! Player, GM, and join desks. Markup stays in the HTML pages.

#![cfg(target_arch = "wasm32")]

use crate::commands::CommandStore as _;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::spawn_local;
use web_sys::{Event, EventSource, HtmlElement, KeyboardEvent};

use crate::bind::{self, by_id, fetch_json, query_all, set_hidden, set_html, set_text};
use crate::dice::{self, Draw};
use crate::html::{esc, json_i64, json_text};
use crate::panels;
use crate::ui;
use enedi_core::protocol::{mismatch_message, ProtocolHello, CLIENT_PROTOCOL};

thread_local! {
    static PLAYER: std::cell::RefCell<PlayerDesk> = std::cell::RefCell::new(PlayerDesk::default());
    static GM: std::cell::RefCell<GmDesk> = std::cell::RefCell::new(GmDesk::default());
    static THEATER: std::cell::RefCell<TheaterRun> = std::cell::RefCell::new(TheaterRun::default());
    static PRESENCE: std::cell::RefCell<Option<EventSource>> = const { std::cell::RefCell::new(None) };
}

fn hold_desk_presence() {
    PRESENCE.with(|slot| {
        if slot.borrow().is_some() {
            return;
        }
        if let Ok(source) = EventSource::new("/api/stream") {
            *slot.borrow_mut() = Some(source);
        }
    });
}

#[derive(Default)]
struct PlayerDesk {
    state: Option<serde_json::Value>,
    busy: bool,
    blocked: Option<String>,
    story_mode: String,
    typed: Vec<String>,
    primed: bool,
    sync: crate::desk_load::DeskSync,
}

#[derive(Default)]
struct GmDesk {
    state: Option<serde_json::Value>,
    seats: Option<serde_json::Value>,
    busy: bool,
    blocked: Option<String>,
    last_fp: String,
    join_url: String,
    sync: crate::desk_load::DeskSync,
}

#[derive(Default)]
struct TheaterRun {
    gen: u64,
    key: String,
    timer: i32,
    tick: Option<Closure<dyn FnMut()>>,
}

fn player_begin_mutation() {
    PLAYER.with(|desk| {
        let mut desk = desk.borrow_mut();
        desk.busy = true;
        desk.sync.begin_mutation();
    });
}

fn player_end_mutation() {
    PLAYER.with(|desk| {
        let mut desk = desk.borrow_mut();
        desk.busy = false;
        desk.sync.end_mutation();
    });
}

fn gm_begin_mutation() {
    GM.with(|desk| {
        let mut desk = desk.borrow_mut();
        desk.busy = true;
        desk.sync.begin_mutation();
    });
}

fn gm_end_mutation() {
    GM.with(|desk| {
        let mut desk = desk.borrow_mut();
        desk.busy = false;
        desk.sync.end_mutation();
    });
}

fn cancel_theater() {
    THEATER.with(|run| {
        let mut run = run.borrow_mut();
        if run.timer != 0 {
            bind::clear_timeout(run.timer);
            run.timer = 0;
        }
        run.tick = None;
        run.gen += 1;
        run.key.clear();
    });
}

const SEEN_BEATS: &str = "dm-theater-seen";

/// The dice this tab has continued past. A refresh must not show them again.
fn seen_beats() -> Vec<String> {
    bind::BrowserStore
        .get(SEEN_BEATS)
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn dismiss_theater() {
    let state = PLAYER.with(|desk| desk.borrow().state.clone());
    cancel_theater();
    let state = state.unwrap_or(serde_json::Value::Null);
    let seen = crate::theater::see_beat(&state, &seen_beats());
    bind::BrowserStore.set(
        SEEN_BEATS,
        &serde_json::to_string(&seen).unwrap_or_default(),
    );
    paint_theater(&state);
    if crate::theater::next_beat(&state, &seen).is_none() {
        focus_control("input");
    }
}

pub fn start_join() {
    spawn_local(async {
        if let Err(message) = check_protocol().await {
            show_join_error(&message);
            return;
        }
        load_join().await;
    });
}

pub fn start_gm() {
    wire_gm();
    spawn_local(async {
        match check_protocol().await {
            Ok(()) => {
                hold_desk_presence();
                load_gm().await
            }
            Err(message) => {
                GM.with(|desk| desk.borrow_mut().blocked = Some(message.clone()));
                gm_error(&message);
            }
        }
    });
    let tick = Closure::wrap(Box::new(|| {
        spawn_local(load_gm());
    }) as Box<dyn FnMut()>);
    let _ = bind::window().set_interval_with_callback_and_timeout_and_arguments_0(
        tick.as_ref().unchecked_ref(),
        1500,
    );
    tick.forget();
}

pub fn start_player() {
    PLAYER.with(|desk| desk.borrow_mut().story_mode = "narrative".into());
    wire_player();
    crate::design::boot();
    spawn_local(async {
        match check_protocol().await {
            Ok(()) => {
                hold_desk_presence();
                crate::mic::load().await;
                load_player().await;
            }
            Err(message) => {
                PLAYER.with(|desk| desk.borrow_mut().blocked = Some(message.clone()));
                player_error(&message);
            }
        }
    });
    let tick = Closure::wrap(Box::new(|| {
        spawn_local(async {
            let busy = PLAYER.with(|desk| desk.borrow().busy);
            if !busy {
                load_player().await;
            }
        });
    }) as Box<dyn FnMut()>);
    let _ = bind::window().set_interval_with_callback_and_timeout_and_arguments_0(
        tick.as_ref().unchecked_ref(),
        8000,
    );
    tick.forget();
}

async fn check_protocol() -> Result<(), String> {
    match fetch_json("/api/protocol", "GET", None).await {
        Ok((status, data)) if status < 400 => {
            let hello: ProtocolHello = serde_json::from_value(data)
                .map_err(|_| "This table did not say which client it speaks.".to_string())?;
            if let Some(message) = mismatch_message(&hello, CLIENT_PROTOCOL) {
                Err(message)
            } else {
                Ok(())
            }
        }
        Ok((404, _)) => Ok(()),
        Ok((_, data)) => Err(data
            .get("error")
            .and_then(|v| v.as_str())
            .unwrap_or("This table refused the client check.")
            .to_string()),
        Err(_) => {
            // Static desk pages used by the command-id tests have no host.
            // A live table that cannot be reached is reported by the next call.
            Ok(())
        }
    }
}

pub async fn api_public(
    path: &str,
    body: Option<serde_json::Value>,
) -> Result<serde_json::Value, String> {
    api(path, body).await.map_err(|err| err.message)
}

pub fn player_state() -> Option<serde_json::Value> {
    PLAYER.with(|desk| desk.borrow().state.clone())
}

pub fn apply_player_state(state: serde_json::Value) {
    PLAYER.with(|desk| {
        let mut desk = desk.borrow_mut();
        desk.sync.apply_local_update();
        desk.state = Some(state);
    });
    render_player();
}

pub fn player_error_public(message: &str) {
    player_error(message);
}

pub fn reload_player() {
    spawn_local(load_player());
}

async fn api(path: &str, body: Option<serde_json::Value>) -> Result<serde_json::Value, ApiError> {
    let stamped = body.as_ref().map(|value| bind::stamp(path, value));
    let method = if stamped.is_some() { "POST" } else { "GET" };
    match fetch_json(path, method, stamped.as_ref()).await {
        Ok((status, data)) => {
            if let Some(stamped) = stamped.as_ref() {
                if status < 500 {
                    bind::settle(path, stamped);
                }
            }
            if status >= 400 {
                Err(ApiError {
                    status,
                    message: data
                        .get("error")
                        .and_then(|v| v.as_str())
                        .unwrap_or("request failed")
                        .to_string(),
                    data,
                })
            } else {
                Ok(data)
            }
        }
        Err(message) => Err(ApiError {
            status: 0,
            message,
            data: serde_json::json!({}),
        }),
    }
}

struct ApiError {
    status: u16,
    message: String,
    data: serde_json::Value,
}

fn show_join_error(message: &str) {
    if message.is_empty() {
        set_hidden("err", true);
        set_text("err", "");
    } else {
        set_hidden("err", false);
        set_text("err", message);
    }
}

async fn load_join() {
    if let Some(token) = bind::query_param("k") {
        let path = format!("/join?k={}", js_sys::encode_uri_component(&token));
        let _ = fetch_json(&path, "GET", None).await;
    }
    match api("/api/state", None).await {
        Ok(state) => {
            let title = state
                .get("scenario")
                .and_then(|v| v.as_str())
                .unwrap_or("Table");
            set_text("scenario", &format!("{title} — pick an open seat"));
            match api("/api/seats", None).await {
                Ok(seats) => {
                    let list = seats
                        .get("seats")
                        .cloned()
                        .or_else(|| state.get("party").cloned())
                        .unwrap_or(serde_json::json!([]));
                    render_join_seats(&list);
                    let party_len = list.as_array().map(|rows| rows.len()).unwrap_or(0);
                    if party_len == 1 {
                        if let Some(seat) = state.get("seat").and_then(|v| v.as_str()) {
                            let filled = list.as_array().into_iter().flatten().any(|row| {
                                row.get("id").and_then(|v| v.as_str()) == Some(seat)
                                    && row.get("open").and_then(|v| v.as_bool()) == Some(false)
                            });
                            if filled {
                                let _ = bind::window().location().replace("/?view=phone");
                            }
                        }
                    }
                }
                Err(err) => show_join_error(&err.message),
            }
        }
        Err(err) => show_join_error(if err.status == 0 || err.status == 404 {
            "Cannot reach the table. Open the QR link from the host."
        } else {
            &err.message
        }),
    }
}

fn render_join_seats(seats: &serde_json::Value) {
    let Some(host) = by_id("seats") else { return };
    host.set_inner_html("");
    let rows = seats.as_array().cloned().unwrap_or_default();
    if rows.is_empty() {
        host.set_inner_html("<p class=\"busy\">This scenario has no party seats.</p>");
        return;
    }
    for seat in rows {
        let id = seat.get("id").and_then(|v| v.as_str()).unwrap_or("");
        let name = seat.get("name").and_then(|v| v.as_str()).unwrap_or(id);
        let open = seat.get("open").and_then(|v| v.as_bool()).unwrap_or(false);
        let label = seat
            .get("label")
            .or_else(|| seat.get("name"))
            .and_then(|v| v.as_str())
            .unwrap_or("");
        let button = bind::document().create_element("button").unwrap();
        button.set_attribute("type", "button").ok();
        button.set_class_name(&format!("seat {}", if open { "open" } else { "filled" }));
        if !open {
            button.set_attribute("disabled", "").ok();
        }
        let meta = if open {
            "Open — tap to sit".to_string()
        } else {
            format!("Filled — {label}")
        };
        button.set_inner_html(&format!(
            "<span>{}</span><span class=\"meta\">{}</span>",
            esc(name),
            esc(&meta)
        ));
        if open {
            let seat_id = id.to_string();
            let handler = Closure::wrap(Box::new(move |_event: Event| {
                let seat_id = seat_id.clone();
                spawn_local(async move { claim_seat(&seat_id).await });
            }) as Box<dyn FnMut(Event)>);
            let _ =
                button.add_event_listener_with_callback("click", handler.as_ref().unchecked_ref());
            handler.forget();
        }
        let _ = host.append_child(&button);
    }
}

async fn claim_seat(seat: &str) {
    show_join_error("");
    set_hidden("busy", false);
    match api(
        "/api/seats/claim",
        Some(serde_json::json!({ "seat": seat })),
    )
    .await
    {
        Ok(_) => {
            let _ = bind::window().location().replace("/?view=phone");
        }
        Err(err) => {
            show_join_error(if err.message.is_empty() {
                "Could not claim that seat"
            } else {
                &err.message
            });
            if let Some(seats) = err.data.get("seats") {
                render_join_seats(seats);
            } else {
                load_join().await;
            }
        }
    }
    set_hidden("busy", true);
}

fn gm_error(message: &str) {
    set_text("error", message);
    if let Some(el) = by_id("error") {
        let _ = el.class_list().remove_1("hidden");
    }
}

fn wire_gm() {
    if let Some(commit) = by_id("commit") {
        let handler = Closure::wrap(Box::new(move |_event: Event| {
            spawn_local(send_gm_turn());
        }) as Box<dyn FnMut(Event)>);
        let _ = commit.add_event_listener_with_callback("click", handler.as_ref().unchecked_ref());
        handler.forget();
    }
    if let Some(input) = by_id("input") {
        let handler = Closure::wrap(Box::new(move |event: Event| {
            if let Ok(key) = event.dyn_into::<KeyboardEvent>() {
                if key.key() == "Enter" && !key.shift_key() {
                    key.prevent_default();
                    spawn_local(send_gm_turn());
                }
            }
        }) as Box<dyn FnMut(Event)>);
        let _ = input.add_event_listener_with_callback("keydown", handler.as_ref().unchecked_ref());
        handler.forget();
    }
    if let Some(reset) = by_id("reset") {
        let handler = Closure::wrap(Box::new(move |_event: Event| {
            spawn_local(reset_gm());
        }) as Box<dyn FnMut(Event)>);
        let _ = reset.add_event_listener_with_callback("click", handler.as_ref().unchecked_ref());
        handler.forget();
    }
    if let Some(copy) = by_id("copy-join") {
        let handler = Closure::wrap(Box::new(move |_event: Event| {
            spawn_local(copy_join_link());
        }) as Box<dyn FnMut(Event)>);
        let _ = copy.add_event_listener_with_callback("click", handler.as_ref().unchecked_ref());
        handler.forget();
    }
    if let Some(end_turn) = by_id("end-turn") {
        let handler = Closure::wrap(Box::new(move |_event: Event| {
            spawn_local(send_gm_end_turn());
        }) as Box<dyn FnMut(Event)>);
        let _ =
            end_turn.add_event_listener_with_callback("click", handler.as_ref().unchecked_ref());
        handler.forget();
    }
}

async fn copy_join_link() {
    let url = GM.with(|desk| desk.borrow().join_url.clone());
    if url.is_empty() {
        return;
    }
    let clipboard = bind::window().navigator().clipboard();
    if wasm_bindgen_futures::JsFuture::from(clipboard.write_text(&url))
        .await
        .is_ok()
    {
        set_text("copy-join", "Copied");
        let restore = Closure::wrap(Box::new(|| {
            set_text("copy-join", "Copy join link");
        }) as Box<dyn FnMut()>);
        bind::set_timeout(&restore, 1200);
        restore.forget();
    } else {
        gm_error("Could not copy — select the link instead");
    }
}

async fn load_gm() {
    if GM.with(|desk| desk.borrow().busy) {
        return;
    }
    if let Some(message) = GM.with(|desk| desk.borrow().blocked.clone()) {
        gm_error(&message);
        return;
    }
    let (poll_id, started) = GM.with(|desk| desk.borrow_mut().sync.start_poll());
    match api("/api/state", None).await {
        Ok(state) => {
            let seats = api("/api/seats", None).await.ok();
            let may_apply = GM.with(|desk| desk.borrow().sync.may_apply_poll(poll_id, started));
            if !may_apply {
                return;
            }
            let fp = crate::gm::refresh_fingerprint(&state, seats.as_ref());
            let changed = GM.with(|desk| {
                let mut desk = desk.borrow_mut();
                desk.sync.settle_poll(poll_id);
                let changed = desk.last_fp != fp;
                desk.state = Some(state);
                desk.seats = seats;
                if changed {
                    desk.last_fp = fp;
                }
                changed
            });
            if changed {
                render_gm();
            }
        }
        Err(err) => {
            let may_apply = GM.with(|desk| desk.borrow().sync.may_apply_poll(poll_id, started));
            if !may_apply {
                return;
            }
            GM.with(|desk| desk.borrow_mut().sync.settle_poll(poll_id));
            gm_error(&crate::desk_load::load_failure_message(
                err.status,
                &err.message,
                crate::desk_load::GM_OFFLINE,
            ));
        }
    }
}

fn render_gm() {
    let Some(state) = GM.with(|desk| desk.borrow().state.clone()) else {
        return;
    };
    set_text(
        "scenario",
        state
            .get("scenario")
            .and_then(|v| v.as_str())
            .unwrap_or("DungeonMaster"),
    );
    set_text(
        "provider",
        state.get("provider").and_then(|v| v.as_str()).unwrap_or(""),
    );
    if let Some(location) = state.get("location") {
        set_text(
            "location",
            location.get("name").and_then(|v| v.as_str()).unwrap_or(""),
        );
        render_gm_room(&state);
    }
    render_gm_narration(&state);
    render_gm_seats(&state);
    let pc = state.get("pc").cloned().unwrap_or(serde_json::json!({}));
    set_html(
        "vitals",
        &ui::sheet(&pc, state.get("system").unwrap_or(&serde_json::Value::Null)),
    );
    let pool = state
        .pointer("/system/pool")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
        && state.get("authored").is_none();
    if let Some(el) = by_id("pool-line") {
        if pool {
            let _ = el.class_list().remove_1("hidden");
            render_gm_pool(&state);
        } else {
            let _ = el.class_list().add_1("hidden");
        }
    }
    render_gm_enemies(&state);
    set_html("readouts", &crate::gm::readouts_html(&state));
    let meta = [
        json_text(state.get("campaign_id").unwrap_or(&serde_json::Value::Null)),
        json_text(
            state
                .pointer("/system/name")
                .or_else(|| state.get("ruleset"))
                .unwrap_or(&serde_json::Value::Null),
        ),
    ]
    .into_iter()
    .filter(|part| !part.is_empty())
    .collect::<Vec<_>>()
    .join(" · ");
    set_text("meta", &meta);
}

fn render_gm_room(state: &serde_json::Value) {
    let loc = state
        .get("location")
        .cloned()
        .unwrap_or(serde_json::json!({}));
    let exits = loc
        .get("exits")
        .and_then(|v| v.as_array())
        .map(|rows| {
            rows.iter()
                .filter_map(|row| row.get("name").and_then(|v| v.as_str()))
                .collect::<Vec<_>>()
                .join(", ")
        })
        .filter(|text| !text.is_empty())
        .unwrap_or_else(|| "None".into());
    let html = format!(
        "<div class=\"room-name\">{}</div>{}<div class=\"room-row\"><span class=\"label\">Ways out</span><span>{}</span></div>",
        esc(loc.get("name").and_then(|v| v.as_str()).unwrap_or("Here")),
        loc.get("description")
            .and_then(|v| v.as_str())
            .map(|text| format!("<p class=\"room-text\">{}</p>", esc(text)))
            .unwrap_or_default(),
        esc(&exits)
    );
    set_html("room", &html);
}

fn render_gm_narration(state: &serde_json::Value) {
    let entries = state
        .get("transcript")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let html = entries
        .iter()
        .map(|entry| {
            let role = entry.get("role").and_then(|v| v.as_str()).unwrap_or("system");
            let text = esc(entry.get("text").and_then(|v| v.as_str()).unwrap_or(""));
            match role {
                "player" => format!(
                    "<div class=\"entry player\"><div class=\"who\">{}</div><div class=\"text\">{text}</div></div>",
                    esc(entry.get("who").or_else(|| entry.get("seat")).and_then(|v| v.as_str()).unwrap_or("Player"))
                ),
                "gm" | "npc" => format!(
                    "<div class=\"entry gm\"><div class=\"who\">{}</div><div class=\"text\">{text}</div></div>",
                    esc(entry.get("who").and_then(|v| v.as_str()).unwrap_or(if role == "gm" { "GM" } else { "NPC" }))
                ),
                _ => format!("<div class=\"entry system\"><div class=\"text\">{text}</div></div>"),
            }
        })
        .collect::<String>();
    set_html("narration", &html);
}

fn render_gm_seats(state: &serde_json::Value) {
    let seats = GM
        .with(|desk| desk.borrow().seats.clone())
        .and_then(|value| value.get("seats").cloned())
        .or_else(|| state.get("party").cloned())
        .unwrap_or(serde_json::json!([]));
    let html = seats
        .as_array()
        .into_iter()
        .flatten()
        .map(|seat| {
            let open = seat.get("open").and_then(|v| v.as_bool()).unwrap_or(false)
                && !seat
                    .get("filled")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false);
            format!(
                "<div class=\"seat-card {}\"><b>{}</b><span>{}</span>{}</div>",
                if open { "open" } else { "filled" },
                esc(seat.get("name").and_then(|v| v.as_str()).unwrap_or("Seat")),
                if open { "Open" } else { "Filled" },
                if open {
                    String::new()
                } else {
                    format!(
                        "<button type=\"button\" data-free=\"{}\" class=\"link\" style=\"margin-top:6px\">Free seat</button>",
                        esc(seat.get("id").and_then(|v| v.as_str()).unwrap_or(""))
                    )
                }
            )
        })
        .collect::<String>();
    set_html(
        "seat-roster",
        if html.is_empty() {
            "<div class=\"sub\">No party seats in this scenario.</div>"
        } else {
            &html
        },
    );
    if let Some(url) = GM
        .with(|desk| desk.borrow().seats.clone())
        .and_then(|value| {
            value
                .get("join_url")
                .and_then(|v| v.as_str())
                .map(str::to_string)
        })
        .or_else(|| {
            state
                .get("join_url")
                .and_then(|v| v.as_str())
                .map(str::to_string)
        })
    {
        set_text("join-url", &url);
        GM.with(|desk| desk.borrow_mut().join_url = url.clone());
        spawn_local(async move {
            let _ = crate::qr::draw("join-qr", &url, 3).await;
        });
    }
    for button in query_all("#seat-roster [data-free]") {
        let seat = button.get_attribute("data-free").unwrap_or_default();
        let handler = Closure::wrap(Box::new(move |_event: Event| {
            let seat = seat.clone();
            spawn_local(async move {
                if GM.with(|desk| desk.borrow().busy) {
                    return;
                }
                gm_begin_mutation();
                match api(
                    "/api/seats/release",
                    Some(serde_json::json!({ "seat": seat })),
                )
                .await
                {
                    Ok(_) => {
                        gm_end_mutation();
                        load_gm().await;
                    }
                    Err(err) => {
                        gm_end_mutation();
                        gm_error(&err.message);
                    }
                }
            });
        }) as Box<dyn FnMut(Event)>);
        let _ = button.add_event_listener_with_callback("click", handler.as_ref().unchecked_ref());
        handler.forget();
    }
}

fn render_gm_pool(state: &serde_json::Value) {
    let pool = state
        .pointer("/pc/pool")
        .cloned()
        .unwrap_or(serde_json::json!({}));
    let chips = ["Brawn", "Finesse", "Vision", "Resolve"]
        .into_iter()
        .map(|name| {
            let n = pool.get(name).map(json_i64).unwrap_or(0);
            format!(
                "<span class=\"chip\" {}>{name} <b>{n}</b></span>",
                if n == 0 { "style=\"opacity:.42\"" } else { "" }
            )
        })
        .collect::<String>();
    set_html(
        "pool-line",
        &format!("<div class=\"pool-row\"><span class=\"label\">Pool</span>{chips}</div>"),
    );
}

fn render_gm_enemies(state: &serde_json::Value) {
    let enemies = state
        .get("enemies")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    if enemies.is_empty() {
        set_html(
            "enemies",
            "<div class=\"sub\">No combatants in the room.</div>",
        );
        return;
    }
    let html = enemies
        .iter()
        .map(|enemy| {
            format!(
                "<div class=\"enemy\"><div class=\"enemy-name\">{}</div><div class=\"enemy-stats\"><span>HP <b>{}/{}</b></span></div></div>",
                esc(enemy.get("name").and_then(|v| v.as_str()).unwrap_or("Foe")),
                json_i64(enemy.get("hp").unwrap_or(&serde_json::Value::Null)),
                json_i64(enemy.get("max_hp").unwrap_or(&serde_json::Value::Null)),
            )
        })
        .collect::<String>();
    set_html("enemies", &html);
}

async fn send_gm_turn() {
    if GM.with(|desk| desk.borrow().busy || desk.borrow().blocked.is_some()) {
        return;
    }
    let text = bind::input_value("input").trim().to_string();
    if text.is_empty() {
        return;
    }
    bind::set_input("input", "");
    gm_begin_mutation();
    if let Some(commit) = by_id("commit").and_then(|el| el.dyn_into::<HtmlElement>().ok()) {
        let _ = commit.set_attribute("disabled", "");
    }
    match api(
        "/api/turn",
        Some(serde_json::json!({ "text": text, "as": "gm" })),
    )
    .await
    {
        Ok(state) => {
            GM.with(|desk| desk.borrow_mut().state = Some(state));
            render_gm();
        }
        Err(err) => {
            if let Some(state) = err.data.get("state") {
                GM.with(|desk| desk.borrow_mut().state = Some(state.clone()));
                render_gm();
            }
            bind::set_input("input", &text);
            gm_error(&err.message);
        }
    }
    gm_end_mutation();
    if let Some(commit) = by_id("commit") {
        let _ = commit.remove_attribute("disabled");
    }
}

async fn send_gm_end_turn() {
    if GM.with(|desk| desk.borrow().busy || desk.borrow().blocked.is_some()) {
        return;
    }
    gm_begin_mutation();
    if let Some(end_turn) = by_id("end-turn").and_then(|el| el.dyn_into::<HtmlElement>().ok()) {
        let _ = end_turn.set_attribute("disabled", "");
    }
    let outcome = api("/api/gm/act", Some(serde_json::json!({ "op": "end_turn" }))).await;
    gm_end_mutation();
    if let Some(end_turn) = by_id("end-turn") {
        let _ = end_turn.remove_attribute("disabled");
    }
    match outcome {
        Ok(_) => load_gm().await,
        Err(err) => {
            gm_error(if err.status == 0 {
                "Can't reach the table."
            } else {
                &err.message
            });
        }
    }
}

async fn reset_gm() {
    if GM.with(|desk| desk.borrow().busy) {
        return;
    }
    let confirmed = bind::window()
        .confirm_with_message(
            "Start a new game? The current campaign is backed up on the PC first.",
        )
        .unwrap_or(false);
    if !confirmed {
        return;
    }
    gm_begin_mutation();
    match api("/api/reset", Some(serde_json::json!({}))).await {
        Ok(state) => {
            GM.with(|desk| desk.borrow_mut().state = Some(state));
            render_gm();
        }
        Err(err) => gm_error(&err.message),
    }
    gm_end_mutation();
}

fn player_error(message: &str) {
    set_text("error", message);
    if let Some(el) = by_id("error") {
        let _ = el.class_list().remove_1("hidden");
    }
}

fn wire_player() {
    if let Some(commit) = by_id("commit") {
        let handler = Closure::wrap(Box::new(move |_event: Event| {
            spawn_local(send_player_turn());
        }) as Box<dyn FnMut(Event)>);
        let _ = commit.add_event_listener_with_callback("click", handler.as_ref().unchecked_ref());
        handler.forget();
    }
    if let Some(input) = by_id("input") {
        let handler = Closure::wrap(Box::new(move |event: Event| {
            if let Ok(key) = event.dyn_into::<KeyboardEvent>() {
                if key.key() == "Enter" && !key.shift_key() {
                    key.prevent_default();
                    spawn_local(send_player_turn());
                }
            }
        }) as Box<dyn FnMut(Event)>);
        let _ = input.add_event_listener_with_callback("keydown", handler.as_ref().unchecked_ref());
        handler.forget();
    }
    if let Some(skip) = by_id("forge-skip") {
        let handler = Closure::wrap(Box::new(move |_event: Event| {
            spawn_local(async {
                player_run_then_reload("/api/character", serde_json::json!({ "skip": true })).await;
            });
        }) as Box<dyn FnMut(Event)>);
        let _ = skip.add_event_listener_with_callback("click", handler.as_ref().unchecked_ref());
        handler.forget();
    }
    if let Some(ok) = by_id("theater-ok") {
        let handler = Closure::wrap(Box::new(move |_event: Event| {
            dismiss_theater();
        }) as Box<dyn FnMut(Event)>);
        let _ = ok.add_event_listener_with_callback("click", handler.as_ref().unchecked_ref());
        handler.forget();
    }
    for (id, path) in [
        ("look", "/api/look"),
        ("glance", "/api/glance"),
        ("roll", "/api/round"),
    ] {
        if let Some(button) = by_id(id) {
            let path = path.to_string();
            let handler = Closure::wrap(Box::new(move |_event: Event| {
                let path = path.clone();
                spawn_local(async move {
                    player_run_then_reload(&path, serde_json::json!({})).await;
                });
            }) as Box<dyn FnMut(Event)>);
            let _ =
                button.add_event_listener_with_callback("click", handler.as_ref().unchecked_ref());
            handler.forget();
        }
    }
    if let Some(theater) = by_id("theater") {
        // Continue is the dialog's only control, so Tab has nowhere else to go.
        let handler = Closure::wrap(Box::new(move |event: KeyboardEvent| {
            if event.key() == "Tab" {
                event.prevent_default();
                focus_control("theater-ok");
            }
        }) as Box<dyn FnMut(KeyboardEvent)>);
        let _ =
            theater.add_event_listener_with_callback("keydown", handler.as_ref().unchecked_ref());
        handler.forget();
    }
}

async fn player_run_then_reload(path: &str, body: serde_json::Value) {
    if PLAYER.with(|desk| desk.borrow().busy || desk.borrow().blocked.is_some()) {
        return;
    }
    if crate::desk_load::player_action_sets_busy() {
        player_begin_mutation();
    }
    let _ = api(path, Some(body)).await;
    player_end_mutation();
    load_player().await;
}

async fn load_player() {
    if PLAYER.with(|desk| desk.borrow().busy) {
        return;
    }
    if let Some(message) = PLAYER.with(|desk| desk.borrow().blocked.clone()) {
        player_error(&message);
        return;
    }
    let (poll_id, started) = PLAYER.with(|desk| desk.borrow_mut().sync.start_poll());
    match api("/api/state", None).await {
        Ok(state) => {
            let may_apply = PLAYER.with(|desk| desk.borrow().sync.may_apply_poll(poll_id, started));
            if !may_apply {
                return;
            }
            let party_len = state
                .get("party")
                .and_then(|v| v.as_array())
                .map(|rows| rows.len())
                .unwrap_or(0);
            let seated = state
                .get("seated")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let desk = bind::document()
                .document_element()
                .map(|el| el.class_list().contains("desk"))
                .unwrap_or(false);
            if party_len > 1 && !seated && !desk {
                PLAYER.with(|desk| desk.borrow_mut().sync.settle_poll(poll_id));
                let _ = bind::window().location().replace("/join");
                return;
            }
            PLAYER.with(|desk| {
                let mut desk = desk.borrow_mut();
                desk.sync.settle_poll(poll_id);
                desk.state = Some(state);
            });
            if seated || party_len <= 1 {
                hold_desk_presence();
            }
            render_player();
        }
        Err(err) => {
            let may_apply = PLAYER.with(|desk| desk.borrow().sync.may_apply_poll(poll_id, started));
            if !may_apply {
                return;
            }
            PLAYER.with(|desk| desk.borrow_mut().sync.settle_poll(poll_id));
            if err.status == 403 && err.message.to_lowercase().contains("seat") {
                let _ = bind::window().location().replace("/join");
                return;
            }
            player_error(&crate::desk_load::load_failure_message(
                err.status,
                &err.message,
                crate::desk_load::PLAYER_OFFLINE,
            ));
        }
    }
}

fn render_player() {
    let Some(state) = PLAYER.with(|desk| desk.borrow().state.clone()) else {
        return;
    };
    crate::chargen::sync(&state);
    set_text(
        "where",
        state
            .pointer("/location/name")
            .and_then(|v| v.as_str())
            .unwrap_or("Here"),
    );
    set_text(
        "scenario",
        state
            .pointer("/pc/name")
            .and_then(|v| v.as_str())
            .unwrap_or("You"),
    );
    if state.get("location").is_some() {
        set_html("place-brief", &panels::place_brief(&state));
    }
    let system = state.get("system").unwrap_or(&serde_json::Value::Null);
    if let Some(pc) = state.get("pc") {
        let base = ui::sheet(pc, system);
        set_html("you", &panels::you(pc, system, &base));
        let pack = state
            .get("hand")
            .or_else(|| pc.get("inventory"))
            .cloned()
            .unwrap_or(serde_json::json!([]));
        set_html("pack", &panels::pack_html(&pack, &state));
    }
    if let Some(hands) = panels::hands(&state) {
        set_html("hands-mount", &hands);
    }
    let mode = PLAYER.with(|desk| {
        let mode = desk.borrow().story_mode.clone();
        if mode.is_empty() {
            "narrative".into()
        } else {
            mode
        }
    });
    let mut story = crate::story::scene_html(&state, &mode);
    story.push_str(&crate::story::ending_html(&state));
    let dice = pool_dice(&state);
    let (resources, authored_actions) = ui::authored_play(&state, true);
    let mut actions = authored_actions;
    if actions.is_empty() {
        actions = ui::card_plays(state.get("hand").unwrap_or(&serde_json::Value::Null));
    }
    actions = panels::play(&state, &actions);
    // An authored travel map offers its own ways, with what each one asks.
    let mapped = state.pointer("/authored/journey/place").is_some();
    if let Some(exits) = state.pointer("/location/exits").filter(|_| !mapped) {
        actions.push_str(&ui::ways(exits));
    }
    if by_id("place-mount").is_some() {
        set_html("place-mount", &ui::place(&state));
    }
    if by_id("story").is_some() {
        set_html("story", &story);
    }
    if by_id("hand").is_some() {
        // A redraw for someone else's move keeps what this player is writing.
        let writing: Vec<(String, String)> = query_all("#hand input[id^='write-']")
            .iter()
            .map(|el| (el.id(), bind::control_value(el)))
            .collect();
        let focused = bind::document().active_element().map(|el| el.id());
        set_html("hand", &format!("{story}{actions}{dice}"));
        for (id, words) in writing {
            bind::set_input(&id, &words);
            if focused.as_deref() == Some(id.as_str()) {
                if let Some(el) = by_id(&id).and_then(|el| el.dyn_into::<HtmlElement>().ok()) {
                    let _ = el.focus();
                }
            }
        }
    }
    if !resources.is_empty() && by_id("you").is_some() {
        let sheet = by_id("you").map(|el| el.inner_html()).unwrap_or_default();
        set_html("you", &format!("{sheet}{resources}"));
    }
    paint_theater(&state);
    bind_player_chips();
    bind_story_switch();
    bind_rail();
    bind_dock();
    run_typewriter();
}

fn bind_story_switch() {
    for (id, mode) in [("mode-narrative", "narrative"), ("mode-log", "log")] {
        if let Some(button) = by_id(id) {
            let mode = mode.to_string();
            let handler = Closure::wrap(Box::new(move |_event: Event| {
                PLAYER.with(|desk| desk.borrow_mut().story_mode = mode.clone());
                render_player();
            }) as Box<dyn FnMut(Event)>);
            let _ =
                button.add_event_listener_with_callback("click", handler.as_ref().unchecked_ref());
            handler.forget();
        }
    }
}

fn run_typewriter() {
    let Some(root) = by_id("hand").or_else(|| by_id("story")) else {
        return;
    };
    let primed = PLAYER.with(|desk| desk.borrow().primed);
    let blocks = query_all("[data-type-key]");
    if !primed {
        PLAYER.with(|desk| {
            let mut desk = desk.borrow_mut();
            for block in &blocks {
                if let Some(key) = block.get_attribute("data-type-key") {
                    desk.typed.push(key);
                }
            }
            desk.primed = true;
        });
        return;
    }
    if !bind::motion_ok() {
        PLAYER.with(|desk| {
            let mut desk = desk.borrow_mut();
            for block in &blocks {
                if let Some(key) = block.get_attribute("data-type-key") {
                    if !desk.typed.contains(&key) {
                        desk.typed.push(key);
                    }
                }
            }
        });
        return;
    }
    for block in blocks {
        let key = block.get_attribute("data-type-key").unwrap_or_default();
        let already = PLAYER.with(|desk| desk.borrow().typed.contains(&key));
        if already {
            continue;
        }
        let pace = block.get_attribute("data-type-pace").unwrap_or_default();
        if pace == "instant" {
            PLAYER.with(|desk| desk.borrow_mut().typed.push(key));
            continue;
        }
        if let Ok(nodes) = block.query_selector_all("p") {
            for index in 0..nodes.length() {
                if let Some(node) = nodes.item(index) {
                    let full = node.text_content().unwrap_or_default();
                    node.set_text_content(Some(""));
                    type_node(node, full, 0);
                }
            }
        }
        PLAYER.with(|desk| desk.borrow_mut().typed.push(key));
    }
    let _ = root;
}

fn type_node(node: web_sys::Node, full: String, at: usize) {
    if at >= full.chars().count() {
        node.set_text_content(Some(&full));
        return;
    }
    let shown: String = full.chars().take(at + 1).collect();
    node.set_text_content(Some(&shown));
    let next = at + 1;
    let callback = Closure::wrap(Box::new(move || {
        type_node(node.clone(), full.clone(), next);
    }) as Box<dyn FnMut()>);
    bind::set_timeout(&callback, 17);
    callback.forget();
}

fn pool_dice(state: &serde_json::Value) -> String {
    let shown = state
        .get("last_shown")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    if shown.is_empty() {
        return String::new();
    }
    let dice = shown
        .iter()
        .map(|row| {
            let face = row.get("face").cloned().unwrap_or(serde_json::Value::Null);
            let sides = row
                .get("sides")
                .and_then(|v| v.as_i64())
                .unwrap_or(4)
                .max(1);
            let name = row
                .get("die")
                .and_then(|v| v.as_str())
                .unwrap_or("die");
            let draw = Draw {
                sides,
                fill: dice::BONE.into(),
                rim: "rgba(24,21,17,.55)".into(),
                ink: dice::INK.into(),
                content: Some(dice::face_content(&face)),
                ..Draw::default()
            };
            format!(
                "<div class=\"die dsolid\" role=\"img\" aria-label=\"{}\">{}<span class=\"die-id\">{}</span></div>",
                esc(name),
                dice::svg(&draw),
                esc(name)
            )
        })
        .collect::<String>();
    format!("<div class=\"dice\">{dice}</div>")
}

fn focus_control(id: &str) {
    if let Some(el) = by_id(id) {
        if let Ok(element) = el.dyn_into::<HtmlElement>() {
            let _ = element.focus();
        }
    }
}

fn paint_theater(state: &serde_json::Value) {
    let Some(beat) = crate::theater::next_beat(state, &seen_beats()) else {
        cancel_theater();
        if let Some(theater) = by_id("theater") {
            let _ = theater.class_list().add_1("hidden");
        }
        return;
    };
    let opened = if let Some(theater) = by_id("theater") {
        let hidden = theater.class_list().contains("hidden");
        let _ = theater.class_list().remove_1("hidden");
        hidden
    } else {
        false
    };
    if opened {
        focus_control("theater-ok");
    }
    let previous = THEATER.with(|run| run.borrow().key.clone());
    if !crate::theater::theater_should_animate(&previous, &beat.key) {
        return;
    }
    THEATER.with(|run| {
        let mut run = run.borrow_mut();
        if run.timer != 0 {
            bind::clear_timeout(run.timer);
            run.timer = 0;
        }
        run.tick = None;
        run.gen += 1;
        run.key = beat.key.clone();
    });
    set_html("theater-read", &crate::theater::covered_html(&beat));
    let face = crate::theater::first_face(&beat);
    dress_theater_dice(&beat);
    let gen = THEATER.with(|run| run.borrow().gen);
    animate_theater_die(&beat, &face, gen);
}

/// Name whose die is falling, and give it that side's colours.
fn dress_theater_dice(beat: &crate::theater::Beat) {
    let (kind, label) = crate::theater::die_kind(beat);
    set_text("theater-die-label", label);
    let hidden = |on: bool| if on { " hidden" } else { "" };
    let second = crate::theater::second_face(beat);
    for (id, class) in [
        (
            "theater-die-label",
            format!("theater-die-label {kind}{}", hidden(label.is_empty())),
        ),
        ("theater-die", format!("d20 {kind}")),
        (
            "theater-die-b",
            format!("d20 {kind}{}", hidden(second.is_none())),
        ),
    ] {
        if let Some(el) = by_id(id) {
            el.set_class_name(&class);
        }
    }
}

/// Bone is the player's die, obsidian the enemy's, oxblood the omen's.
fn theater_paint_face(beat: &crate::theater::Beat, first: &str, second: &str) {
    let (fill, rim, ink) = match crate::theater::die_kind(beat).0 {
        "red-die" => (dice::OXBLOOD, dice::KICKER, dice::BONE),
        "enemy-die" => (dice::INK, dice::OXBLOOD, dice::BONE),
        "boss-die" => (dice::INK, dice::KICKER, dice::BONE),
        _ => (dice::BONE, dice::MUTED_ON_PAPER, dice::INK),
    };
    for (id, text) in [("theater-die", first), ("theater-die-b", second)] {
        let draw = Draw {
            sides: 20,
            content: Some(dice::FaceContent::Text {
                text: text.to_string(),
            }),
            fill: fill.into(),
            rim: rim.into(),
            ink: ink.into(),
            ..Draw::default()
        };
        if let Some(die) = by_id(id) {
            die.set_inner_html(&dice::svg(&draw));
            let _ = die.class_list().add_1("dsolid");
        }
    }
}

fn theater_tick_live(gen: u64) -> bool {
    THEATER.with(|run| crate::theater::theater_tick_applies(gen, run.borrow().gen))
}

fn animate_theater_die(beat: &crate::theater::Beat, settled: &str, gen: u64) {
    if by_id("theater-die").is_none() {
        return;
    }
    let frames = crate::theater::frames(&beat.face);
    let second = crate::theater::second_face(beat).unwrap_or_default();
    if !theater_tick_live(gen) {
        return;
    }
    if !bind::motion_ok() || frames.is_empty() {
        theater_paint_face(beat, settled, &second);
        set_html("theater-read", &crate::theater::settled_html(beat));
        return;
    }
    theater_paint_face(beat, frames[0], frames[0]);
    let settled = settled.to_string();
    let beat = beat.clone();
    let step = std::rc::Rc::new(std::cell::Cell::new(0usize));
    let tick = Closure::wrap(Box::new(move || {
        if !theater_tick_live(gen) {
            return;
        }
        let index = step.get() + 1;
        step.set(index);
        if index >= frames.len() {
            theater_paint_face(&beat, &settled, &second);
            set_html("theater-read", &crate::theater::settled_html(&beat));
            return;
        }
        theater_paint_face(&beat, frames[index], frames[frames.len() - 1 - index]);
        THEATER.with(|run| {
            let mut run = run.borrow_mut();
            if let Some(callback) = run.tick.as_ref() {
                run.timer = bind::set_timeout(callback, 70);
            }
        });
    }) as Box<dyn FnMut()>);
    let timer = bind::set_timeout(&tick, 70);
    THEATER.with(|run| {
        let mut run = run.borrow_mut();
        run.tick = Some(tick);
        run.timer = timer;
    });
}

fn bind_rail() {
    for button in query_all("[data-rail]") {
        let name = button.get_attribute("data-rail").unwrap_or_default();
        let handler = Closure::wrap(Box::new(move |_event: Event| {
            for tab in query_all("[data-rail]") {
                let on = tab.get_attribute("data-rail").as_deref() == Some(name.as_str());
                let _ = tab.class_list().toggle_with_force("rail-on", on);
                if on {
                    let _ = tab.set_attribute("aria-current", "page");
                } else {
                    let _ = tab.remove_attribute("aria-current");
                }
            }
            for panel in query_all("[data-rail-panel]") {
                let on = panel.get_attribute("data-rail-panel").as_deref() == Some(name.as_str());
                let _ = panel.class_list().toggle_with_force("rail-on", on);
            }
            if let Some(scroll) = by_id("rail-scroll") {
                let _ = scroll
                    .class_list()
                    .toggle_with_force("rail-on", ui::rail_scroll_open(&name));
            }
        }) as Box<dyn FnMut(Event)>);
        let _ = button.add_event_listener_with_callback("click", handler.as_ref().unchecked_ref());
        handler.forget();
    }
}

/// The phone's bottom tabs. Each shows one surface and stays chosen as play goes on.
fn bind_dock() {
    for button in query_all("nav.dock [data-tab]:not([data-bound])") {
        let _ = button.set_attribute("data-bound", "true");
        let name = button.get_attribute("data-tab").unwrap_or_default();
        let handler = Closure::wrap(Box::new(move |_event: Event| {
            for tab in query_all("nav.dock [data-tab]") {
                let on = tab.get_attribute("data-tab").as_deref() == Some(name.as_str());
                let _ = tab.class_list().toggle_with_force("active", on);
                if on {
                    let _ = tab.set_attribute("aria-current", "page");
                } else {
                    let _ = tab.remove_attribute("aria-current");
                }
                let surface = tab.get_attribute("data-tab").unwrap_or_default();
                if let Some(panel) = by_id(&format!("tab-{surface}")) {
                    let _ = panel.class_list().toggle_with_force("active", on);
                }
            }
            if let Some(root) = query_all("html").into_iter().next() {
                let _ = root.set_attribute("data-surface", &name);
            }
        }) as Box<dyn FnMut(Event)>);
        let _ = button.add_event_listener_with_callback("click", handler.as_ref().unchecked_ref());
        handler.forget();
    }
}

fn bind_player_chips() {
    for button in query_all("[data-suggest]") {
        let line = button.get_attribute("data-suggest").unwrap_or_default();
        let handler = Closure::wrap(Box::new(move |_event: Event| {
            if PLAYER.with(|desk| desk.borrow().busy || desk.borrow().blocked.is_some()) {
                return;
            }
            bind::set_input("input", &line);
            if let Some(el) = by_id("input") {
                if let Ok(element) = el.dyn_into::<HtmlElement>() {
                    let _ = element.focus();
                }
            }
        }) as Box<dyn FnMut(Event)>);
        let _ = button.add_event_listener_with_callback("click", handler.as_ref().unchecked_ref());
        handler.forget();
    }
    for button in query_all("[data-act]") {
        let spec = button.get_attribute("data-act").unwrap_or_default();
        let handler = Closure::wrap(Box::new(move |_event: Event| {
            let spec = spec.clone();
            spawn_local(async move {
                if PLAYER.with(|desk| desk.borrow().busy || desk.borrow().blocked.is_some()) {
                    return;
                }
                if let Ok(mut body) = serde_json::from_str::<serde_json::Value>(&spec) {
                    // An answer in the player's own words is in the box beside it.
                    if body.get("text").is_some() {
                        let id = body["action"].as_str().unwrap_or_default();
                        let words = bind::input_value(&format!("write-{id}"));
                        if words.trim().is_empty() {
                            player_error("Write something first");
                            return;
                        }
                        body["text"] = serde_json::Value::String(words.trim().into());
                    }
                    if crate::desk_load::player_action_sets_busy() {
                        player_begin_mutation();
                    }
                    match api("/api/act", Some(body)).await {
                        Ok(state) => {
                            PLAYER.with(|desk| desk.borrow_mut().state = Some(state));
                            render_player();
                        }
                        Err(err) => player_error(&err.message),
                    }
                    player_end_mutation();
                }
            });
        }) as Box<dyn FnMut(Event)>);
        let _ = button.add_event_listener_with_callback("click", handler.as_ref().unchecked_ref());
        handler.forget();
    }
    for button in query_all("[data-read]") {
        let item = button.get_attribute("data-read").unwrap_or_default();
        let handler = Closure::wrap(Box::new(move |_event: Event| {
            let item = item.clone();
            spawn_local(async move {
                player_run_then_reload("/api/read", serde_json::json!({ "item": item })).await;
            });
        }) as Box<dyn FnMut(Event)>);
        let _ = button.add_event_listener_with_callback("click", handler.as_ref().unchecked_ref());
        handler.forget();
    }
    for button in query_all("[data-use-item]") {
        let item = button.get_attribute("data-use-item").unwrap_or_default();
        let ability = button.get_attribute("data-use-ability").unwrap_or_default();
        let handler = Closure::wrap(Box::new(move |_event: Event| {
            let item = item.clone();
            let ability = ability.clone();
            spawn_local(async move {
                player_run_then_reload(
                    "/api/use",
                    serde_json::json!({ "item": item, "ability": ability }),
                )
                .await;
            });
        }) as Box<dyn FnMut(Event)>);
        let _ = button.add_event_listener_with_callback("click", handler.as_ref().unchecked_ref());
        handler.forget();
    }
    for button in query_all("[data-location]") {
        let location = button.get_attribute("data-location").unwrap_or_default();
        let handler = Closure::wrap(Box::new(move |_event: Event| {
            let location = location.clone();
            spawn_local(async move {
                player_run_then_reload("/api/move", serde_json::json!({ "location": location }))
                    .await;
            });
        }) as Box<dyn FnMut(Event)>);
        let _ = button.add_event_listener_with_callback("click", handler.as_ref().unchecked_ref());
        handler.forget();
    }
}

async fn send_player_turn() {
    if PLAYER.with(|desk| desk.borrow().busy || desk.borrow().blocked.is_some()) {
        if let Some(message) = PLAYER.with(|desk| desk.borrow().blocked.clone()) {
            player_error(&message);
        }
        return;
    }
    let text = bind::input_value("input").trim().to_string();
    if text.is_empty() {
        return;
    }
    bind::set_input("input", "");
    player_begin_mutation();
    match api("/api/turn", Some(serde_json::json!({ "text": text }))).await {
        Ok(state) => {
            PLAYER.with(|desk| desk.borrow_mut().state = Some(state));
            render_player();
        }
        Err(err) => {
            if let Some(state) = err.data.get("state") {
                PLAYER.with(|desk| desk.borrow_mut().state = Some(state.clone()));
                render_player();
            }
            bind::set_input("input", &text);
            player_error(if err.status == 0 {
                "Can't reach the table."
            } else {
                &err.message
            });
        }
    }
    player_end_mutation();
}
