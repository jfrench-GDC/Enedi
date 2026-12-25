//! In-play design mode. Save writes the same scenario document as /edit.

#![cfg(target_arch = "wasm32")]

use serde_json::{json, Value};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::spawn_local;
use web_sys::Event;

use crate::bind::{self, by_id, query_all};
use crate::html::esc;

thread_local! {
    static DESIGN: std::cell::RefCell<Design> = std::cell::RefCell::new(Design::default());
}

#[derive(Default)]
struct Design {
    open: bool,
    dirty: bool,
    tab: String,
    doc: Option<Value>,
    revision: Option<Value>,
    audio: Vec<String>,
    loc_id: String,
}

pub fn boot() {
    if by_id("edit-mode").is_none() {
        return;
    }
    DESIGN.with(|design| design.borrow_mut().tab = "place".into());
    if let Some(btn) = by_id("edit-mode") {
        let handler = Closure::wrap(Box::new(move |_event: Event| {
            if DESIGN.with(|design| design.borrow().open) {
                close_sheet();
            } else {
                spawn_local(open_sheet());
            }
        }) as Box<dyn FnMut(Event)>);
        let _ = btn.add_event_listener_with_callback("click", handler.as_ref().unchecked_ref());
        handler.forget();
    }
    if let Some(close) = by_id("design-close") {
        let handler =
            Closure::wrap(Box::new(move |_event: Event| close_sheet()) as Box<dyn FnMut(Event)>);
        let _ = close.add_event_listener_with_callback("click", handler.as_ref().unchecked_ref());
        handler.forget();
    }
    if let Some(save) = by_id("design-save") {
        let handler = Closure::wrap(Box::new(move |_event: Event| {
            spawn_local(save_doc());
        }) as Box<dyn FnMut(Event)>);
        let _ = save.add_event_listener_with_callback("click", handler.as_ref().unchecked_ref());
        handler.forget();
    }
    if let Some(sheet) = by_id("design-sheet") {
        let handler = Closure::wrap(Box::new(move |event: Event| {
            if event
                .target()
                .and_then(|node| node.dyn_into::<web_sys::Element>().ok())
                .and_then(|el| el.get_attribute("id"))
                .as_deref()
                == Some("design-sheet")
            {
                close_sheet();
            }
        }) as Box<dyn FnMut(Event)>);
        let _ = sheet.add_event_listener_with_callback("click", handler.as_ref().unchecked_ref());
        handler.forget();
    }
    for button in query_all("#design-tabs button") {
        let tab = button.get_attribute("data-tab").unwrap_or_default();
        let handler = Closure::wrap(Box::new(move |_event: Event| {
            DESIGN.with(|design| design.borrow_mut().tab = tab.clone());
            for other in query_all("#design-tabs button") {
                let on = other.get_attribute("data-tab").as_deref() == Some(tab.as_str());
                let _ = other.set_attribute("aria-selected", if on { "true" } else { "false" });
                let _ = other.class_list().toggle_with_force("journal-tab-on", on);
            }
            paint();
        }) as Box<dyn FnMut(Event)>);
        let _ = button.add_event_listener_with_callback("click", handler.as_ref().unchecked_ref());
        handler.forget();
    }
}

async fn open_sheet() {
    DESIGN.with(|design| design.borrow_mut().open = true);
    if let Some(sheet) = by_id("design-sheet") {
        let _ = sheet.class_list().add_1("open");
        let _ = sheet.set_attribute("aria-hidden", "false");
    }
    if let Some(btn) = by_id("edit-mode") {
        let _ = btn.set_attribute("aria-pressed", "true");
    }
    load().await;
}

fn close_sheet() {
    if DESIGN.with(|design| design.borrow().dirty)
        && !bind::confirm("Discard unsaved design changes?")
    {
        return;
    }
    DESIGN.with(|design| {
        let mut design = design.borrow_mut();
        design.open = false;
        design.dirty = false;
    });
    if let Some(sheet) = by_id("design-sheet") {
        let _ = sheet.class_list().remove_1("open");
        let _ = sheet.set_attribute("aria-hidden", "true");
    }
    if let Some(btn) = by_id("edit-mode") {
        let _ = btn.set_attribute("aria-pressed", "false");
    }
}

async fn load() {
    let loc = crate::desk::player_state()
        .and_then(|state| {
            state
                .pointer("/location/id")
                .and_then(|v| v.as_str())
                .map(str::to_string)
        })
        .unwrap_or_default();
    DESIGN.with(|design| design.borrow_mut().loc_id = loc);
    let scenario = crate::desk::api_public("/api/scenario", None).await;
    let audio = crate::desk::api_public("/api/audio", None).await;
    match scenario {
        Ok(data) => {
            DESIGN.with(|design| {
                let mut design = design.borrow_mut();
                design.doc = Some(data.get("document").cloned().unwrap_or(data.clone()));
                design.revision = data.get("revision").cloned();
                design.dirty = false;
            });
        }
        Err(message) => {
            set_status(&message, "err");
            return;
        }
    }
    if let Ok(data) = audio {
        let files = data
            .get("files")
            .and_then(|v| v.as_array())
            .map(|rows| {
                rows.iter()
                    .filter_map(|row| {
                        row.as_str()
                            .map(str::to_string)
                            .or_else(|| row.get("id").and_then(|v| v.as_str()).map(str::to_string))
                            .or_else(|| {
                                row.get("name").and_then(|v| v.as_str()).map(str::to_string)
                            })
                    })
                    .collect()
            })
            .unwrap_or_default();
        DESIGN.with(|design| design.borrow_mut().audio = files);
    }
    set_status("", "");
    paint();
}

async fn save_doc() {
    let (doc, revision) = DESIGN.with(|design| {
        let design = design.borrow();
        (design.doc.clone(), design.revision.clone())
    });
    let Some(doc) = doc else { return };
    set_status("Saving…", "");
    match crate::desk::api_public(
        "/api/scenario",
        Some(json!({ "document": doc, "revision": revision })),
    )
    .await
    {
        Ok(data) if data.get("ok").and_then(|v| v.as_bool()) != Some(false) => {
            DESIGN.with(|design| {
                let mut design = design.borrow_mut();
                design.doc = Some(data.get("document").cloned().unwrap_or(doc));
                design.revision = data.get("revision").cloned().or(design.revision.clone());
                design.dirty = false;
            });
            set_status("Saved to YAML", "ok");
            crate::desk::reload_player();
        }
        Ok(data) => {
            let issues = data
                .get("issues")
                .and_then(|v| v.as_array())
                .map(|rows| {
                    rows.iter()
                        .filter_map(|row| row.as_str())
                        .collect::<Vec<_>>()
                        .join(" · ")
                })
                .unwrap_or_else(|| "Could not save".into());
            set_status(&issues, "err");
        }
        Err(message) => set_status(&message, "err"),
    }
}

fn set_status(msg: &str, kind: &str) {
    if let Some(el) = by_id("design-status") {
        el.set_text_content(Some(msg));
        let _ = el.class_list().remove_1("ok");
        let _ = el.class_list().remove_1("err");
        if !kind.is_empty() {
            let _ = el.class_list().add_1(kind);
        }
    }
}

fn mark_dirty() {
    DESIGN.with(|design| design.borrow_mut().dirty = true);
    set_status("Unsaved changes", "");
}

fn loc_index(doc: &Value, loc_id: &str) -> Option<usize> {
    doc.get("locations")
        .and_then(|v| v.as_array())
        .and_then(|rows| {
            rows.iter()
                .position(|row| row.get("id").and_then(|v| v.as_str()) == Some(loc_id))
        })
}

fn audio_options(current: &str) -> String {
    let mut names = DESIGN.with(|design| design.borrow().audio.clone());
    if !current.is_empty() && !names.iter().any(|name| name == current) {
        names.insert(0, current.to_string());
    }
    let mut html = String::from("<option value=\"\">None</option>");
    for name in names {
        html.push_str(&format!(
            "<option value=\"{}\"{}>{}</option>",
            esc(&name),
            if name == current { " selected" } else { "" },
            esc(&name)
        ));
    }
    html
}

fn paint() {
    let (tab, loc_id, doc) = DESIGN.with(|design| {
        let design = design.borrow();
        (
            design.tab.clone(),
            design.loc_id.clone(),
            design.doc.clone(),
        )
    });
    let Some(doc) = doc else { return };
    let loc = loc_index(&doc, &loc_id).and_then(|i| doc["locations"].get(i).cloned());
    if let Some(title) = by_id("design-title") {
        title.set_text_content(Some(match tab.as_str() {
            "aims" => "Aims",
            "journal" => "Journal",
            "scenario" => "Scenario",
            _ => loc
                .as_ref()
                .and_then(|loc| loc.get("name").and_then(|v| v.as_str()))
                .unwrap_or(if loc_id.is_empty() {
                    "Edit place"
                } else {
                    &loc_id
                }),
        }));
    }
    let html = match tab.as_str() {
        "place" => paint_place(loc.as_ref()),
        "beds" => paint_beds(loc.as_ref()),
        "features" => paint_features(loc.as_ref()),
        "items" => paint_items(&doc, &loc_id),
        "people" => paint_people(&doc, &loc_id),
        "aims" => paint_aims(&doc),
        "journal" => paint_journal(&doc),
        _ => paint_scenario(&doc),
    };
    if let Some(body) = by_id("design-body") {
        body.set_inner_html(&html);
    }
    bind_body();
}

fn paint_place(loc: Option<&Value>) -> String {
    let Some(loc) = loc else {
        return "<p class=\"prose\">No location loaded.</p>".into();
    };
    let exits = loc
        .get("exits")
        .and_then(|v| v.as_array())
        .map(|rows| {
            rows.iter()
                .filter_map(|row| row.as_str())
                .collect::<Vec<_>>()
                .join(", ")
        })
        .unwrap_or_default();
    let clock = loc
        .get("clock")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let beats = clock
        .iter()
        .enumerate()
        .map(|(i, beat)| {
            let verb = beat.get("do").and_then(|v| v.as_str()).unwrap_or("note");
            format!(
                "<div class=\"card\" data-clock=\"{i}\"><h3>Beat {}</h3><div class=\"row-2\"><label>After round<input data-clock-bind=\"{i}:after_round\" type=\"number\" min=\"1\" value=\"{}\"></label><label>Do<select data-clock-bind=\"{i}:do\">{}</select></label></div><label>Encounter (optional)<input data-clock-bind=\"{i}:encounter\" type=\"text\" value=\"{}\"></label><label>Text<textarea data-clock-bind=\"{i}:text\">{}</textarea></label><div class=\"actions\"><button type=\"button\" data-clock-remove=\"{i}\">Remove</button></div></div>",
                i + 1,
                esc(&beat.get("after_round").map(|v| v.to_string()).unwrap_or_default()),
                ["note", "cast_off", "close_in", "draw"]
                    .into_iter()
                    .map(|d| format!("<option value=\"{d}\"{}>{d}</option>", if d == verb { " selected" } else { "" }))
                    .collect::<String>(),
                esc(beat.get("encounter").and_then(|v| v.as_str()).unwrap_or("")),
                esc(beat.get("text").and_then(|v| v.as_str()).unwrap_or(""))
            )
        })
        .collect::<String>();
    format!(
        "<label>Name<input data-bind=\"name\" type=\"text\" value=\"{}\"></label><label>Id<input type=\"text\" value=\"{}\" disabled></label><label>Description<textarea data-bind=\"description\">{}</textarea></label><label>Environment<input data-bind=\"environment\" type=\"text\" value=\"{}\"></label><label>Surface<select data-bind=\"surface\">{}</select></label><label>Draws<input data-bind=\"draws\" type=\"text\" value=\"{}\"></label><label>Exits (comma ids)<input data-bind=\"exits\" type=\"text\" value=\"{}\"></label><h3>Clock</h3><div class=\"actions\"><button type=\"button\" id=\"design-add-clock\">Add clock beat</button></div>{}",
        esc(loc.get("name").and_then(|v| v.as_str()).unwrap_or("")),
        esc(loc.get("id").and_then(|v| v.as_str()).unwrap_or("")),
        esc(loc.get("description").and_then(|v| v.as_str()).unwrap_or("")),
        esc(loc.get("environment").and_then(|v| v.as_str()).unwrap_or("")),
        ["", "wood", "stone", "gravel", "leaves", "mud"]
            .into_iter()
            .map(|s| format!(
                "<option value=\"{s}\"{}>{}</option>",
                if loc.get("surface").and_then(|v| v.as_str()).unwrap_or("") == s { " selected" } else { "" },
                if s.is_empty() { "None" } else { s }
            ))
            .collect::<String>(),
        esc(loc.get("draws").and_then(|v| v.as_str()).unwrap_or("")),
        esc(&exits),
        if beats.is_empty() { "<p class=\"prose\">No clock beats yet.</p>".into() } else { beats }
    )
}

fn paint_beds(loc: Option<&Value>) -> String {
    let Some(loc) = loc else { return String::new() };
    let layers = loc
        .get("ambience_layers")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let layer_html = layers
        .iter()
        .enumerate()
        .map(|(i, row)| {
            let file = row.as_str().unwrap_or_else(|| {
                row.get("file").or_else(|| row.get("name")).and_then(|v| v.as_str()).unwrap_or("")
            });
            let gain = row.get("gain").and_then(|v| v.as_f64()).unwrap_or(0.32);
            format!(
                "<div class=\"card\" data-layer=\"{i}\"><h3>Layer {}</h3><label>File<select data-layer-file=\"{i}\">{}</select></label><label>Gain<div class=\"gain\"><input type=\"range\" min=\"0\" max=\"1\" step=\"0.01\" data-bind=\"layer-gain:{i}\" value=\"{gain}\"><span data-gain-label=\"layer-gain:{i}\">{gain:.2}</span></div></label><div class=\"actions\"><button type=\"button\" data-layer-remove=\"{i}\">Remove</button></div></div>",
                i + 1,
                audio_options(file)
            )
        })
        .collect::<String>();
    format!(
        "<label>Ambience<select data-bind=\"ambience\">{}</select></label><label>Music<select data-bind=\"music\">{}</select></label><div class=\"actions\"><button type=\"button\" id=\"design-add-layer\">Add layer</button></div>{layer_html}",
        audio_options(loc.get("ambience").and_then(|v| v.as_str()).unwrap_or("")),
        audio_options(loc.get("music").and_then(|v| v.as_str()).unwrap_or(""))
    )
}

fn paint_features(loc: Option<&Value>) -> String {
    let feats = loc
        .and_then(|loc| loc.get("features"))
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    if feats.is_empty() {
        return "<p class=\"prose\">No features here.</p>".into();
    }
    feats
        .iter()
        .enumerate()
        .map(|(i, feat)| {
            format!(
                "<div class=\"card\" data-feat=\"{i}\"><h3>{}</h3><label>Name<input data-feat-bind=\"{i}:name\" type=\"text\" value=\"{}\"></label><label>Look text<textarea data-feat-bind=\"{i}:text\">{}</textarea></label><label>Words<input data-feat-bind=\"{i}:words\" type=\"text\" value=\"{}\"></label><label class=\"toggle\"><input data-feat-bind=\"{i}:hidden\" type=\"checkbox\"{}> Hidden</label><label>Check ability<input data-feat-bind=\"{i}:check.ability\" type=\"text\" value=\"{}\"></label><label>Check DC<input data-feat-bind=\"{i}:check.dc\" type=\"number\" value=\"{}\"></label></div>",
                esc(feat.get("name").or_else(|| feat.get("id")).and_then(|v| v.as_str()).unwrap_or("Feature")),
                esc(feat.get("name").and_then(|v| v.as_str()).unwrap_or("")),
                esc(feat.get("text").and_then(|v| v.as_str()).unwrap_or("")),
                esc(&feat.get("words").and_then(|v| v.as_array()).map(|rows| rows.iter().filter_map(|row| row.as_str()).collect::<Vec<_>>().join(", ")).unwrap_or_default()),
                if feat.get("hidden").and_then(|v| v.as_bool()).unwrap_or(false) { " checked" } else { "" },
                esc(feat.pointer("/check/ability").and_then(|v| v.as_str()).unwrap_or("")),
                esc(&feat.pointer("/check/dc").map(|v| v.to_string()).unwrap_or_default())
            )
        })
        .collect()
}

fn paint_items(doc: &Value, loc_id: &str) -> String {
    let items = doc
        .get("items")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let rows = items
        .iter()
        .enumerate()
        .filter(|(_, item)| item.get("at").and_then(|v| v.as_str()) == Some(loc_id))
        .map(|(idx, item)| {
            format!(
                "<div class=\"card\" data-item=\"{idx}\"><h3>{}</h3><label>Name<input data-item-bind=\"{idx}:name\" type=\"text\" value=\"{}\"></label><label>Found<textarea data-item-bind=\"{idx}:found\">{}</textarea></label><label>Text / page<textarea data-item-bind=\"{idx}:text\">{}</textarea></label><label>Journal<input data-item-bind=\"{idx}:journal\" type=\"text\" value=\"{}\"></label></div>",
                esc(item.get("name").or_else(|| item.get("id")).and_then(|v| v.as_str()).unwrap_or("Item")),
                esc(item.get("name").and_then(|v| v.as_str()).unwrap_or("")),
                esc(item.get("found").and_then(|v| v.as_str()).unwrap_or("")),
                esc(item.get("text").and_then(|v| v.as_str()).unwrap_or("")),
                esc(item.get("journal").and_then(|v| v.as_str()).unwrap_or(""))
            )
        })
        .collect::<String>();
    if rows.is_empty() {
        "<p class=\"prose\">No items authored at this place.</p>".into()
    } else {
        rows
    }
}

fn paint_people(doc: &Value, loc_id: &str) -> String {
    let npcs = doc
        .get("npcs")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let rows = npcs
        .iter()
        .enumerate()
        .filter(|(_, npc)| npc.get("location").and_then(|v| v.as_str()) == Some(loc_id))
        .map(|(idx, npc)| {
            format!(
                "<div class=\"card\" data-npc=\"{idx}\"><h3>{}</h3><label>Personality<textarea data-npc-bind=\"{idx}:personality\">{}</textarea></label><label>Motivations<textarea data-npc-bind=\"{idx}:motivations\">{}</textarea></label><label>Knowledge (one per line)<textarea data-npc-bind=\"{idx}:knowledge\">{}</textarea></label></div>",
                esc(npc.get("name").or_else(|| npc.get("id")).and_then(|v| v.as_str()).unwrap_or("Person")),
                esc(npc.get("personality").and_then(|v| v.as_str()).unwrap_or("")),
                esc(npc.get("motivations").and_then(|v| v.as_str()).unwrap_or("")),
                esc(&npc.get("knowledge").and_then(|v| v.as_array()).map(|rows| rows.iter().filter_map(|row| row.as_str()).collect::<Vec<_>>().join("\n")).unwrap_or_default())
            )
        })
        .collect::<String>();
    if rows.is_empty() {
        "<p class=\"prose\">No people authored here.</p>".into()
    } else {
        rows
    }
}

fn paint_aims(doc: &Value) -> String {
    let rows = doc
        .get("objectives")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let cards = rows
        .iter()
        .enumerate()
        .map(|(i, aim)| {
            format!(
                "<div class=\"card\" data-aim=\"{i}\"><h3>Aim {}</h3><label>Name<input data-aim-bind=\"{i}:name\" type=\"text\" value=\"{}\"></label><label>Description<textarea data-aim-bind=\"{i}:description\">{}</textarea></label><div class=\"actions\"><button type=\"button\" data-aim-remove=\"{i}\">Remove</button></div></div>",
                i + 1,
                esc(aim.get("name").and_then(|v| v.as_str()).unwrap_or("")),
                esc(aim.get("description").and_then(|v| v.as_str()).unwrap_or(""))
            )
        })
        .collect::<String>();
    format!(
        "<div class=\"actions\"><button type=\"button\" id=\"design-add-aim\">Add aim</button></div>{}",
        if cards.is_empty() { "<p class=\"prose\">No aims yet. Add one for the Journal Aims list.</p>".into() } else { cards }
    )
}

fn paint_journal(doc: &Value) -> String {
    let rows = doc
        .get("journal")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let cards = rows
        .iter()
        .enumerate()
        .map(|(i, entry)| {
            format!(
                "<div class=\"card\" data-journal=\"{i}\"><h3>{}</h3><label>Id<input data-journal-bind=\"{i}:id\" type=\"text\" value=\"{}\"></label><label>Title<input data-journal-bind=\"{i}:title\" type=\"text\" value=\"{}\"></label><label>Text<textarea data-journal-bind=\"{i}:text\">{}</textarea></label><div class=\"actions\"><button type=\"button\" data-journal-remove=\"{i}\">Remove</button></div></div>",
                esc(entry.get("title").or_else(|| entry.get("id")).and_then(|v| v.as_str()).unwrap_or("Entry")),
                esc(entry.get("id").and_then(|v| v.as_str()).unwrap_or("")),
                esc(entry.get("title").and_then(|v| v.as_str()).unwrap_or("")),
                esc(entry.get("text").and_then(|v| v.as_str()).unwrap_or(""))
            )
        })
        .collect::<String>();
    format!(
        "<div class=\"actions\"><button type=\"button\" id=\"design-add-journal\">Add journal entry</button></div>{}",
        if cards.is_empty() { "<p class=\"prose\">No journal entries yet.</p>".into() } else { cards }
    )
}

fn paint_scenario(doc: &Value) -> String {
    format!(
        "<label>Title<input data-scenario-bind=\"title\" type=\"text\" value=\"{}\"></label><label>Description<textarea data-scenario-bind=\"description\">{}</textarea></label><label>Opening setup<textarea data-scenario-bind=\"setup\">{}</textarea></label><p class=\"prose\"><a class=\"lib\" href=\"/edit\" target=\"_blank\" rel=\"noopener\">Open full Scenario Builder</a></p>",
        esc(doc.get("title").and_then(|v| v.as_str()).unwrap_or("")),
        esc(doc.get("description").and_then(|v| v.as_str()).unwrap_or("")),
        esc(doc.get("setup").and_then(|v| v.as_str()).unwrap_or(""))
    )
}

fn bind_body() {
    for el in query_all("#design-body [data-bind]") {
        let key = el.get_attribute("data-bind").unwrap_or_default();
        if key.starts_with("layer-gain:") {
            continue;
        }
        let handler = Closure::wrap(Box::new(move |event: Event| {
            if let Some(target) = event
                .target()
                .and_then(|node| node.dyn_into::<web_sys::Element>().ok())
            {
                apply_place_bind(&key, &target);
            }
        }) as Box<dyn FnMut(Event)>);
        let _ = el.add_event_listener_with_callback("change", handler.as_ref().unchecked_ref());
        handler.forget();
    }
    bind_indexed("[data-feat-bind]", apply_feat);
    bind_indexed("[data-item-bind]", apply_item);
    bind_indexed("[data-npc-bind]", apply_npc);
    bind_indexed("[data-aim-bind]", apply_aim);
    bind_indexed("[data-journal-bind]", apply_journal);
    bind_indexed("[data-scenario-bind]", apply_scenario);
    bind_indexed("[data-clock-bind]", apply_clock);
    if let Some(add) = by_id("design-add-clock") {
        let handler = Closure::wrap(Box::new(move |_event: Event| {
            mutate_loc(|loc| {
                let mut clock = loc
                    .get("clock")
                    .and_then(|v| v.as_array())
                    .cloned()
                    .unwrap_or_default();
                clock
                    .push(json!({"after_round": clock.len() as i64 + 1, "do": "note", "text": ""}));
                loc["clock"] = json!(clock);
            });
            paint();
        }) as Box<dyn FnMut(Event)>);
        let _ = add.add_event_listener_with_callback("click", handler.as_ref().unchecked_ref());
        handler.forget();
    }
    if let Some(add) = by_id("design-add-aim") {
        let handler = Closure::wrap(Box::new(move |_event: Event| {
            mutate_doc(|doc| {
                let mut rows = doc
                    .get("objectives")
                    .and_then(|v| v.as_array())
                    .cloned()
                    .unwrap_or_default();
                rows.push(json!({"name": "New aim", "description": "", "when": "start"}));
                doc["objectives"] = json!(rows);
            });
            paint();
        }) as Box<dyn FnMut(Event)>);
        let _ = add.add_event_listener_with_callback("click", handler.as_ref().unchecked_ref());
        handler.forget();
    }
    if let Some(add) = by_id("design-add-journal") {
        let handler = Closure::wrap(Box::new(move |_event: Event| {
            mutate_doc(|doc| {
                let mut rows = doc
                    .get("journal")
                    .and_then(|v| v.as_array())
                    .cloned()
                    .unwrap_or_default();
                let n = rows.len() + 1;
                rows.push(json!({"id": format!("entry-{n}"), "title": "New entry", "text": "", "unlock": {"on": "start"}}));
                doc["journal"] = json!(rows);
            });
            paint();
        }) as Box<dyn FnMut(Event)>);
        let _ = add.add_event_listener_with_callback("click", handler.as_ref().unchecked_ref());
        handler.forget();
    }
}

fn bind_indexed(selector: &str, apply: fn(&str, &web_sys::Element)) {
    for el in query_all(selector) {
        let attr = selector.trim_start_matches('[').trim_end_matches(']');
        let bind = el.get_attribute(attr).unwrap_or_default();
        let handler = Closure::wrap(Box::new(move |event: Event| {
            if let Some(target) = event
                .target()
                .and_then(|node| node.dyn_into::<web_sys::Element>().ok())
            {
                apply(&bind, &target);
            }
        }) as Box<dyn FnMut(Event)>);
        let _ = el.add_event_listener_with_callback("change", handler.as_ref().unchecked_ref());
        handler.forget();
    }
}

fn mutate_doc(edit: impl FnOnce(&mut Value)) {
    DESIGN.with(|design| {
        if let Some(doc) = design.borrow_mut().doc.as_mut() {
            edit(doc);
        }
    });
    mark_dirty();
}

fn mutate_loc(edit: impl FnOnce(&mut Value)) {
    let loc_id = DESIGN.with(|design| design.borrow().loc_id.clone());
    mutate_doc(|doc| {
        if let Some(index) = loc_index(doc, &loc_id) {
            if let Some(loc) = doc.get_mut("locations").and_then(|v| v.get_mut(index)) {
                edit(loc);
            }
        }
    });
}

fn apply_place_bind(key: &str, el: &web_sys::Element) {
    let value = bind::control_value(el);
    mutate_loc(|loc| {
        if key == "exits" {
            loc["exits"] = json!(value
                .split(',')
                .map(|part| part.trim())
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>());
        } else {
            loc[key] = json!(value);
        }
    });
}

fn apply_feat(bind_key: &str, el: &web_sys::Element) {
    let Some((idx, path)) = bind_key.split_once(':') else {
        return;
    };
    let i: usize = idx.parse().unwrap_or(0);
    let value = bind::control_value(el);
    mutate_loc(|loc| {
        let Some(feat) = loc.get_mut("features").and_then(|v| v.get_mut(i)) else {
            return;
        };
        if path == "words" {
            feat["words"] = json!(value
                .split(',')
                .map(|part| part.trim())
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>());
        } else if path == "hidden" {
            feat["hidden"] = json!(bind::checked(el));
        } else if let Some(rest) = path.strip_prefix("check.") {
            if !feat.get("check").map(|v| v.is_object()).unwrap_or(false) {
                feat["check"] = json!({});
            }
            feat["check"][rest] = if rest == "ability" {
                json!(value)
            } else {
                json!(value.parse::<i64>().unwrap_or(0))
            };
        } else {
            feat[path] = json!(value);
        }
    });
}

fn apply_item(bind_key: &str, el: &web_sys::Element) {
    let Some((idx, path)) = bind_key.split_once(':') else {
        return;
    };
    let i: usize = idx.parse().unwrap_or(0);
    let value = bind::control_value(el);
    mutate_doc(|doc| {
        if let Some(item) = doc.get_mut("items").and_then(|v| v.get_mut(i)) {
            item[path] = json!(value);
        }
    });
}

fn apply_npc(bind_key: &str, el: &web_sys::Element) {
    let Some((idx, path)) = bind_key.split_once(':') else {
        return;
    };
    let i: usize = idx.parse().unwrap_or(0);
    let value = bind::control_value(el);
    mutate_doc(|doc| {
        if let Some(npc) = doc.get_mut("npcs").and_then(|v| v.get_mut(i)) {
            if path == "knowledge" {
                npc["knowledge"] = json!(value
                    .lines()
                    .map(str::trim)
                    .filter(|line| !line.is_empty())
                    .collect::<Vec<_>>());
            } else {
                npc[path] = json!(value);
            }
        }
    });
}

fn apply_aim(bind_key: &str, el: &web_sys::Element) {
    let Some((idx, path)) = bind_key.split_once(':') else {
        return;
    };
    let i: usize = idx.parse().unwrap_or(0);
    let value = bind::control_value(el);
    mutate_doc(|doc| {
        if let Some(aim) = doc.get_mut("objectives").and_then(|v| v.get_mut(i)) {
            aim[path] = json!(value);
        }
    });
}

fn apply_journal(bind_key: &str, el: &web_sys::Element) {
    let Some((idx, path)) = bind_key.split_once(':') else {
        return;
    };
    let i: usize = idx.parse().unwrap_or(0);
    let value = bind::control_value(el);
    mutate_doc(|doc| {
        if let Some(entry) = doc.get_mut("journal").and_then(|v| v.get_mut(i)) {
            entry[path] = json!(value);
        }
    });
}

fn apply_scenario(key: &str, el: &web_sys::Element) {
    let value = bind::control_value(el);
    mutate_doc(|doc| {
        doc[key] = json!(value);
    });
}

fn apply_clock(bind_key: &str, el: &web_sys::Element) {
    let Some((idx, path)) = bind_key.split_once(':') else {
        return;
    };
    let i: usize = idx.parse().unwrap_or(0);
    let value = bind::control_value(el);
    mutate_loc(|loc| {
        if !loc.get("clock").map(|v| v.is_array()).unwrap_or(false) {
            loc["clock"] = json!([]);
        }
        if let Some(beat) = loc.get_mut("clock").and_then(|v| v.get_mut(i)) {
            if path == "after_round" {
                beat[path] = json!(value.parse::<i64>().unwrap_or(0));
            } else {
                beat[path] = json!(value);
            }
        }
    });
}
