//! The scenario inspector. Each entity keeps the fields the original editor writes.

use rune::{El, SurfaceFit, Tx, col, el, icon, row, text};
use rune_kit::{
    Button, ButtonVariant, Field, Kit, Select, SelectAppearance, Slider, TextArea, TextInput,
};

use crate::icons;
use crate::model::{Section, Selection, Studio};
use crate::shell;

#[path = "character.rs"]
pub mod character;
#[path = "inspect_clocks.rs"]
mod clocks;
#[path = "inspect_fields.rs"]
mod fields;

const TAB: &str = "@inspector.tab";

fn tab_rail(k: &Kit, tabs: &[&'static str], current: &str) -> El {
    // Each page of the panel shows its name under its mark.
    let mut rail = col()
        .w(TAB_RAIL_W)
        .min_w(TAB_RAIL_W)
        .grow(0.0)
        .h_full()
        .items_stretch()
        .gap(4.0)
        .py(12.0)
        .border_sides([0.0, 1.0, 0.0, 0.0], crate::parts::line(k))
        .role("tablist")
        .focus_group()
        .label("Inspector");
    for &tab in tabs {
        let on = tab == current;
        let ink = if on { shell::bone() } else { shell::muted() };
        rail = rail.child(
            col()
                .w_full()
                .min_h(56.0)
                .py(6.0)
                .gap(4.0)
                .items_center()
                .justify_center()
                // The open page is marked on the side that faces it.
                .border_sides(
                    [0.0, 3.0, 0.0, 0.0],
                    if on {
                        shell::brass()
                    } else {
                        shell::bone().alpha(0.0)
                    },
                )
                .child(icon(tab_mark(tab), 20.0).color(ink).a11y_hidden())
                .child(text(tab).font(crate::parts::Type::Fine.style(k)).color(ink))
                .key(format!("inspector-tab-{tab}"))
                .role("tab")
                .label(tab)
                .checked(on)
                .focusable(true)
                .focus_selected(on)
                .press_on_return()
                .on_press(move |s: &mut Studio| {
                    s.audio_menu.clear();
                    s.draft_mut(TAB).text = tab.into();
                }),
        );
    }
    rail
}

/// Wide enough for the longest page name under its mark.
const TAB_RAIL_W: f32 = 76.0;

fn tab_mark(tab: &str) -> &'static rune::Icon {
    match tab {
        "Basics" => &icons::SCROLL,
        "Audio" => &icons::LANTERN,
        "Clocks" => &icons::FACE_RESOLVE,
        "Doors" => &icons::MAP,
        "Check" => &icons::JOURNAL_EVIDENCE,
        "Outcomes" => &icons::FACE_RESOLVE,
        "Story" | "Brief" => &icons::RAIL_JOURNAL,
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

/// The tabs only a rulebook saved before books held their steps can use. In every
/// other book, what they set is written as an action on the scenario's Rules tab.
fn older_tabs(title: &str) -> &'static [&'static str] {
    match title {
        "Location" => &["Clocks"],
        "Feature" => &["Check", "Outcomes", "Audio"],
        "Person" => &["Lines", "Audio"],
        "Item" => &["Effects", "Clocks", "Audio"],
        "Threat" => &["Reward"],
        _ => &[],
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
    let (title, id, tabs): (&str, String, &[&'static str]) = match &s.selection {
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
        // The page holds the sheet, so the panel shows what comes of it.
        Selection::Person(id) if s.open_character().is_some() => {
            ("Person", id.clone(), &["Brief", "Lines", "Audio"])
        }
        Selection::Person(id) => ("Person", id.clone(), &["Basics", "Story", "Lines", "Audio"]),
        Selection::Item(id) => (
            "Item",
            id.clone(),
            &["Basics", "Text", "Effects", "Clocks", "Audio"],
        ),
        Selection::Threat(id) => ("Threat", id.clone(), &["Basics", "Enemies", "Reward"]),
        Selection::Fact(id) => ("Fact", id.clone(), &["Basics", "Visibility"]),
        Selection::Aim(_) => ("Aim", String::new(), &["Basics", "Visibility"]),
        Selection::Sheet(id) => ("Character", id.clone(), &["Basics", "Sheet"]),
        Selection::Reaction(id) => ("Reaction", id.clone(), &["Basics"]),
        Selection::Scenario(id) => ("Scenario", id.clone(), &["Basics", "Opening"]),
        _ if s.open_scenario().is_some() => ("Scenario", String::new(), &["Basics", "Opening"]),
        _ => {
            return col()
                .key("board-inspector")
                .w_full()
                .h_full()
                .min_h(0.0)
                .fill(shell::color("#121A24"))
                .padding(16.0)
                .child(shell::prose(
                    k,
                    "Select a location, person, item, threat, or sheet.",
                ));
        }
    };
    // What the table never asks of a rulebook that plays by its steps stays out of sight.
    let steps = s.scene_plays_by_steps();
    let tabs: Vec<&'static str> = tabs
        .iter()
        .copied()
        .filter(|tab| !steps || !older_tabs(title).contains(tab))
        .collect();
    let tab = s
        .drafts
        .get(TAB)
        .map(|edit| edit.text.as_str())
        .and_then(|current| tabs.iter().copied().find(|tab| *tab == current))
        .unwrap_or(tabs[0]);
    let mut page = col().w_full().gap(12.0).pt(6.0).px(16.0).pb(16.0).child(
        match s.open_character().filter(|_| tab == "Brief") {
            Some(person) => shell::stack_title(k, &format!("What {} has to go on", person.name)),
            // The menu calls them places, so the panel does too.
            None => shell::stack_title(k, if title == "Location" { "Place" } else { title }),
        },
    );
    if !id.is_empty() && tab != "Brief" {
        page = page.child(shell::kicker(k, &id));
    }
    if let Some(scene) = s
        .open_scenario()
        .filter(|scene| scene.built_in && !s.catalog_owner())
    {
        let copy_id = scene.id.clone();
        page = page.child(shell::ownership_lock_banner(
            k,
            "scenario",
            &scene.id,
            move |s: &mut Studio| s.duplicate_scenario(&copy_id),
        ));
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
                s.world_climate_choices(),
            ))
            .children((!steps).then(|| fields::environment(s, k, layer)))
            .child(here(s, k)),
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
                s.world_surface_choices(),
            ))
            .child(shell::prose(
                k,
                "Ambience and music crossfade on a move. The walking surface sets the footsteps.",
            )),
        (Selection::Place(_), "Clocks") => body.child(clocks::place_clocks(s, k, layer)),
        (Selection::Place(id), "Doors") => doors(body, s, k, layer, id),
        (Selection::Feature { .. }, "Basics") => body
            .child(line(k, s, "Name", "name"))
            .child(area(k, s, "What a look shows", "text"))
            .children((!steps).then(|| line(k, s, "Words", "words")))
            .child(flag(k, s, "Hidden until they look", "hidden"))
            .child({
                let current = s
                    .drafts
                    .get("blocked_by")
                    .map(|edit| edit.text.clone())
                    .unwrap_or_default();
                draft_select(
                    k,
                    s,
                    layer,
                    "Blocked by item",
                    "blocked_by",
                    s.item_id_choices(&current),
                )
            })
            .children(
                (!steps)
                    .then(|| area(k, s, "What a look shows once it is taken", "text_unblocked")),
            )
            .children((!steps).then(|| line(k, s, "Wake encounter", "wake_encounter"))),
        (Selection::Feature { .. }, "Check") => {
            let mut abilities = vec![pair("", "None")];
            abilities.extend(fields::ability_choices(s, false));
            let mut tags = vec![pair("", "None")];
            tags.extend(fields::ability_choices(s, true));
            body.child(draft_select(k, s, layer, "Ability", "ability", abilities))
                .child(draft_select(k, s, layer, "Tag", "tag", tags))
                .child(line(k, s, "DC", "dc"))
                .child(line(k, s, "Partial width", "partial"))
                .child(line(k, s, "Requires item", "requires_item"))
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
            .child(place_choice(k, s, layer, "Place", "place"))
            .child(portrait_choice(k, s, layer))
            .child({
                let id = id.clone();
                Button::new("Open the character sheet")
                    .variant(ButtonVariant::Outline)
                    .on_press(move |s: &mut Studio| s.open_character_sheet(&id))
                    .build(k)
                    .key("open-character-sheet")
            }),
        (Selection::Person(_), "Brief") => match (s.open_scenario(), s.open_character()) {
            (Some(scene), Some(person)) => body.child(character::panel(s, k, scene, person)),
            _ => body,
        },
        (Selection::Person(_), "Story") => body
            .child(area(k, s, "Personality", "personality"))
            .child(area(k, s, "What they want", "motivations"))
            .child(area(k, s, "What they know", "knowledge"))
            .child(area(k, s, "Relationships", "relationships"))
            .child(line(k, s, "Reacts to secrets", "reacts")),
        (Selection::Person(_), "Lines") => body
            .child(line(k, s, "Plea DC", "plea_dc"))
            .child(line(k, s, "Knife DC (the ask)", "knife_dc"))
            .child(knife_routes(k, s, layer))
            .child(lines(s, k)),
        (Selection::Person(_), _) => body.child(line_sounds(k, s, layer)),
        (Selection::Item(id), "Basics") => {
            let basics = body
                .child(line(k, s, "Name", "name"))
                .child(draft_select(k, s, layer, "Kind", "kind", item_kinds(s, id)))
                .child(place_choice(k, s, layer, "Place", "at"))
                .child(feature_choice(k, s, layer))
                .child(flag(k, s, "Tucked away until they look", "tucked"))
                .children((!steps).then(|| line(k, s, "Light (0–2, blank uses the Kit)", "light")))
                .children((!steps).then(|| kindles_toggle(k, s)));
            if !steps && s.selected_item_light() > 0 {
                basics.child(starts_lit(k, s))
            } else {
                basics
            }
        }
        (Selection::Item(_), "Text") => body
            .child(area(k, s, "When they can take it", "found"))
            .child(area(k, s, "What it says", "text"))
            .child(area(k, s, "Journal line", "journal"))
            .children((!steps).then(|| line(k, s, "Ways it teaches", "discovers"))),
        (Selection::Item(_), "Effects") => body.child(fields::item(s, k, layer)),
        (Selection::Item(_), "Clocks") => body.child(clocks::item_clocks(s, k, layer)),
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
            let facts = fact_options(s, "Never");
            body.child(line(k, s, "Name", "name"))
                .child(area(k, s, "Description", "description"))
                .child(shell::kicker(k, "Reworded when"))
                .child(draft_select(
                    k,
                    s,
                    layer,
                    "They learn",
                    "update.fact",
                    facts,
                ))
                .child(area(k, s, "Then it reads", "update.text"))
                .children(
                    aim_update_warning(s)
                        .map(|text| shell::prose(k, &text).key("inspect-aim-update-warning")),
                )
        }
        (Selection::Aim(_), _) => body
            .child(draft_select(
                k,
                s,
                layer,
                "Shown",
                "when",
                vec![
                    pair("start", "From the start"),
                    pair("noticed", "After they notice something"),
                ],
            ))
            .child(draft_select(
                k,
                s,
                layer,
                "Only once they know",
                "requires_fact",
                fact_options(s, "Nothing in particular"),
            )),
        (Selection::Sheet(_), "Basics") => body
            .child(line(k, s, "Name", "name"))
            .child(shell::prose(
                k,
                "Whoever can see this character knows how they look, and the AI GM is told.",
            ))
            .child(area(k, s, "Appearance", "sheet.appearance"))
            .child(area(k, s, "Clothing", "sheet.clothing"))
            .child(line(k, s, "How they move", "sheet.movement"))
            .child(line(
                k,
                s,
                "What stands out",
                "sheet.distinguishing_features",
            )),
        (Selection::Sheet(_), _) => body.child(sheet_fields(s, k)),
        (Selection::Reaction(_), _) => body
            .child(line(k, s, "Name", "name"))
            .child(line(k, s, "Cost in dice points, such as Brawn 1", "cost"))
            .child(line(k, s, "Defence", "defence"))
            .child(area(k, s, "Text", "text")),
        (_, "Opening") => opening(body, s, k, layer),
        _ => basics(body, s, k, layer),
    };
    page = page.child(body);
    if steps && !older_tabs(title).is_empty() {
        page = page.child(
            shell::prose(
                k,
                "What players can do here, and what comes of it, is written on the Rules page.",
            )
            .key("inspect-rules-hint"),
        );
    }
    page = page.child(draft_actions(s, k));
    page = page.child(kit_stamps(s, k));
    let status = shell::current_status(s);
    if !status.is_empty() {
        page = page.child(shell::prose(k, status));
    }
    let page = col()
        .w_full()
        .h_full()
        .min_h(0.0)
        .min_w(0.0)
        .fill(shell::color("#121A24"))
        .child(shell::scrolling(page).grow(1.0).min_w(0.0).min_h(0.0));
    row()
        .key("board-inspector")
        .w_full()
        .h_full()
        .min_h(0.0)
        .min_w(0.0)
        .child(tab_rail(k, &tabs, tab))
        .child(page.grow(1.0).min_w(0.0))
}

/// The scenario's own page: what it is, how it opens and who made it.
pub fn about(s: &Studio, k: &Kit, layer: &mut Vec<El>) -> El {
    let Some(scene) = s.open_scenario() else {
        return col();
    };
    let part = || col().w_full().max_w(760.0).gap(12.0);
    let body = col()
        .w_full()
        .min_w(0.0)
        .gap(28.0)
        .child(guide(part(), s, k))
        .child(basics(part(), s, k, layer))
        .child(opening(
            part().child(crate::paper::section_title(k, "How it opens")),
            s,
            k,
            layer,
        ));
    crate::paper::page(k, "scenario-about", "Scenario / About", &scene.title, body)
}

/// Who and what is at the open place. A row opens that person, threat or item.
fn here(s: &Studio, k: &Kit) -> El {
    let (Some(scene), Selection::Place(place)) = (s.open_scenario(), &s.selection) else {
        return col();
    };
    let mut list = col().w_full().min_w(0.0).role("list").key("place-here");
    let mut any = false;
    for person in scene.people.iter().filter(|row| &row.place == place) {
        let id = person.id.clone();
        any = true;
        list = list.child(crate::parts::list_row(
            k,
            format!("place-here-person-{id}"),
            &person.name,
            "",
            "Person",
            false,
            move |s: &mut Studio| {
                s.set_section(Section::People.index());
                s.select_person(&id);
            },
        ));
    }
    for threat in scene.threats.iter().filter(|row| &row.place == place) {
        let id = threat.id.clone();
        any = true;
        list = list.child(crate::parts::list_row(
            k,
            format!("place-here-threat-{id}"),
            &threat.name,
            "",
            "Threat",
            false,
            move |s: &mut Studio| {
                s.set_section(Section::People.index());
                s.select_threat(&id);
            },
        ));
    }
    for item in scene.items.iter().filter(|row| &row.at == place) {
        let id = item.id.clone();
        let page = if item.is_gear() {
            Section::Weapons
        } else {
            Section::Items
        };
        any = true;
        list = list.child(crate::parts::list_row(
            k,
            format!("place-here-item-{id}"),
            &item.name,
            "",
            if item.is_gear() { "Gear" } else { "Item" },
            false,
            move |s: &mut Studio| {
                s.set_section(page.index());
                s.select_item(&id);
            },
        ));
    }
    let body = if any {
        list
    } else {
        col().child(crate::parts::quiet_words(
            k,
            crate::parts::Type::Body,
            "Nobody and nothing yet. Give a person, threat or item this place on its own page.",
        ))
    };
    col()
        .w_full()
        .min_w(0.0)
        .gap(6.0)
        .pt(8.0)
        .child(shell::kicker(k, "Here"))
        .child(body)
}

/// One thing to build in a scenario: its name, whether it is done, what
/// there is of it so far, and the page that builds it.
pub(crate) struct Step {
    pub name: &'static str,
    pub done: bool,
    pub so_far: String,
    pub page: Option<Section>,
}

fn counted(count: usize, one: &str, many: &str) -> String {
    match count {
        0 => format!("No {many} yet"),
        1 => format!("1 {one}"),
        _ => format!("{count} {many}"),
    }
}

/// The steps of a scenario in the order a designer builds them.
pub(crate) fn steps(scene: &crate::model::Scenario) -> Vec<Step> {
    let start = scene
        .places
        .iter()
        .find(|place| place.id == scene.starting)
        .map(|place| place.name.clone());
    let named = !scene.title.trim().is_empty() && !scene.setup.trim().is_empty();
    let cast = scene.people.len() + scene.threats.len();
    vec![
        Step {
            name: "Name it and write how it opens",
            done: named,
            so_far: if named {
                "Named, with an opening to read aloud".to_owned()
            } else if scene.setup.trim().is_empty() {
                "The opening is not written yet. It is on this page, below".to_owned()
            } else {
                "It has no title yet. It is on this page, below".to_owned()
            },
            page: None,
        },
        Step {
            name: "Places",
            done: start.is_some(),
            so_far: match &start {
                Some(name) => format!(
                    "{}, starting at {name}",
                    counted(scene.places.len(), "place", "places")
                ),
                None if scene.places.is_empty() => "No places yet".to_owned(),
                None => format!(
                    "{}, and no starting place yet",
                    counted(scene.places.len(), "place", "places")
                ),
            },
            page: Some(Section::Locations),
        },
        Step {
            name: "People and threats",
            done: cast > 0,
            so_far: counted(cast, "person or threat", "people and threats"),
            page: Some(Section::People),
        },
        Step {
            name: "Items and gear",
            done: !scene.items.is_empty(),
            so_far: counted(scene.items.len(), "item", "items"),
            page: Some(Section::Items),
        },
        Step {
            name: "Facts and aims",
            done: !scene.aims.is_empty(),
            so_far: if scene.aims.is_empty() {
                "No aim yet, so the game has no way to end".to_owned()
            } else {
                format!(
                    "{} and {}",
                    counted(scene.facts.len(), "fact", "facts").to_lowercase(),
                    counted(scene.aims.len(), "aim", "aims").to_lowercase()
                )
            },
            page: Some(Section::Flow),
        },
        Step {
            name: "Play it through",
            done: false,
            so_far: "Playtests show where players get stuck".to_owned(),
            page: Some(Section::Stats),
        },
    ]
}

/// What to build, in order, with what is there so far and a way to each page.
fn guide(body: El, s: &Studio, k: &Kit) -> El {
    let Some(scene) = s.open_scenario() else {
        return body;
    };
    let steps = steps(scene);
    let next = steps.iter().position(|step| !step.done);
    let mut list = col().w_full().min_w(0.0).key("scenario-guide");
    for (index, step) in steps.iter().enumerate() {
        let last = index + 1 == steps.len();
        let mark = if step.done {
            icon(k.glyph.check, 14.0).color(shell::bone())
        } else {
            text((index + 1).to_string())
                .font(crate::parts::Type::Fine.style(k))
                .color(crate::parts::ink(k))
        };
        let disc = row()
            .w(26.0)
            .h(26.0)
            .min_w(26.0)
            .center_y()
            .justify_center()
            .radius(13.0)
            .border(1.0, crate::parts::ink(k))
            .fill(if step.done {
                crate::parts::ink(k)
            } else {
                rune::Color::TRANSPARENT
            })
            .child(mark);
        let words = col()
            .grow(1.0)
            .min_w(0.0)
            .gap(2.0)
            .child(crate::parts::words(
                k,
                crate::parts::Type::Heading,
                step.name,
            ))
            .child(crate::parts::quiet_words(
                k,
                crate::parts::Type::Body,
                &step.so_far,
            ));
        let mut line = row()
            .w_full()
            .min_w(0.0)
            .gap(14.0)
            .py(12.0)
            .center_y()
            .key(format!("scenario-step-{index}"))
            .label(format!(
                "Step {}, {}. {}. {}",
                index + 1,
                step.name,
                if step.done { "Done" } else { "To do" },
                step.so_far
            ))
            .child(disc)
            .child(words);
        if !last {
            line = line.border_sides([0.0, 0.0, 1.0, 0.0], crate::parts::line(k));
        }
        if let Some(page) = step.page {
            let rank = if next == Some(index) && !last {
                crate::parts::Rank::Main
            } else {
                crate::parts::Rank::Normal
            };
            let to = page.index();
            line = line.child(crate::parts::button(
                k,
                rank,
                if last { "Playtests" } else { "Open" },
                format!("scenario-step-open-{index}"),
                move |s: &mut Studio| s.set_section(to),
            ));
        }
        list = list.child(line);
    }
    body.child(crate::paper::section_title(k, "What to build"))
        .child(list)
}

fn opening(body: El, s: &Studio, k: &Kit, layer: &mut Vec<El>) -> El {
    body.child(place_choice(k, s, layer, "Starting place", "starting"))
        .child(area(k, s, "Opening, read aloud", "setup"))
        .child(area(k, s, "Narration voice", "voice"))
}

fn basics(body: El, s: &Studio, k: &Kit, layer: &mut Vec<El>) -> El {
    let mut basics = body;
    if let Some(scene) = s.open_scenario() {
        if scene.built_in && !s.catalog_owner() {
            basics = basics
                .child(shell::prose(k, &scene.title).key("scenario-title-locked"))
                .child(shell::shop_credit_pills(k, &scene.credit))
                .child(scenario_art(s, k, layer))
                .child(area(k, s, "Description", "description"))
                .child(scenario_ruleset(s, k, layer));
        } else {
            basics = basics
                .child(line(k, s, "Title", "name"))
                .child(area(k, s, "Description", "description"))
                .child(scenario_ruleset(s, k, layer))
                .child(scenario_art(s, k, layer))
                .child(shell::kicker(k, "Credits"))
                .child(shell::credit_editor(k, s, "scenario", |s, role, value| {
                    s.set_scenario_credit_field(role, value);
                }));
        }
    } else {
        basics = basics
            .child(line(k, s, "Title", "name"))
            .child(scenario_art(s, k, layer))
            .child(area(k, s, "Description", "description"))
            .child(scenario_ruleset(s, k, layer));
    }
    basics.child(shell::kicker(k, "Save as a file")).child(
        row()
            .gap(8.0)
            .child(export_button(k, "YAML", "yaml"))
            .child(export_button(k, "JSON", "json")),
    )
}

fn export_button(k: &Kit, label: &'static str, encoding: &'static str) -> El {
    Button::new(label)
        .variant(ButtonVariant::Outline)
        .help("Save this scenario as a file you can import again")
        .on_press(move |s: &mut Studio| s.export_scenario(encoding))
        .build(k)
        .key(format!("export-{encoding}"))
}

fn item_kinds(s: &Studio, id: &str) -> Vec<(String, String)> {
    s.open_scenario()
        .and_then(|scene| scene.items.iter().find(|item| item.id == id))
        .into_iter()
        .flat_map(|item| item.kinds())
        .map(|(id, label)| pair(id, label))
        .collect()
}

fn draft_actions(s: &Studio, k: &Kit) -> El {
    let promote = matches!(
        s.selection,
        Selection::Person(_) | Selection::Item(_) | Selection::Threat(_)
    );
    let reorder = matches!(
        s.selection,
        Selection::Place(_)
            | Selection::Feature { .. }
            | Selection::Person(_)
            | Selection::Item(_)
            | Selection::Threat(_)
            | Selection::Sheet(_)
            | Selection::Reaction(_)
            | Selection::Fact(_)
            | Selection::Aim(_)
    );
    if !promote && !reorder {
        return col();
    }
    let mut actions = row().gap(6.0).pt(8.0).w_full();
    if promote {
        actions = actions.child(shell::icon_action(
            k,
            &icons::CHEST,
            "Add to kit",
            "kit-promote",
            |s: &mut Studio| s.promote_selection_to_kit(),
        ));
    }
    if reorder {
        actions = actions
            .child(shell::icon_action(
                k,
                k.glyph.chevron_up,
                "Move up",
                "board-row-up",
                |s: &mut Studio| keep_tab(s, |s| s.edit_entity_order(Some(-1))),
            ))
            .child(shell::icon_action(
                k,
                k.glyph.chevron_down,
                "Move down",
                "board-row-down",
                |s: &mut Studio| keep_tab(s, |s| s.edit_entity_order(Some(1))),
            ))
            .child(shell::icon_action(
                k,
                &icons::TRASH,
                "Remove from draft",
                "board-row-remove",
                |s: &mut Studio| s.edit_entity_order(None),
            ));
    }
    actions
}

fn kit_stamps(s: &Studio, k: &Kit) -> El {
    let stamp_kind = match s.section {
        crate::model::Section::People => "npcs",
        crate::model::Section::Items | crate::model::Section::Weapons => "items",
        crate::model::Section::Flow => "enemies",
        _ => "",
    };
    if stamp_kind.is_empty() {
        return col();
    }
    let stamps = s.kit_template_names(stamp_kind);
    if stamps.is_empty() {
        return col();
    }
    let mut column = col().w_full().gap(6.0).pt(8.0);
    column = column.child(shell::kicker(k, "From kit"));
    for (id, name) in stamps.into_iter().take(12) {
        let kind = stamp_kind.to_string();
        let template = id.clone();
        let tip = format!("Stamp {name} into the draft");
        column = column.child(
            Button::new(name.as_str())
                .variant(ButtonVariant::Outline)
                .icon(shell::plus_mark())
                .help(tip)
                .on_press(move |s: &mut Studio| s.stamp_from_kit(&kind, &template))
                .build(k)
                .key(format!("kit-stamp-{stamp_kind}-{id}")),
        );
    }
    column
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
    column.child(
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
                        s.status = "Ruleset changed. Save for new campaigns.".into();
                    }
                }
            })
            .build(k, layer),
    )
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
        .child(shell::kicker(k, "Cover"))
        .child(
            Select::new("pick-art", &options)
                .appearance(SelectAppearance::Field)
                .fill()
                .label("Cover")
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
                    if next.is_empty() {
                        s.set_draft("art", "");
                        return;
                    }
                    if let Some((owner, name)) = next.split_once('|') {
                        if let Some(stored) = s.adopt_scenario_art(owner, name) {
                            s.set_draft("art", &stored);
                        }
                    } else {
                        s.set_draft("art", &next);
                    }
                })
                .build(k, layer),
        )
        .child(art_plate(s))
}

fn library_art(s: &Studio) -> Vec<(String, String)> {
    let mut choices = vec![("No art".to_string(), String::new())];
    let mut labels = vec!["No art".to_string()];
    for file in crate::assets::on_machine(&s.scenarios) {
        if !file.art && !file.portrait {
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
        let path = crate::audio::picture_path(&file, &name)?;
        crate::pictures::open(&path)
    });
    let mut plate = el()
        .key("scenario-art-plate")
        .w(160.0)
        .h(234.0)
        .radius(2.0)
        .fill(shell::color("#121A24"))
        .border(1.0, shell::color("#243447"))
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
    let mut column = col().w_full().gap(8.0).child(
        row()
            .w_full()
            .gap(6.0)
            .items_center()
            .child(shell::kicker_inline(k, "Triggers").grow(1.0).min_w(0.0))
            .child(shell::icon_action(
                k,
                shell::plus_mark(),
                "Add trigger",
                format!("add-trigger-{bed}"),
                move |s: &mut Studio| keep_tab(s, |s| s.add_bed_trigger(&add_bed)),
            )),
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
                .child(row().w_full().justify_end().child(shell::icon_action_ghost(
                    k,
                    &icons::TRASH,
                    "Remove trigger",
                    format!("remove-trigger-{bed}-{index}"),
                    move |s: &mut Studio| keep_tab(s, |s| s.remove_bed_trigger(&remove_bed, index)),
                ))),
        );
    }
    if count > 0 {
        column = column.child(shell::prose(
            k,
            "The table does not play triggers yet. Remove them before you save.",
        ));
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
    let mut column = col().w_full().gap(8.0).child(
        row()
            .w_full()
            .gap(6.0)
            .items_center()
            .child(
                shell::kicker_inline(k, "Ambience layers")
                    .grow(1.0)
                    .min_w(0.0),
            )
            .child(shell::icon_action(
                k,
                shell::plus_mark(),
                "Add layer",
                "add-layer",
                |s: &mut Studio| keep_tab(s, |s| s.add_layer()),
            )),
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
                .child(row().w_full().justify_end().child(shell::icon_action_ghost(
                    k,
                    &icons::TRASH,
                    "Remove layer",
                    format!("remove-layer-{index}"),
                    move |s: &mut Studio| keep_tab(s, |s| s.remove_layer(index)),
                ))),
        );
    }
    column
}

/// Asking for the carried item, then forcing it. Each route names the ability
/// that rolls and the pool points it spends (hit or miss). The force route can
/// stay shut until the ask has been refused. Blank means the engine's old pair.
fn knife_routes(k: &Kit, s: &Studio, layer: &mut Vec<El>) -> El {
    let mut abilities = vec![pair("", "Default")];
    abilities.extend(fields::ability_choices(s, false));
    let force_pick = abilities.clone();
    col()
        .w_full()
        .gap(8.0)
        .child(shell::prose(
            k,
            "Asking for the item rolls the ask ability; a miss is his refusal. \
             The force route then rolls its own ability and, when marked, only \
             opens after that refusal. Leave blank to keep the old Insight ask \
             and Finesse take.",
        ))
        .child(draft_select(
            k,
            s,
            layer,
            "He mentions it when",
            "knife.revealed_by",
            vec![
                pair("", "Offered from the start"),
                pair("ask", "You question him"),
            ],
        ))
        .children(
            knife_mention_warning(s)
                .map(|text| shell::prose(k, &text).key("inspect-knife-mention-warning")),
        )
        .child(draft_select(
            k,
            s,
            layer,
            "Ask with",
            "knife.ask.ability",
            abilities,
        ))
        .child(line(k, s, "Ask costs (points)", "knife.ask.cost"))
        .child(draft_select(
            k,
            s,
            layer,
            "Force with",
            "knife.force.ability",
            force_pick,
        ))
        .child(line(k, s, "Force DC", "knife.force.dc"))
        .child(line(k, s, "Force costs (points)", "knife.force.cost"))
        .child(flag(
            k,
            s,
            "Force only after he refuses",
            "knife.force.needs_refusal",
        ))
}

/// A knife route needs a reachable mention: the question has to be authored and
/// has to actually bring the item up, or the route can never open (D-035).
fn knife_mention_warning(s: &Studio) -> Option<String> {
    let draft = |key: &str| {
        s.drafts
            .get(key)
            .map(|edit| edit.text.trim().to_string())
            .unwrap_or_default()
    };
    let has_routes = ["knife.ask.ability", "knife.force.ability"]
        .iter()
        .any(|key| !draft(key).is_empty());
    let topic = draft("knife.revealed_by");
    if topic.is_empty() {
        return has_routes.then(|| {
            "Warning: no mention is set, so the knife can be asked for before he \
             ever brings it up."
                .to_string()
        });
    }
    let reply = draft(&format!("line.{topic}")).to_lowercase();
    if reply.is_empty() {
        return Some(format!(
            "Warning: the '{topic}' line is empty, so he never mentions the knife \
             and the routes can never open."
        ));
    }
    let names_it = |word: &str| {
        reply
            .split(|c: char| !c.is_alphanumeric())
            .any(|part| part == word)
    };
    (!names_it("knife") && !names_it("blade")).then(|| {
        format!(
            "Warning: the '{topic}' line never mentions the knife, so the routes \
             open on a reply that does not bring it up."
        )
    })
}

/// The scenario's facts as a bound menu: a blank first row, then each fact by id.
fn fact_options(s: &Studio, blank: &str) -> Vec<(String, String)> {
    let mut options = vec![pair("", blank)];
    if let Some(scene) = s.open_scenario() {
        for fact in &scene.facts {
            let text: String = fact.text.chars().take(52).collect();
            options.push(reference(&fact.id, text.trim()));
        }
    }
    options
}

/// An aim's reword needs both halves: the fact it waits on and the new wording.
fn aim_update_warning(s: &Studio) -> Option<String> {
    let draft = |key: &str| {
        s.drafts
            .get(key)
            .map(|edit| edit.text.trim().to_string())
            .unwrap_or_default()
    };
    let (fact, text) = (draft("update.fact"), draft("update.text"));
    match (fact.is_empty(), text.is_empty()) {
        (true, false) => {
            Some("Warning: pick the fact that rewords this aim, or clear the new wording.".into())
        }
        (false, true) => {
            Some("Warning: the new wording is empty, so the aim never changes.".into())
        }
        _ => None,
    }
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
    use crate::sheet_parts::{Parts, entry_button, parts};
    let Some(sheet) = s.selected_sheet() else {
        return col();
    };
    let mut column = col().w_full().gap(8.0);
    for field in &sheet.fields {
        // How they look is on the first tab.
        if enedi_core::scene_graph::LOOKS.contains(&field.key.as_str()) {
            continue;
        }
        let label = field.key.replace('_', " ");
        let draft = format!("sheet.{}", field.key);
        column = match parts(field) {
            Parts::Plain if !field.long => column.child(line_owned(k, s, &label, draft)),
            Parts::Plain | Parts::Json => column.child(area_owned(k, s, &label, draft)),
            Parts::Lines(_) => column.child(area_owned(
                k,
                s,
                &format!("{label}, one on each line"),
                draft,
            )),
            Parts::Dice(dice) => {
                let mut group = column.child(shell::kicker(k, &label));
                for (die, _) in dice {
                    let key = format!("{draft}.={die}");
                    group = group.child(line_owned(k, s, &format!("{die} faces"), key));
                }
                group
            }
            Parts::Named(rows) => {
                let mut group = column.child(shell::kicker(k, &label));
                for (name, _) in rows {
                    let (field, entry) = (field.key.clone(), name.clone());
                    group = group.child(
                        row()
                            .w_full()
                            .gap(8.0)
                            .items_end()
                            .child(
                                line_owned(k, s, &name, format!("{draft}.={name}"))
                                    .grow(1.0)
                                    .min_w(0.0),
                            )
                            .child(entry_button(
                                k,
                                "Remove",
                                format!("drop-{draft}-{name}"),
                                move |s| s.remove_sheet_entry(&field, &entry),
                            )),
                    );
                }
                let key = field.key.clone();
                group.child(
                    row()
                        .w_full()
                        .gap(8.0)
                        .items_end()
                        .child(
                            line_owned(k, s, "Another, as Name: value", format!("{draft}.+"))
                                .grow(1.0)
                                .min_w(0.0),
                        )
                        .child(entry_button(k, "Add", format!("add-{draft}"), move |s| {
                            s.add_sheet_entry(&key)
                        })),
                )
            }
        };
    }
    let missing = s.missing_sheet_fields();
    if !missing.is_empty() {
        let names: Vec<String> = missing
            .iter()
            .map(|field| field.key.replace('_', " "))
            .collect();
        column = column
            .child(shell::prose(
                k,
                &format!("This ruleset's characters also have: {}.", names.join(", ")),
            ))
            .child(entry_button(
                k,
                "Add these fields",
                "add-sheet-fields".into(),
                |s| s.add_missing_sheet_fields(),
            ));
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
    let open_file = s
        .open_scenario()
        .map(|scene| scene.file.clone())
        .unwrap_or_default();
    let mut picks: Vec<(String, String)> = vec![("".into(), "Silence".into())];
    let mut seen_names = std::collections::HashSet::new();
    for name in s.audio_names() {
        if name == "Silence" || !seen_names.insert(name.clone()) {
            continue;
        }
        picks.push((format!("{open_file}|{name}"), name));
    }
    for file in crate::assets::on_machine(&s.scenarios) {
        if !crate::assets::is_sound(&file) || file.file == open_file {
            continue;
        }
        if file.file != crate::assets::LIBRARY {
            continue;
        }
        if !seen_names.insert(file.name.clone()) {
            continue;
        }
        picks.push((
            format!("{}|{}", file.file, file.name),
            format!("{} · Library", file.name),
        ));
    }
    if !current.is_empty()
        && !picks
            .iter()
            .any(|(token, _)| token.ends_with(&format!("|{current}")) || token == &current)
    {
        picks.push((current.clone(), format!("{current} (authored)")));
    }
    let shown = if current.is_empty() {
        "Silence".to_string()
    } else {
        picks
            .iter()
            .find(|(token, _)| token == &current || token.ends_with(&format!("|{current}")))
            .map(|(_, label)| label.clone())
            .unwrap_or_else(|| current.clone())
    };
    let menu = format!("pick-{file_key}");
    let open = s.audio_menu == menu;
    let choose_key = file_key.to_string();
    let toggle_key = menu.clone();
    let close_key = menu.clone();
    let pick_map = picks.clone();
    let labels: Vec<String> = picks.iter().map(|(_, label)| label.clone()).collect();
    let mut column = col()
        .w_full()
        .gap(6.0)
        .child(shell::kicker(k, label))
        .child(
            Select::new(&menu, &labels)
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
                    s.audio_menu.clear();
                    if value == "Silence" {
                        s.set_draft(&choose_key, "");
                        return;
                    }
                    let Some((token, _)) = pick_map.iter().find(|(_, label)| label == value) else {
                        return;
                    };
                    if let Some((owner, name)) = token.split_once('|') {
                        if let Some(local) = s.adopt_into_open(owner, name, "audio") {
                            s.set_draft(&choose_key, &local);
                        }
                    } else {
                        s.set_draft(&choose_key, token);
                    }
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
            .on_press_tx(move |s: &mut Studio, tx: &mut Tx| {
                s.pick_loop(&upload_key, tx);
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

fn door_flag(s: &Studio, place: &crate::model::Place, exit: &str, field: &str) -> bool {
    let key = format!("door.{exit}.{field}");
    s.drafts
        .get(&key)
        .map(|edit| edit.text == "true")
        .unwrap_or_else(|| {
            place
                .doors
                .iter()
                .find(|door| door.to == exit)
                .is_some_and(|door| match field {
                    "locked" => door.locked,
                    "force" => door.force,
                    _ => false,
                })
        })
}

fn doors(mut column: El, s: &Studio, k: &Kit, layer: &mut Vec<El>, from: &str) -> El {
    let Some(scene) = s.open_scenario() else {
        return column;
    };
    let Some(place) = scene.places.iter().find(|place| place.id == from) else {
        return column;
    };
    let items = std::iter::once(pair("", "None"))
        .chain(
            scene
                .items
                .iter()
                .map(|item| reference(&item.id, &item.name)),
        )
        .collect::<Vec<_>>();
    let features = std::iter::once(pair("", "None"))
        .chain(place.features.iter().map(|feature| {
            let label = if feature.name.trim().is_empty() {
                feature.id.clone()
            } else {
                feature.name.clone()
            };
            reference(&feature.id, &label)
        }))
        .collect::<Vec<_>>();
    let abilities = std::iter::once(pair("", "None"))
        .chain(fields::ability_choices(s, false))
        .collect::<Vec<_>>();
    let steps = s.scene_plays_by_steps();
    for exit in &place.exits {
        let name = scene
            .places
            .iter()
            .find(|place| &place.id == exit)
            .map(|place| reference(&place.id, &place.name).1)
            .unwrap_or_else(|| exit.clone());
        let to = exit.clone();
        let from_id = from.to_string();
        let locked = door_flag(s, place, exit, "locked");
        let force = door_flag(s, place, exit, "force");
        let mut card = col()
            .w_full()
            .min_w(0.0)
            .gap(6.0)
            .child(shell::kicker(k, &name))
            .child(door_lock(k, s, place, exit));
        if locked {
            card = card
                .child(line_owned(k, s, "Hint", format!("door.{exit}.hint")))
                .child(shell::kicker(k, "Opens with"))
                .child(draft_select(
                    k,
                    s,
                    layer,
                    "Key",
                    &format!("door.{exit}.opens"),
                    items.clone(),
                ))
                .child(draft_select(
                    k,
                    s,
                    layer,
                    "Puzzle",
                    &format!("door.{exit}.feature"),
                    features.clone(),
                ))
                .children((!steps).then(|| door_force_toggle(k, s, place, exit)));
            if force && !steps {
                card = card
                    .child(line_owned(
                        k,
                        s,
                        "Action",
                        format!("door.{exit}.force.label"),
                    ))
                    .child(draft_select(
                        k,
                        s,
                        layer,
                        "Ability",
                        &format!("door.{exit}.force.ability"),
                        abilities.clone(),
                    ))
                    .child(line_owned(k, s, "Cost", format!("door.{exit}.force.cost")))
                    .child(line_owned(k, s, "DC", format!("door.{exit}.force.dc")))
                    .child(line_owned(
                        k,
                        s,
                        "Hurt on partial",
                        format!("door.{exit}.force.partial_damage"),
                    ))
                    .child(line_owned(
                        k,
                        s,
                        "Hurt on fail",
                        format!("door.{exit}.force.fail_damage"),
                    ))
                    .child(area_owned(
                        k,
                        s,
                        "Success",
                        format!("door.{exit}.force.success"),
                    ))
                    .child(area_owned(
                        k,
                        s,
                        "Partial",
                        format!("door.{exit}.force.partial_line"),
                    ))
                    .child(area_owned(k, s, "Fail", format!("door.{exit}.force.fail")));
            }
        }
        card = card.child(
            Button::new(format!("Remove {name}"))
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
        column = column.child(card);
    }
    let inbound = scene
        .places
        .iter()
        .filter(|other| other.id != from && other.exits.iter().any(|exit| exit == from))
        .collect::<Vec<_>>();
    if !inbound.is_empty() {
        column = column.child(shell::kicker(k, "Ways in"));
        for other in inbound {
            let name = reference(&other.id, &other.name).1;
            let already = place.exits.iter().any(|exit| exit == &other.id);
            let from_id = from.to_string();
            let back = other.id.clone();
            column = column.child(if already {
                shell::prose(k, &format!("From {name} (linked)"))
            } else {
                Button::new(format!("Add return from {name}"))
                    .variant(ButtonVariant::Outline)
                    .on_press(move |s: &mut Studio| {
                        keep_tab(s, |s| {
                            s.connect(&from_id, &back);
                            s.dirty = true;
                        })
                    })
                    .build(k)
                    .key(format!("door-return-{from}-{}", other.id))
            });
        }
    }
    let destinations = scene
        .places
        .iter()
        .filter(|to| to.id != from && !place.exits.contains(&to.id))
        .map(|to| reference(&to.id, &to.name))
        .collect::<Vec<_>>();
    if destinations.is_empty() {
        return column;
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

fn door_draft_keys(exit: &str) -> impl Iterator<Item = String> + '_ {
    [
        "opens",
        "feature",
        "fact",
        "hint",
        "force",
        "force.label",
        "force.ability",
        "force.tag",
        "force.dc",
        "force.partial",
        "force.cost_ability",
        "force.cost",
        "force.fail",
        "force.partial_line",
        "force.success",
        "force.partial_damage",
        "force.fail_damage",
    ]
    .into_iter()
    .map(move |suffix| format!("door.{exit}.{suffix}"))
}

fn door_lock(k: &Kit, s: &Studio, place: &crate::model::Place, exit: &str) -> El {
    let locked_key = format!("door.{exit}.locked");
    let on = door_flag(s, place, exit, "locked");
    let exit = exit.to_string();
    Button::new(if on { "Locked" } else { "Unlocked" })
        .variant(if on {
            ButtonVariant::Submit
        } else {
            ButtonVariant::Outline
        })
        .on_press(move |s: &mut Studio| {
            let locked_key = format!("door.{exit}.locked");
            if on {
                s.set_draft(&locked_key, "false");
                for key in door_draft_keys(&exit) {
                    s.set_draft(&key, "");
                }
            } else {
                s.set_draft(&locked_key, "true");
                for key in door_draft_keys(&exit) {
                    if !s.drafts.contains_key(&key) {
                        s.set_draft(&key, "");
                    }
                }
            }
        })
        .build(k)
        .key(format!("door-lock-{locked_key}"))
}

fn door_force_toggle(k: &Kit, s: &Studio, place: &crate::model::Place, exit: &str) -> El {
    let force_key = format!("door.{exit}.force");
    let on = door_flag(s, place, exit, "force");
    let exit = exit.to_string();
    Button::new(if on { "Force: on" } else { "Force: off" })
        .variant(if on {
            ButtonVariant::Submit
        } else {
            ButtonVariant::Outline
        })
        .on_press(move |s: &mut Studio| {
            let force_key = format!("door.{exit}.force");
            s.set_draft(&force_key, if on { "false" } else { "true" });
            if !on {
                // Cost spends the same ability as the check unless authored otherwise.
                let ability = s
                    .drafts
                    .get(&format!("door.{exit}.force.ability"))
                    .map(|edit| edit.text.clone())
                    .unwrap_or_default();
                let cost_key = format!("door.{exit}.force.cost_ability");
                if s.drafts
                    .get(&cost_key)
                    .is_none_or(|edit| edit.text.trim().is_empty())
                    && !ability.trim().is_empty()
                {
                    s.set_draft(&cost_key, &ability);
                }
            }
        })
        .build(k)
        .key(format!("door-force-{force_key}"))
}

fn portrait_choice(k: &Kit, s: &Studio, layer: &mut Vec<El>) -> El {
    let open = s
        .open_scenario()
        .map(|scene| scene.file.clone())
        .unwrap_or_default();
    let mut options = vec![pair("", "No portrait")];
    for file in crate::assets::on_machine(&s.scenarios) {
        if !file.portrait {
            continue;
        }
        let token = format!("{}|{}", file.file, file.name);
        let label = if file.file == open {
            file.name.clone()
        } else {
            format!("{} · {}", file.name, file.scenario)
        };
        options.push((token, label));
    }
    let current = s
        .drafts
        .get("portrait")
        .map(|edit| edit.text.clone())
        .unwrap_or_default();
    // Authored bare names map to the open scenario's file for display.
    let current_token = if current.is_empty() || current.contains('|') {
        current
    } else if !open.is_empty() {
        format!("{open}|{current}")
    } else {
        current
    };
    select(
        k,
        s,
        layer,
        "Portrait",
        "portrait",
        &current_token,
        options,
        move |s, value| {
            if value.is_empty() {
                s.set_draft("portrait", "");
                return;
            }
            let Some((owner, name)) = value.split_once('|') else {
                s.set_draft("portrait", value);
                return;
            };
            if let Some(local) = s.adopt_into_open(owner, name, "portraits") {
                s.set_draft("portrait", &local);
            }
        },
    )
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
    // A choice in the panel shows its name above it, as a line or an area does.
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

/// A choice with its name above it. Pages that already title the control call [`select_bare`].
fn select(
    k: &Kit,
    s: &Studio,
    layer: &mut Vec<El>,
    label: &str,
    id: &str,
    current: &str,
    options: Vec<(String, String)>,
    choose: impl Fn(&mut Studio, &str) + Clone + 'static,
) -> El {
    let control = select_bare(k, s, layer, label, id, current, options, choose);
    Field::new()
        .label(label)
        .control(control)
        .build(k)
        .key(format!("inspect-field-{id}"))
}

fn select_bare(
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

/// Matches or tinder: carrying the item lets the player relight a flame.
pub(crate) fn kindles_toggle(k: &Kit, s: &Studio) -> El {
    let on = s
        .drafts
        .get("kindles")
        .is_some_and(|edit| edit.text == "true");
    Button::new(if on {
        "Lights a flame: on"
    } else {
        "Lights a flame: off"
    })
    .variant(if on {
        ButtonVariant::Submit
    } else {
        ButtonVariant::Outline
    })
    .help("Matches, tinder: carrying it lets the player relight a put-out light")
    .on_press(move |s: &mut Studio| s.set_draft("kindles", if on { "false" } else { "true" }))
    .build(k)
}

/// A light source's "Starts lit" toggle; the draft reads `false` only when it starts put out.
pub(crate) fn starts_lit(k: &Kit, s: &Studio) -> El {
    let on = s.drafts.get("lit").is_none_or(|edit| edit.text != "false");
    Button::new(if on {
        "Starts lit: on"
    } else {
        "Starts lit: off"
    })
    .variant(if on {
        ButtonVariant::Submit
    } else {
        ButtonVariant::Outline
    })
    .help("Off means the scenario starts with this light put out; the player can light it")
    .on_press(move |s: &mut Studio| s.set_draft("lit", if on { "false" } else { "true" }))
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
            source_journal: None,
            play: Default::default(),
            description: String::new(),
            setup: String::new(),
            voice: String::new(),
            credit: Default::default(),
            built_in: false,
            art: String::new(),
            starting: "here".into(),
            ending: String::new(),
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
            reactions: Vec::new(),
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
        rt.state.set_draft("door.there.opens", "key");
        rt.state.commit_selection();
        let door = &rt.state.open_scenario().unwrap().places[0].doors[0];
        assert!(door.locked);
        assert_eq!(door.opens_with, "key");
        press(&mut rt, "door-lock-door.there.locked");
        rt.state.commit_selection();
        assert!(rt.state.open_scenario().unwrap().places[0].doors.is_empty());
    }

    #[test]
    fn doors_force_draft_commits_into_the_door_model() {
        let mut rt = runtime();
        press(&mut rt, "inspector-tab-Doors");
        press(&mut rt, "inspect-select-exit:here-trigger");
        press(&mut rt, "option0");
        press(&mut rt, "door-lock-door.there.locked");
        press(&mut rt, "door-force-door.there.force");
        rt.state.set_draft("door.there.force.ability", "Brawn");
        rt.state.set_draft("door.there.force.cost", "2");
        rt.state.set_draft("door.there.force.dc", "12");
        rt.state.set_draft("door.there.force.partial_damage", "1");
        rt.state.set_draft("door.there.hint", "Barred.");
        rt.state.commit_selection();
        let door = &rt.state.open_scenario().unwrap().places[0].doors[0];
        assert!(door.locked);
        assert!(door.force);
        assert_eq!(door.force_ability, "Brawn");
        assert_eq!(door.force_cost_ability, "Brawn");
        assert_eq!(door.force_cost, "2");
        assert_eq!(door.force_dc, "12");
        assert_eq!(door.force_partial_damage, "1");
        assert_eq!(door.hint, "Barred.");
    }

    #[test]
    fn doors_tab_renders_causeway_kiosk_force_lock() {
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../engine/tests/python_games/scenarios/nightmare_dicebound.yaml");
        let scene = crate::catalog::read_scenario(&path).expect("nightmare scenario");
        let door = scene
            .places
            .iter()
            .find(|place| place.id == "the-causeway")
            .expect("causeway")
            .doors
            .iter()
            .find(|door| door.to == "the-kiosk")
            .expect("kiosk lock from exit_locks");
        assert!(door.locked);
        assert!(door.force);
        assert_eq!(door.opens_with, "kiosk-door-key");
        assert_eq!(door.force_ability, "Brawn");

        let mut s = Studio::sample();
        s.books_before_steps();
        s.scenarios = vec![scene];
        s.choose_scenario(&s.scenarios[0].id.clone());
        s.select_place("the-causeway");
        let mut rt = Runtime::new(
            s,
            inspector,
            (360.0, 1400.0),
            Env {
                system_dark: true,
                scale: 1.0,
            },
        );
        rt.frame(0.0);
        press(&mut rt, "inspector-tab-Doors");
        assert!(rt.find("door-lock-door.the-kiosk.locked").is_some());
        assert!(rt.find("door-force-door.the-kiosk.force").is_some());
        // Expand force fields and keep framing — catches layout panics on the full lock.
        press(&mut rt, "door-force-door.the-kiosk.force");
        for _ in 0..3 {
            rt.frame(1.0 / 60.0);
        }
        assert!(rt.find("door-force-door.the-kiosk.force").is_some());
    }

    fn skiffman_runtime(editable: bool) -> Runtime<Studio> {
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../engine/tests/python_games/scenarios/nightmare_dicebound.yaml");
        let mut scene = crate::catalog::read_scenario(&path).expect("nightmare scenario");
        scene.built_in = !editable;
        let mut s = Studio::sample();
        s.books_before_steps();
        s.scenarios = vec![scene];
        s.choose_scenario(&s.scenarios[0].id.clone());
        s.select_person("the-captain");
        let mut rt = Runtime::new(
            s,
            inspector,
            (360.0, 2400.0),
            Env {
                system_dark: true,
                scale: 1.0,
            },
        );
        rt.frame(0.0);
        rt
    }

    fn aim_runtime(editable: bool) -> Runtime<Studio> {
        let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../engine/tests/python_games/scenarios/nightmare_dicebound.yaml");
        let mut scene = crate::catalog::read_scenario(&path).expect("nightmare scenario");
        scene.built_in = !editable;
        let mut s = Studio::sample();
        s.scenarios = vec![scene];
        s.choose_scenario(&s.scenarios[0].id.clone());
        s.select_aim(0);
        let mut rt = Runtime::new(
            s,
            inspector,
            (360.0, 2400.0),
            Env {
                system_dark: true,
                scale: 1.0,
            },
        );
        rt.frame(0.0);
        rt
    }

    #[test]
    fn the_lodgings_aim_shows_both_wordings_and_the_fact_that_swaps_them() {
        let mut rt = aim_runtime(false);
        let aim = rt.state.open_scenario().unwrap().aims[0].clone();
        assert_eq!(aim.name, "Find Jamerson's Lodgings");
        assert_eq!(aim.description, "Find out where Jamerson was staying.");
        assert_eq!(aim.update_fact, "lodging-address");
        assert_eq!(
            aim.update_text,
            "Find Inspector Jamerson at the Harbour Inn, Room 3."
        );
        // Bound picker for the fact, typed text for the wording; no warning.
        assert!(rt.find("inspect-select-update.fact-trigger").is_some());
        assert!(rt.find("inspect-aim-update-warning").is_none());
        assert_eq!(rt.state.drafts["update.fact"].text, "lodging-address");
        // The picker offers the scenario's facts (blank row first).
        press(&mut rt, "inspect-select-update.fact-trigger");
        assert!(rt.find("option1").is_some());
        // The visibility tab gates the aim on a bound fact too.
        press(&mut rt, "option0");
        press(&mut rt, "inspector-tab-Visibility");
        assert!(rt.find("inspect-select-requires_fact-trigger").is_some());
    }

    #[test]
    fn the_aim_reword_commits_clears_and_warns_through_drafts() {
        let mut rt = aim_runtime(true);
        rt.state.set_draft("update.fact", "lodging-found");
        rt.state.set_draft("update.text", "Search the room.");
        rt.state.set_draft("requires_fact", "lodging-trail");
        rt.state.commit_selection();
        let aim = rt.state.open_scenario().unwrap().aims[0].clone();
        assert_eq!(aim.update_fact, "lodging-found");
        assert_eq!(aim.update_text, "Search the room.");
        assert_eq!(aim.requires_fact, "lodging-trail");
        assert_eq!(aim.description, "Find out where Jamerson was staying.");
        assert!(rt.state.dirty);
        // Half a reword warns, in the inspector and in the helper.
        rt.state.set_draft("update.fact", "");
        assert!(
            super::aim_update_warning(&rt.state)
                .unwrap()
                .contains("pick the fact")
        );
        rt.state.set_draft("update.fact", "lodging-found");
        rt.state.set_draft("update.text", "");
        assert!(
            super::aim_update_warning(&rt.state)
                .unwrap()
                .contains("never changes")
        );
        rt.state.set_draft("update.text", "Search the room.");
        assert!(super::aim_update_warning(&rt.state).is_none());
        // Clearing both removes the reword.
        rt.state.set_draft("update.fact", "");
        rt.state.set_draft("update.text", "");
        rt.state.commit_selection();
        let aim = rt.state.open_scenario().unwrap().aims[0].clone();
        assert!(aim.update_fact.is_empty() && aim.update_text.is_empty());
    }

    #[test]
    fn the_skiffman_lines_tab_shows_the_ask_then_force_knife_routes() {
        let mut rt = skiffman_runtime(false);
        let captain = rt
            .state
            .open_scenario()
            .unwrap()
            .people
            .iter()
            .find(|person| person.id == "the-captain")
            .unwrap()
            .clone();
        // Authored: ask with Insight, force with Brawn once he has refused.
        assert_eq!(captain.knife_dc, "12");
        assert_eq!(captain.knife.revealed_by, "ask");
        assert_eq!(captain.knife.ask_ability, "Insight");
        assert_eq!(captain.knife.ask_cost, "1");
        assert_eq!(captain.knife.force_ability, "Brawn");
        assert_eq!(captain.knife.force_dc, "12");
        assert_eq!(captain.knife.force_cost, "1");
        assert!(captain.knife.force_needs_refusal);
        for key in [
            "knife_resolve",
            "knife_force",
            "knife_force_fail",
            "knife_hold",
            "knife_fail",
        ] {
            assert!(
                captain
                    .lines
                    .iter()
                    .any(|(row, text)| row == key && !text.is_empty()),
                "{key} is authored"
            );
        }
        press(&mut rt, "inspector-tab-Lines");
        assert!(rt.find("inspector-page-Person-Lines").is_some());
        // Bound ability pickers, not free text.
        assert!(
            rt.find("inspect-select-knife.revealed_by-trigger")
                .is_some()
        );
        assert!(
            rt.find("inspect-select-knife.ask.ability-trigger")
                .is_some()
        );
        assert!(
            rt.find("inspect-select-knife.force.ability-trigger")
                .is_some()
        );
        // The authored question mentions the knife: no warning.
        assert!(rt.find("inspect-knife-mention-warning").is_none());
        let drafts = &rt.state.drafts;
        assert_eq!(drafts["knife.revealed_by"].text, "ask");
        assert_eq!(drafts["knife.ask.ability"].text, "Insight");
        assert_eq!(drafts["knife.force.ability"].text, "Brawn");
        assert_eq!(drafts["knife.force.needs_refusal"].text, "true");
        // The ability menu offers the ruleset's attributes.
        press(&mut rt, "inspect-select-knife.force.ability-trigger");
        assert!(rt.find("option1").is_some());
        press(&mut rt, "option0");
        assert_eq!(rt.state.drafts["knife.force.ability"].text, "");
    }

    #[test]
    fn the_knife_mention_picker_commits_and_warns_when_unreachable() {
        let mut rt = skiffman_runtime(true);
        press(&mut rt, "inspector-tab-Lines");
        // Bound menu: pick "Offered from the start" and the routes warn.
        press(&mut rt, "inspect-select-knife.revealed_by-trigger");
        press(&mut rt, "option0");
        assert_eq!(rt.state.drafts["knife.revealed_by"].text, "");
        assert!(rt.find("inspect-knife-mention-warning").is_some());
        press(&mut rt, "inspect-select-knife.revealed_by-trigger");
        press(&mut rt, "option1");
        assert_eq!(rt.state.drafts["knife.revealed_by"].text, "ask");
        assert!(rt.find("inspect-knife-mention-warning").is_none());
        // A question that never names the knife warns too.
        rt.state
            .set_draft("line.ask", "He tells you to get back in the skiff.");
        assert!(
            super::knife_mention_warning(&rt.state)
                .unwrap()
                .contains("never mentions the knife")
        );
        rt.state.set_draft("line.ask", "");
        assert!(
            super::knife_mention_warning(&rt.state)
                .unwrap()
                .contains("is empty")
        );
        rt.state
            .set_draft("line.ask", "His hand rests on the fisher's knife.");
        assert!(super::knife_mention_warning(&rt.state).is_none());
        rt.state.set_draft("knife.revealed_by", "");
        rt.state.commit_selection();
        let captain = rt
            .state
            .open_scenario()
            .unwrap()
            .people
            .iter()
            .find(|person| person.id == "the-captain")
            .unwrap()
            .clone();
        assert_eq!(captain.knife.revealed_by, "");
        assert_eq!(captain.knife.ask_ability, "Insight");
    }

    #[test]
    fn the_skiffman_knife_routes_commit_and_clear_through_drafts() {
        let mut rt = skiffman_runtime(true);
        rt.state.set_draft("knife.force.ability", "Finesse");
        rt.state.set_draft("knife.force.cost", "2");
        rt.state.set_draft("knife.force.dc", "14");
        rt.state.set_draft("knife.force.needs_refusal", "false");
        rt.state.set_draft("knife.ask.cost", "2");
        rt.state.set_draft("line.knife_force", "He lets go.");
        rt.state.commit_selection();
        let routes = |rt: &Runtime<Studio>| {
            rt.state
                .open_scenario()
                .unwrap()
                .people
                .iter()
                .find(|person| person.id == "the-captain")
                .unwrap()
                .clone()
        };
        let captain = routes(&rt);
        assert_eq!(captain.knife.force_ability, "Finesse");
        assert_eq!(captain.knife.force_cost, "2");
        assert_eq!(captain.knife.force_dc, "14");
        assert!(!captain.knife.force_needs_refusal);
        assert_eq!(captain.knife.ask_cost, "2");
        assert_eq!(captain.knife.ask_ability, "Insight");
        assert!(
            captain
                .lines
                .iter()
                .any(|(key, text)| key == "knife_force" && text == "He lets go.")
        );
        assert!(rt.state.dirty);
        // Blank everything and the person keeps no knife block (the old pair).
        for key in [
            "knife.revealed_by",
            "knife.ask.ability",
            "knife.ask.cost",
            "knife.force.ability",
            "knife.force.dc",
            "knife.force.cost",
        ] {
            rt.state.set_draft(key, "");
        }
        rt.state.commit_selection();
        assert_eq!(routes(&rt).knife, crate::model::KnifeRoutes::default());
    }

    #[test]
    fn bare_inspector_choices_keep_their_names() {
        let mut rt = runtime();
        rt.state
            .open_scenario_mut()
            .unwrap()
            .people
            .push(crate::model::Person {
                id: "maren".into(),
                name: "Maren".into(),
                place: "here".into(),
                ..Default::default()
            });
        rt.state.select_person("maren");
        rt.invalidate();
        rt.frame(1.0 / 60.0);
        let (portrait, _) = rt
            .presented("inspect-field-portrait")
            .expect("Portrait keeps its name above the choice");
        assert!(
            portrait[3] > 40.0,
            "Portrait field is labelled, height {}",
            portrait[3]
        );

        rt.state.select_place("here");
        rt.invalidate();
        rt.frame(1.0 / 60.0);
        press(&mut rt, "inspector-tab-Doors");
        let (connect, _) = rt
            .presented("inspect-field-exit:here")
            .expect("Connect to keeps its name above the choice");
        assert!(
            connect[3] > 40.0,
            "Connect to field is labelled, height {}",
            connect[3]
        );
    }

    #[test]
    fn a_narrow_character_sheet_names_its_row_choices() {
        let mut s = Studio::sample();
        s.scenarios = vec![Scenario {
            id: "sheet-test".into(),
            title: "Sheet test".into(),
            ruleset: String::new(),
            file: String::new(),
            source_yaml: String::new(),
            source_journal: None,
            play: Default::default(),
            description: String::new(),
            setup: String::new(),
            voice: String::new(),
            credit: Default::default(),
            built_in: false,
            art: String::new(),
            starting: "here".into(),
            ending: String::new(),
            places: vec![Place {
                id: "here".into(),
                name: "Here".into(),
                ..Default::default()
            }],
            items: vec![],
            people: vec![
                crate::model::Person {
                    id: "wren".into(),
                    name: "Wren".into(),
                    place: "here".into(),
                    sheet: crate::model::CharacterSheet {
                        rows: [(
                            "knows".into(),
                            vec![[("person".into(), "halven".into())].into()],
                        )]
                        .into(),
                        ..Default::default()
                    },
                    ..Default::default()
                },
                crate::model::Person {
                    id: "halven".into(),
                    name: "Halven".into(),
                    place: "here".into(),
                    ..Default::default()
                },
            ],
            facts: vec![],
            aims: vec![],
            threats: vec![],
            sheets: vec![],
            reactions: Vec::new(),
        }];
        s.choose_scenario("sheet-test");
        s.open_character_sheet("wren");
        s.sheet_width = 400.0;
        let mut rt = Runtime::new(
            s,
            |s, _| {
                let mut layer = vec![];
                crate::inspect::character::page(s, &mut layer)
                    .unwrap_or_else(col)
                    .children(layer)
            },
            (400.0, 2400.0),
            Env {
                system_dark: true,
                scale: 1.0,
            },
        );
        rt.frame(0.0);
        let key = crate::model::cell_key("knows", 0, "person");
        let (field, _) = rt
            .presented(&format!("inspect-field-{key}"))
            .expect("a narrow sheet names the Person choice");
        assert!(
            field[3] > 40.0,
            "Person choice is labelled on a narrow sheet, height {}",
            field[3]
        );
    }
}
