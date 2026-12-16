//! Rules editor World screen: the climates, statuses, surfaces, trigger kinds, clock types
//! and clock ops a ruleset's scenarios draw on. Every control is typed (numbers, switches,
//! dropdowns, chips); nothing here asks the author for JSON.

use rune::{El, col, row};
use rune_kit::{Button, ButtonVariant, Kit};
use serde_json::{Value, json};

use crate::icons;
use crate::model::Studio;
use crate::paper;
use crate::pickers;
use crate::shell;
use crate::world_edit::{
    ATTACH, BUILT_IN_CLOCK_TYPES, BUILT_IN_OPS, BUILT_IN_TRIGGERS, PARAMS, UNLOCK_VERBS,
    WORLD_FAMILIES,
};

pub fn workspace(s: &Studio, _dark: &Kit, layer: &mut Vec<El>) -> El {
    let k = &shell::paper_kit();
    if let Some(id) = s
        .drafts
        .get("@world.beat")
        .map(|edit| edit.text.clone())
        .filter(|id| !id.is_empty())
    {
        return paper::page(
            k,
            "world-scroll",
            "World / Climates",
            "World",
            beat_page(s, k, &id),
        );
    }
    let read_only = s.world_read_only();
    let world = s.world_view();
    let family = s.world_family();
    let mut body = col()
        .key("world-workspace")
        .w_full()
        .min_w(0.0)
        .gap(14.0)
        .child(paper::lead(
            k,
            "The light and weather, conditions, walking surfaces and clock vocabulary this ruleset's scenarios draw on. Scenario inspectors offer exactly these choices.",
        ));
    if read_only {
        body = body.child(paper::support(
            k,
            "Catalog ruleset: read-only. Make a copy to change its world.",
        ));
    } else if s.compiles_from_rules() {
        body = body.child(places_author(s, k));
    }
    let options = WORLD_FAMILIES
        .iter()
        .map(|(id, name)| {
            (
                id.to_string(),
                format!("{name} {}", family_count(&world, id)),
                *id == family,
            )
        })
        .collect();
    body = body.child(paper::option_pills(k, "world-family", options, |s, id| {
        s.set_draft("@world.family", id)
    }));
    body = body.child(match family.as_str() {
        "climates" => climates(s, k, &world, read_only),
        "statuses" => statuses(s, k, read_only),
        "damage_tags" => string_section(
            s, k, "damage_tags", "Tags",
            "Labels a check or a blow can carry. A foe can resist or be weak to each tag.",
            "Add a tag", read_only,
        ),
        "surfaces" => string_section(
            s, k, "surfaces", "Walking surfaces",
            "Each one can have its own footstep bed.", "Add a surface", read_only,
        ),
        "unlock_triggers" => unlock_section(s, k, layer, read_only),
        "npc_line_keys" => string_section(
            s, k, "npc_line_keys", "Spoken lines",
            "The standard lines a person can be given.", "Add a line key", read_only,
        ),
        "trigger_kinds" => label_params_section(
            s, k, &world, "trigger_kinds", "Trigger kinds",
            "What can start or advance a clock. Pick what each one asks for.",
            "Add a trigger kind", BUILT_IN_TRIGGERS,
            "The engine fires the built-in kinds. One you add is offered to authors but does not fire until the engine learns it.",
            read_only,
        ),
        "clock_types" => clock_types(s, k, layer, &world, read_only),
        _ => label_params_section(
            s, k, &world, "clock_ops", "Clock ops",
            "What a clock beat can do when it lands.",
            "Add a clock op", BUILT_IN_OPS,
            "The engine runs the built-in ops. One you add is offered to authors but does not run until the engine learns it.",
            read_only,
        ),
    });
    paper::page(k, "world-scroll", "World / Climates", "World", body)
}

fn family_count(world: &Value, key: &str) -> usize {
    world
        .get(key)
        .map(|v| {
            v.as_array()
                .map(Vec::len)
                .or_else(|| v.as_object().map(|o| o.len()))
                .unwrap_or(0)
        })
        .unwrap_or(0)
}

fn tracks_sanity(s: &Studio) -> bool {
    s.open_book_doc()
        .and_then(|book| book.mechanics.get("sanity"))
        .and_then(Value::as_bool)
        .unwrap_or(true)
}

pub fn inspector(s: &Studio, k: &Kit) -> El {
    let family = s.world_family();
    let name = WORLD_FAMILIES
        .iter()
        .find(|(id, _)| *id == family)
        .map_or("World", |(_, name)| *name);
    let testing = family == "climates";
    let mut column = col()
        .key("world-inspector")
        .w_full()
        .min_w(0.0)
        .padding(16.0)
        .gap(10.0)
        .child(shell::kicker(
            k,
            if testing { "Climate" } else { "Records" },
        ))
        .child(paper::side_title(
            k,
            if testing { "Test this place" } else { name },
        ));
    let world = s.world_view();
    if let Some(rows) = world.get(&family).and_then(Value::as_array) {
        for row in rows {
            let id = row
                .get("id")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            if id.is_empty() {
                continue;
            }
            let label = row_label(row, &id);
            let pick = id.clone();
            let section = family.clone();
            column = column.child(paper::side_button(
                k,
                &label,
                format!("world-side-{id}"),
                false,
                move |studio| {
                    studio.draft_mut("@world.record").text = format!("{section}:{pick}");
                },
            ));
        }
    } else if let Some(rows) = world.get(&family).and_then(Value::as_object) {
        for (id, row) in rows {
            let label = row_label(row, id);
            let pick = id.clone();
            let section = family.clone();
            column = column.child(paper::side_button(
                k,
                &label,
                format!("world-side-{id}"),
                testing && s.world_test().0 == *id,
                move |studio| {
                    if section == "climates" {
                        studio.world_test_set("status", &pick);
                    }
                    studio.draft_mut("@world.record").text = format!("{section}:{pick}");
                },
            ));
        }
    }
    if s.book_editable() {
        let section = family.clone();
        column = column.child(paper::command(
            k,
            "New record",
            "world-side-new",
            false,
            true,
            move |studio| {
                if section == "places" || section == "locations" {
                    studio.add_world_place();
                } else {
                    studio.world_row_add(&section, "New record");
                }
            },
        ));
    }
    if testing {
        column = column.child(light_test(s, k)).child(paper::command(
            k,
            "Use in Try It",
            "world-use-try",
            true,
            true,
            |studio| studio.show_try_it(),
        ));
    }
    shell::scrolling(column)
}

/// Try a place without changing it: its own climate, a weather layer over it and a held
/// light. The engine does the arithmetic; the raw climate and the played one are shown apart.
fn light_test(s: &Studio, k: &Kit) -> El {
    let world = s.world_view();
    let climates: Vec<(String, String, bool)> = world
        .get("climates")
        .and_then(Value::as_object)
        .map(|map| {
            map.iter()
                .map(|(id, row)| {
                    (
                        id.clone(),
                        row_label(row, id),
                        row.get("weather").and_then(Value::as_bool).unwrap_or(false),
                    )
                })
                .collect()
        })
        .unwrap_or_default();
    let (status, layer, held) = s.world_test();
    let mut panel = col().key("world-test").w_full().min_w(0.0).gap(8.0);
    panel = panel.child(shell::kicker(k, "Try a place"));
    panel = panel.child(shell::prose(k, "Pick a climate, then add a weather layer or a held light. Nothing here changes the ruleset or a scenario."));
    panel = panel.child(paper::option_pills(
        k,
        "world-test-status",
        climates
            .iter()
            .map(|(id, label, _)| (id.clone(), label.clone(), *id == status))
            .collect(),
        |s, id| s.world_test_set("status", id),
    ));
    let mut layers = vec![(String::new(), "No weather".to_string(), layer.is_empty())];
    layers.extend(
        climates
            .iter()
            .filter(|(_, _, weather)| *weather)
            .map(|(id, label, _)| (id.clone(), label.clone(), *id == layer)),
    );
    panel = panel.child(paper::option_pills(
        k,
        "world-test-weather",
        layers,
        |s, id| s.world_test_set("weather", id),
    ));
    let lights = [
        ("0", "No light"),
        ("1", "Candle 1"),
        ("2", "Lantern 2"),
        ("3", "Bright 3"),
    ]
    .iter()
    .map(|(id, name)| (id.to_string(), name.to_string(), held.to_string() == *id))
    .collect();
    panel = panel.child(paper::option_pills(
        k,
        "world-test-held",
        lights,
        |s, id| s.world_test_set("held", id),
    ));
    panel = match s.world_test_reading() {
        Some(Ok(reading)) => panel.child(reading_view(s, k, &world, &reading)),
        Some(Err(error)) => panel.child(shell::prose(k, &error)),
        None => panel,
    };
    panel
}

/// Named kit lights in the test panel. A bare number and a named item stay separate controls.
fn kit_light_pills(s: &Studio, k: &Kit) -> El {
    let chosen = s.world_test_item();
    let lights = held_kit_lights(s);
    let block = col().key("world-test-items").w_full().min_w(0.0).gap(6.0);
    if lights.is_empty() {
        return block;
    }
    block
        .child(shell::kicker(k, "A kit light"))
        .child(paper::option_pills(
            k,
            "world-test-item",
            lights
                .into_iter()
                .map(|(id, name, _)| (id.clone(), name, id == chosen))
                .collect(),
            |s, id| s.world_test_set("item", id),
        ))
}

/// Kit items that cast light, by name, so a test can hold the Dock Lantern rather than a bare number.
fn held_kit_lights(s: &Studio) -> Vec<(String, String, i64)> {
    let Some(book) = s.open_book_doc() else {
        return Vec::new();
    };
    let mut rows: Vec<(String, String, i64)> = book
        .kit
        .table("items")
        .iter()
        .filter_map(|(id, row)| {
            let light = row.get("light").and_then(Value::as_i64).unwrap_or(0);
            if light <= 0 {
                return None;
            }
            let name = row
                .get("name")
                .and_then(Value::as_str)
                .filter(|name| !name.is_empty())
                .unwrap_or(id);
            Some((id.clone(), name.to_string(), light))
        })
        .collect();
    rows.sort_by(|a, b| a.1.cmp(&b.1).then(a.0.cmp(&b.0)));
    rows
}

fn signed(value: i64) -> String {
    if value > 0 {
        format!("+{value}")
    } else {
        value.to_string()
    }
}

fn reading_view(s: &Studio, k: &Kit, world: &Value, reading: &Value) -> El {
    let int = |at: &str| reading.pointer(at).and_then(Value::as_i64).unwrap_or(0);
    let name = |id: &str| {
        world
            .pointer(&format!("/climates/{id}"))
            .map(|row| row_label(row, id))
            .unwrap_or_else(|| id.to_string())
    };
    let sanity = tracks_sanity(s);
    let costs = |at: &str| {
        let mut out = format!("vision {}", int(&format!("{at}/vision")));
        if sanity {
            out.push_str(&format!(
                " · sanity {} per round",
                int(&format!("{at}/sanity"))
            ));
        }
        out
    };
    let status = reading.get("status").and_then(Value::as_str).unwrap_or("");
    let level = reading.get("level").and_then(Value::as_str).unwrap_or("");
    let raw_vision = int("/raw/vision");
    let effective_vision = int("/effective/vision");
    let mut view = col().key("world-test-reading").w_full().min_w(0.0).gap(6.0);
    view = view
        .child(shell::kicker(k, "Raw climate"))
        .child(
            shell::prose(k, &format!("{} · {}", name(status), costs("/raw")))
                .key(format!("world-test-raw-{status}")),
        )
        .child(
            shell::prose(k, &format!("Raw vision {raw_vision}"))
                .key(format!("world-test-raw-vision-{raw_vision}")),
        )
        .child(shell::kicker(k, "Plays as"))
        .child(
            shell::prose(k, &format!("{} · {}", name(level), costs("/effective")))
                .key(format!("world-test-effective-{level}")),
        )
        .child(
            shell::prose(k, &format!("Plays as vision {effective_vision}"))
                .key(format!("world-test-effective-vision-{effective_vision}")),
        );
    let entry_heal = int("/effective/entry_heal");
    if entry_heal > 0 {
        view = view.child(shell::prose(
            k,
            &format!("Heals {entry_heal} sanity on entry."),
        ));
    }
    view = view.child(shell::kicker(k, "Light"));
    if let Some(parts) = reading.get("parts").and_then(Value::as_array) {
        for (at, part) in parts.iter().enumerate() {
            let label = part.get("label").and_then(Value::as_str).unwrap_or("");
            let note = part
                .get("note")
                .and_then(Value::as_str)
                .map(|note| format!(" ({note})"))
                .unwrap_or_default();
            let shown = world
                .pointer(&format!("/climates/{label}"))
                .map(|row| row_label(row, label))
                .unwrap_or_else(|| label.to_string());
            view = view.child(
                shell::prose(
                    k,
                    &format!(
                        "{shown} {}{note}",
                        signed(part.get("light").and_then(Value::as_i64).unwrap_or(0))
                    ),
                )
                .key(format!("world-test-part-{at}")),
            );
        }
    }
    view.child(shell::prose(
        k,
        &format!("Total light {}", signed(int("/light"))),
    ))
}

/// Places that sit in this climate, and beats that set it over a place's own schedule.
fn climate_uses(s: &Studio, k: &Kit, world: &Value, climate: &str) -> El {
    let label = world
        .pointer(&format!("/climates/{climate}"))
        .map(|row| row_label(row, climate))
        .unwrap_or_else(|| climate.to_string());
    let uses = s.climate_uses(climate);
    let beats = s.climate_beats(climate);
    let ruleset_places = s.world_places_for(climate);
    let rules = s.world_rules_for(climate);
    let mut list = col()
        .key("world-uses")
        .w_full()
        .min_w(0.0)
        .gap(6.0)
        .child(shell::kicker(k, &format!("Where {label} is read")));
    if uses.is_empty() && beats.is_empty() && ruleset_places.is_empty() && rules.is_empty() {
        return list.child(shell::prose(
            k,
            &format!(
                "No scenario place or beat on this ruleset reads {}.",
                label.to_lowercase()
            ),
        ));
    }
    for (id, rule) in rules {
        let open = id.clone();
        list = list
            .child(shell::prose(k, &format!("{rule} reads this")).key(format!("world-rule-{id}")))
            .child(
                Button::new("Open")
                    .variant(ButtonVariant::Outline)
                    .on_press(move |studio: &mut Studio| studio.show_engine_procedures())
                    .build(k)
                    .key(format!("world-rule-open-{open}")),
            );
    }
    for (id, name) in ruleset_places {
        list = list.child(
            shell::prose(k, &format!("{name} sits in {label}")).key(format!("world-place-{id}")),
        );
    }
    for (id, title, places) in uses {
        let open = id.clone();
        list = list.child(
            Button::new(format!("{title} · {}", places.join(", ")))
                .variant(ButtonVariant::Outline)
                .on_press(move |studio: &mut Studio| studio.open_scenario_board(&open))
                .build(k)
                .key(format!("world-use-{id}")),
        );
    }
    for beat in beats {
        let id = format!("{}:{}:{}", beat.scenario, beat.place, beat.index);
        let from = world
            .pointer(&format!("/climates/{}", beat.place_climate))
            .map(|row| row_label(row, &beat.place_climate))
            .unwrap_or_else(|| beat.place_climate.clone());
        list = list.child(
            Button::new(format!(
                "{} / Round {} · {} · {from} stays, this beat sets {label}",
                beat.place_name, beat.after_round, beat.verb
            ))
            .variant(ButtonVariant::Outline)
            .on_press(move |studio: &mut Studio| {
                crate::find::remember(studio);
                studio.draft_mut("@world.beat").text = id.clone();
            })
            .build(k)
            .key(format!(
                "world-beat-{}-{}-{}",
                beat.scenario, beat.place, beat.index
            )),
        );
    }
    list
}

/// The place's own schedule, the beat that overrides it, and the engine's current test, side by side.
fn beat_page(s: &Studio, k: &Kit, id: &str) -> El {
    let mut parts = id.split(':');
    let scenario_id = parts.next().unwrap_or("");
    let place_id = parts.next().unwrap_or("");
    let index = parts
        .next()
        .and_then(|text| text.parse::<usize>().ok())
        .unwrap_or(0);
    let scene = s.scenarios.iter().find(|scene| scene.id == scenario_id);
    let place = scene.and_then(|scene| scene.places.iter().find(|place| place.id == place_id));
    let beat = place.and_then(|place| place.clock.get(index));
    let Some((scene, place, beat)) = scene
        .zip(place)
        .zip(beat)
        .map(|((scene, place), beat)| (scene, place, beat))
    else {
        return shell::prose(k, "That beat is not on this ruleset.");
    };
    let world = s.world_view();
    let name = |climate: &str| {
        world
            .pointer(&format!("/climates/{climate}"))
            .map(|row| row_label(row, climate))
            .unwrap_or_else(|| climate.to_string())
    };
    let place_name = if place.name.is_empty() {
        place.id.clone()
    } else {
        place.name.clone()
    };
    let mut schedule = col()
        .key("world-beat-schedule")
        .min_w(0.0)
        .gap(6.0)
        .child(shell::kicker(k, "Original schedule"))
        .child(
            shell::prose(
                k,
                &format!("{place_name} starts as {}.", name(&place.climate)),
            )
            .key(format!("world-beat-schedule-{}", place.climate)),
        );
    for (at, step) in place.clock.iter().enumerate() {
        let mark = if at == index { " · this beat" } else { "" };
        schedule = schedule.child(
            shell::prose(
                k,
                &format!("Round {} · {}{mark}", step.after_round, step.verb),
            )
            .key(format!("world-beat-step-{at}")),
        );
    }
    let mut override_col = col()
        .key("world-beat-override")
        .min_w(0.0)
        .gap(6.0)
        .child(shell::kicker(k, "Scenario override"))
        .child(
            shell::prose(
                k,
                &format!("Round {} sets {}.", beat.after_round, name(&beat.climate)),
            )
            .key(format!("world-beat-override-{}", beat.climate)),
        )
        .child(
            shell::prose(k, &format!("After round {}", beat.after_round))
                .key(format!("world-beat-trigger-{}", beat.after_round)),
        );
    if !beat.text.is_empty() {
        override_col = override_col.child(shell::prose(k, &beat.text).key("world-beat-text"));
    }
    let mut example = col()
        .key("world-beat-example")
        .min_w(0.0)
        .gap(6.0)
        .child(shell::kicker(k, "Example result"));
    example = match s.world_test_reading() {
        Some(Ok(reading)) => {
            let raw = reading
                .pointer("/raw/vision")
                .and_then(Value::as_i64)
                .unwrap_or(0);
            let effective = reading
                .pointer("/effective/vision")
                .and_then(Value::as_i64)
                .unwrap_or(0);
            let level = reading.get("level").and_then(Value::as_str).unwrap_or("");
            let status = reading.get("status").and_then(Value::as_str).unwrap_or("");
            example
                .child(
                    shell::prose(k, &format!("Raw {} · vision {raw}", name(status)))
                        .key(format!("world-beat-raw-vision-{raw}")),
                )
                .child(
                    shell::prose(k, &format!("Plays as {} · vision {effective}", name(level)))
                        .key(format!("world-beat-effective-vision-{effective}")),
                )
                .child(
                    shell::prose(k, &format!("Level {level}"))
                        .key(format!("world-beat-level-{level}")),
                )
        }
        Some(Err(error)) => example.child(shell::prose(k, &error)),
        None => example.child(shell::prose(
            k,
            "The engine has not answered this test yet.",
        )),
    };
    let held = s.world_test_item();
    if !held.is_empty() {
        example = example
            .child(shell::prose(k, &format!("Held {held}")).key(format!("world-beat-held-{held}")));
    }
    col()
        .key("world-beat")
        .w_full()
        .min_w(0.0)
        .gap(16.0)
        .child(shell::kicker(k, &format!("{} · {place_name}", scene.title)))
        .child(
            row()
                .w_full()
                .gap(18.0)
                .flex_wrap()
                .child(schedule)
                .child(override_col)
                .child(example),
        )
}

fn section(k: &Kit, title: &str, blurb: &str, key: &str) -> El {
    pickers::card(k, title, key).child(shell::prose(k, blurb))
}

fn remove_button(k: &Kit, key: String, on_press: impl Fn(&mut Studio) + 'static) -> El {
    shell::icon_action_ghost(k, &icons::TRASH, "Remove", key, on_press)
}

fn row_label(row: &Value, id: &str) -> String {
    row.get("label")
        .and_then(Value::as_str)
        .filter(|l| !l.is_empty())
        .unwrap_or(id)
        .to_string()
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
    let mut card = section(k, "Climates", blurb, "world-climates").child(kit_light_pills(s, k));
    let Some(map) = world.get("climates").and_then(Value::as_object) else {
        return card;
    };
    for (id, row_value) in map {
        if read_only {
            let selected = s.world_test().0 == *id;
            let pick = id.clone();
            card = card.child(paper::entry(
                k,
                format!("world-climate-row-{id}"),
                &int_of(row_value, "severity").to_string(),
                &row_label(row_value, id),
                &format!(
                    "Vision {}{}{}",
                    int_of(row_value, "vision"),
                    if tracks_sanity {
                        format!(" · sanity {} per round", int_of(row_value, "sanity"))
                    } else {
                        String::new()
                    },
                    if int_of(row_value, "entry_heal") > 0 {
                        format!(" · heals {} on entry", int_of(row_value, "entry_heal"))
                    } else {
                        String::new()
                    },
                ),
                if selected { "Testing" } else { "Test" },
                selected,
                move |studio: &mut Studio| studio.world_test_set("status", &pick),
            ));
            continue;
        }
        let key = |field: &str| format!("world.climates.{id}.{field}");
        let numeric = |field: &'static str, label: &str, range: std::ops::RangeInclusive<i64>| {
            let id = id.clone();
            pickers::number(
                k,
                s,
                &key(field),
                label,
                int_of(row_value, field),
                range,
                move |s, value| {
                    s.world_row_set("climates", &id, field, json!(value));
                },
            )
        };
        let weather = row_value
            .get("weather")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let toggle_id = id.clone();
        let remove_id = id.clone();
        let label_id = id.clone();
        card = card.child(
            pickers::card(k, &row_label(row_value, id), &format!("world-climate-{id}"))
                .child(pickers::text_line(
                    k,
                    s,
                    &key("label"),
                    "Name",
                    move |s, value| {
                        s.world_row_set("climates", &label_id, "label", json!(value.trim()));
                    },
                ))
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
                .child(
                    row()
                        .w_full()
                        .gap(8.0)
                        .child(
                            Button::new(if s.world_test().0 == *id {
                                "Testing"
                            } else {
                                "Test this climate"
                            })
                            .variant(ButtonVariant::Outline)
                            .on_press({
                                let pick = id.clone();
                                move |studio: &mut Studio| studio.world_test_set("status", &pick)
                            })
                            .build(k)
                            .key(format!("world-climate-test-{id}")),
                        )
                        .child(remove_button(
                            k,
                            format!("world-climate-remove-{id}"),
                            move |s| s.world_row_remove("climates", &remove_id),
                        )),
                ),
        );
    }
    if !read_only {
        card = card.child(pickers::add_row(
            k,
            s,
            "world.add.climates",
            "Add a climate",
            |s, name| {
                s.world_row_add("climates", &name);
                s.world_seed_label_drafts();
            },
        ));
    }
    let (status, _, _) = s.world_test();
    card.child(climate_uses(s, k, world, &status))
}

fn statuses(s: &Studio, k: &Kit, read_only: bool) -> El {
    let mut page = col().w_full().min_w(0.0).gap(14.0);
    if let Some(rules) = condition_rules(s, k) {
        page = page.child(rules);
    }
    page.child(string_section(
        s,
        k,
        "statuses",
        "Conditions",
        "Named conditions a play, a beat or a weak point can put on someone. Every status dropdown in the builder offers these.",
        "Add a condition",
        read_only,
    ))
}

fn places_author(s: &Studio, k: &Kit) -> El {
    let mut card = section(
        k,
        "Places",
        "Rooms this ruleset can put a scene in. A connection is how you leave one for another.",
        "world-places",
    );
    if s.blank_authoring() {
        card = card.child(
            shell::prose(
                k,
                "Places are stored on this book. Condition records, clock instances, and lookup tables are not fields on the book. Status names, clock types, and clock ops are vocabularies and are not those records.",
            )
            .key("world-model-gap"),
        );
    }
    let world = s.world_view();
    let climates: Vec<(String, String)> = world
        .get("climates")
        .and_then(Value::as_object)
        .map(|map| {
            let mut rows: Vec<(String, String)> = map
                .iter()
                .map(|(id, row)| {
                    let label = row
                        .get("label")
                        .and_then(Value::as_str)
                        .filter(|text| !text.is_empty())
                        .unwrap_or(id);
                    (id.clone(), label.to_string())
                })
                .collect();
            rows.sort();
            rows
        })
        .unwrap_or_default();
    let place_ids: Vec<String> = world
        .get("places")
        .and_then(Value::as_object)
        .map(|map| {
            let mut ids: Vec<String> = map.keys().cloned().collect();
            ids.sort();
            ids
        })
        .unwrap_or_default();
    if let Some(map) = world.get("places").and_then(Value::as_object) {
        let mut ids: Vec<&String> = map.keys().collect();
        ids.sort();
        for id in ids {
            let place = &map[id];
            let name = place
                .get("name")
                .and_then(Value::as_str)
                .filter(|name| !name.is_empty())
                .unwrap_or(id);
            let climate = place.get("climate").and_then(Value::as_str).unwrap_or("");
            let to = place
                .pointer("/connections/0/to")
                .and_then(Value::as_str)
                .unwrap_or("");
            let note = if to.is_empty() {
                format!("Climate {climate}")
            } else {
                format!("Climate {climate} · to {to}")
            };
            card = card.child(
                shell::prose(k, &format!("{name} · {note}")).key(format!("world-authored-{id}")),
            );
            if s.blank_authoring() {
                let place = id.clone();
                card = card.child(pickers::text_line(
                    k,
                    s,
                    &format!("world.places.{id}.name"),
                    "Name",
                    move |studio, value| {
                        let next = value.trim();
                        if !next.is_empty() {
                            studio.world_row_set("places", &place, "name", json!(next));
                        }
                    },
                ));
                if climates.is_empty() {
                    card = card.child(
                        shell::prose(k, "Add a climate before this place can use one.")
                            .key(format!("world-place-{id}-needs-climate")),
                    );
                } else {
                    let mut choices = row().w_full().gap(6.0).flex_wrap();
                    for (climate_id, label) in &climates {
                        let on = climate == climate_id;
                        let place = id.clone();
                        let picked = climate_id.clone();
                        choices = choices.child(
                            Button::new(label.clone())
                                .variant(if on {
                                    ButtonVariant::Submit
                                } else {
                                    ButtonVariant::Outline
                                })
                                .on_press(move |studio: &mut Studio| {
                                    studio.world_row_set(
                                        "places",
                                        &place,
                                        "climate",
                                        json!(picked),
                                    );
                                })
                                .build(k)
                                .key(format!("world-place-{id}-climate-{climate_id}")),
                        );
                    }
                    card = card.child(choices);
                }
                let others: Vec<&String> = place_ids
                    .iter()
                    .filter(|other| other.as_str() != id)
                    .collect();
                if !others.is_empty() {
                    let mut links = row().w_full().gap(6.0).flex_wrap();
                    for other in others {
                        let on = to == other.as_str();
                        let place = id.clone();
                        let dest = other.clone();
                        links = links.child(
                            Button::new(format!("To {other}"))
                                .variant(if on {
                                    ButtonVariant::Submit
                                } else {
                                    ButtonVariant::Outline
                                })
                                .on_press(move |studio: &mut Studio| {
                                    studio.set_world_place_link(&place, &dest)
                                })
                                .build(k)
                                .key(format!("world-place-{id}-to-{other}")),
                        );
                    }
                    card = card.child(links);
                }
            }
        }
    }
    card.child(
        Button::new("Add a place")
            .variant(ButtonVariant::Outline)
            .on_press(|studio: &mut Studio| studio.add_world_place())
            .build(k)
            .key("world-add-place"),
    )
}

fn condition_rules(s: &Studio, k: &Kit) -> Option<El> {
    let mut names = s.world_list("statuses");
    if let Some(map) = s.world_view().get("conditions").and_then(Value::as_object) {
        for id in map.keys() {
            if !names.iter().any(|have| have == id) {
                names.push(id.clone());
            }
        }
    }
    let mut list = col()
        .key("world-condition-rules")
        .w_full()
        .min_w(0.0)
        .gap(6.0);
    let mut shown = false;
    for name in names {
        for (id, label) in s.world_rules_for(&name) {
            shown = true;
            let open = id.clone();
            list = list.child(
                shell::prose(k, &format!("{label} applies {name}"))
                    .key(format!("world-condition-{name}-{open}")),
            );
        }
    }
    shown.then_some(list)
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
    card = card.child(pickers::removable_chips(
        k,
        &format!("world-{key}-chip"),
        &items,
        move |s, at| s.world_list_remove(key, at),
    ));
    card.child(pickers::add_row(
        k,
        s,
        &format!("world.add.{key}"),
        add_label,
        move |s, value| s.world_list_add(key, &value),
    ))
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
    card = card.child(pickers::removable_chips(
        k,
        "world-unlock-chip",
        &items,
        |s, at| s.world_list_remove("unlock_triggers", at),
    ));
    let options: Vec<(String, String)> = UNLOCK_VERBS
        .iter()
        .filter(|(id, _)| !items.iter().any(|have| have == id))
        .map(|(id, label)| ((*id).to_string(), (*label).to_string()))
        .collect();
    if options.is_empty() {
        return card;
    }
    card.child(pickers::select(
        k,
        layer,
        s,
        "world-unlock-add",
        "Add a moment",
        &options,
        "",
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
    let Some(map) = world.get(key).and_then(Value::as_object) else {
        return card;
    };
    let options: Vec<(String, String)> = PARAMS
        .iter()
        .map(|(id, label)| ((*id).to_string(), (*label).to_string()))
        .collect();
    for (id, row_value) in map {
        let params: Vec<String> = row_value
            .get("params")
            .and_then(Value::as_array)
            .map(|rows| {
                rows.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            })
            .unwrap_or_default();
        if read_only {
            let asks = if params.is_empty() {
                "asks for nothing".to_string()
            } else {
                format!("asks for {}", params.join(", "))
            };
            card = card.child(shell::prose(
                k,
                &format!("{} · {asks}", row_label(row_value, id)),
            ));
            continue;
        }
        let locked = built_in.contains(&id.as_str());
        let label_id = id.clone();
        let toggle_id = id.clone();
        let mut entry = pickers::card(
            k,
            &format!(
                "{}{}",
                row_label(row_value, id),
                if locked { " · built in" } else { "" }
            ),
            &format!("world-{key}-{id}"),
        )
        .child(pickers::text_line(
            k,
            s,
            &format!("world.{key}.{id}.label"),
            "Name",
            move |s, value| {
                s.world_row_set(key, &label_id, "label", json!(value.trim()));
            },
        ))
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
            entry = entry.child(remove_button(
                k,
                format!("world-{key}-remove-{id}"),
                move |s| s.world_row_remove(key, &remove_id),
            ));
        }
        card = card.child(entry);
    }
    if !read_only {
        card = card.child(pickers::add_row(
            k,
            s,
            &format!("world.add.{key}"),
            add_label,
            move |s, name| {
                s.world_row_add(key, &name);
                s.world_seed_label_drafts();
            },
        ));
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
    let Some(map) = world.get("clock_types").and_then(Value::as_object) else {
        return card;
    };
    let kinds: Vec<(String, String)> = world
        .get("trigger_kinds")
        .and_then(Value::as_object)
        .map(|kinds| {
            kinds
                .iter()
                .map(|(id, row)| (id.clone(), row_label(row, id)))
                .collect()
        })
        .unwrap_or_default();
    let attach_options: Vec<(String, String)> = ATTACH
        .iter()
        .map(|(id, label)| ((*id).to_string(), (*label).to_string()))
        .collect();
    for (id, row_value) in map {
        let attach: Vec<String> = row_value
            .get("attach")
            .and_then(Value::as_array)
            .map(|rows| {
                rows.iter()
                    .filter_map(|v| v.as_str().map(str::to_string))
                    .collect()
            })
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
                &format!(
                    "{} · on {} · starts on {}",
                    row_label(row_value, id),
                    attach.join(", "),
                    starts
                ),
            ));
            continue;
        }
        let locked = BUILT_IN_CLOCK_TYPES.contains(&id.as_str());
        let label_id = id.clone();
        let toggle_id = id.clone();
        let when_id = id.clone();
        let mut entry = pickers::card(
            k,
            &format!(
                "{}{}",
                row_label(row_value, id),
                if locked { " · built in" } else { "" }
            ),
            &format!("world-clock_types-{id}"),
        )
        .child(pickers::text_line(
            k,
            s,
            &format!("world.clock_types.{id}.label"),
            "Name",
            move |s, value| {
                s.world_row_set("clock_types", &label_id, "label", json!(value.trim()));
            },
        ))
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
            entry = entry.child(remove_button(
                k,
                format!("world-clock_types-remove-{id}"),
                move |s| s.world_row_remove("clock_types", &remove_id),
            ));
        }
        card = card.child(entry);
    }
    if !read_only {
        card = card.child(pickers::add_row(
            k,
            s,
            "world.add.clock_types",
            "Add a clock type",
            |s, name| {
                s.world_row_add("clock_types", &name);
                s.world_seed_label_drafts();
            },
        ));
    }
    card
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Cx, Env, Runtime, TextEdit};

    fn view(s: &Studio, _: &mut Cx<Studio>) -> El {
        let mut layer = Vec::new();
        workspace(s, &shell::paper_kit(), &mut layer)
    }

    #[test]
    fn a_climate_shows_the_place_and_the_rule_that_read_it() {
        let mut studio = Studio::sample();
        studio.show_my_rules();
        studio.draft_name = TextEdit::new("World Book");
        studio.write_ruleset();
        studio.show_world();
        studio.world_test_set("status", "fog");
        studio.set_mechanic(
            "procedures",
            serde_json::json!({
                "version": 1,
                "procedures": [{
                    "id": "search",
                    "label": "Search",
                    "steps": [
                        {"op": "set", "name": "total", "value": {"ref": "resource.fog"}},
                        {"op": "condition", "id": "Bleeding", "target": "self"}
                    ]
                }]
            }),
        );
        let env = Env {
            system_dark: true,
            scale: 1.0,
        };
        let mut rt = Runtime::new(studio, view, (900.0, 2200.0), env);
        rt.frame(0.0);
        let click = |rt: &mut Runtime<Studio>, key: &str| {
            let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(1.0 / 60.0);
        };
        click(&mut rt, "world-add-place");
        click(&mut rt, "world-add-place");
        assert!(
            rt.find("world-place-room").is_some(),
            "the room that sits in fog is listed"
        );
        assert!(
            rt.find("world-rule-search").is_some(),
            "the rule that reads fog is listed"
        );
        let book = rt
            .state
            .books
            .iter()
            .find(|book| book.id == "world-book")
            .expect("world book");
        assert_eq!(book.world["places"]["room"]["connections"][0]["to"], "hall");
        click(&mut rt, "world-family-statuses");
        assert!(
            rt.find("world-condition-Bleeding-search").is_some(),
            "the rule that applies the condition is listed"
        );
    }
}
