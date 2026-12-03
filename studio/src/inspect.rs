//! The scenario inspector. Each entity keeps the fields the original editor writes.

use rune::{El, FileDialogOptions, SurfaceFit, Tx, col, el, row, text};
use rune_kit::{Button, ButtonVariant, Field, Kit, Select, SelectAppearance, Slider, TextArea, TextInput};

use crate::model::{Selection, Studio};
use crate::shell;

pub fn column(s: &Studio, k: &Kit, layer: &mut Vec<El>) -> El {
    let mut column = col()
        .key("board-inspector")
        .w_full()
        .padding(16.0)
        .gap(12.0);
    match &s.selection {
        Selection::Place(id) => {
            let id = id.clone();
            column = column
                .child(shell::stack_title(k, "Place"))
                .child(shell::kicker(k, &id))
                .child(line(k, s, "Name", "name"))
                .child(area(k, s, "Description", "description"))
                .child(audio_field(k, s, layer, "Ambience", "ambience", "ambience_gain", 1.0))
                .child(bed_triggers(s, k, layer, "ambience"))
                .child(layers(s, k, layer))
                .child(audio_field(k, s, layer, "Music", "music", "music_gain", 1.0))
                .child(choices(
                    k,
                    s,
                    "Walking surface",
                    "surface",
                    &[
                        ("", "None"),
                        ("wood", "Wood"),
                        ("stone", "Stone"),
                        ("gravel", "Gravel"),
                        ("leaves", "Leaves"),
                        ("mud", "Mud"),
                    ],
                ))
                .child(line(k, s, "Environment", "climate"))
                .child(clock(s, k))
                .child(area(k, s, "Environment shifts (JSON)", "environment"))
                .child(shell::prose(
                    k,
                    "Ambience and music loop here and crossfade on a move. The walking surface plays footsteps from this scenario's audio folder.",
                ));
            column = doors(column, s, k, &id);
        }
        Selection::Feature { place, id } => {
            column = column
                .child(shell::stack_title(k, "In this place"))
                .child(shell::kicker(k, &format!("{place} · {id}")))
                .child(line(k, s, "Name", "name"))
                .child(area(k, s, "What a look shows", "text"))
                .child(line(k, s, "Words", "words"))
                .child(flag(k, s, "Hidden until they look", "hidden"))
                .child(shell::kicker(k, "Check"))
                .child(line(k, s, "Ability", "ability"))
                .child(line(k, s, "Tag", "tag"))
                .child(line(k, s, "DC", "dc"))
                .child(line(k, s, "Partial width", "partial"))
                .child(shell::kicker(k, "Outcome prose"))
                .child(area(k, s, "Fail", "prose.fail"))
                .child(area(k, s, "Partial", "prose.partial"))
                .child(area(k, s, "Open", "prose.open"))
                .child(shell::kicker(k, "Outcome sounds"))
                .child(sounds(
                    k,
                    s,
                    layer,
                    &[("fail", "Fail"), ("partial", "Partial"), ("open", "Open")],
                ));
        }
        Selection::Person(id) => {
            column = column
                .child(shell::stack_title(k, "Person"))
                .child(shell::kicker(k, id))
                .child(line(k, s, "Name", "name"))
                .child(place_choice(k, s, "Location", "place"))
                .child(line(k, s, "Portrait", "portrait"))
                .child(area(k, s, "Personality", "personality"))
                .child(area(k, s, "What they want", "motivations"))
                .child(area(k, s, "What they know", "knowledge"))
                .child(area(k, s, "Relationships", "relationships"))
                .child(line(k, s, "Reacts to secrets", "reacts"))
                .child(shell::kicker(k, "Lines"))
                .child(line(k, s, "plea_dc", "plea_dc"))
                .child(line(k, s, "knife_dc", "knife_dc"))
                .child(lines(s, k))
                .child(shell::kicker(k, "Sounds for lines"))
                .child(line_sounds(k, s, layer));
        }
        Selection::Item(id) => {
            column = column
                .child(shell::stack_title(k, "Item"))
                .child(shell::kicker(k, id))
                .child(line(k, s, "Name", "name"))
                .child(choices(
                    k,
                    s,
                    "Kind",
                    "kind",
                    &[
                        ("weapon", "Weapon"),
                        ("tool", "Tool"),
                        ("document", "Document"),
                        ("clue", "Clue"),
                        ("collectable", "Collectable"),
                        ("armor", "Armor"),
                        ("consumable", "Consumable"),
                        ("generic", "Generic"),
                    ],
                ))
                .child(place_choice(k, s, "Location", "at"))
                .child(feature_choice(k, s))
                .child(flag(k, s, "Tucked away until they look", "tucked"))
                .child(area(k, s, "When they can take it", "found"))
                .child(area(k, s, "What it says", "text"))
                .child(area(k, s, "Journal line", "journal"))
                .child(line(k, s, "Ways it teaches", "discovers"))
                .child(area(k, s, "Effect (JSON)", "effect"))
                .child(area(k, s, "Abilities (JSON)", "abilities"))
                .child(shell::kicker(k, "Sounds"))
                .child(sounds(k, s, layer, &[("read", "Read"), ("take", "Take")]));
        }
        Selection::Threat(id) => {
            column = column
                .child(shell::stack_title(k, "Threat"))
                .child(shell::kicker(k, id))
                .child(line(k, s, "Name", "name"))
                .child(place_choice(k, s, "Where", "place"))
                .child(area(k, s, "What brings it on", "trigger"))
                .child(area(k, s, "Note", "note"))
                .child(area(k, s, "Enemies (JSON)", "enemies"))
                .child(area(k, s, "Reward (JSON)", "reward"))
                .child(shell::prose(
                    k,
                    "Each enemy carries a name, hp, ac, to_hit, damage, and resist. A threat stays off the phone until the scene wakes it.",
                ));
        }
        Selection::Fact(id) => {
            column = column
                .child(shell::stack_title(k, "Fact"))
                .child(shell::kicker(k, id))
                .child(flag(k, s, "GM only", "gm"))
                .child(line(k, s, "Known by", "known"))
                .child(area(k, s, "Text", "text"));
        }
        Selection::Aim(_) => {
            column = column
                .child(shell::stack_title(k, "Aim"))
                .child(line(k, s, "Name", "name"))
                .child(area(k, s, "Description", "description"))
                .child(choices(
                    k,
                    s,
                    "Shown",
                    "when",
                    &[
                        ("start", "From the start"),
                        ("noticed", "After they notice something"),
                    ],
                ));
        }
        Selection::Sheet(id) => {
            column = column
                .child(shell::stack_title(k, "Character"))
                .child(shell::kicker(k, id))
                .child(line(k, s, "Name", "name"))
                .child(sheet_fields(s, k));
        }
        Selection::Scenario(id) => {
            column = column
                .child(shell::stack_title(k, "Scenario"))
                .child(shell::kicker(k, id))
                .child(scenario_fields(s, k, layer));
        }
        _ => {
            if s.open_scenario().is_some() {
                column = column
                    .child(shell::stack_title(k, "Scenario"))
                    .child(scenario_fields(s, k, layer));
            } else {
                column = column.child(shell::prose(
                    k,
                    "Select a place, a person, an item, a threat, or a sheet.",
                ));
            }
        }
    }
    if matches!(s.selection, Selection::Place(_) | Selection::Feature { .. } |
        Selection::Person(_) | Selection::Item(_) | Selection::Threat(_) |
        Selection::Sheet(_) | Selection::Fact(_) | Selection::Aim(_)) {
        column = column
            .child(row().gap(6.0)
                .child(Button::new("Move up").variant(ButtonVariant::Outline)
                    .on_press(|s: &mut Studio| s.edit_entity_order(Some(-1))).build(k).key("board-row-up"))
                .child(Button::new("Move down").variant(ButtonVariant::Outline)
                    .on_press(|s: &mut Studio| s.edit_entity_order(Some(1))).build(k).key("board-row-down")))
            .child(Button::new("Remove from draft").variant(ButtonVariant::Outline)
                .on_press(|s: &mut Studio| s.edit_entity_order(None)).build(k).key("board-row-remove"));
    }
    column.child(shell::prose(k, &s.status))
}

fn scenario_fields(s: &Studio, k: &Kit, layer: &mut Vec<El>) -> El {
    col()
        .w_full()
        .gap(12.0)
        .child(line(k, s, "Title", "name"))
        .child(scenario_art(s, k, layer))
        .child(area(k, s, "Description", "description"))
        .child(scenario_ruleset(s, k, layer))
        .child(place_choice(k, s, "Starting place", "starting"))
        .child(area(k, s, "Opening, read aloud", "setup"))
        .child(area(k, s, "Narration voice", "voice"))
}

fn scenario_ruleset(s: &Studio, k: &Kit, layer: &mut Vec<El>) -> El {
    let Some(scene) = s.open_scenario() else {
        return col();
    };
    const MENU: &str = "pick-scenario-ruleset";
    let scene_id = scene.id.clone();
    let current = &scene.ruleset;
    let choices: Vec<_> = s.books.iter()
        .filter(|book| book.runs && !s.book_archived(&book.id))
        .map(|book| (format!("{} · {}", book.name, book.id), book.id.clone()))
        .collect();
    let shown = choices.iter().find(|(_, id)| id == current)
        .map_or_else(|| {
            if current.is_empty() { "No ruleset".into() } else { current.clone() }
        }, |(label, _)| label.clone());
    let options: Vec<_> = choices.iter().map(|(label, _)| label.clone()).collect();
    let column = col().w_full().gap(6.0).child(shell::kicker(k, "Ruleset"));
    if options.is_empty() {
        return column
            .child(shell::prose(k, &shown))
            .child(shell::prose(k, "No runnable rulesets on the shelf."));
    }
    column
        .child(Select::new(MENU, &options)
            .appearance(SelectAppearance::Field)
            .fill()
            .label("Ruleset")
            .current(Some(&shown))
            .open(s.audio_menu == MENU)
            .on_toggle(|s: &mut Studio| {
                if s.audio_menu == MENU { s.audio_menu.clear(); }
                else { s.audio_menu = MENU.into(); }
            })
            .on_close(|s: &mut Studio| {
                if s.audio_menu == MENU { s.audio_menu.clear(); }
            })
            .on_choose(move |s: &mut Studio, value: &str, _| {
                s.audio_menu.clear();
                let Some((_, id)) = choices.iter().find(|(label, _)| label == value) else { return; };
                if s.scenario.as_deref() != Some(&scene_id)
                    || !s.books.iter().any(|book| book.id == *id && book.runs)
                    || s.book_archived(id)
                {
                    return;
                }
                if let Some(scene) = s.scenarios.iter_mut().find(|scene| scene.id == scene_id) {
                    if scene.ruleset != *id {
                        scene.ruleset.clone_from(id);
                        s.dirty = true;
                        s.status = "Ruleset changed in the draft. Save to use it in a new campaign.".into();
                    }
                }
            })
            .build(k, layer))
        .child(shell::prose(k, "A new campaign uses the saved ruleset. An existing campaign keeps its rules."))
}

fn scenario_art(s: &Studio, k: &Kit, layer: &mut Vec<El>) -> El {
    let choices = library_art(s);
    let current = s
        .drafts
        .get("art")
        .map(|edit| edit.text.clone())
        .unwrap_or_default();
    let shown = choices
        .iter()
        .find(|(_, stored)| stored == &current)
        .map(|(label, _)| label.clone())
        .unwrap_or_else(|| "No art".to_string());
    let options: Vec<String> = choices.iter().map(|(label, _)| label.clone()).collect();
    let pick = choices.clone();
    let open = s.audio_menu == "pick-art";
    col()
        .w_full()
        .gap(6.0)
        .child(shell::kicker(k, "Scenario Art"))
        .child(shell::prose(k, "A picture from the asset library."))
        .child(
            Select::new("pick-art", &options)
                .appearance(SelectAppearance::Field)
                .fill()
                .label("Scenario Art")
                .placeholder("No art")
                .current(Some(shown.as_str()))
                .open(open)
                .on_toggle(|s: &mut Studio| {
                    if s.audio_menu == "pick-art" {
                        s.audio_menu.clear();
                    } else {
                        s.audio_menu = "pick-art".into();
                    }
                })
                .on_close(|s: &mut Studio| {
                    if s.audio_menu == "pick-art" {
                        s.audio_menu.clear();
                    }
                })
                .on_choose(move |s: &mut Studio, value: &str, _| {
                    let next = pick
                        .iter()
                        .find(|(label, _)| label == value)
                        .map(|(_, stored)| stored.clone())
                        .unwrap_or_default();
                    s.audio_menu.clear();
                    s.set_draft("art", &next);
                })
                .build(k, layer),
        )
        .child(art_plate(s))
}

fn library_art(s: &Studio) -> Vec<(String, String)> {
    let mut choices = vec![("No art".to_string(), String::new())];
    let mut labels = vec!["No art".to_string()];
    for file in crate::assets::on_machine(&s.scenarios) {
        if !file.portrait {
            continue;
        }
        let stored = format!("{}|{}", file.file, file.name);
        let mut label = format!("{} · {}", file.name, file.scenario);
        if labels.iter().any(|row| row == &label) {
            label = format!("{label} · {}", file.file);
        }
        labels.push(label.clone());
        choices.push((label, stored));
    }
    let current = s
        .drafts
        .get("art")
        .map(|edit| edit.text.clone())
        .unwrap_or_default();
    if !current.is_empty() && choices.iter().all(|(_, stored)| stored != &current) {
        choices.push((current.clone(), current));
    }
    choices
}

fn art_plate(s: &Studio) -> El {
    let pixels = chosen_art(s).and_then(|(file, name)| {
        let path = crate::audio::portraits(&file)?.join(name);
        if path.is_file() {
            crate::pictures::open(&path)
        } else {
            None
        }
    });
    let mut plate = el()
        .key("scenario-art-plate")
        .w(160.0)
        .h(234.0)
        .radius(2.0)
        .fill(shell::color("#1a1816"))
        .border(1.0, shell::color("#3a342c"))
        .clip_soft(0.0);
    if let Some(pixels) = pixels.as_ref() {
        plate = plate.child(
            el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .pixels_fit(pixels, SurfaceFit::Fill),
        );
    }
    plate
}

fn chosen_art(s: &Studio) -> Option<(String, String)> {
    let value = s.drafts.get("art")?.text.clone();
    if value.is_empty() {
        return None;
    }
    if let Some((file, name)) = value.split_once('|') {
        if !file.is_empty() && !name.is_empty() && !name.contains('/') && !name.contains('\\') {
            return Some((file.to_string(), name.to_string()));
        }
    }
    let file = s.open_scenario()?.file.clone();
    if file.is_empty() || value.contains('|') || value.contains('/') || value.contains('\\') {
        return None;
    }
    Some((file, value))
}

fn bed_triggers(s: &Studio, k: &Kit, overlay: &mut Vec<El>, bed: &str) -> El {
    let count = bed_len(s, bed);
    let add_bed = bed.to_string();
    let mut column = col()
        .w_full()
        .gap(8.0)
        .child(shell::kicker(k, "Triggers"))
        .child(shell::prose(
            k,
            "This bed turns on or off when an event happens. Choose fade in, fade out, or instant.",
        ))
        .child(
            Button::new("Add trigger")
                .variant(ButtonVariant::Outline)
                .on_press(move |s: &mut Studio| s.add_bed_trigger(&add_bed))
                .build(k)
                .key(format!("add-trigger-{bed}")),
        );
    for index in 0..count {
        let prefix = if bed == "ambience" {
            format!("ambience.trigger.{index}")
        } else {
            format!("{bed}.trigger.{index}")
        };
        let remove_bed = bed.to_string();
        column = column.child(
            col()
                .w_full()
                .gap(6.0)
                .child(event_select(k, s, overlay, &format!("{prefix}.event")))
                .child(choices_owned(
                    k,
                    s,
                    "Turn the bed",
                    format!("{prefix}.state"),
                    &[("on", "On"), ("off", "Off")],
                ))
                .child(choices_owned(
                    k,
                    s,
                    "Fade",
                    format!("{prefix}.fade"),
                    &[
                        ("in", "Fade in"),
                        ("out", "Fade out"),
                        ("instant", "Instant"),
                    ],
                ))
                .child(
                    Button::new("Remove trigger")
                        .variant(ButtonVariant::Ghost)
                        .on_press(move |s: &mut Studio| s.remove_bed_trigger(&remove_bed, index))
                        .build(k)
                        .key(format!("remove-trigger-{bed}-{index}")),
                ),
        );
    }
    column
}

fn bed_len(s: &Studio, bed: &str) -> usize {
    let Some(place) = s.open_scenario().and_then(|scene| match &s.selection {
        Selection::Place(id) => scene.places.iter().find(|place| place.id == *id),
        _ => None,
    }) else {
        return 0;
    };
    if bed == "ambience" {
        return place.ambience_triggers.len();
    }
    let Some(index) = bed
        .strip_prefix("layer.")
        .and_then(|rest| rest.parse::<usize>().ok())
    else {
        return 0;
    };
    place
        .layers
        .get(index)
        .map(|layer| layer.triggers.len())
        .unwrap_or(0)
}

fn event_select(k: &Kit, s: &Studio, overlay: &mut Vec<El>, draft_key: &str) -> El {
    let current = s
        .drafts
        .get(draft_key)
        .map(|edit| edit.text.clone())
        .unwrap_or_default();
    let mut events = s
        .open_scenario()
        .map(crate::model::scenario_events)
        .unwrap_or_default();
    if !current.is_empty() && !events.iter().any(|(id, _)| id == &current) {
        events.push((current.clone(), current.clone()));
    }
    let shown = events
        .iter()
        .find(|(id, _)| id == &current)
        .map(|(_, label)| label.clone())
        .unwrap_or_else(|| "Choose an event".to_string());
    let mut options = vec!["Choose an event".to_string()];
    for (_, label) in &events {
        if !options.iter().any(|row| row == label) {
            options.push(label.clone());
        }
    }
    let menu = format!("pick-{draft_key}");
    let open = s.audio_menu == menu;
    let toggle_key = menu.clone();
    let close_key = menu.clone();
    let choose_key = draft_key.to_string();
    col()
        .w_full()
        .gap(6.0)
        .child(
            Select::new(&menu, &options)
                .appearance(SelectAppearance::Field)
                .fill()
                .label("Event")
                .placeholder("Choose an event")
                .current(Some(shown.as_str()))
                .open(open)
                .on_toggle(move |s: &mut Studio| {
                    if s.audio_menu == toggle_key {
                        s.audio_menu.clear();
                    } else {
                        s.audio_menu = toggle_key.clone();
                    }
                })
                .on_close(move |s: &mut Studio| {
                    if s.audio_menu == close_key {
                        s.audio_menu.clear();
                    }
                })
                .on_choose(move |s: &mut Studio, value: &str, _| {
                    let next = if value == "Choose an event" {
                        String::new()
                    } else {
                        events
                            .iter()
                            .find(|(_, label)| label == value)
                            .map(|(id, _)| id.clone())
                            .unwrap_or_default()
                    };
                    s.audio_menu.clear();
                    s.set_draft(&choose_key, &next);
                })
                .build(k, overlay),
        )
}

fn layers(s: &Studio, k: &Kit, layer: &mut Vec<El>) -> El {
    let count = s
        .open_scenario()
        .and_then(|scene| match &s.selection {
            Selection::Place(id) => scene.places.iter().find(|place| place.id == *id),
            _ => None,
        })
        .map(|place| place.layers.len())
        .unwrap_or(0);
    let mut column = col()
        .w_full()
        .gap(8.0)
        .child(shell::kicker(k, "Ambience layers"))
        .child(
            Button::new("Add layer")
                .variant(ButtonVariant::Outline)
                .on_press(|s: &mut Studio| s.add_layer())
                .build(k)
                .key("add-layer"),
        );
    for index in 0..count {
        column = column.child(
            col()
                .w_full()
                .gap(6.0)
                .child(audio_field(
                    k,
                    s,
                    layer,
                    &format!("Layer {}", index + 1),
                    &format!("layer.{index}.file"),
                    &format!("layer.{index}.gain"),
                    0.32,
                ))
                .child(bed_triggers(s, k, layer, &format!("layer.{index}")))
                .child(
                    Button::new("Remove layer")
                        .variant(ButtonVariant::Ghost)
                        .on_press(move |s: &mut Studio| s.remove_layer(index))
                        .build(k)
                        .key(format!("remove-layer-{index}")),
                ),
        );
    }
    column
}

fn clock(s: &Studio, k: &Kit) -> El {
    let count = s
        .open_scenario()
        .and_then(|scene| match &s.selection {
            Selection::Place(id) => scene.places.iter().find(|place| place.id == *id),
            _ => None,
        })
        .map(|place| place.clock.len())
        .unwrap_or(0);
    let mut column = col()
        .w_full()
        .gap(8.0)
        .child(shell::kicker(k, "Place clock"))
        .child(shell::prose(
            k,
            "Fires after counted player rounds here. Do: note, cast_off, close_in, draw.",
        ))
        .child(
            Button::new("Add beat")
                .variant(ButtonVariant::Outline)
                .on_press(|s: &mut Studio| s.add_clock())
                .build(k)
                .key("add-clock"),
        );
    for index in 0..count {
        column = column.child(
            col()
                .w_full()
                .gap(6.0)
                .child(line_owned(
                    k,
                    s,
                    "After round",
                    format!("clock.{index}.after"),
                ))
                .child(choices_owned(
                    k,
                    s,
                    "Do",
                    format!("clock.{index}.verb"),
                    &[
                        ("note", "Note"),
                        ("cast_off", "Cast off"),
                        ("close_in", "Close in"),
                        ("draw", "Draw"),
                    ],
                ))
                .child(line_owned(
                    k,
                    s,
                    "Encounter",
                    format!("clock.{index}.encounter"),
                ))
                .child(area_owned(k, s, "Text", format!("clock.{index}.text")))
                .child(
                    Button::new("Remove beat")
                        .variant(ButtonVariant::Ghost)
                        .on_press(move |s: &mut Studio| s.remove_clock(index))
                        .build(k)
                        .key(format!("remove-clock-{index}")),
                ),
        );
    }
    column
}

fn lines(s: &Studio, k: &Kit) -> El {
    let keys: Vec<String> = s
        .drafts
        .keys()
        .filter_map(|key| key.strip_prefix("line.").map(str::to_string))
        .collect();
    let mut ordered = crate::model::NPC_LINES
        .iter()
        .map(|key| (*key).to_string())
        .collect::<Vec<_>>();
    for key in keys {
        if !ordered.iter().any(|row| row == &key) {
            ordered.push(key);
        }
    }
    let mut column = col().w_full().gap(8.0);
    for key in ordered {
        column = column.child(area_owned(k, s, &key, format!("line.{key}")));
    }
    column
}

fn sheet_fields(s: &Studio, k: &Kit) -> El {
    let Some(sheet) = s.open_scenario().and_then(|scene| match &s.selection {
        Selection::Sheet(id) => scene.sheets.iter().find(|sheet| sheet.id == *id),
        _ => None,
    }) else {
        return col();
    };
    let fields: Vec<(String, bool)> = sheet
        .fields
        .iter()
        .map(|field| (field.key.clone(), field.long))
        .collect();
    let mut column = col().w_full().gap(8.0);
    for (key, long) in fields {
        let label = key.replace('_', " ");
        let draft = format!("sheet.{key}");
        column = if long {
            column.child(area_owned(k, s, &label, draft))
        } else {
            column.child(line_owned(k, s, &label, draft))
        };
    }
    column
}

fn sounds(k: &Kit, s: &Studio, layer: &mut Vec<El>, rows: &[(&str, &str)]) -> El {
    let mut column = col().w_full().gap(8.0);
    for (key, label) in rows {
        column = column.child(audio_field(
            k,
            s,
            layer,
            &format!("{label} sound"),
            &format!("sound.{key}"),
            &format!("gain.{key}"),
            0.7,
        ));
    }
    column
}

fn line_sounds(k: &Kit, s: &Studio, layer: &mut Vec<El>) -> El {
    let mut column = col().w_full().gap(8.0);
    for key in crate::model::NPC_LINES {
        column = column.child(audio_field(
            k,
            s,
            layer,
            key,
            &format!("sound.{key}"),
            &format!("gain.{key}"),
            0.7,
        ));
    }
    column
}

fn audio_field(
    k: &Kit,
    s: &Studio,
    layer: &mut Vec<El>,
    label: &str,
    file_key: &str,
    gain_key: &str,
    fallback: f32,
) -> El {
    let current = s
        .drafts
        .get(file_key)
        .map(|edit| edit.text.clone())
        .unwrap_or_default();
    let mut options = vec!["Silence".to_string()];
    for name in s.audio_names() {
        if name != "Silence" {
            options.push(name);
        }
    }
    if !current.is_empty() && !options.iter().any(|name| name == &current) {
        options.push(current.clone());
    }
    let shown = if current.is_empty() {
        "Silence".to_string()
    } else {
        current.clone()
    };
    let menu = format!("pick-{file_key}");
    let open = s.audio_menu == menu;
    let choose_key = file_key.to_string();
    let toggle_key = menu.clone();
    let close_key = menu.clone();
    let mut column = col()
        .w_full()
        .gap(6.0)
        .child(shell::kicker(k, label))
        .child(
            Select::new(&menu, &options)
                .appearance(SelectAppearance::Field)
                .fill()
                .label(label)
                .placeholder("Silence")
                .current(Some(shown.as_str()))
                .open(open)
                .on_toggle(move |s: &mut Studio| {
                    if s.audio_menu == toggle_key {
                        s.audio_menu.clear();
                    } else {
                        s.audio_menu = toggle_key.clone();
                    }
                })
                .on_close(move |s: &mut Studio| {
                    if s.audio_menu == close_key {
                        s.audio_menu.clear();
                    }
                })
                .on_choose(move |s: &mut Studio, value: &str, _| {
                    let next = if value == "Silence" { "" } else { value };
                    s.audio_menu.clear();
                    s.set_draft(&choose_key, next);
                })
                .build(k, layer),
        )
        .child(gain(k, s, gain_key, fallback));
    if !current.is_empty() {
        let play_name = current.clone();
        let owner = s
            .open_scenario()
            .map(|scene| scene.file.clone())
            .unwrap_or_default();
        let playing = s.playing_clip(&owner, &current);
        let label = if playing { "Stop" } else { "Play" };
        column = column.child(
            Button::new(label)
                .variant(ButtonVariant::Outline)
                .on_press(move |s: &mut Studio| s.play_loop(&play_name))
                .build(k)
                .key(format!("play-{file_key}")),
        );
    }
    let upload_key = file_key.to_string();
    column.child(
        Button::new("Upload a loop")
            .variant(ButtonVariant::Ghost)
            .on_press_tx(move |_s: &mut Studio, tx: &mut Tx| {
                let key = upload_key.clone();
                let options = FileDialogOptions {
                    title: "Upload a loop".into(),
                    ..Default::default()
                }
                .filter("Audio", &["mp3", "ogg", "wav", "m4a", "aac", "flac", "webm"]);
                tx.open_file(options, move |s: &mut Studio, result, _| {
                    if let Ok(Some(path)) = result {
                        s.store_loop(&key, path);
                    }
                });
            })
            .build(k)
            .key(format!("upload-{file_key}")),
    )
}

fn gain(k: &Kit, s: &Studio, key: &str, fallback: f32) -> El {
    let raw = s
        .drafts
        .get(key)
        .map(|edit| edit.text.clone())
        .unwrap_or_default();
    let value = raw.parse::<f32>().unwrap_or(fallback).clamp(0.0, crate::audio::GAIN_MAX);
    let write = key.to_string();
    Slider::new(format!("gain-slider-{key}"), value)
        .label("Gain")
        .range(0.0..=crate::audio::GAIN_MAX)
        .step(0.01)
        .width(220.0)
        .value_text(format!("{value:.2}"))
        .on_change(move |s: &mut Studio, value, done| {
            if done {
                s.set_draft(&write, &format!("{value:.2}"));
            }
        })
        .build(k)
}

fn doors(mut column: El, s: &Studio, k: &Kit, from: &str) -> El {
    let Some(scene) = s.open_scenario() else {
        return column;
    };
    let Some(place) = scene.places.iter().find(|place| place.id == from) else {
        return column;
    };
    let exits = place.exits.clone();
    let names: Vec<(String, String)> = scene
        .places
        .iter()
        .map(|place| (place.id.clone(), place.name.clone()))
        .collect();
    column = column.child(shell::kicker(k, "Doors"));
    for exit in &exits {
        let name = names
            .iter()
            .find(|(id, _)| id == exit)
            .map(|(_, name)| name.clone())
            .unwrap_or_else(|| exit.clone());
        let to = exit.clone();
        let from_id = from.to_string();
        column = column
            .child(shell::kicker(k, &format!("Door · {name}")))
            .child(flag_owned(k, s, "Locked", format!("door.{exit}.locked")))
            .child(line_owned(
                k,
                s,
                "Opens with",
                format!("door.{exit}.opens"),
            ))
            .child(
                Button::new(format!("Disconnect {name}"))
                    .variant(ButtonVariant::Ghost)
                    .on_press(move |s: &mut Studio| s.disconnect(&from_id, &to))
                    .build(k)
                    .key(format!("door-{from}-{exit}")),
            );
    }
    for (id, name) in &names {
        if id == from || exits.iter().any(|exit| exit == id) {
            continue;
        }
        let to = id.clone();
        let from_id = from.to_string();
        let label = name.clone();
        column = column.child(
            Button::new(format!("Connect {label}"))
                .variant(ButtonVariant::Outline)
                .on_press(move |s: &mut Studio| s.connect(&from_id, &to))
                .build(k)
                .key(format!("connect-{from}-{id}")),
        );
    }
    column
}

fn place_choice(k: &Kit, s: &Studio, label: &str, key: &'static str) -> El {
    let mut options = vec![("".to_string(), "None".to_string())];
    if let Some(scene) = s.open_scenario() {
        for place in &scene.places {
            options.push((place.id.clone(), place.name.clone()));
        }
    }
    let refs: Vec<(&str, &str)> = options
        .iter()
        .map(|(id, name)| (id.as_str(), name.as_str()))
        .collect();
    choices(k, s, label, key, &refs)
}

fn feature_choice(k: &Kit, s: &Studio) -> El {
    let at = s
        .drafts
        .get("at")
        .map(|edit| edit.text.clone())
        .unwrap_or_default();
    let mut options = vec![("".to_string(), "No place".to_string())];
    if let Some(place) = s
        .open_scenario()
        .and_then(|scene| scene.places.iter().find(|place| place.id == at))
    {
        for feature in &place.features {
            options.push((feature.id.clone(), feature.name.clone()));
        }
    }
    let refs: Vec<(&str, &str)> = options
        .iter()
        .map(|(id, name)| (id.as_str(), name.as_str()))
        .collect();
    choices(k, s, "Place", "feature", &refs)
}

fn choices(k: &Kit, s: &Studio, label: &str, key: &'static str, options: &[(&str, &str)]) -> El {
    let owned: Vec<(String, String)> = options
        .iter()
        .map(|(id, name)| ((*id).to_string(), (*name).to_string()))
        .collect();
    choices_owned(k, s, label, key.to_string(), &owned.iter().map(|(id, name)| (id.as_str(), name.as_str())).collect::<Vec<_>>())
}

fn choices_owned(k: &Kit, s: &Studio, label: &str, key: String, options: &[(&str, &str)]) -> El {
    let current = s
        .drafts
        .get(&key)
        .map(|edit| edit.text.clone())
        .unwrap_or_default();
    let mut column = col()
        .w_full()
        .gap(6.0)
        .child(shell::kicker(k, label));
    for (id, name) in options {
        let on = current == *id;
        let key = key.clone();
        let value = (*id).to_string();
        column = column.child(
            Button::new((*name).to_string())
                .variant(if on {
                    ButtonVariant::Submit
                } else {
                    ButtonVariant::Outline
                })
                .on_press(move |s: &mut Studio| s.set_draft(&key, &value))
                .build(k),
        );
    }
    column
}

fn flag(k: &Kit, s: &Studio, label: &str, key: &'static str) -> El {
    flag_owned(k, s, label, key.to_string())
}

fn flag_owned(k: &Kit, s: &Studio, label: &str, key: String) -> El {
    let on = s.drafts.get(&key).is_some_and(|edit| edit.text == "true");
    let next = if on { "false" } else { "true" };
    let shown = if on {
        format!("{label}: on")
    } else {
        format!("{label}: off")
    };
    Button::new(shown)
        .variant(if on {
            ButtonVariant::Submit
        } else {
            ButtonVariant::Outline
        })
        .on_press(move |s: &mut Studio| s.set_draft(&key, next))
        .build(k)
}

fn line(k: &Kit, s: &Studio, label: &str, key: &'static str) -> El {
    line_owned(k, s, label, key.to_string())
}

fn line_owned(k: &Kit, s: &Studio, label: &str, key: String) -> El {
    let Some(edit) = s.drafts.get(&key) else {
        return text(format!("{label} is missing")).font(k.ty.small);
    };
    let write = key.clone();
    Field::new()
        .label(label)
        .control(
            TextInput::new(edit)
                .label(label)
                .width(None)
                .on_edit(move |s: &mut Studio| s.draft_mut(&write))
                .on_change(move |s: &mut Studio, _| s.commit_selection())
                .build(k),
        )
        .build(k)
}

fn area(k: &Kit, s: &Studio, label: &str, key: &'static str) -> El {
    area_owned(k, s, label, key.to_string())
}

fn area_owned(k: &Kit, s: &Studio, label: &str, key: String) -> El {
    let Some(edit) = s.drafts.get(&key) else {
        return text(format!("{label} is missing")).font(k.ty.small);
    };
    let write = key.clone();
    Field::new()
        .label(label)
        .control(
            TextArea::new(edit)
                .label(label)
                .width(None)
                .rows(4)
                .on_edit(move |s: &mut Studio| s.draft_mut(&write))
                .on_change(move |s: &mut Studio, _| s.commit_selection())
                .build(k),
        )
        .build(k)
}
