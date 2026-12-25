//! Character creation. Rules stay on the table; this draws the sheet and sends choices.

#![cfg(target_arch = "wasm32")]

use serde_json::{json, Value};
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;
use wasm_bindgen_futures::spawn_local;
use web_sys::Event;

use crate::bind::{self, by_id, query_all};
use crate::dice::{self, Draw, FaceContent};
use crate::html::esc;

thread_local! {
    static STATE: std::cell::RefCell<Chargen> = std::cell::RefCell::new(Chargen::default());
}

#[derive(Default)]
struct Chargen {
    key: String,
    building: bool,
    pick: String,
    draft: Value,
    rev: i64,
    adopted: i64,
    busy: bool,
    choice: Option<Value>,
    pc: Option<Value>,
}

fn rows<'a>(value: &'a Value, key: &str) -> Vec<&'a Value> {
    value
        .get(key)
        .and_then(|v| v.as_array())
        .map(|rows| rows.iter().collect())
        .unwrap_or_default()
}

fn at<'a>(sheet: &'a Value, path: &str) -> Option<&'a Value> {
    let mut here = sheet;
    for part in path.split('.') {
        here = here.get(part)?;
    }
    Some(here)
}

fn shown(value: Option<&Value>) -> String {
    match value {
        None | Some(Value::Null) => String::new(),
        Some(Value::Array(rows)) => rows
            .iter()
            .map(|row| shown(Some(row)))
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join(", "),
        Some(Value::Object(map)) => map
            .iter()
            .map(|(key, value)| format!("{key} {}", shown(Some(value))))
            .collect::<Vec<_>>()
            .join(", "),
        Some(Value::Bool(true)) => "Yes".into(),
        Some(Value::Bool(false)) => "No".into(),
        Some(other) => other
            .as_str()
            .map(str::to_string)
            .unwrap_or_else(|| other.to_string()),
    }
}

fn num(value: Option<&Value>) -> Option<i64> {
    let text = shown(value);
    if text.is_empty() {
        return None;
    }
    text.trim_start_matches('+')
        .parse::<f64>()
        .ok()
        .map(|n| n.round() as i64)
}

fn applies(when: Option<&Value>, sheet: &Value) -> bool {
    let Some(Value::Object(map)) = when else {
        return true;
    };
    map.iter().all(|(key, allowed)| {
        let have = shown(at(sheet, key));
        match allowed {
            Value::Array(rows) => rows.iter().any(|row| shown(Some(row)) == have),
            other => shown(Some(other)) == have,
        }
    })
}

fn schema() -> Value {
    STATE.with(|state| {
        state
            .borrow()
            .choice
            .as_ref()
            .and_then(|choice| choice.get("schema").cloned())
            .unwrap_or(Value::Null)
    })
}

fn echo() -> Option<Value> {
    STATE.with(|state| {
        state
            .borrow()
            .choice
            .as_ref()
            .and_then(|choice| choice.get("draft").cloned())
            .filter(|draft| draft.is_object())
    })
}

fn put(draft: &mut Value, path: &str, value: Option<Value>) {
    if !draft.is_object() {
        *draft = json!({});
    }
    let parts: Vec<&str> = path.split('.').collect();
    let mut here = draft;
    for part in &parts[..parts.len().saturating_sub(1)] {
        if !here.get(*part).map(|v| v.is_object()).unwrap_or(false) {
            here[*part] = json!({});
        }
        here = here.get_mut(*part).unwrap();
    }
    let last = parts[parts.len() - 1];
    match value {
        Some(value) => here[last] = value,
        None => {
            if let Some(map) = here.as_object_mut() {
                map.remove(last);
            }
        }
    }
}

fn rating_text(section: &Value, value: i64) -> String {
    if section
        .get("dots")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
    {
        let max = rows(section, "items")
            .iter()
            .filter_map(|item| num(item.get("max")))
            .max()
            .unwrap_or(5)
            .clamp(1, 10);
        let filled = value.clamp(0, max);
        return format!(
            "{}{}",
            "●".repeat(filled as usize),
            "○".repeat((max - filled) as usize)
        );
    }
    if let Some(label) = section
        .get("ladder")
        .and_then(|ladder| ladder.get(value.to_string()))
        .and_then(|v| v.as_str())
    {
        return format!("{label} (+{value})");
    }
    if section
        .get("percent")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
    {
        return format!("{value}%");
    }
    if section
        .get("dice")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
    {
        return format!("{value}d");
    }
    if section
        .get("signed")
        .and_then(|v| v.as_bool())
        .unwrap_or(false)
        && value > 0
    {
        return format!("+{value}");
    }
    value.to_string()
}

fn grid(cells: &[(String, String)]) -> String {
    let body = cells
        .iter()
        .map(|(name, value)| {
            format!(
                "<div class=\"cg-cell\"><span class=\"cg-name\">{}</span><b>{}</b></div>",
                esc(name),
                esc(value)
            )
        })
        .collect::<String>();
    format!("<div class=\"cg-grid\">{body}</div>")
}

fn sheet_view(sheet: &Value) -> String {
    let mut page = String::from("<div class=\"cg-sheet\">");
    for section in rows(&schema(), "sections") {
        if !applies(section.get("when"), sheet) {
            continue;
        }
        let kind = section.get("kind").and_then(|v| v.as_str()).unwrap_or("");
        let body = match kind {
            "fields" => {
                let lines = rows(section, "fields")
                    .into_iter()
                    .filter(|field| applies(field.get("when"), sheet))
                    .filter_map(|field| {
                        let mut value = shown(at(
                            sheet,
                            field.get("key").and_then(|v| v.as_str()).unwrap_or(""),
                        ));
                        if let Some(option) = rows(field, "options").into_iter().find(|option| {
                            option.get("id").and_then(|v| v.as_str()) == Some(value.as_str())
                        }) {
                            value = option
                                .get("label")
                                .and_then(|v| v.as_str())
                                .unwrap_or(&value)
                                .to_string();
                        }
                        if value.is_empty() {
                            None
                        } else {
                            Some(format!(
                                "<dt>{}</dt><dd>{}</dd>",
                                esc(field.get("label").and_then(|v| v.as_str()).unwrap_or("")),
                                esc(&value)
                            ))
                        }
                    })
                    .collect::<String>();
                if lines.is_empty() {
                    String::new()
                } else {
                    format!("<dl class=\"cg-pairs\">{lines}</dl>")
                }
            }
            "ratings" => {
                let table = at(
                    sheet,
                    section.get("key").and_then(|v| v.as_str()).unwrap_or(""),
                )
                .cloned()
                .unwrap_or(json!({}));
                let items = rows(section, "items");
                let long = items.len() > 20;
                let mut cells = Vec::new();
                for item in &items {
                    let name = item.get("name").and_then(|v| v.as_str()).unwrap_or("");
                    let value = num(table.get(name))
                        .or_else(|| num(item.get("base")))
                        .unwrap_or(0);
                    let untaken = value == 0 && num(item.get("base")).is_none() && items.len() > 6;
                    if !(long && value == 0) && !untaken {
                        cells.push((name.to_string(), rating_text(section, value)));
                    }
                }
                if cells.is_empty() {
                    String::new()
                } else {
                    grid(&cells)
                }
            }
            "derived" => {
                let items = rows(section, "items");
                let cells = items
                    .iter()
                    .filter_map(|item| {
                        let value = shown(at(
                            sheet,
                            item.get("key").and_then(|v| v.as_str()).unwrap_or(""),
                        ));
                        if value.is_empty() {
                            None
                        } else {
                            Some((
                                item.get("label")
                                    .and_then(|v| v.as_str())
                                    .unwrap_or("")
                                    .to_string(),
                                value,
                            ))
                        }
                    })
                    .collect::<Vec<_>>();
                if cells.is_empty() {
                    String::new()
                } else {
                    grid(&cells)
                }
            }
            "picks" => {
                let list = at(
                    sheet,
                    section.get("key").and_then(|v| v.as_str()).unwrap_or(""),
                )
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
                if list.is_empty() {
                    String::new()
                } else {
                    let chips = list
                        .iter()
                        .map(|item| {
                            format!("<span class=\"cg-chip\">{}</span>", esc(&shown(Some(item))))
                        })
                        .collect::<String>();
                    format!("<div class=\"cg-chips\">{chips}</div>")
                }
            }
            "dice" => {
                let dice = at(
                    sheet,
                    section.get("key").and_then(|v| v.as_str()).unwrap_or(""),
                )
                .and_then(|v| v.as_array())
                .cloned()
                .unwrap_or_default();
                let mut html = String::from("<dl class=\"cg-pairs\">");
                for (index, die) in dice.iter().enumerate() {
                    let faces = rows(die, "faces");
                    html.push_str(&format!(
                        "<dt>Die {}</dt><dd class=\"cg-die-faces\">",
                        index + 1
                    ));
                    for face in &faces {
                        let draw = Draw {
                            sides: faces.len().max(1) as i64,
                            small: true,
                            plant: 1.0,
                            rim_width: 1.75,
                            fill: "rgba(232,220,200,.14)".into(),
                            rim: "rgba(198,161,90,.9)".into(),
                            ink: crate::dice::BONE.into(),
                            content: Some(dice::face_content(face)),
                            ..Draw::default()
                        };
                        html.push_str(&format!(
                            "<span class=\"cg-die-face\">{}</span>",
                            dice::svg(&draw)
                        ));
                    }
                    html.push_str("</dd>");
                }
                html.push_str("</dl>");
                if dice.is_empty() {
                    String::new()
                } else {
                    html
                }
            }
            _ => String::new(),
        };
        if !body.is_empty() {
            page.push_str(&format!(
                "<section class=\"cg-section\"><h3 class=\"cg-kicker\">{}</h3>{body}</section>",
                esc(section.get("title").and_then(|v| v.as_str()).unwrap_or(""))
            ));
        }
    }
    page.push_str("</div>");
    page
}

pub fn details_html(sheet_schema: &Value, pc: &Value) -> String {
    let Some(details) = pc.get("details").filter(|value| {
        value
            .as_object()
            .map(|map| !map.is_empty())
            .unwrap_or(false)
    }) else {
        return String::new();
    };
    let keep = STATE.with(|state| state.borrow().choice.clone());
    STATE.with(|state| {
        state.borrow_mut().choice = Some(json!({ "schema": sheet_schema }));
    });
    let mut merged = pc.clone();
    if let (Some(dst), Some(src)) = (merged.as_object_mut(), details.as_object()) {
        for (key, value) in src {
            dst.insert(key.clone(), value.clone());
        }
    }
    let html = sheet_view(&merged).replace("cg-sheet", "cg-sheet cg-details");
    STATE.with(|state| state.borrow_mut().choice = keep);
    html
}

pub fn sync(state: &Value) {
    let choice = state
        .get("character_choice")
        .filter(|value| value.is_object())
        .cloned();
    let Some(box_el) = by_id("chargen") else {
        return;
    };
    STATE.with(|slot| {
        let mut slot = slot.borrow_mut();
        slot.pc = state.get("pc").cloned();
        slot.choice = choice.clone();
    });
    if choice.is_none() {
        let _ = box_el.class_list().add_1("hidden");
        STATE.with(|slot| {
            let mut slot = slot.borrow_mut();
            if !slot.key.is_empty() {
                *slot = Chargen {
                    pc: slot.pc.clone(),
                    ..Chargen::default()
                };
            }
        });
        return;
    }
    let _ = box_el.class_list().remove_1("hidden");
    let choice = choice.unwrap();
    let key = format!(
        "{}|{}",
        state
            .pointer("/pc/id")
            .and_then(|v| v.as_str())
            .unwrap_or(""),
        choice.get("ruleset").and_then(|v| v.as_str()).unwrap_or("")
    );
    let changed = STATE.with(|slot| {
        let mut slot = slot.borrow_mut();
        if slot.key != key {
            let first = rows(&choice, "premades")
                .first()
                .and_then(|row| row.get("id").and_then(|v| v.as_str()))
                .unwrap_or("written")
                .to_string();
            slot.key = key;
            slot.building = false;
            slot.pick = first;
            slot.draft = json!({});
            slot.rev = 0;
            slot.adopted = 0;
            true
        } else {
            false
        }
    });
    if changed {
        paint();
        return;
    }
    if let Some(echo) = echo() {
        let rolled = echo
            .get("rolled")
            .and_then(|v| v.as_bool())
            .unwrap_or(false);
        let rev = echo.get("rev").and_then(|v| v.as_i64()).unwrap_or(0);
        STATE.with(|slot| {
            let mut slot = slot.borrow_mut();
            if slot.building && rolled && rev == slot.rev && rev > slot.adopted {
                slot.adopted = rev;
                slot.draft = echo.get("sheet").cloned().unwrap_or(json!({}));
            }
        });
    }
    if STATE.with(|slot| slot.borrow().building) {
        paint_form();
        paint_live();
    }
    paint_actions();
}

fn paint() {
    let Some(box_el) = by_id("chargen") else {
        return;
    };
    let choice = STATE
        .with(|slot| slot.borrow().choice.clone())
        .unwrap_or(Value::Null);
    let building = STATE.with(|slot| slot.borrow().building);
    let title = choice
        .pointer("/written/name")
        .and_then(|v| v.as_str())
        .unwrap_or("Character");
    let body = if building {
        "<div class=\"cg-body building\"><div class=\"cg-form\" id=\"cg-form\"></div><aside class=\"cg-live\" id=\"cg-live\"></aside></div>"
    } else {
        "<div class=\"cg-body\"><div class=\"cg-cast\" id=\"cg-cast\"></div><div class=\"cg-preview\" id=\"cg-preview\"></div></div>"
    };
    box_el.set_inner_html(&format!(
        "<header class=\"cg-header\"><p class=\"create-system\">Who are you? · {}</p><h1>{}</h1>{}<div class=\"cg-tabs\"><button type=\"button\" class=\"{}\" data-cg-tab=\"cast\">Premade characters</button><button type=\"button\" class=\"{}\" data-cg-tab=\"build\">Build a character</button></div></header>{body}<div class=\"create-actions\" id=\"cg-actions\"></div>",
        esc(choice.get("ruleset_name").and_then(|v| v.as_str()).unwrap_or("")),
        esc(choice.get("title").and_then(|v| v.as_str()).unwrap_or(title)),
        choice
            .get("summary")
            .and_then(|v| v.as_str())
            .map(|summary| format!("<p class=\"cg-lead\">{}</p>", esc(summary)))
            .unwrap_or_default(),
        if building { "" } else { "on" },
        if building { "on" } else { "" }
    ));
    bind_tabs();
    if building {
        paint_form();
        paint_live();
    } else {
        paint_cast();
    }
    paint_actions();
}

fn bind_tabs() {
    for button in query_all("[data-cg-tab]") {
        let tab = button.get_attribute("data-cg-tab").unwrap_or_default();
        let handler = Closure::wrap(Box::new(move |_event: Event| {
            STATE.with(|slot| {
                let mut slot = slot.borrow_mut();
                slot.building = tab == "build";
                if slot.building
                    && slot
                        .draft
                        .as_object()
                        .map(|map| map.is_empty())
                        .unwrap_or(true)
                {
                    slot.draft = json!({});
                }
            });
            paint();
            if tab == "build" {
                spawn_local(send(None));
            }
        }) as Box<dyn FnMut(Event)>);
        let _ = button.add_event_listener_with_callback("click", handler.as_ref().unchecked_ref());
        handler.forget();
    }
}

fn picked() -> (String, String, Value, Value) {
    let choice = STATE
        .with(|slot| slot.borrow().choice.clone())
        .unwrap_or(Value::Null);
    let pick = STATE.with(|slot| slot.borrow().pick.clone());
    if pick != "written" {
        if let Some(row) = rows(&choice, "premades")
            .into_iter()
            .find(|row| row.get("id").and_then(|v| v.as_str()) == Some(pick.as_str()))
        {
            return (
                row.get("name")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                row.get("concept")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string(),
                row.get("sheet").cloned().unwrap_or(json!({})),
                row.get("draft").cloned().unwrap_or(json!({})),
            );
        }
    }
    let written = choice.get("written").cloned().unwrap_or(json!({}));
    let mut sheet = STATE
        .with(|slot| slot.borrow().pc.clone())
        .unwrap_or(json!({}));
    if let Some(details) = sheet.get("details").cloned() {
        if let (Some(dst), Some(src)) = (sheet.as_object_mut(), details.as_object()) {
            for (key, value) in src {
                dst.insert(key.clone(), value.clone());
            }
        }
    }
    (
        written
            .get("name")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        written
            .get("concept")
            .and_then(|v| v.as_str())
            .unwrap_or("")
            .to_string(),
        sheet.clone(),
        sheet,
    )
}

fn paint_cast() {
    let choice = STATE
        .with(|slot| slot.borrow().choice.clone())
        .unwrap_or(Value::Null);
    let pick = STATE.with(|slot| slot.borrow().pick.clone());
    let mut html = String::from("<h3 class=\"cg-kicker\">Premade</h3>");
    for row in rows(&choice, "premades") {
        let id = row.get("id").and_then(|v| v.as_str()).unwrap_or("");
        html.push_str(&format!(
            "<button type=\"button\" class=\"cg-card{}\" data-cg-pick=\"{}\"><strong>{}</strong>{}</button>",
            if pick == id { " on" } else { "" },
            esc(id),
            esc(row.get("name").and_then(|v| v.as_str()).unwrap_or("")),
            row.get("concept")
                .and_then(|v| v.as_str())
                .map(|concept| format!("<span>{}</span>", esc(concept)))
                .unwrap_or_default()
        ));
    }
    let written = choice.get("written").cloned().unwrap_or(json!({}));
    html.push_str(&format!(
        "<h3 class=\"cg-kicker\">The scenario's character</h3><button type=\"button\" class=\"cg-card{}\" data-cg-pick=\"written\"><strong>{}</strong><small>As written, with the scenario's sheet</small></button>",
        if pick == "written" { " on" } else { "" },
        esc(written.get("name").and_then(|v| v.as_str()).unwrap_or(""))
    ));
    if let Some(list) = by_id("cg-cast") {
        list.set_inner_html(&html);
    }
    let (name, concept, sheet, _) = picked();
    if let Some(preview) = by_id("cg-preview") {
        preview.set_inner_html(&format!(
            "<h2 class=\"cg-title\">{}</h2>{}{}",
            esc(&name),
            if concept.is_empty() {
                String::new()
            } else {
                format!("<p class=\"cg-lead\">{}</p>", esc(&concept))
            },
            sheet_view(&sheet)
        ));
    }
    for button in query_all("[data-cg-pick]") {
        let id = button.get_attribute("data-cg-pick").unwrap_or_default();
        let handler = Closure::wrap(Box::new(move |_event: Event| {
            STATE.with(|slot| slot.borrow_mut().pick = id.clone());
            paint_cast();
            paint_actions();
        }) as Box<dyn FnMut(Event)>);
        let _ = button.add_event_listener_with_callback("click", handler.as_ref().unchecked_ref());
        handler.forget();
    }
}

fn paint_form() {
    let Some(form) = by_id("cg-form") else { return };
    let sc = schema();
    if sc.get("forge").and_then(|v| v.as_bool()).unwrap_or(false) {
        form.set_inner_html(&format!(
            "<h2 class=\"cg-title\">Forge your own dice</h2><p class=\"cg-lead\">{}</p><p class=\"cg-help\">The forge opens next: mark every face, then split Health and Sanity.</p>",
            esc(sc.get("summary").and_then(|v| v.as_str()).unwrap_or(""))
        ));
        return;
    }
    let draft = STATE.with(|slot| slot.borrow().draft.clone());
    let echo = echo();
    let sheet = echo
        .as_ref()
        .and_then(|echo| echo.pointer("/result/sheet").cloned())
        .unwrap_or_else(|| draft.clone());
    let mut html = String::new();
    for section in rows(&sc, "sections") {
        if !applies(section.get("when"), &draft) && !applies(section.get("when"), &sheet) {
            continue;
        }
        let kind = section.get("kind").and_then(|v| v.as_str()).unwrap_or("");
        let body = match kind {
            "fields" => {
                let fields = rows(section, "fields")
                    .into_iter()
                    .filter(|field| {
                        applies(field.get("when"), &draft) || applies(field.get("when"), &sheet)
                    })
                    .map(|field| field_html(field, &draft, &sheet))
                    .collect::<String>();
                format!("<div class=\"cg-fields\">{fields}</div>")
            }
            "ratings" => ratings_html(section, &draft, &sheet),
            "picks" => picks_html(section, &draft),
            "list" => list_html(section, &draft),
            "table" => table_html(section, &draft),
            _ => String::new(),
        };
        if body.is_empty() {
            continue;
        }
        let roll = if section.get("roll").is_some() {
            format!(
                "<button type=\"button\" class=\"secondary\" data-cg-roll=\"{}\">{}</button>",
                esc(section.get("id").and_then(|v| v.as_str()).unwrap_or("")),
                esc(section
                    .get("roll_label")
                    .and_then(|v| v.as_str())
                    .unwrap_or("Roll"))
            )
        } else {
            String::new()
        };
        html.push_str(&format!(
            "<section class=\"cg-section\"><div class=\"cg-head\" data-section=\"{}\"><h3 class=\"cg-kicker\">{}</h3>{roll}</div>{}{body}</section>",
            esc(section.get("id").and_then(|v| v.as_str()).unwrap_or("")),
            esc(section.get("title").and_then(|v| v.as_str()).unwrap_or("")),
            section
                .get("help")
                .and_then(|v| v.as_str())
                .map(|help| format!("<p class=\"cg-help\">{}</p>", esc(help)))
                .unwrap_or_default()
        ));
    }
    form.set_inner_html(&html);
    bind_form();
    paint_budgets();
}

fn field_html(field: &Value, draft: &Value, sheet: &Value) -> String {
    let key = field.get("key").and_then(|v| v.as_str()).unwrap_or("");
    let label = field.get("label").and_then(|v| v.as_str()).unwrap_or("");
    let kind = field.get("type").and_then(|v| v.as_str()).unwrap_or("text");
    let current = shown(at(draft, key));
    if kind == "choice" {
        let options = rows(field, "options")
            .into_iter()
            .map(|option| {
                let (id, text) = if let Some(text) = option.as_str() {
                    (text.to_string(), text.to_string())
                } else {
                    (
                        option
                            .get("id")
                            .and_then(|v| v.as_str())
                            .unwrap_or("")
                            .to_string(),
                        option
                            .get("label")
                            .and_then(|v| v.as_str())
                            .or_else(|| option.get("id").and_then(|v| v.as_str()))
                            .unwrap_or("")
                            .to_string(),
                    )
                };
                format!(
                    "<option value=\"{}\"{}>{}</option>",
                    esc(&id),
                    if id == current { " selected" } else { "" },
                    esc(&text)
                )
            })
            .collect::<String>();
        return format!(
            "<label class=\"cg-field\"><span class=\"cg-label\">{}</span><select data-cg-set=\"{}\"><option value=\"\">Choose…</option>{options}</select></label>",
            esc(label),
            esc(key)
        );
    }
    let value = if !current.is_empty() {
        current
    } else if kind == "number" {
        shown(at(sheet, key))
    } else {
        String::new()
    };
    if kind == "longtext" {
        format!(
            "<label class=\"cg-field\"><span class=\"cg-label\">{}</span><textarea data-cg-set=\"{}\" rows=\"3\">{}</textarea></label>",
            esc(label),
            esc(key),
            esc(&value)
        )
    } else {
        format!(
            "<label class=\"cg-field\"><span class=\"cg-label\">{}</span><input data-cg-set=\"{}\" type=\"{}\" value=\"{}\"></label>",
            esc(label),
            esc(key),
            if kind == "number" { "number" } else { "text" },
            esc(&value)
        )
    }
}

fn ratings_html(section: &Value, draft: &Value, sheet: &Value) -> String {
    let key = section.get("key").and_then(|v| v.as_str()).unwrap_or("");
    let draft_table = at(draft, key).cloned().unwrap_or(json!({}));
    let checked = at(sheet, key).cloned().unwrap_or(json!({}));
    let mut html = String::from("<div class=\"cg-ratings\"><div class=\"cg-rates\">");
    for item in rows(section, "items") {
        let name = item.get("name").and_then(|v| v.as_str()).unwrap_or("");
        let value = num(draft_table.get(name))
            .or_else(|| num(checked.get(name)))
            .or_else(|| num(item.get("base")))
            .or_else(|| num(item.get("min")))
            .unwrap_or(0);
        let min = num(item.get("min")).unwrap_or(0);
        let max = num(item.get("max")).unwrap_or(99).max(min);
        html.push_str(&format!(
            "<div class=\"cg-rate\"><span class=\"cg-name\">{}</span>",
            esc(name)
        ));
        if section
            .get("locked")
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
        {
            html.push_str(&format!("<b>{}</b>", esc(&rating_text(section, value))));
        } else if section
            .get("dots")
            .and_then(|v| v.as_bool())
            .unwrap_or(false)
        {
            html.push_str("<span class=\"cg-dots\">");
            for dot in 1..=max.min(10).max(1) {
                html.push_str(&format!(
                    "<button type=\"button\" class=\"{}\" data-cg-dot=\"{}.{}\" data-cg-dot-value=\"{dot}\" aria-label=\"{} {dot}\"></button>",
                    if dot <= value { "on" } else { "" },
                    esc(key),
                    esc(name),
                    esc(name)
                ));
            }
            html.push_str("</span>");
        } else {
            html.push_str(&format!(
                "<input type=\"number\" min=\"{min}\" max=\"{max}\" value=\"{value}\" data-cg-set=\"{}.{}\">",
                esc(key),
                esc(name)
            ));
        }
        html.push_str("</div>");
    }
    html.push_str("</div></div>");
    html
}

fn picks_html(section: &Value, draft: &Value) -> String {
    let key = section.get("key").and_then(|v| v.as_str()).unwrap_or("");
    let chosen: Vec<String> = at(draft, key)
        .and_then(|v| v.as_array())
        .map(|rows| rows.iter().map(|row| shown(Some(row))).collect())
        .unwrap_or_default();
    let options = section
        .get("options")
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let chips = options
        .iter()
        .map(|option| {
            let label = shown(Some(option));
            format!(
                "<button type=\"button\" class=\"cg-chip{}\" data-cg-pick-item=\"{}\" data-cg-pick-key=\"{}\">{}</button>",
                if chosen.contains(&label) { " on" } else { "" },
                esc(&label),
                esc(key),
                esc(&label)
            )
        })
        .collect::<String>();
    format!("<div class=\"cg-picks\"><div class=\"cg-chips\">{chips}</div></div>")
}

fn list_html(section: &Value, draft: &Value) -> String {
    let key = section.get("key").and_then(|v| v.as_str()).unwrap_or("");
    let items = at(draft, key)
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let min = section
        .get("min")
        .and_then(|v| v.as_i64())
        .unwrap_or(0)
        .max(0);
    let max = section
        .get("max")
        .and_then(|v| v.as_i64())
        .unwrap_or(8)
        .max(1);
    let count = (items.len() as i64 + 1).max(min).min(max).max(1);
    let mut html = String::from("<div class=\"cg-list\">");
    for i in 0..count {
        let value = items
            .get(i as usize)
            .map(|item| shown(Some(item)))
            .unwrap_or_default();
        html.push_str(&format!(
            "<label class=\"cg-field\"><input data-cg-list=\"{key}\" data-cg-list-at=\"{i}\" value=\"{}\"></label>",
            esc(&value)
        ));
    }
    html.push_str("</div>");
    html
}

fn table_html(section: &Value, draft: &Value) -> String {
    let key = section.get("key").and_then(|v| v.as_str()).unwrap_or("");
    let list = at(draft, key)
        .and_then(|v| v.as_array())
        .cloned()
        .unwrap_or_default();
    let mut html = String::from("<div class=\"cg-tableedit\">");
    for (i, item) in list.iter().enumerate() {
        html.push_str("<div class=\"cg-tablerow\">");
        for column in rows(section, "columns") {
            let col = column.get("key").and_then(|v| v.as_str()).unwrap_or("");
            html.push_str(&format!(
                "<input data-cg-table=\"{key}\" data-cg-table-at=\"{i}\" data-cg-table-col=\"{}\" placeholder=\"{}\" value=\"{}\">",
                esc(col),
                esc(column.get("label").and_then(|v| v.as_str()).unwrap_or("")),
                esc(&shown(item.get(col)))
            ));
        }
        html.push_str(&format!(
            "<button type=\"button\" class=\"quiet\" data-cg-table-drop=\"{key}\" data-cg-table-at=\"{i}\">Remove</button></div>"
        ));
    }
    html.push_str(&format!(
        "<button type=\"button\" class=\"secondary\" data-cg-table-add=\"{key}\">Add a row</button></div>"
    ));
    html
}

fn bind_form() {
    for el in query_all("[data-cg-set]") {
        let path = el.get_attribute("data-cg-set").unwrap_or_default();
        let handler = Closure::wrap(Box::new(move |event: Event| {
            if let Some(target) = event
                .target()
                .and_then(|node| node.dyn_into::<web_sys::Element>().ok())
            {
                let raw = bind::control_value(&target);
                let value = if target.get_attribute("type").as_deref() == Some("number") {
                    raw.parse::<i64>().ok().map(|n| json!(n))
                } else if raw.is_empty() {
                    None
                } else {
                    Some(json!(raw))
                };
                STATE.with(|slot| put(&mut slot.borrow_mut().draft, &path, value));
                spawn_local(send(None));
            }
        }) as Box<dyn FnMut(Event)>);
        let _ = el.add_event_listener_with_callback("input", handler.as_ref().unchecked_ref());
        handler.forget();
    }
    for button in query_all("[data-cg-dot]") {
        let path = button.get_attribute("data-cg-dot").unwrap_or_default();
        let dot = button
            .get_attribute("data-cg-dot-value")
            .and_then(|value| value.parse::<i64>().ok())
            .unwrap_or(1);
        let handler = Closure::wrap(Box::new(move |_event: Event| {
            STATE.with(|slot| {
                let mut slot = slot.borrow_mut();
                let current = num(at(&slot.draft, &path)).unwrap_or(0);
                let next = if current == dot {
                    (dot - 1).max(0)
                } else {
                    dot
                };
                put(&mut slot.draft, &path, Some(json!(next)));
            });
            paint_form();
            spawn_local(send(None));
        }) as Box<dyn FnMut(Event)>);
        let _ = button.add_event_listener_with_callback("click", handler.as_ref().unchecked_ref());
        handler.forget();
    }
    for button in query_all("[data-cg-pick-item]") {
        let label = button
            .get_attribute("data-cg-pick-item")
            .unwrap_or_default();
        let key = button.get_attribute("data-cg-pick-key").unwrap_or_default();
        let handler = Closure::wrap(Box::new(move |_event: Event| {
            STATE.with(|slot| {
                let mut slot = slot.borrow_mut();
                let mut list: Vec<Value> = at(&slot.draft, &key)
                    .and_then(|v| v.as_array())
                    .cloned()
                    .unwrap_or_default();
                if list.iter().any(|item| shown(Some(item)) == label) {
                    list.retain(|item| shown(Some(item)) != label);
                } else {
                    list.push(json!(label));
                }
                put(&mut slot.draft, &key, Some(json!(list)));
            });
            paint_form();
            spawn_local(send(None));
        }) as Box<dyn FnMut(Event)>);
        let _ = button.add_event_listener_with_callback("click", handler.as_ref().unchecked_ref());
        handler.forget();
    }
    for button in query_all("[data-cg-roll]") {
        let section = button.get_attribute("data-cg-roll").unwrap_or_default();
        let handler = Closure::wrap(Box::new(move |_event: Event| {
            spawn_local(send(Some(section.clone())));
        }) as Box<dyn FnMut(Event)>);
        let _ = button.add_event_listener_with_callback("click", handler.as_ref().unchecked_ref());
        handler.forget();
    }
}

fn paint_budgets() {
    let Some(echo) = echo() else { return };
    let result = echo.get("result").cloned().unwrap_or(Value::Null);
    for head in query_all("#cg-form .cg-head") {
        let section = head.get_attribute("data-section").unwrap_or_default();
        for budget in rows(&result, "budgets") {
            if budget.get("section").and_then(|v| v.as_str()) != Some(section.as_str()) {
                continue;
            }
            let used = budget.get("used").and_then(|v| v.as_i64()).unwrap_or(0);
            let total = budget.get("total").and_then(|v| v.as_i64()).unwrap_or(0);
            let tone = if used == total {
                "ok"
            } else if used > total {
                "bad"
            } else {
                "warn"
            };
            if let Ok(chip) = bind::document().create_element("span") {
                chip.set_class_name(&format!("cg-budget {tone}"));
                chip.set_text_content(Some(&format!(
                    "{} {used}/{total}",
                    budget.get("label").and_then(|v| v.as_str()).unwrap_or("")
                )));
                let _ = head.append_child(&chip);
            }
        }
    }
}

fn paint_live() {
    let Some(live) = by_id("cg-live") else { return };
    let Some(echo) = echo() else {
        live.set_inner_html("<p class=\"cg-help\">Checking with the table…</p>");
        return;
    };
    let result = echo.get("result").cloned().unwrap_or(Value::Null);
    let mut html = String::new();
    let budgets = rows(&result, "budgets");
    if !budgets.is_empty() {
        html.push_str("<h3 class=\"cg-kicker\">Budgets</h3><dl class=\"cg-pairs\">");
        for budget in budgets {
            let used = budget.get("used").and_then(|v| v.as_i64()).unwrap_or(0);
            let total = budget.get("total").and_then(|v| v.as_i64()).unwrap_or(0);
            html.push_str(&format!(
                "<dt>{}</dt><dd class=\"{}\">{used} / {total}</dd>",
                esc(budget.get("label").and_then(|v| v.as_str()).unwrap_or("")),
                if used == total { "ok" } else { "bad" }
            ));
        }
        html.push_str("</dl>");
    }
    if result.get("ok").and_then(|v| v.as_bool()).unwrap_or(false) {
        html.push_str("<p class=\"cg-ready\">Ready for the table.</p>");
    } else {
        let issues = rows(&result, "issues")
            .into_iter()
            .map(|issue| format!("<li>{}</li>", esc(&shown(Some(issue)))))
            .collect::<String>();
        html.push_str(&format!(
            "<h3 class=\"cg-kicker\">Still to settle</h3><ul class=\"cg-bullets\">{issues}</ul>"
        ));
    }
    live.set_inner_html(&html);
}

fn paint_actions() {
    let Some(bar) = by_id("cg-actions") else {
        return;
    };
    let sc = schema();
    let building = STATE.with(|slot| slot.borrow().building);
    let busy = STATE.with(|slot| slot.borrow().busy);
    if !building {
        let (name, _, _, draft) = picked();
        let mut html = String::new();
        if sc.get("buildable").and_then(|v| v.as_bool()) != Some(false)
            && !sc.get("forge").and_then(|v| v.as_bool()).unwrap_or(false)
        {
            html.push_str("<button type=\"button\" class=\"secondary\" id=\"cg-start\">Start from this one</button>");
        }
        html.push_str(&format!(
            "<button type=\"button\" class=\"primary\" id=\"cg-play\"{}>Play as {}</button>",
            if busy { " disabled" } else { "" },
            esc(if name.is_empty() {
                "this character"
            } else {
                &name
            })
        ));
        bar.set_inner_html(&html);
        if let Some(start) = by_id("cg-start") {
            let handler = Closure::wrap(Box::new(move |_event: Event| {
                STATE.with(|slot| {
                    let mut slot = slot.borrow_mut();
                    let mut copy = draft.clone();
                    if let Some(map) = copy.as_object_mut() {
                        map.remove("id");
                    }
                    slot.draft = copy;
                    slot.building = true;
                });
                paint();
                spawn_local(send(None));
            }) as Box<dyn FnMut(Event)>);
            let _ =
                start.add_event_listener_with_callback("click", handler.as_ref().unchecked_ref());
            handler.forget();
        }
        if let Some(play) = by_id("cg-play") {
            let handler = Closure::wrap(Box::new(move |_event: Event| {
                let pick = STATE.with(|slot| slot.borrow().pick.clone());
                let body = if pick == "written" {
                    json!({ "mode": "written" })
                } else {
                    json!({ "mode": "premade", "id": pick })
                };
                spawn_local(choose(body));
            }) as Box<dyn FnMut(Event)>);
            let _ =
                play.add_event_listener_with_callback("click", handler.as_ref().unchecked_ref());
            handler.forget();
        }
        return;
    }
    if sc.get("forge").and_then(|v| v.as_bool()).unwrap_or(false) {
        bar.set_inner_html(&format!(
            "<button type=\"button\" class=\"primary\" id=\"cg-forge\"{}>Forge your dice</button>",
            if busy { " disabled" } else { "" }
        ));
        if let Some(forge) = by_id("cg-forge") {
            let handler = Closure::wrap(Box::new(move |_event: Event| {
                spawn_local(choose(json!({ "mode": "forge" })));
            }) as Box<dyn FnMut(Event)>);
            let _ =
                forge.add_event_listener_with_callback("click", handler.as_ref().unchecked_ref());
            handler.forget();
        }
        return;
    }
    let ready = echo()
        .map(|echo| {
            echo.get("rev").and_then(|v| v.as_i64()) == Some(STATE.with(|slot| slot.borrow().rev))
                && echo
                    .pointer("/result/ok")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false)
        })
        .unwrap_or(false);
    let name = shown(at(&STATE.with(|slot| slot.borrow().draft.clone()), "name"));
    bar.set_inner_html(&format!(
        "<button type=\"button\" class=\"secondary\" id=\"cg-reset\">Start over</button><button type=\"button\" class=\"primary\" id=\"cg-build-play\"{}>{}</button>",
        if busy || !ready { " disabled" } else { "" },
        esc(&if name.trim().is_empty() {
            "Play this character".into()
        } else {
            format!("Play as {name}")
        })
    ));
    if let Some(reset) = by_id("cg-reset") {
        let handler = Closure::wrap(Box::new(move |_event: Event| {
            STATE.with(|slot| {
                slot.borrow_mut().draft = json!({});
                slot.borrow_mut().building = true;
            });
            paint();
            spawn_local(send(None));
        }) as Box<dyn FnMut(Event)>);
        let _ = reset.add_event_listener_with_callback("click", handler.as_ref().unchecked_ref());
        handler.forget();
    }
    if let Some(play) = by_id("cg-build-play") {
        let handler = Closure::wrap(Box::new(move |_event: Event| {
            let sheet = STATE.with(|slot| slot.borrow().draft.clone());
            spawn_local(choose(json!({ "mode": "build", "sheet": sheet })));
        }) as Box<dyn FnMut(Event)>);
        let _ = play.add_event_listener_with_callback("click", handler.as_ref().unchecked_ref());
        handler.forget();
    }
}

async fn send(roll: Option<String>) {
    let (draft, rev) = STATE.with(|slot| {
        let mut slot = slot.borrow_mut();
        slot.rev += 1;
        (slot.draft.clone(), slot.rev)
    });
    let mut body = json!({ "sheet": draft, "rev": rev });
    if let Some(roll) = roll {
        body["roll"] = json!(roll);
    }
    match crate::desk::api_public("/api/character/check", Some(body)).await {
        Ok(state) => crate::desk::apply_player_state(state),
        Err(message) => crate::desk::player_error_public(&message),
    }
}

async fn choose(body: Value) {
    if STATE.with(|slot| slot.borrow().busy) {
        return;
    }
    STATE.with(|slot| slot.borrow_mut().busy = true);
    paint_actions();
    match crate::desk::api_public("/api/character/choose", Some(body)).await {
        Ok(state) => crate::desk::apply_player_state(state),
        Err(message) => crate::desk::player_error_public(&message),
    }
    STATE.with(|slot| slot.borrow_mut().busy = false);
    paint_actions();
}

#[allow(dead_code)]
fn _face() -> FaceContent {
    FaceContent::Blank
}
