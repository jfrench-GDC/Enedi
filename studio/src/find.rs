//! Search across one ruleset: a routing tool. A result opens the page, the record and the
//! field it names; Back returns to where the search began.
//!
//! The index is built from the open ruleset's own data each time the panel draws (procedures,
//! groups, engine values, characters, items and cards, World rows, rulebook entries and the
//! scenarios that run on it), so a rename or a delete is in the next result. Nothing here is
//! stored in a published ruleset.

use rune::{El, Key, KeyEvent, Tx, col, row, text};
use rune_kit::list_nav::{NavAction, NavPolicy};
use rune_kit::search::Fold;
use rune_kit::{Button, ButtonVariant, Kit, TextInput};
use serde_json::Value;

use crate::model::{DesignTool, Selection, Studio};
use crate::shell;

const OPEN: &str = "@find.open";
const QUERY: &str = "@find.query";
const AREA: &str = "@find.area";
const AT: &str = "@find.at";
/// Most results drawn; the count above them says how many matched.
const SHOWN: usize = 40;

/// Drafts that hold where an author is inside a ruleset. A search jump saves these so Back
/// can put them back exactly.
const POSITION_DRAFTS: &[&str] = &[
    "@engine.",
    "@screens.",
    "@rules.",
    "@world.",
    "@kit.",
    "chargen-library-pick",
];

#[derive(Clone, Debug, PartialEq)]
pub enum Route {
    Procedure(String),
    Group(String),
    Setting(String),
    Character(String),
    Kit { kind: String, id: String },
    World { family: &'static str, id: String },
    Chapter(String),
    Entry { chapter: String, id: String },
    Scenario(String),
    Place { scenario: String, id: String },
    Person { scenario: String, id: String },
    Item { scenario: String, id: String },
}

#[derive(Clone, Debug)]
pub struct Doc {
    /// The part of the ruleset it lives in: Engine, Characters, Kit, World, Book or Scenario.
    pub area: &'static str,
    /// What it is, in a word: Procedure, Setting, Place.
    pub kind: &'static str,
    pub title: String,
    pub id: String,
    /// Where it sits, shown beside the title.
    pub parent: String,
    /// Extra words that find it without being shown.
    pub terms: String,
    pub route: Route,
}

/// Where the search began, so Back can return to the same page and place.
#[derive(Clone, Debug)]
pub struct Return {
    pub label: String,
    tool: DesignTool,
    book: String,
    drafts: Vec<(String, String)>,
    selection: Selection,
    kit_kind: String,
    chapter: String,
}

const AREAS: &[&str] = &["Engine", "Characters", "Kit", "World", "Book", "Scenario"];

/// What a search area is called on its tab. The areas keep their short ids.
fn area_name(area: &str) -> &str {
    match area {
        "Engine" => "Actions",
        "Kit" => "Items and cards",
        "Book" => "Rulebook",
        other => other,
    }
}

fn text_of(row: &Value, key: &str) -> String {
    row.get(key)
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim()
        .to_string()
}

fn words(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Array(rows) => rows.iter().map(words).collect::<Vec<_>>().join(" "),
        Value::Object(map) => map
            .iter()
            .filter(|(key, _)| matches!(key.as_str(), "name" | "id" | "label" | "type"))
            .map(|(_, value)| words(value))
            .collect::<Vec<_>>()
            .join(" "),
        _ => String::new(),
    }
}

fn pretty(key: &str) -> String {
    let spaced = key.replace(['_', '-', '.'], " ");
    let mut chars = spaced.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().collect::<String>() + chars.as_str())
        .unwrap_or_default()
}

/// Everything the open ruleset can be searched for. Only data an author may see is read.
pub fn index(s: &Studio) -> Vec<Doc> {
    let Some(book) = s.open_book_doc() else {
        return Vec::new();
    };
    let mut docs = Vec::new();

    // Engine: procedures, the groups they sit in, and the values they read.
    let procedures = crate::procedure_ui::procedures(s);
    let mut groups: Vec<String> = Vec::new();
    for proc in &procedures {
        let id = text_of(proc, "id");
        let group = crate::procedure_ui::group_name(proc);
        if !groups.contains(&group) {
            groups.push(group.clone());
        }
        let label = Some(text_of(proc, "label"))
            .filter(|label| !label.is_empty())
            .unwrap_or_else(|| id.clone());
        let terms = [
            text_of(proc, "when"),
            proc.get("inputs").map(words).unwrap_or_default(),
            proc.get("outputs").map(words).unwrap_or_default(),
        ]
        .join(" ");
        docs.push(Doc {
            area: "Engine",
            kind: "Action",
            title: label,
            id: id.clone(),
            parent: format!("Actions / {group}"),
            terms,
            route: Route::Procedure(id),
        });
    }
    for group in groups {
        docs.push(Doc {
            area: "Engine",
            kind: "Group",
            title: group.clone(),
            id: group.clone(),
            parent: "Actions".into(),
            terms: String::new(),
            route: Route::Group(group),
        });
    }
    // The Values page names each setting under a section; search uses the same words.
    let mut named: std::collections::BTreeMap<&str, (&str, &str)> =
        std::collections::BTreeMap::new();
    for section in &book.ruling_sections {
        for field in &section.fields {
            named.insert(
                field.key.as_str(),
                (field.label.as_str(), section.title.as_str()),
            );
        }
    }
    for (key, value) in &book.mechanics {
        if key == "procedures" {
            continue;
        }
        let terms = match value {
            Value::Object(_) | Value::Array(_) => words(value),
            Value::String(text) => text.clone(),
            _ => String::new(),
        };
        let (title, parent) = match named.get(key.as_str()) {
            Some((label, section)) => (label.to_string(), format!("Numbers / {section}")),
            None => (pretty(key), "Numbers".to_string()),
        };
        docs.push(Doc {
            area: "Engine",
            kind: "Setting",
            title,
            id: key.clone(),
            parent,
            terms,
            route: Route::Setting(key.clone()),
        });
    }

    // Characters: the premades the ruleset ships and the ones it adds.
    let mut people: Vec<(String, &Value)> = Vec::new();
    if let Some(shipped) = book
        .character_library
        .get("shipped")
        .and_then(Value::as_array)
    {
        people.extend(
            shipped
                .iter()
                .map(|row| (format!("ship:{}", text_of(row, "id")), row)),
        );
    }
    people.extend(
        book.characters
            .iter()
            .map(|row| (format!("own:{}", text_of(row, "id")), row)),
    );
    for (pick, row) in people {
        let name = text_of(row, "name");
        if name.is_empty() {
            continue;
        }
        docs.push(Doc {
            area: "Characters",
            kind: "Character",
            title: name,
            id: pick.clone(),
            parent: "Characters".into(),
            terms: text_of(row, "concept"),
            route: Route::Character(pick),
        });
    }

    // Kit: templates in every library.
    let libraries: Vec<(String, String)> = book
        .kit
        .kind_specs()
        .into_iter()
        .map(|spec| (spec.id, spec.label))
        .collect();
    for (kind, label) in libraries {
        for (id, row) in book.kit.table(&kind) {
            let name = Some(text_of(row, "name"))
                .filter(|name| !name.is_empty())
                .unwrap_or_else(|| id.clone());
            docs.push(Doc {
                area: "Kit",
                kind: "Template",
                title: name,
                id: id.clone(),
                parent: format!("Items and cards / {label}"),
                terms: text_of(row, "notes"),
                route: Route::Kit {
                    kind: kind.clone(),
                    id: id.clone(),
                },
            });
        }
    }

    // World: the rows scenarios choose from.
    let world = s.world_view();
    for (family, label) in crate::world_edit::WORLD_FAMILIES.iter().copied() {
        match world.get(family) {
            Some(Value::Object(map)) => {
                for (id, row) in map {
                    let name = Some(text_of(row, "label"))
                        .filter(|name| !name.is_empty())
                        .unwrap_or_else(|| id.clone());
                    docs.push(Doc {
                        area: "World",
                        kind: "World row",
                        title: name,
                        id: id.clone(),
                        parent: format!("World / {label}"),
                        terms: String::new(),
                        route: Route::World {
                            family,
                            id: id.clone(),
                        },
                    });
                }
            }
            Some(Value::Array(rows)) => {
                for value in rows.iter().filter_map(Value::as_str) {
                    docs.push(Doc {
                        area: "World",
                        kind: "World row",
                        title: value.to_string(),
                        id: value.to_string(),
                        parent: format!("World / {label}"),
                        terms: String::new(),
                        route: Route::World {
                            family,
                            id: value.to_string(),
                        },
                    });
                }
            }
            _ => {}
        }
    }

    // Book: chapters, and the entries inside them.
    for chapter in &book.chapters {
        docs.push(Doc {
            area: "Book",
            kind: "Chapter",
            title: chapter.title.clone(),
            id: chapter.id.clone(),
            parent: "Rulebook".into(),
            terms: chapter.about.clone(),
            route: Route::Chapter(chapter.id.clone()),
        });
        for entry in &chapter.entries {
            let title = Some(entry.title.clone())
                .filter(|title| !title.trim().is_empty())
                .unwrap_or_else(|| entry.id.clone());
            docs.push(Doc {
                area: "Book",
                kind: "Entry",
                title,
                id: entry.id.clone(),
                parent: format!("Rulebook / {}", chapter.title),
                terms: entry.text.chars().take(400).collect(),
                route: Route::Entry {
                    chapter: chapter.id.clone(),
                    id: entry.id.clone(),
                },
            });
        }
    }

    // Scenario records on this ruleset.
    for scene in s.scenarios.iter().filter(|scene| scene.ruleset == book.id) {
        let parent = format!("Scenario / {}", scene.title);
        docs.push(Doc {
            area: "Scenario",
            kind: "Scenario",
            title: scene.title.clone(),
            id: scene.id.clone(),
            parent: "Scenario".into(),
            terms: scene.description.clone(),
            route: Route::Scenario(scene.id.clone()),
        });
        for place in &scene.places {
            docs.push(Doc {
                area: "Scenario",
                kind: "Place",
                title: Some(place.name.clone())
                    .filter(|name| !name.is_empty())
                    .unwrap_or_else(|| place.id.clone()),
                id: place.id.clone(),
                parent: parent.clone(),
                terms: format!("{} {}", place.description, place.climate),
                route: Route::Place {
                    scenario: scene.id.clone(),
                    id: place.id.clone(),
                },
            });
        }
        for person in &scene.people {
            docs.push(Doc {
                area: "Scenario",
                kind: "Person",
                title: Some(person.name.clone())
                    .filter(|name| !name.is_empty())
                    .unwrap_or_else(|| person.id.clone()),
                id: person.id.clone(),
                parent: parent.clone(),
                terms: person.personality.clone(),
                route: Route::Person {
                    scenario: scene.id.clone(),
                    id: person.id.clone(),
                },
            });
        }
        for item in &scene.items {
            docs.push(Doc {
                area: "Scenario",
                kind: "Item",
                title: Some(item.name.clone())
                    .filter(|name| !name.is_empty())
                    .unwrap_or_else(|| item.id.clone()),
                id: item.id.clone(),
                parent: parent.clone(),
                terms: String::new(),
                route: Route::Item {
                    scenario: scene.id.clone(),
                    id: item.id.clone(),
                },
            });
        }
    }
    docs
}

/// How well `doc` answers `query`: exact title or ID, then a prefix, then every term in the
/// title, then every term anywhere. Zero when it does not answer.
fn score(doc: &Doc, query: &str) -> u32 {
    let fold = Fold::default();
    let query = query.trim();
    if query.is_empty() {
        return 0;
    }
    let lower = query.to_lowercase();
    let title = doc.title.to_lowercase();
    let id = doc.id.to_lowercase();
    if title == lower || id == lower {
        return 100;
    }
    if title.starts_with(&lower) || id.starts_with(&lower) {
        return 80;
    }
    let terms: Vec<&str> = query.split_whitespace().collect();
    if terms.iter().all(|term| fold.contains(&doc.title, term)) {
        return 60;
    }
    let everything = format!("{} {} {} {}", doc.title, doc.id, doc.parent, doc.terms);
    if terms.iter().all(|term| fold.contains(&everything, term)) {
        return 40;
    }
    0
}

/// Results for `query`, best first, optionally narrowed to one area.
pub fn rank(docs: &[Doc], query: &str, area: &str) -> Vec<Doc> {
    let mut hits: Vec<(u32, usize, &Doc)> = docs
        .iter()
        .filter(|doc| area.is_empty() || doc.area == area)
        .filter_map(|doc| {
            let points = score(doc, query);
            (points > 0).then(|| {
                (
                    points,
                    AREAS
                        .iter()
                        .position(|a| *a == doc.area)
                        .unwrap_or(AREAS.len()),
                    doc,
                )
            })
        })
        .collect();
    hits.sort_by(|a, b| {
        b.0.cmp(&a.0)
            .then(a.1.cmp(&b.1))
            .then_with(|| a.2.title.to_lowercase().cmp(&b.2.title.to_lowercase()))
    });
    hits.into_iter().map(|(_, _, doc)| doc.clone()).collect()
}

fn draft(s: &Studio, key: &str) -> String {
    s.drafts
        .get(key)
        .map(|edit| edit.text.clone())
        .unwrap_or_default()
}

pub fn is_open(s: &Studio) -> bool {
    draft(s, OPEN) == "1"
}

pub fn query(s: &Studio) -> String {
    draft(s, QUERY)
}

pub fn area(s: &Studio) -> String {
    let wanted = draft(s, AREA);
    AREAS
        .iter()
        .find(|a| **a == wanted)
        .map(|a| a.to_string())
        .unwrap_or_default()
}

pub fn at(s: &Studio) -> usize {
    draft(s, AT).parse().unwrap_or(0)
}

/// What the panel lists right now.
pub fn results(s: &Studio) -> Vec<Doc> {
    rank(&index(s), &query(s), &area(s))
}

/// Open the panel on a ruleset page. Escape and the Find button both come back here.
pub fn open(s: &mut Studio) {
    if !available(s) {
        return;
    }
    // A field on the page underneath keeps the keys unless the query takes focus.
    s.name_edit.focused = false;
    s.body_edit.focused = false;
    for edit in s.drafts.values_mut() {
        edit.focused = false;
    }
    s.draft_mut(OPEN).text = "1".into();
    s.draft_mut(AT).text = "0".into();
    let query = s.draft_mut(QUERY);
    query.text.clear();
    query.anchor = 0;
    query.focus = 0;
    query.focused = true;
}

/// True on a ruleset page with a ruleset open: the Engine, Kit, World and the rest, and the
/// written book.
pub fn available(s: &Studio) -> bool {
    s.surface == crate::model::Surface::Rules && s.rules_mine && s.open_book_doc().is_some()
}

pub fn close(s: &mut Studio) {
    s.draft_mut(OPEN).text.clear();
}

fn set_area(s: &mut Studio, area: &str) {
    s.draft_mut(AREA).text = area.to_string();
    s.draft_mut(AT).text = "0".into();
}

fn move_to(s: &mut Studio, target: usize) {
    s.draft_mut(AT).text = target.to_string();
}

/// Keys while the panel is open: arrows and Enter move through the results, Escape closes.
/// True when the key was used.
pub fn on_key(s: &mut Studio, ev: &KeyEvent, tx: &mut Tx) -> bool {
    if !is_open(s) {
        return false;
    }
    let found = results(s);
    let shown = found.len().min(SHOWN);
    let Some(action) = NavPolicy::search_list(query(s).is_empty()).decode(ev, 8) else {
        return false;
    };
    match action {
        NavAction::Escape => {
            close(s);
            true
        }
        NavAction::Move { step, .. } => {
            if let Some(target) = step.target(Some(at(s).min(shown.saturating_sub(1))), shown, true)
            {
                move_to(s, target);
            }
            true
        }
        NavAction::Activate => {
            if let Some(doc) = found.get(at(s).min(shown.saturating_sub(1))).cloned() {
                go(s, &doc, tx);
            }
            true
        }
        NavAction::SelectAll => false,
    }
}

/// The slash key opens the panel from a ruleset page, outside any text field.
pub fn on_slash(s: &mut Studio, ev: &KeyEvent, tx: &Tx) -> bool {
    let plain = !(ev.mods.cmd || ev.mods.ctrl || ev.mods.alt || ev.mods.logo);
    if !plain
        || !matches!(&ev.key, Key::Text(text) if text == "/")
        || tx.focused().is_some_and(|key| key == "find-input")
    {
        return false;
    }
    if is_open(s) || !available(s) {
        return false;
    }
    open(s);
    true
}

fn same_place(left: &Return, right: &Return) -> bool {
    left.tool == right.tool
        && left.book == right.book
        && left.selection == right.selection
        && position(left) == position(right)
}

fn position(place: &Return) -> Vec<(String, String)> {
    let mut rows: Vec<_> = place
        .drafts
        .iter()
        .filter(|(key, _)| {
            key.starts_with("@engine.")
                || key.starts_with("@screens.")
                || key.starts_with("@rules.")
                || key.starts_with("@kit.")
                || key.starts_with("@world.")
        })
        .cloned()
        .collect();
    rows.sort();
    rows
}

fn snapshot(s: &Studio) -> Option<Return> {
    let book = s.book.clone()?;
    let tool = s.design_tool().unwrap_or(DesignTool::Book);
    let drafts = s
        .drafts
        .iter()
        .filter(|(key, _)| POSITION_DRAFTS.iter().any(|prefix| key.starts_with(prefix)))
        .map(|(key, edit)| (key.clone(), edit.text.clone()))
        .collect();
    let label = tool.label().to_string();
    Some(Return {
        label,
        tool,
        book,
        drafts,
        selection: s.selection.clone(),
        kit_kind: s.kit_kind.clone(),
        chapter: s.chapter.clone(),
    })
}

/// Remember the page a cross-link is leaving, so Back can return to it.
pub fn remember(s: &mut Studio) {
    let Some(place) = snapshot(s) else { return };
    if s.trail.last().is_some_and(|prev| same_place(prev, &place)) {
        return;
    }
    s.trail.push(place);
}

fn restore(s: &mut Studio, from: Return) {
    s.book = Some(from.book.clone());
    s.open_design_tool(from.tool);
    s.chapter = from.chapter;
    s.kit_kind = from.kit_kind;
    s.selection = from.selection;
    // The kit detail reads the selected template. Reload its fields after the
    // tool open, then put the saved place back on top.
    if s.kit {
        s.load_fields();
    }
    let saved: Vec<(String, String)> = from.drafts.clone();
    for (key, value) in &saved {
        s.draft_mut(key).text = value.clone();
    }
    // A field reload keeps every @ draft. Back returns to the place that was saved,
    // so a beat or other page opened after that snapshot does not stay open.
    s.drafts.retain(|key, _| {
        !key.starts_with('@') || saved.iter().any(|(saved_key, _)| saved_key == key)
    });
    s.world_test_refresh();
}

/// Go back. A search returns to where it began. Any other cross-link returns one page.
pub fn back(s: &mut Studio) {
    if let Some(from) = s.find_return.take() {
        s.trail.clear();
        restore(s, from);
        return;
    }
    if let Some(from) = s.trail.pop() {
        restore(s, from);
    }
}

/// The place Back would open, when there is one.
pub fn back_label(s: &Studio) -> Option<String> {
    s.find_return
        .as_ref()
        .or(s.trail.last())
        .map(|place| place.label.clone())
}

/// Open one result: the page, the record and the field, with its ancestors showing.
pub fn go(s: &mut Studio, doc: &Doc, tx: &mut Tx) {
    // Keep the first place the author searched from through any number of jumps.
    if s.find_return.is_none() {
        s.find_return = snapshot(s);
    }
    close(s);
    let reveal = match &doc.route {
        Route::Procedure(id) => {
            s.show_engine_procedures();
            crate::procedure_ui::open_procedure(s, id);
            String::new()
        }
        Route::Group(name) => {
            s.show_engine_procedures();
            crate::procedure_ui::show_group(s, name);
            String::new()
        }
        Route::Setting(key) => {
            s.show_engine_values();

            format!("value-{key}")
        }
        Route::Character(pick) => {
            s.show_characters();
            s.draft_mut("chargen-library-pick").text = pick.clone();
            format!("chargen-library-{}", pick.replace(':', "-"))
        }
        Route::Kit { kind, id } => {
            s.show_kit();
            s.select_kit_entry(kind, id);
            String::new()
        }
        Route::World { family, id } => {
            s.show_world();
            s.set_draft(crate::world_edit::WORLD_FAMILY, family);
            if *family == "climates" {
                s.world_test_set("status", id);
                format!("world-climate-row-{id}")
            } else {
                String::new()
            }
        }
        Route::Chapter(id) => {
            s.show_book_nav();
            s.open_chapter(id);
            String::new()
        }
        Route::Entry { chapter, id } => {
            s.show_book_nav();
            s.open_chapter(chapter);
            s.select_entry(id);
            String::new()
        }
        Route::Scenario(id) => {
            s.open_scenario_board(id);
            String::new()
        }
        Route::Place { scenario, id } => {
            s.open_scenario_board(scenario);
            s.selection = Selection::Place(id.clone());
            String::new()
        }
        Route::Person { scenario, id } => {
            s.open_scenario_board(scenario);
            s.selection = Selection::Person(id.clone());
            String::new()
        }
        Route::Item { scenario, id } => {
            s.open_scenario_board(scenario);
            s.selection = Selection::Item(id.clone());
            String::new()
        }
    };
    if !reveal.is_empty() {
        tx.scroll_center(reveal);
    }
}

/// The panel, drawn over whatever page is open.
pub fn overlay(s: &Studio, k: &Kit, window: (f32, f32)) -> Option<El> {
    if !is_open(s) {
        return None;
    }
    let docs = index(s);
    let query = query(s);
    let area = area(s);
    let found = rank(&docs, &query, &area);
    let at = at(s).min(found.len().min(SHOWN).saturating_sub(1));

    let mut areas = row().w_full().gap(6.0).flex_wrap().role("tablist");
    let mut options = vec![String::new()];
    options.extend(
        AREAS
            .iter()
            .filter(|a| docs.iter().any(|doc| doc.area == **a))
            .map(|a| a.to_string()),
    );
    for option in options {
        let on = option == area;
        let label = if option.is_empty() {
            "All".to_string()
        } else {
            area_name(&option).to_string()
        };
        let pick = option.clone();
        areas = areas.child(
            Button::new(label.clone())
                .variant(if on {
                    ButtonVariant::Submit
                } else {
                    ButtonVariant::Outline
                })
                .on_press(move |studio: &mut Studio| set_area(studio, &pick))
                .build(k)
                .key(format!(
                    "find-area-{}",
                    if option.is_empty() {
                        "all".into()
                    } else {
                        option.to_lowercase()
                    }
                ))
                .role("tab")
                .label(label)
                .checked(on),
        );
    }

    let mut list = col().w_full().min_w(0.0).gap(2.0).key("find-results");
    if query.trim().is_empty() {
        list = list.child(shell::prose(
            k,
            "Search this ruleset: actions, values, characters, items and cards, World rows, rulebook entries and scenario records.",
        ));
    } else if found.is_empty() {
        list = list.child(
            shell::prose(k, &format!("Nothing in this ruleset matches \u{201c}{}\u{201d}. Try fewer words, or clear the area filter.", query.trim()))
                .key("find-empty"),
        );
    } else {
        list = list.child(
            shell::kicker(
                k,
                &format!(
                    "{} {}",
                    found.len(),
                    if found.len() == 1 {
                        "result"
                    } else {
                        "results"
                    }
                ),
            )
            .key("find-count"),
        );
    }
    for (index, doc) in found.iter().take(SHOWN).enumerate() {
        let target = doc.clone();
        let on = index == at;
        list = list.child(
            row()
                .key(format!("find-hit-{index}"))
                .role("button")
                .label(format!("{}, {}, {}", doc.title, doc.kind, doc.parent))
                .checked(on)
                .w_full()
                .min_w(0.0)
                .gap(10.0)
                .px(10.0)
                .py(7.0)
                .center_y()
                .radius(3.0)
                .fill(if on {
                    shell::bone().alpha(0.12)
                } else {
                    rune::Color::TRANSPARENT
                })
                .hover_fill(shell::bone().alpha(0.08))
                .on_press_tx(move |studio: &mut Studio, tx: &mut Tx| go(studio, &target, tx))
                .child(
                    text(doc.kind.to_uppercase())
                        .font(shell::small_caps(k, 11.0))
                        .color(shell::brass())
                        .w(84.0)
                        .shrink(),
                )
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(0.0)
                        .child(
                            text(doc.title.clone())
                                .font(k.ty.body_medium)
                                .color(shell::bone())
                                .truncate_fade()
                                .min_w(0.0),
                        )
                        .child(
                            text(doc.parent.clone())
                                .font(k.ty.small)
                                .color(shell::muted())
                                .truncate_fade()
                                .min_w(0.0),
                        ),
                ),
        );
    }

    let field = TextInput::new(s.drafts.get(QUERY).unwrap_or(&rune::TextEdit::new("")))
        .label("Search this ruleset")
        .placeholder("Search this ruleset")
        .width(None)
        .on_edit(|s: &mut Studio| s.draft_mut(QUERY))
        .on_change(|s: &mut Studio, _| s.draft_mut(AT).text = "0".into())
        .on_key(|s: &mut Studio, ev: &KeyEvent, tx: &mut Tx| on_key(s, ev, tx))
        .build(k)
        .key("find-input")
        .autofocus();

    let panel = col()
        .key("find-panel")
        .role("dialog")
        .label("Search this ruleset")
        .w(600.0)
        .max_w(window.0 - 32.0)
        .h((window.1 - 120.0).clamp(240.0, 560.0))
        .gap(10.0)
        .padding(14.0)
        .radius(6.0)
        .fill(shell::ink_deep())
        .border(1.0, shell::bone().alpha(0.14))
        .child(field)
        .child(areas)
        .child(
            col()
                .w_full()
                .min_h(0.0)
                .grow(1.0)
                .scroll(rune::ScrollSpec {
                    stick_bottom: false,
                })
                .child(list),
        )
        .child(
            text("Up and Down to move, Enter to open, Esc to close".to_string())
                .font(k.ty.small)
                .color(shell::muted()),
        );
    Some(
        rune::el()
            .key("find-overlay")
            .absolute(0.0, 0.0)
            .w(window.0)
            .h(window.1)
            .fill(shell::color("#0c0a08").alpha(0.55))
            .modal(false, |s: &mut Studio| close(s))
            .child(
                col()
                    .key("find-scrim")
                    .absolute(0.0, 0.0)
                    .w(window.0)
                    .h(window.1)
                    .on_press(|s: &mut Studio| close(s)),
            )
            .child(panel.absolute(((window.0 - 600.0) / 2.0).max(16.0), 72.0)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn doc(area: &'static str, title: &str, id: &str, terms: &str) -> Doc {
        Doc {
            area,
            kind: "Thing",
            title: title.into(),
            id: id.into(),
            parent: String::new(),
            terms: terms.into(),
            route: Route::Setting(id.into()),
        }
    }

    #[test]
    fn exact_beats_prefix_beats_title_words_beats_hidden_words() {
        let docs = vec![
            doc("Book", "Resting well", "rest-well", "pool"),
            doc("Engine", "Pool", "pool", ""),
            doc("Engine", "Open the pool", "open_pool", ""),
            doc("Engine", "Poolside", "poolside", ""),
        ];
        let order: Vec<String> = rank(&docs, "pool", "")
            .into_iter()
            .map(|doc| doc.title)
            .collect();
        assert_eq!(order, ["Pool", "Poolside", "Open the pool", "Resting well"]);
        // Case and accents do not matter; several words must all be present.
        assert_eq!(rank(&docs, "OPEN POOL", "").len(), 1);
        // The area filter narrows, and nothing matching returns nothing.
        assert_eq!(rank(&docs, "pool", "Book").len(), 1);
        assert!(rank(&docs, "nothing like it", "").is_empty());
        assert!(rank(&docs, "   ", "").is_empty());
    }
}
