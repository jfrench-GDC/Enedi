//! Rules editor World screen: the climates, statuses, surfaces, trigger kinds, clock types
//! and clock ops a ruleset's scenarios draw on. Every control is typed (numbers, switches,
//! dropdowns, chips); nothing here asks the author for JSON.

use rune::{El, col, row, text};
use rune_kit::Kit;
use serde_json::{Value, json};

use crate::icons;
use crate::model::Studio;
use crate::pickers;
use crate::shell;
use crate::world_edit::{
    ATTACH, BUILT_IN_CLOCK_TYPES, BUILT_IN_OPS, BUILT_IN_TRIGGERS, PARAMS, UNLOCK_VERBS,
};

pub fn workspace(s: &Studio, k: &Kit, layer: &mut Vec<El>) -> El {
    let read_only = s.world_read_only();
    let world = s.world_view();
    let mut column = col()
        .key("world-workspace")
        .w_full()
        .min_w(0.0)
        .gap(16.0)
        .padding(16.0)
        .pl(shell::PAGE_INSET)
        .child(shell::stack_title(k, "World"))
        .child(shell::prose(
            k,
            "The light and weather, conditions, walking surfaces and clock vocabulary this ruleset's scenarios draw on. Scenario inspectors offer exactly these choices.",
        ));
    if read_only {
        column = column.child(shell::prose(
            k,
            "Catalog ruleset: read-only. Make a copy to change its world.",
        ));
    }
    column = column
        .child(climates(s, k, &world, read_only))
        .child(statuses(s, k, read_only))
        .child(string_section(
            s, k, "damage_tags", "Tags",
            "Labels a check or a blow can carry. A foe can resist or be weak to each tag.",
            "Add a tag", read_only,
        ))
        .child(string_section(
            s, k, "surfaces", "Walking surfaces",
            "Each one can have its own footstep bed.", "Add a surface", read_only,
        ))
        .child(unlock_section(s, k, layer, read_only))
        .child(string_section(
            s, k, "npc_line_keys", "Spoken lines",
            "The standard lines a person can be given.", "Add a line key", read_only,
        ))
        .child(label_params_section(
            s, k, &world, "trigger_kinds", "Trigger kinds",
            "What can start or advance a clock. Pick what each one asks for.",
            "Add a trigger kind", BUILT_IN_TRIGGERS,
            "The engine fires the built-in kinds. One you add is offered to authors but does not fire until the engine learns it.",
            read_only,
        ))
        .child(clock_types(s, k, layer, &world, read_only))
        .child(label_params_section(
            s, k, &world, "clock_ops", "Clock ops",
            "What a clock beat can do when it lands.",
            "Add a clock op", BUILT_IN_OPS,
            "The engine runs the built-in ops. One you add is offered to authors but does not run until the engine learns it.",
            read_only,
        ));
    shell::scrolling(column)
}

pub fn inspector(s: &Studio, k: &Kit) -> El {
    let world = s.world_view();
    let count = |key: &str| {
        world
            .get(key)
            .map(|v| v.as_array().map(|a| a.len()).or_else(|| v.as_object().map(|o| o.len())).unwrap_or(0))
            .unwrap_or(0)
    };
    col()
        .w(280.0)
        .padding(16.0)
        .gap(12.0)
        .child(shell::stack_title(k, "World catalog"))
        .child(shell::prose(
            k,
            "Changes are part of the ruleset and are saved with it. Scenarios pick from these lists; they never type them.",
        ))
        .child(
            text(format!(
                "{} climates · {} statuses · {} surfaces · {} trigger kinds · {} clock ops",
                count("climates"),
                count("statuses"),
                count("surfaces"),
                count("trigger_kinds"),
                count("clock_ops"),
            ))
            .font(k.ty.small)
            .color(shell::cream().alpha(0.7))
            .wrap()
            .w_full()
            .min_w(0.0),
        )
}

fn section(k: &Kit, title: &str, blurb: &str, key: &str) -> El {
    pickers::card(k, title, key).child(shell::prose(k, blurb))
}

fn remove_button(k: &Kit, key: String, on_press: impl Fn(&mut Studio) + 'static) -> El {
    shell::icon_action_ghost(k, &icons::TRASH, "Remove", key, on_press)
}

fn row_label(row: &Value, id: &str) -> String {
    row.get("label").and_then(Value::as_str).filter(|l| !l.is_empty()).unwrap_or(id).to_string()
}

fn int_of(row: &Value, field: &str) -> i64 {
    row.get(field).and_then(Value::as_i64).unwrap_or(0)
}

fn climates(s: &Studio, k: &Kit, world: &Value, read_only: bool) -> El {
    let tracks_sanity = s
        .open_book_doc()
        .and_then(|book| book.mechanics.get("sanity"))
        .and_then(Value::as_bool)
        .unwrap_or(true);
    let blurb = if tracks_sanity {
        "Light and weather bands. Severity orders them, vision and sanity are what they cost per round, and weather layers a band over a place's own light (fog over darkness is pitch black)."
    } else {
        "Light and weather bands. Severity orders them, vision is what they cost per round, and weather layers a band over a place's own light (fog over darkness is pitch black)."
    };
    let mut card = section(k, "Climates", blurb, "world-climates");
    let Some(map) = world.get("climates").and_then(Value::as_object) else { return card };
    for (id, row_value) in map {
        if read_only {
            card = card.child(shell::prose(
                k,
                &format!(
                    "{} · severity {} · vision {}{}",
                    row_label(row_value, id),
                    int_of(row_value, "severity"),
                    int_of(row_value, "vision"),
                    if tracks_sanity {
                        format!(" · sanity {} per round", int_of(row_value, "sanity"))
                    } else {
                        String::new()
                    },
                ),
            ));
            continue;
        }
        let key = |field: &str| format!("world.climates.{id}.{field}");
        let numeric = |field: &'static str, label: &str, range: std::ops::RangeInclusive<i64>| {
            let id = id.clone();
            pickers::number(k, s, &key(field), label, int_of(row_value, field), range, move |s, value| {
                s.world_row_set("climates", &id, field, json!(value));
            })
        };
        let weather = row_value.get("weather").and_then(Value::as_bool).unwrap_or(false);
        let toggle_id = id.clone();
        let remove_id = id.clone();
        let label_id = id.clone();
        card = card.child(
            pickers::card(k, &row_label(row_value, id), &format!("world-climate-{id}"))
                .child(pickers::text_line(k, s, &key("label"), "Name", move |s, value| {
                    s.world_row_set("climates", &label_id, "label", json!(value.trim()));
                }))
                .child({
                    let mut numbers = row()
                        .w_full()
                        .gap(8.0)
                        .flex_wrap()
                        .child(numeric("severity", "Severity", -1..=9))
                        .child(numeric("vision", "Vision", 0..=9));
                    if tracks_sanity {
                        numbers = numbers.child(numeric("sanity", "Sanity per round", -9..=9));
                    }
                    numbers.child(numeric("entry_heal", "Heals on entry", 0..=9))
                })
                .child(pickers::switch(
                    k,
                    "Weather: layers over the place's light",
                    &format!("world-climate-weather-{id}"),
                    weather,
                    move |s| s.world_row_set("climates", &toggle_id, "weather", json!(!weather)),
                ))
                .child(remove_button(k, format!("world-climate-remove-{id}"), move |s| {
                    s.world_row_remove("climates", &remove_id)
                })),
        );
    }
    if !read_only {
        card = card.child(pickers::add_row(k, s, "world.add.climates", "Add a climate", |s, name| {
            s.world_row_add("climates", &name);
            s.world_seed_label_drafts();
        }));
    }
    card
}

fn statuses(s: &Studio, k: &Kit, read_only: bool) -> El {
    string_section(
        s,
        k,
        "statuses",
        "Conditions",
        "Named conditions a play, a beat or a weak point can put on someone. Every status dropdown in the builder offers these.",
        "Add a condition",
        read_only,
    )
}

fn string_section(
    s: &Studio,
    k: &Kit,
    key: &'static str,
    title: &str,
    blurb: &str,
    add_label: &str,
    read_only: bool,
) -> El {
    let items = s.world_list(key);
    let mut card = section(k, title, blurb, &format!("world-{key}"));
    if read_only {
        return card.child(shell::prose(k, &items.join(", ")));
    }
    card = card.child(pickers::removable_chips(k, &format!("world-{key}-chip"), &items, move |s, at| {
        s.world_list_remove(key, at)
    }));
    card.child(pickers::add_row(k, s, &format!("world.add.{key}"), add_label, move |s, value| {
        s.world_list_add(key, &value)
    }))
}

fn unlock_section(s: &Studio, k: &Kit, layer: &mut Vec<El>, read_only: bool) -> El {
    let items = s.world_list("unlock_triggers");
    let mut card = section(
        k,
        "Journal unlocks",
        "Moments that can unlock a journal entry.",
        "world-unlock_triggers",
    );
    if read_only {
        return card.child(shell::prose(k, &items.join(", ")));
    }
    card = card.child(pickers::removable_chips(k, "world-unlock-chip", &items, |s, at| {
        s.world_list_remove("unlock_triggers", at)
    }));
    let options: Vec<(String, String)> = UNLOCK_VERBS
        .iter()
        .filter(|(id, _)| !items.iter().any(|have| have == id))
        .map(|(id, label)| ((*id).to_string(), (*label).to_string()))
        .collect();
    if options.is_empty() {
        return card;
    }
    card.child(pickers::select(
        k, layer, s, "world-unlock-add", "Add a moment", &options, "",
        |s, value| s.world_list_add("unlock_triggers", value),
    ))
}

#[allow(clippy::too_many_arguments)]
fn label_params_section(
    s: &Studio,
    k: &Kit,
    world: &Value,
    key: &'static str,
    title: &str,
    blurb: &str,
    add_label: &str,
    built_in: &'static [&'static str],
    caveat: &str,
    read_only: bool,
) -> El {
    let mut card = section(k, title, blurb, &format!("world-{key}")).child(shell::prose(k, caveat));
    let Some(map) = world.get(key).and_then(Value::as_object) else { return card };
    let options: Vec<(String, String)> = PARAMS
        .iter()
        .map(|(id, label)| ((*id).to_string(), (*label).to_string()))
        .collect();
    for (id, row_value) in map {
        let params: Vec<String> = row_value
            .get("params")
            .and_then(Value::as_array)
            .map(|rows| rows.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
            .unwrap_or_default();
        if read_only {
            let asks = if params.is_empty() { "asks for nothing".to_string() } else { format!("asks for {}", params.join(", ")) };
            card = card.child(shell::prose(k, &format!("{} · {asks}", row_label(row_value, id))));
            continue;
        }
        let locked = built_in.contains(&id.as_str());
        let label_id = id.clone();
        let toggle_id = id.clone();
        let mut entry = pickers::card(
            k,
            &format!("{}{}", row_label(row_value, id), if locked { " · built in" } else { "" }),
            &format!("world-{key}-{id}"),
        )
        .child(pickers::text_line(k, s, &format!("world.{key}.{id}.label"), "Name", move |s, value| {
            s.world_row_set(key, &label_id, "label", json!(value.trim()));
        }))
        .child(pickers::choice_chips(
            k,
            "Asks for",
            &format!("world-{key}-{id}-param"),
            &options,
            &params,
            move |s, param| s.world_row_toggle(key, &toggle_id, "params", param),
        ));
        if !locked {
            let remove_id = id.clone();
            entry = entry.child(remove_button(k, format!("world-{key}-remove-{id}"), move |s| {
                s.world_row_remove(key, &remove_id)
            }));
        }
        card = card.child(entry);
    }
    if !read_only {
        card = card.child(pickers::add_row(k, s, &format!("world.add.{key}"), add_label, move |s, name| {
            s.world_row_add(key, &name);
            s.world_seed_label_drafts();
        }));
    }
    card
}

fn clock_types(s: &Studio, k: &Kit, layer: &mut Vec<El>, world: &Value, read_only: bool) -> El {
    let mut card = section(
        k,
        "Clock types",
        "What a clock can be attached to, and what starts it by default.",
        "world-clock_types",
    );
    let Some(map) = world.get("clock_types").and_then(Value::as_object) else { return card };
    let kinds: Vec<(String, String)> = world
        .get("trigger_kinds")
        .and_then(Value::as_object)
        .map(|kinds| kinds.iter().map(|(id, row)| (id.clone(), row_label(row, id))).collect())
        .unwrap_or_default();
    let attach_options: Vec<(String, String)> = ATTACH
        .iter()
        .map(|(id, label)| ((*id).to_string(), (*label).to_string()))
        .collect();
    for (id, row_value) in map {
        let attach: Vec<String> = row_value
            .get("attach")
            .and_then(Value::as_array)
            .map(|rows| rows.iter().filter_map(|v| v.as_str().map(str::to_string)).collect())
            .unwrap_or_default();
        let starts = row_value
            .get("default_when")
            .and_then(|when| when.get("kind"))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        if read_only {
            card = card.child(shell::prose(
                k,
                &format!("{} · on {} · starts on {}", row_label(row_value, id), attach.join(", "), starts),
            ));
            continue;
        }
        let locked = BUILT_IN_CLOCK_TYPES.contains(&id.as_str());
        let label_id = id.clone();
        let toggle_id = id.clone();
        let when_id = id.clone();
        let mut entry = pickers::card(
            k,
            &format!("{}{}", row_label(row_value, id), if locked { " · built in" } else { "" }),
            &format!("world-clock_types-{id}"),
        )
        .child(pickers::text_line(k, s, &format!("world.clock_types.{id}.label"), "Name", move |s, value| {
            s.world_row_set("clock_types", &label_id, "label", json!(value.trim()));
        }))
        .child(pickers::choice_chips(
            k,
            "Can be attached to",
            &format!("world-clock_types-{id}-attach"),
            &attach_options,
            &attach,
            move |s, item| s.world_row_toggle("clock_types", &toggle_id, "attach", item),
        ))
        .child(pickers::select(
            k,
            layer,
            s,
            &format!("world-clock-when-{id}"),
            "Starts on",
            &kinds,
            &starts,
            move |s, kind| s.world_default_when(&when_id, kind),
        ));
        if !locked {
            let remove_id = id.clone();
            entry = entry.child(remove_button(k, format!("world-clock_types-remove-{id}"), move |s| {
                s.world_row_remove("clock_types", &remove_id)
            }));
        }
        card = card.child(entry);
    }
    if !read_only {
        card = card.child(pickers::add_row(k, s, "world.add.clock_types", "Add a clock type", |s, name| {
            s.world_row_add("clock_types", &name);
            s.world_seed_label_drafts();
        }));
    }
    card
}
