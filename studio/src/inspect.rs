//! The scenario inspector. Each entity keeps the fields the original editor writes.

use rune::{El, FileDialogOptions, SurfaceFit, TextStyle, Tx, col, el, icon, row, text};
use rune_kit::{
    Button, ButtonVariant, Field, Kit, Select, SelectAppearance, Slider, TextArea, TextInput,
};

use crate::icons;
use crate::model::{Selection, Studio};
use crate::shell;

#[path = "inspect_fields.rs"]
mod fields;

const TAB: &str = "@inspector.tab";

fn tab_rail(k: &Kit, tabs: &[&'static str], current: &str) -> El {
    // Match the desk RHSP: fixed icon rail, page column scrolls beside it.
    let mut rail = col()
        .w(54.0)
        .grow(0.0)
        .h_full()
        .items_center()
        .justify_center()
        .gap(6.0)
        .py(12.0)
        .px(6.0)
        .border_sides([0.0, 1.0, 0.0, 0.0], shell::cream().alpha(0.10))
        .role("tablist")
        .label("Inspector");
    for &tab in tabs {
        let on = tab == current;
        let ink = if on {
            shell::color("#ff5c00")
        } else {
            shell::color("#a89b88")
        };
        rail = rail.child(
            col()
                .w_full()
                .min_h(58.0)
                .items_center()
                .justify_center()
                .gap(4.0)
                .pt(8.0)
                .pb(7.0)
                .radius(8.0)
                .fill(if on {
                    shell::cream().alpha(0.06)
                } else {
                    shell::color("#1a1816").alpha(0.0)
                })
                .border(
                    1.0,
                    if on {
                        shell::color("#ff5c00")
                    } else {
                        shell::cream().alpha(0.0)
                    },
                )
                .child(icon(tab_mark(tab), 22.0).color(ink))
                .child(
                    text(tab_short(tab).to_uppercase())
                        .font(TextStyle {
                            weight: 750.0,
                            size: 8.5,
                            tracking: 0.8,
                            ..k.ty.small
                        })
                        .color(if on { shell::cream() } else { ink }),
                )
                .key(format!("inspector-tab-{tab}"))
                .role("tab")
                .label(tab)
                .checked(on)
                .help(tab)
                .on_press(move |s: &mut Studio| {
                    s.audio_menu.clear();
                    s.draft_mut(TAB).text = tab.into();
                }),
        );
    }
    rail
}

fn tab_short(tab: &str) -> &str {
    match tab {
        "Outcomes" => "Result",
        "Visibility" => "Shown",
        "Opening" => "Open",
        "Environment" => "Env",
        other => other,
    }
}

fn tab_mark(tab: &str) -> &'static rune::Icon {
    match tab {
        "Basics" => &icons::SCROLL,
        "Audio" => &icons::LANTERN,
        "Clocks" => &icons::FACE_RESOLVE,
        "Doors" => &icons::MAP,
        "Check" => &icons::JOURNAL_EVIDENCE,
        "Outcomes" => &icons::FACE_RESOLVE,
        "Story" => &icons::RAIL_JOURNAL,
        "Lines" => &icons::QUILL,
        "Text" => &icons::SCROLL,
        "Effects" => &icons::CHEST,
        "Enemies" => &icons::JOURNAL_ENEMIES,
        "Reward" => &icons::CHEST,
        "Visibility" => &icons::JOURNAL_EVIDENCE,
        "Sheet" => &icons::RAIL_YOU,
        "Opening" => &icons::JOURNAL_SCENARIO,
        _ => &icons::JOURNAL_HELP,
    }
}

// Model operations that change structure reload the entity's drafts.
fn keep_tab(s: &mut Studio, edit: impl FnOnce(&mut Studio)) {
    let tab = s.drafts.get(TAB).map(|edit| edit.text.clone());
    let selection = s.selection.clone();
    edit(s);
    if s.selection == selection {
        if let Some(tab) = tab {
            s.draft_mut(TAB).text = tab;
        }
    }
}

pub fn column(s: &Studio, k: &Kit, layer: &mut Vec<El>) -> El {
    let (title, id, tabs): (&str, String, &[&str]) = match &s.selection {
        Selection::Place(id) => (
            "Location",
            id.clone(),
            &["Basics", "Audio", "Clocks", "Doors"],
        ),
        Selection::Feature { place, id } => (
            "Feature",
            format!("{place} · {id}"),
            &["Basics", "Check", "Outcomes", "Audio"],
        ),
        Selection::Person(id) => ("Person", id.clone(), &["Basics", "Story", "Lines", "Audio"]),
        Selection::Item(id) => ("Item", id.clone(), &["Basics", "Text", "Effects", "Audio"]),
        Selection::Threat(id) => ("Threat", id.clone(), &["Basics", "Enemies", "Reward"]),
        Selection::Fact(id) => ("Fact", id.clone(), &["Basics", "Visibility"]),
        Selection::Aim(_) => ("Aim", String::new(), &["Basics", "Visibility"]),
        Selection::Sheet(id) => ("Character", id.clone(), &["Basics", "Sheet"]),
        Selection::Scenario(id) => ("Scenario", id.clone(), &["Basics", "Opening"]),
        _ if s.open_scenario().is_some() => ("Scenario", String::new(), &["Basics", "Opening"]),
        _ => {
            return col()
                .key("board-inspector")
                .w_full()
                .h_full()
                .min_h(0.0)
                .fill(shell::color("#1a1816"))
                .padding(16.0)
                .child(shell::prose(
                    k,
                    "Select a location, person, item, threat, or sheet.",
                ));
        }
    };
    let tab = s
        .drafts
        .get(TAB)
        .map(|edit| edit.text.as_str())
        .and_then(|current| tabs.iter().copied().find(|tab| *tab == current))
        .unwrap_or(tabs[0]);
    let mut page = col()
        .w_full()
        .gap(12.0)
        .pt(6.0)
        .px(16.0)
        .pb(16.0)
        .child(shell::stack_title(k, title));
    if !id.is_empty() {
        page = page.child(shell::kicker(k, &id));
    }
    let body = col()
        .w_full()
        .gap(12.0)
        .key(format!("inspector-page-{title}-{tab}"));
    let body = match (&s.selection, tab) {
        (Selection::Place(_), "Basics") => body
            .child(line(k, s, "Name", "name"))
            .child(area(k, s, "Description", "description"))
            .child(draft_select(
                k,
                s,
                layer,
                "Environment",
                "climate",
                vec![
                    pair("", "None"),
                    pair("lit", "Lit"),
                    pair("dim", "Dim"),
                    pair("fog", "Fog"),
                    pair("darkness", "Darkness"),
                ],
            ))
            .child(fields::environment(s, k, layer)),
        (Selection::Place(_), "Audio") => body
            .child(audio_field(
                k,
                s,
                layer,
                "Ambience",
                "ambience",
                "ambience_gain",
                1.0,
            ))
            .child(bed_triggers(s, k, layer, "ambience"))
            .child(layers(s, k, layer))
            .child(audio_field(
                k,
                s,
                layer,
                "Music",
                "music",
                "music_gain",
                1.0,
            ))
            .child(draft_select(
                k,
                s,
                layer,
                "Walking surface",
                "surface",
                vec![
                    pair("", "None"),
                    pair("wood", "Wood"),
                    pair("stone", "Stone"),
                    pair("gravel", "Gravel"),
                    pair("leaves", "Leaves"),
                    pair("mud", "Mud"),
                ],
            ))
            .child(shell::prose(
                k,
                "Ambience and music crossfade on a move. The walking surface sets the footsteps.",
            )),
        (Selection::Place(_), "Clocks") => body.child(clock(s, k)),
        (Selection::Place(id), "Doors") => doors(body, s, k, layer, id),
        (Selection::Feature { .. }, "Basics") => body
            .child(line(k, s, "Name", "name"))
            .child(area(k, s, "What a look shows", "text"))
            .child(line(k, s, "Words", "words"))
            .child(flag(k, s, "Hidden until they look", "hidden")),
        (Selection::Feature { .. }, "Check") => {
            let mut abilities = vec![pair("", "None")];
            abilities.extend(fields::ability_choices(s, false));
            let mut tags = vec![pair("", "None")];
            tags.extend(fields::ability_choices(s, true));
            body.child(draft_select(k, s, layer, "Ability", "ability", abilities))
                .child(draft_select(k, s, layer, "Tag", "tag", tags))
                .child(line(k, s, "DC", "dc"))
                .child(line(k, s, "Partial width", "partial"))
        }
        (Selection::Feature { .. }, "Outcomes") => body
            .child(area(k, s, "Fail", "prose.fail"))
            .child(area(k, s, "Partial", "prose.partial"))
            .child(area(k, s, "Open", "prose.open")),
        (Selection::Feature { .. }, _) => body.child(sounds(
            k,
            s,
            layer,
            &[("fail", "Fail"), ("partial", "Partial"), ("open", "Open")],
        )),
        (Selection::Person(_), "Basics") => body
            .child(line(k, s, "Name", "name"))
            .child(place_choice(k, s, layer, "Location", "place"))
            .child(portrait_choice(k, s, layer)),
        (Selection::Person(_), "Story") => body
            .child(area(k, s, "Personality", "personality"))
            .child(area(k, s, "What they want", "motivations"))
            .child(area(k, s, "What they know", "knowledge"))
            .child(area(k, s, "Relationships", "relationships"))
            .child(line(k, s, "Reacts to secrets", "reacts")),
        (Selection::Person(_), "Lines") => body
            .child(line(k, s, "Plea DC", "plea_dc"))
            .child(line(k, s, "Knife DC", "knife_dc"))
            .child(lines(s, k)),
        (Selection::Person(_), _) => body.child(line_sounds(k, s, layer)),
        (Selection::Item(_), "Basics") => body
            .child(line(k, s, "Name", "name"))
            .child(draft_select(
                k,
                s,
                layer,
                "Kind",
                "kind",
                vec![
                    pair("weapon", "Weapon"),
                    pair("tool", "Tool"),
                    pair("document", "Document"),
                    pair("clue", "Clue"),
                    pair("collectable", "Collectable"),
                    pair("armor", "Armor"),
                    pair("consumable", "Consumable"),
                    pair("generic", "Generic"),
                ],
            ))
            .child(place_choice(k, s, layer, "Location", "at"))
            .child(feature_choice(k, s, layer))
            .child(flag(k, s, "Tucked away until they look", "tucked")),
        (Selection::Item(_), "Text") => body
            .child(area(k, s, "When they can take it", "found"))
            .child(area(k, s, "What it says", "text"))
            .child(area(k, s, "Journal line", "journal"))
            .child(line(k, s, "Ways it teaches", "discovers")),
        (Selection::Item(_), "Effects") => body.child(fields::item(s, k, layer)),
        (Selection::Item(_), _) => {
            body.child(sounds(k, s, layer, &[("read", "Read"), ("take", "Take")]))
        }
        (Selection::Threat(_), "Basics") => body
            .child(line(k, s, "Name", "name"))
            .child(place_choice(k, s, layer, "Where", "place"))
            .child(area(k, s, "What brings it on", "trigger"))
            .child(area(k, s, "Note", "note")),
        (Selection::Threat(_), "Enemies") => body.child(fields::enemies(s, k, layer)),
        (Selection::Threat(_), _) => body.child(fields::reward(s, k, layer)),
        (Selection::Fact(_), "Basics") => body.child(area(k, s, "Text", "text")),
        (Selection::Fact(_), _) => body
            .child(flag(k, s, "GM only", "gm"))
            .child(line(k, s, "Known by", "known")),
        (Selection::Aim(_), "Basics") => {
            body.child(line(k, s, "Name", "name"))
                .child(area(k, s, "Description", "description"))
        }
        (Selection::Aim(_), _) => body.child(draft_select(
            k,
            s,
            layer,
            "Shown",
            "when",
            vec![
                pair("start", "From the start"),
                pair("noticed", "After they notice something"),
            ],
        )),
        (Selection::Sheet(_), "Basics") => body.child(line(k, s, "Name", "name")),
        (Selection::Sheet(_), _) => body.child(sheet_fields(s, k)),
        (_, "Opening") => body
            .child(place_choice(k, s, layer, "Starting location", "starting"))
            .child(area(k, s, "Opening, read aloud", "setup"))
            .child(area(k, s, "Narration voice", "voice")),
        _ => body
            .child(line(k, s, "Title", "name"))
            .child(scenario_art(s, k, layer))
            .child(area(k, s, "Description", "description"))
            .child(scenario_ruleset(s, k, layer)),
    };
    page = page.child(body);
    if matches!(
        s.selection,
        Selection::Place(_)
            | Selection::Feature { .. }
            | Selection::Person(_)
            | Selection::Item(_)
            | Selection::Threat(_)
            | Selection::Sheet(_)
            | Selection::Fact(_)
            | Selection::Aim(_)
    ) {
        page = page
            .child(
                row()
                    .gap(6.0)
                    .child(
                        Button::new("Move up")
                            .variant(ButtonVariant::Outline)
                            .on_press(|s: &mut Studio| {
                                keep_tab(s, |s| s.edit_entity_order(Some(-1)))
                            })
                            .build(k)
                            .key("board-row-up"),
                    )
                    .child(
                        Button::new("Move down")
                            .variant(ButtonVariant::Outline)
                            .on_press(|s: &mut Studio| {
                                keep_tab(s, |s| s.edit_entity_order(Some(1)))
                            })
                            .build(k)
                            .key("board-row-down"),
                    ),
            )
            .child(
                Button::new("Remove from draft")
                    .variant(ButtonVariant::Outline)
                    .on_press(|s: &mut Studio| s.edit_entity_order(None))
                    .build(k)
                    .key("board-row-remove"),
            );
    }
    if !s.status.is_empty() {
        page = page.child(shell::prose(k, &s.status));
    }
    let page = col()
        .w_full()
        .h_full()
        .min_h(0.0)
        .min_w(0.0)
        .fill(shell::color("#1a1816"))
        .child(shell::scrolling(page).grow(1.0).min_w(0.0).min_h(0.0));
    row()
        .key("board-inspector")
        .w_full()
        .h_full()
        .min_h(0.0)
        .min_w(0.0)
        .child(tab_rail(k, tabs, tab))
        .child(page.grow(1.0).min_w(0.0))
}

fn scenario_ruleset(s: &Studio, k: &Kit, layer: &mut Vec<El>) -> El {
    let Some(scene) = s.open_scenario() else {
        return col();
    };
    const MENU: &str = "pick-scenario-ruleset";
    let scene_id = scene.id.clone();
    let current = &scene.ruleset;
    let choices: Vec<_> = s
        .books
        .iter()
        .filter(|book| book.runs && !s.book_archived(&book.id))
        .map(|book| (format!("{} · {}", book.name, book.id), book.id.clone()))
        .collect();
    let shown = choices.iter().find(|(_, id)| id == current).map_or_else(
        || {
            if current.is_empty() {
                "No ruleset".into()
            } else {
                current.clone()
            }
        },
        |(label, _)| label.clone(),
    );
    let options: Vec<_> = choices.iter().map(|(label, _)| label.clone()).collect();
    let column = col().w_full().gap(6.0).child(shell::kicker(k, "Ruleset"));
    if options.is_empty() {
        return column
            .child(shell::prose(k, &shown))
            .child(shell::prose(k, "No runnable rulesets on the shelf."));
    }
    column
        .child(
            Select::new(MENU, &options)
                .appearance(SelectAppearance::Field)
                .fill()
                .label("Ruleset")
                .current(Some(&shown))
                .open(s.audio_menu == MENU)
                .on_toggle(|s: &mut Studio| {
                    if s.audio_menu == MENU {
                        s.audio_menu.clear();
                    } else {
                        s.audio_menu = MENU.into();
                    }
                })
                .on_close(|s: &mut Studio| {
                    if s.audio_menu == MENU {
                        s.audio_menu.clear();
                    }
                })
                .on_choose(move |s: &mut Studio, value: &str, _| {
                    s.audio_menu.clear();
                    let Some((_, id)) = choices.iter().find(|(label, _)| label == value) else {
                        return;
                    };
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
                            s.status =
                                "Ruleset changed in the draft. Save to use it in a new campaign."
                                    .into();
                        }
                    }
                })
                .build(k, layer),
        )
        .child(shell::prose(
            k,
            "A new campaign uses the saved ruleset. An existing campaign keeps its rules.",
        ))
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
                .on_press(move |s: &mut Studio| keep_tab(s, |s| s.add_bed_trigger(&add_bed)))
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
                        .on_press(move |s: &mut Studio| {
                            keep_tab(s, |s| s.remove_bed_trigger(&remove_bed, index))
                        })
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
    col().w_full().gap(6.0).child(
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
                .on_press(|s: &mut Studio| keep_tab(s, |s| s.add_layer()))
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
                        .on_press(move |s: &mut Studio| keep_tab(s, |s| s.remove_layer(index)))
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
                .on_press(|s: &mut Studio| keep_tab(s, |s| s.add_clock()))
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
                        .on_press(move |s: &mut Studio| keep_tab(s, |s| s.remove_clock(index)))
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
                .filter(
                    "Audio",
                    &["mp3", "ogg", "wav", "m4a", "aac", "flac", "webm"],
                );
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
    let value = raw
        .parse::<f32>()
        .unwrap_or(fallback)
        .clamp(0.0, crate::audio::GAIN_MAX);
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

fn doors(mut column: El, s: &Studio, k: &Kit, layer: &mut Vec<El>, from: &str) -> El {
    let Some(scene) = s.open_scenario() else {
        return column;
    };
    let Some(place) = scene.places.iter().find(|place| place.id == from) else {
        return column;
    };
    let items = std::iter::once(pair("", "No item"))
        .chain(
            scene
                .items
                .iter()
                .map(|item| reference(&item.id, &item.name)),
        )
        .collect::<Vec<_>>();
    for exit in &place.exits {
        let name = scene
            .places
            .iter()
            .find(|place| &place.id == exit)
            .map(|place| reference(&place.id, &place.name).1)
            .unwrap_or_else(|| exit.clone());
        let to = exit.clone();
        let from_id = from.to_string();
        let locked_key = format!("door.{exit}.locked");
        let locked = s
            .drafts
            .get(&locked_key)
            .map(|edit| edit.text == "true")
            .unwrap_or_else(|| {
                place
                    .doors
                    .iter()
                    .find(|door| &door.to == exit)
                    .is_some_and(|door| door.locked)
            });
        column = column
            .child(shell::kicker(k, &format!("Door · {name}")))
            .child(door_lock(k, s, locked_key, format!("door.{exit}.opens")))
            .child(if locked {
                draft_select(
                    k,
                    s,
                    layer,
                    "Key or item",
                    &format!("door.{exit}.opens"),
                    items.clone(),
                )
            } else {
                shell::prose(k, "Unlocked doors keep the existing map edge.")
            })
            .child(
                Button::new(format!("Disconnect {name}"))
                    .variant(ButtonVariant::Ghost)
                    .on_press(move |s: &mut Studio| {
                        keep_tab(s, |s| {
                            s.audio_menu.clear();
                            s.disconnect(&from_id, &to);
                            s.dirty = true;
                        })
                    })
                    .build(k)
                    .key(format!("door-{from}-{exit}")),
            );
    }
    let destinations = scene
        .places
        .iter()
        .filter(|to| to.id != from && !place.exits.contains(&to.id))
        .map(|to| reference(&to.id, &to.name))
        .collect::<Vec<_>>();
    if destinations.is_empty() {
        return column.child(shell::prose(k, "No other destinations to connect."));
    }
    let from = from.to_string();
    column.child(select(
        k,
        s,
        layer,
        "Connect to",
        &format!("exit:{from}"),
        "",
        destinations,
        move |s, to| {
            keep_tab(s, |s| {
                s.connect(&from, to);
                s.dirty = true;
            })
        },
    ))
}

fn door_lock(k: &Kit, s: &Studio, locked_key: String, opens_key: String) -> El {
    let on = s.drafts.get(&locked_key).is_some_and(|edit| edit.text == "true");
    let shown = if on { "Locked: on" } else { "Locked: off" };
    let key = format!("door-lock-{locked_key}");
    Button::new(shown)
        .variant(if on {
            ButtonVariant::Submit
        } else {
            ButtonVariant::Outline
        })
        .on_press(move |s: &mut Studio| {
            if on {
                s.set_draft(&locked_key, "false");
                s.set_draft(&opens_key, "");
            } else {
                s.set_draft(&locked_key, "true");
            }
        })
        .build(k)
        .key(key)
}

fn portrait_choice(k: &Kit, s: &Studio, layer: &mut Vec<El>) -> El {
    let mut options = vec![pair("", "No portrait")];
    for file in crate::assets::on_machine(&s.scenarios) {
        if file.portrait {
            options.push((
                file.name.clone(),
                format!("{} · {}", file.name, file.scenario),
            ));
        }
    }
    draft_select(k, s, layer, "Portrait", "portrait", options)
}

fn place_choice(k: &Kit, s: &Studio, layer: &mut Vec<El>, label: &str, key: &'static str) -> El {
    let mut options = if key == "starting" {
        vec![]
    } else {
        vec![pair("", "None")]
    };
    if let Some(scene) = s.open_scenario() {
        for place in &scene.places {
            options.push(reference(&place.id, &place.name));
        }
    }
    draft_select(k, s, layer, label, key, options)
}

fn feature_choice(k: &Kit, s: &Studio, layer: &mut Vec<El>) -> El {
    let at = s
        .drafts
        .get("at")
        .map(|edit| edit.text.clone())
        .unwrap_or_default();
    let mut options = vec![pair("", "No feature")];
    if let Some(place) = s
        .open_scenario()
        .and_then(|scene| scene.places.iter().find(|place| place.id == at))
    {
        for feature in &place.features {
            options.push(reference(&feature.id, &feature.name));
        }
    }
    draft_select(k, s, layer, "Feature", "feature", options)
}

fn pair(id: &str, label: &str) -> (String, String) {
    (id.into(), label.into())
}

fn reference(id: &str, name: &str) -> (String, String) {
    if name.trim().is_empty() || id == name {
        pair(id, id)
    } else {
        (id.into(), format!("{name} · {id}"))
    }
}

fn draft_select(
    k: &Kit,
    s: &Studio,
    layer: &mut Vec<El>,
    label: &str,
    key: &str,
    options: Vec<(String, String)>,
) -> El {
    let current = s
        .drafts
        .get(key)
        .map(|edit| edit.text.as_str())
        .unwrap_or_default();
    let write = key.to_string();
    select(
        k,
        s,
        layer,
        label,
        key,
        current,
        options,
        move |s, value| s.set_draft(&write, value),
    )
}

fn select(
    k: &Kit,
    s: &Studio,
    layer: &mut Vec<El>,
    label: &str,
    id: &str,
    current: &str,
    mut options: Vec<(String, String)>,
    choose: impl Fn(&mut Studio, &str) + Clone + 'static,
) -> El {
    if !current.is_empty() && !options.iter().any(|(id, _)| id == current) {
        options.push((current.into(), format!("{current} (authored)")));
    }
    // Select reports the label, so even unusual authored names must map to exactly one ID.
    let mut used = std::collections::HashSet::new();
    for (id, label) in &mut options {
        while !used.insert(label.clone()) {
            *label = format!("{label} · {id}");
        }
    }
    let shown = options
        .iter()
        .find(|(id, _)| id == current)
        .map(|(_, label)| label.as_str());
    let labels = options
        .iter()
        .map(|(_, label)| label.clone())
        .collect::<Vec<_>>();
    let menu = format!("inspect-select-{id}");
    let toggle = menu.clone();
    let close = menu.clone();
    let choose_menu = menu.clone();
    let starts_unset = shown.is_none();
    let current_id = current.to_owned();
    Select::new(&menu, &labels)
        .appearance(SelectAppearance::Field)
        .fill()
        .label(label)
        .placeholder("Choose…")
        .current(shown)
        .open(s.audio_menu == menu)
        .on_toggle(move |s: &mut Studio| {
            if s.audio_menu == toggle {
                s.audio_menu.clear();
            } else {
                s.audio_menu = toggle.clone();
            }
        })
        .on_close(move |s: &mut Studio| {
            if s.audio_menu == close {
                s.audio_menu.clear();
            }
        })
        .on_choose(move |s: &mut Studio, value: &str, _| {
            // Rune steps a closed Select with arrow keys. Unset pickers can
            // run commands (e.g. connect an exit), so require an open menu.
            if starts_unset && s.audio_menu != choose_menu {
                return;
            }
            s.audio_menu.clear();
            if let Some((id, _)) = options.iter().find(|(_, label)| label == value) {
                if id != &current_id {
                    choose(s, id);
                }
            }
        })
        .build(k, layer)
}

fn choices_owned(k: &Kit, s: &Studio, label: &str, key: String, options: &[(&str, &str)]) -> El {
    let current = s
        .drafts
        .get(&key)
        .map(|edit| edit.text.clone())
        .unwrap_or_default();
    let mut column = col().w_full().gap(6.0).child(shell::kicker(k, label));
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Item, Place, Scenario};
    use rune::{Cx, Env, Runtime};

    fn inspector(s: &Studio, _: &mut Cx<Studio>) -> El {
        let k = Kit::neutral(true);
        let mut layer = vec![];
        let body = column(s, &k, &mut layer);
        el().w_full()
            .h_full()
            .child(shell::scrolling(body))
            .children(layer)
    }

    fn runtime() -> Runtime<Studio> {
        let mut s = Studio::sample();
        s.scenarios = vec![Scenario {
            id: "inspector-test".into(),
            title: "Inspector test".into(),
            ruleset: String::new(),
            file: String::new(),
            source_yaml: String::new(),
            description: String::new(),
            setup: String::new(),
            voice: String::new(),
            art: String::new(),
            starting: "here".into(),
            places: vec![
                Place {
                    id: "here".into(),
                    name: "Here".into(),
                    ..Default::default()
                },
                Place {
                    id: "there".into(),
                    name: "There".into(),
                    ..Default::default()
                },
            ],
            items: vec![Item {
                id: "key".into(),
                name: "Key".into(),
                ..Default::default()
            }],
            people: vec![],
            facts: vec![],
            aims: vec![],
            threats: vec![],
            sheets: vec![],
        }];
        s.choose_scenario("inspector-test");
        s.select_place("here");
        let mut rt = Runtime::new(
            s,
            inspector,
            (320.0, 900.0),
            Env {
                system_dark: true,
                scale: 1.0,
            },
        );
        rt.frame(0.0);
        rt
    }

    fn press(rt: &mut Runtime<Studio>, key: &str) {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
    }

    #[test]
    fn location_tabs_switch_and_survive_clock_edits() {
        let mut rt = runtime();
        assert!(rt.find("inspector-page-Location-Basics").is_some());
        assert!(rt.find("add-clock").is_none());
        press(&mut rt, "inspector-tab-Audio");
        assert!(rt.find("add-layer").is_some());
        press(&mut rt, "inspector-tab-Clocks");
        press(&mut rt, "add-clock");
        assert!(rt.find("inspector-page-Location-Clocks").is_some());
        assert_eq!(rt.state.open_scenario().unwrap().places[0].clock.len(), 1);
        rt.state.select_place("there");
        rt.invalidate();
        rt.frame(1.0 / 60.0);
        assert!(rt.find("inspector-page-Location-Basics").is_some());
    }

    #[test]
    fn doors_choose_a_destination_and_item_by_id() {
        let mut rt = runtime();
        press(&mut rt, "inspector-tab-Doors");
        press(&mut rt, "inspect-select-exit:here-trigger");
        press(&mut rt, "option0");
        assert_eq!(rt.state.open_scenario().unwrap().places[0].exits, ["there"]);
        assert!(rt.state.dirty);
        assert!(rt.find("inspector-page-Location-Doors").is_some());
        // Keys are only offered for locked doors; unlocking clears the key.
        press(&mut rt, "door-lock-door.there.locked");
        press(&mut rt, "inspect-select-door.there.opens-trigger");
        press(&mut rt, "option1");
        rt.state.commit_selection();
        let door = &rt.state.open_scenario().unwrap().places[0].doors[0];
        assert!(door.locked);
        assert_eq!(door.opens_with, "key");
        press(&mut rt, "door-lock-door.there.locked");
        rt.state.commit_selection();
        assert!(rt.state.open_scenario().unwrap().places[0].doors.is_empty());
    }
}
