//! Counts, offered actions, and field errors from the in-process compiler.
//!
//! A blank ruleset is compiled with `enedi_core::document::compile_bundle`. The
//! input is the whole editable book: procedures, characters, kit, world, engine
//! values, and book advice. A gap or a prose cost is a diagnostic. A book with
//! no procedures still publishes the other definitions. A book saved before books
//! held their steps has nothing to compile, and its pages say so.
//!
//! A written procedure document the pin runs is compiled as that document.
//! This page asks the Rust procedure diagnose before it calls the book ready.

use enedi_core::diagnostic::{Diagnostic, INVALID};
use enedi_core::document::compile_bundle;
use enedi_core::seat_controls;
use rune::{El, col};
use rune_kit::{Button, ButtonVariant, Kit};
use serde_json::{Map, Value, json};
use std::cell::RefCell;

use crate::model::{Book, DeskFace, ScreenInsertion, Studio};
use crate::shell;

thread_local! {
    static PROCEDURE_FAULTS: RefCell<Option<(String, Vec<Fault>)>> = const { RefCell::new(None) };
}

pub const UNAVAILABLE: &str = "This older rulebook runs on rules built into Enedi, not on steps written in the book, so Studio cannot count its parts or list its actions here.";

#[derive(Debug)]
pub enum CompilerView {
    /// The document compiler published a plan.
    Ready {
        procedures: usize,
        values: usize,
        /// Player procedures bound to a seat whose layout shows Actions.
        actions: Vec<(String, String)>,
        /// Player procedures in the compiled ruleset, whether or not a layout shows them.
        authored: Vec<(String, String)>,
    },
    /// The in-process compiler or its importer refused the document.
    Faults(Vec<Fault>),
    /// The book was saved before books held their steps.
    Unavailable,
}

#[derive(Clone, Debug)]
pub struct Fault {
    pub code: String,
    /// Dotted field path. Empty when the importer reported a document error.
    pub path: String,
    pub message: String,
}

impl From<Diagnostic> for Fault {
    fn from(row: Diagnostic) -> Self {
        Self {
            message: if row.path.is_empty() {
                row.message
            } else {
                format!("{} {}", row.path, row.message)
            },
            code: row.code.into(),
            path: row.path,
        }
    }
}

/// What the open ruleset can tell the in-process compiler.
pub fn view(s: &Studio) -> CompilerView {
    read(s, true)
}

/// The same, and without the pages of the table unless `laid_out`.
fn read(s: &Studio, laid_out: bool) -> CompilerView {
    let Some(book) = s.open_book_doc() else {
        return CompilerView::Unavailable;
    };
    if !book.holds_its_rules() || book.kernels.is_some() {
        return CompilerView::Unavailable;
    }
    let mut procedures = s.mechanic("procedures").unwrap_or_else(|| json!({}));
    if let Some(object) = procedures.as_object_mut() {
        crate::procedure_ui::author::apply_sheet(s, object);
    }
    // A written action may read what the Play tab's rules bring, such as the foes near.
    let whole = procedures.clone();
    if let Some(object) = procedures.as_object_mut() {
        // The Play tab's rules have their own checks and become actions of their own.
        if object
            .remove("journeys")
            .is_some_and(|held| !held.is_null())
        {
            return with_journeys(s, compile(book, procedures, &whole, laid_out));
        }
    }
    compile(book, procedures, &whole, laid_out)
}

fn with_journeys(s: &Studio, rest: CompilerView) -> CompilerView {
    match (crate::procedure_ui::journeys_page::compiled(s), rest) {
        (Err(found), _) => CompilerView::Faults(
            found
                .into_iter()
                .map(|problem| Fault {
                    code: "INVALID".into(),
                    message: format!("{} {}", problem.message, problem.repair),
                    path: problem.path,
                })
                .collect(),
        ),
        (
            Ok(made),
            CompilerView::Ready {
                procedures,
                values,
                mut actions,
                mut authored,
            },
        ) => {
            let shown = s.open_book_doc().is_some_and(player_shows_actions);
            if shown {
                actions.extend(made.iter().cloned());
            }
            let procedures = procedures + made.len();
            authored.extend(made);
            CompilerView::Ready {
                procedures,
                values,
                actions,
                authored,
            }
        }
        (Ok(_), refused) => refused,
    }
}

/// `whole` is the document with its journeys, which the checks of a written action read.
fn compile(book: &Book, procedures: Value, whole: &Value, laid_out: bool) -> CompilerView {
    let mut source = authored_source(book, &procedures);
    if let Some(source) = source.as_object_mut().filter(|_| !laid_out) {
        source.remove("layout");
    }
    let bundle = compile_bundle(&source);
    if bundle.get("ok").and_then(Value::as_bool) == Some(true) {
        if bundle.get("scope").and_then(Value::as_str) == Some("procedure_document") {
            return procedure_ready(book, &procedures, whole)
                .unwrap_or_else(|| ready_bundle(&bundle));
        }
        return ready_bundle(&bundle);
    }
    procedure_view(book, &procedures, whole, &bundle).unwrap_or_else(|| ready_bundle(&bundle))
}

/// Actions a seat can start. `None` when the compiler did not produce a plan.
///
/// A layout that shelves Actions omits the procedure here. The procedure is
/// still in [`authored`].
pub fn offered(s: &Studio) -> Option<Vec<(String, String)>> {
    match view(s) {
        CompilerView::Ready { actions, .. } => Some(actions),
        _ => None,
    }
}

/// Player procedures that exist in the compiled ruleset.
///
/// Hiding the Actions control does not remove these. Seat offers are [`offered`].
pub fn authored(s: &Studio) -> Option<Vec<(String, String)>> {
    // What the pages lack does not change which actions there are.
    match read(s, false) {
        CompilerView::Ready { authored, .. } => Some(authored),
        _ => None,
    }
}

fn counted(count: usize, thing: &str) -> String {
    let plural = if count == 1 { "" } else { "s" };
    format!("{count} {thing}{plural}")
}

/// The unavailable line or the compiler's field errors. Empty when a plan is ready.
pub fn notice(s: &Studio, k: &Kit, page: &str) -> El {
    match view(s) {
        CompilerView::Unavailable => {
            shell::prose(k, UNAVAILABLE).key(format!("{page}-compiler-unavailable"))
        }
        CompilerView::Faults(faults) => fault_column(k, page, &faults),
        CompilerView::Ready {
            procedures,
            values,
            actions,
            ..
        } => shell::prose(
            k,
            &format!(
                "The compiler reads {}, {}, and {}.",
                counted(procedures, "procedure"),
                counted(values, "definition"),
                counted(actions.len(), "offered action"),
            ),
        )
        .key(format!("{page}-compiler-ready")),
    }
}

/// Field errors for a page that only speaks when the compiler refused something.
pub fn faults(s: &Studio, k: &Kit, page: &str) -> El {
    match view(s) {
        CompilerView::Faults(faults) => fault_column(k, page, &faults),
        _ => col(),
    }
}

fn fault_column(k: &Kit, page: &str, faults: &[Fault]) -> El {
    let mut column = col()
        .w_full()
        .min_w(0.0)
        .gap(6.0)
        .key(format!("{page}-compiler"));
    for fault in faults {
        column = column.child(shell::prose(k, &fault.message).key(fault_key(page, fault)));
    }
    if faults
        .iter()
        .any(|fault| fault.code == seat_controls::NO_CONTROL)
    {
        column = column.child(
            Button::new("Put the answers back on a page")
                .variant(ButtonVariant::Outline)
                .on_press(answer_again)
                .build(k)
                .press_on_return()
                .key(format!("{page}-answer-again")),
        );
    }
    column
}

/// Show the players' pages with the control that answers questions back on one.
fn answer_again(s: &mut Studio) {
    let Some(book) = s.open_book_doc() else {
        return;
    };
    let zones = book.screens.player.iter().filter(|zone| zone.id != "off");
    let pages: Vec<(String, usize)> = zones
        .map(|zone| (zone.id.clone(), zone.blocks.len()))
        .collect();
    s.show_table_designer();
    s.select_screen_face(DeskFace::Player);
    for id in seat_controls::ANSWERS {
        for (zone, index) in &pages {
            let at = ScreenInsertion {
                zone: zone.clone(),
                index: *index,
            };
            if s.place_screen_block(DeskFace::Player, id, &at) {
                return;
            }
        }
    }
}

fn fault_key(page: &str, fault: &Fault) -> String {
    // The availability page looks this diagnostic code up. A prose cost stays INVALID.
    format!("{page}-compiler-{}", fault.code)
}

/// Procedure document plus the character, kit, world, engine values, book chapters, and screen layout.
fn authored_source(book: &Book, procedures: &Value) -> Value {
    let advice: Vec<Value> = book
        .advice
        .iter()
        .map(|note| json!({"id": note.id, "text": note.text, "rule": note.rule}))
        .collect();
    let kit = serde_json::to_value(&book.kit).unwrap_or_else(|_| json!({}));
    let mut rules = Map::new();
    for (key, value) in &book.mechanics {
        if key == "procedures" {
            continue;
        }
        if value.as_i64().is_some() || value.is_boolean() {
            rules.insert(key.clone(), value.clone());
        }
    }
    let mut authored_book = Map::new();
    authored_book.insert("advice".into(), json!(advice));
    for chapter in &book.chapters {
        let entries = chapter
            .entries
            .iter()
            .map(|entry| json!({"id": entry.id}))
            .collect::<Vec<_>>();
        authored_book.insert(chapter.id.clone(), json!(entries));
    }
    let mut source = json!({
        "family": "blank",
        "sheet": "written",
        "name": book.name,
        "procedures": procedures,
        "character": book.character,
        "characters": book.characters,
        "kit": kit,
        "world": book.world,
        "rules": rules,
        "book": authored_book,
    });
    if let Some(layout) = layout_from_screens(&book.screens) {
        source["layout"] = layout;
    }
    source
}

fn layout_from_screens(screens: &crate::model::Screens) -> Option<Value> {
    if screens.player.is_empty() && screens.gm.is_empty() {
        return None;
    }
    let zones = |rows: &[crate::model::ScreenZone]| {
        let mut map = Map::new();
        for zone in rows {
            let blocks = zone
                .blocks
                .iter()
                .map(|block| Value::String(block.id.clone()))
                .collect();
            map.insert(zone.id.clone(), Value::Array(blocks));
        }
        Value::Object(map)
    };
    Some(json!({
        "player": zones(&screens.player),
        "gm": zones(&screens.gm),
    }))
}

/// A procedure document the pin runs is ready only when the procedure
/// validator accepts it. Kit, world, and book faults still refuse the plan.
fn procedure_ready(book: &Book, procedures: &Value, whole: &Value) -> Option<CompilerView> {
    if procedures
        .get("procedures")
        .and_then(Value::as_array)
        .is_none_or(Vec::is_empty)
    {
        return None;
    }
    let diagnosed = diagnose_procedures(whole)?;
    if !diagnosed.is_empty() {
        return Some(CompilerView::Faults(diagnosed));
    }
    let authored = player_rows(procedures);
    let actions = if player_shows_actions(book) {
        authored.clone()
    } else {
        Vec::new()
    };
    Some(CompilerView::Ready {
        procedures: procedures["procedures"]
            .as_array()
            .map(Vec::len)
            .unwrap_or(0),
        values: document_values(book, procedures),
        actions,
        authored,
    })
}

/// When the imported-check compiler is the only refusal, the procedure pin is
/// the runtime. Kit, world, and book faults still refuse the plan.
fn procedure_view(
    book: &Book,
    procedures: &Value,
    whole: &Value,
    bundle: &Value,
) -> Option<CompilerView> {
    let rows = bundle.get("diagnostics").and_then(Value::as_array)?;
    if rows.is_empty() {
        return None;
    }
    let faults = faults_from(&bundle["diagnostics"]);
    if faults.iter().any(|fault| !procedure_import_fault(fault)) {
        return None;
    }
    if procedures
        .get("procedures")
        .and_then(Value::as_array)
        .is_none_or(Vec::is_empty)
    {
        return None;
    }
    let diagnosed = diagnose_procedures(whole)?;
    if !diagnosed.is_empty() {
        return Some(CompilerView::Faults(diagnosed));
    }
    let authored = player_rows(procedures);
    let actions = if player_shows_actions(book) {
        authored.clone()
    } else {
        Vec::new()
    };
    Some(CompilerView::Ready {
        procedures: procedures["procedures"]
            .as_array()
            .map(Vec::len)
            .unwrap_or(0),
        values: document_values(book, procedures),
        actions,
        authored,
    })
}

fn procedure_import_fault(fault: &Fault) -> bool {
    fault.path == "/procedures"
        || fault.path.starts_with("/procedures/")
        || fault.path == "procedures"
        || fault.path.starts_with("procedures.")
}

/// The compiler's own words, or a plain refusal when it gave none.
fn faults_from(rows: &Value) -> Vec<Fault> {
    let mut found: Vec<Fault> = Diagnostic::rows(rows)
        .into_iter()
        .map(Fault::from)
        .collect();
    if found.is_empty() {
        let message = "The compiler refused this document.";
        found.push(Diagnostic::error("", INVALID, message).into());
    }
    found
}

fn player_rows(procedures: &Value) -> Vec<(String, String)> {
    procedures["procedures"]
        .as_array()
        .into_iter()
        .flatten()
        .filter(|row| row.get("player_action").and_then(Value::as_bool) != Some(false))
        .filter_map(|row| {
            let id = row.get("id")?.as_str()?.to_string();
            let label = row
                .get("label")
                .and_then(Value::as_str)
                .filter(|text| !text.is_empty())
                .unwrap_or(id.as_str())
                .to_string();
            Some((id, label))
        })
        .collect()
}

fn player_shows_actions(book: &Book) -> bool {
    if book.screens.player.is_empty() {
        return true;
    }
    book.screens.player.iter().any(|zone| {
        zone.blocks
            .iter()
            .any(|block| block.id == "actions" || block.id == "authored_actions")
    })
}

fn document_values(book: &Book, procedures: &Value) -> usize {
    let mut count = 0;
    for key in [
        "resources",
        "tracks",
        "zones",
        "cards",
        "dice",
        "values",
        "facts",
        "conditions",
        "tokens",
    ] {
        count += procedures[key].as_array().map(Vec::len).unwrap_or(0);
    }
    count += book
        .character
        .get("fields")
        .and_then(Value::as_array)
        .map(Vec::len)
        .unwrap_or(0);
    count
}

fn diagnose_procedures(document: &Value) -> Option<Vec<Fault>> {
    let key = document.to_string();
    if let Some(cached) = PROCEDURE_FAULTS.with(|slot| {
        slot.borrow()
            .as_ref()
            .filter(|(have, _)| have == &key)
            .map(|(_, faults)| faults.clone())
    }) {
        return Some(cached);
    }
    let found = validate_procedures(document);
    PROCEDURE_FAULTS.with(|slot| {
        *slot.borrow_mut() = Some((key, found.clone()));
    });
    Some(found)
}

fn validate_procedures(document: &Value) -> Vec<Fault> {
    enedi_core::procedure_diagnose::diagnose(document)
        .into_iter()
        .map(Fault::from)
        .collect()
}

fn ready_bundle(bundle: &Value) -> CompilerView {
    if bundle.get("ok").and_then(Value::as_bool) != Some(true) {
        let faults = faults_from(&bundle["diagnostics"]);
        return CompilerView::Faults(faults);
    }
    let procedures = bundle
        .pointer("/counts/procedures")
        .and_then(Value::as_u64)
        .unwrap_or(0) as usize;
    let values = bundle
        .pointer("/counts/values")
        .and_then(Value::as_u64)
        .unwrap_or(0) as usize;
    let actions = bundle
        .get("actions")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|row| {
            Some((
                row.get("id")?.as_str()?.to_string(),
                row.get("label")?.as_str()?.to_string(),
            ))
        })
        .collect();
    CompilerView::Ready {
        procedures,
        values,
        actions,
        authored: player_procedures(bundle),
    }
}

/// Player procedures the compiler kept. A shelved layout does not drop them.
fn player_procedures(bundle: &Value) -> Vec<(String, String)> {
    let labels = bundle
        .pointer("/draft/presentation/labels")
        .and_then(Value::as_object);
    let mut rows: Vec<(String, String)> = bundle
        .pointer("/draft/rules/procedures")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|row| row.get("access").and_then(Value::as_str) == Some("player"))
        .filter_map(|row| {
            let id = row.get("id")?.as_str()?.to_string();
            let owner = row.get("owner").and_then(Value::as_str).unwrap_or("actor");
            let key = format!("{owner}.procedure.{id}");
            let label = labels
                .and_then(|map| map.get(&key))
                .and_then(Value::as_str)
                .filter(|text| !text.is_empty())
                .unwrap_or(id.as_str())
                .to_string();
            Some((id, label))
        })
        .collect();
    rows.sort();
    rows
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{BookNote, ScreenBlock, ScreenZone};
    use rune::TextEdit;
    use std::collections::BTreeMap;

    fn glance() -> Value {
        json!({
            "version": 1,
            "revision": "1",
            "procedures": [{
                "id": "glance",
                "label": "Glance",
                "steps": [{"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 6}]
            }]
        })
    }

    fn open_blank(name: &str) -> Studio {
        let mut studio = Studio::sample();
        studio.show_my_rules();
        studio.draft_family = "blank".into();
        studio.draft_name = TextEdit::new(name);
        studio.write_ruleset();
        assert!(studio.blank_authoring(), "{}", studio.status);
        studio
    }

    fn book_mut(studio: &mut Studio) -> &mut Book {
        let id = studio.book.clone().expect("open book");
        studio
            .books
            .iter_mut()
            .find(|book| book.id == id)
            .expect("open book")
    }

    fn ready_actions(studio: &Studio) -> Vec<(String, String)> {
        match view(studio) {
            CompilerView::Ready {
                actions,
                procedures,
                ..
            } => {
                assert!(procedures >= 1, "the procedure document was not compiled");
                actions
            }
            CompilerView::Faults(faults) => panic!("expected a plan, got {faults:?}"),
            CompilerView::Unavailable => panic!("expected a plan, compiler unavailable"),
        }
    }

    #[test]
    fn compiler_keeps_a_procedure_document_ready() {
        let mut studio = open_blank("Compiler Ready");
        studio.set_mechanic("procedures", glance());
        let actions = ready_actions(&studio);
        assert_eq!(actions, vec![("glance".into(), "Glance".into())]);

        {
            let book = book_mut(&mut studio);
            book.advice.push(BookNote {
                id: "note".into(),
                text: "Different advice.".into(),
                rule: String::new(),
            });
            book.character = json!({"budget": 4, "loadout": 2, "fields": [{"id": "nerve", "type": "number", "initial": 1}]});
            book.characters = vec![json!({"id": "ada", "name": "Ada", "nerve": 1})];
            book.world = json!({
                "clocks": {"tide": {"label": "Tide", "max": 4, "initial": 1}},
                "conditions": {"wet": {"label": "Wet"}},
            });
            book.kit
                .items
                .insert("lamp".into(), json!({"id": "lamp", "name": "Lamp"}));
        }
        assert_eq!(
            ready_actions(&studio),
            actions,
            "advice, a clock, and a matching sheet stay on the plan"
        );
    }

    #[test]
    fn compiler_sends_the_book_and_names_unexecuted_fields() {
        let mut studio = open_blank("Compiler Input");
        studio.set_mechanic("procedures", glance());
        {
            let book = book_mut(&mut studio);
            book.advice.push(BookNote {
                id: "note".into(),
                text: "This sentence is not a rule.".into(),
                rule: String::new(),
            });
            book.character = json!({"fields": [{"id": "nerve", "type": "number", "initial": 1}]});
            book.characters = vec![json!({"id": "ada", "name": "Ada", "nerve": 2})];
            book.kit.items.insert(
                "lamp".into(),
                json!({"id": "lamp", "name": "Lamp", "light": 2}),
            );
            let mut cards = BTreeMap::new();
            cards.insert(
                "gift".into(),
                json!({
                    "id": "gift",
                    "name": "Gift",
                    "plays": [{
                        "name": "Send",
                        "cost": {"resource": "action", "amount": 1},
                        "effect": {
                            "operation": "move",
                            "target": "ally",
                            "amount": 2,
                            "parameters": {"what": "counters"}
                        }
                    }]
                }),
            );
            book.kit.tables.insert("cards".into(), cards);
            book.world = json!({
                "climates": {"fog": {"label": "Fog", "severity": 1}},
                "conditions": {"wet": {"label": "Wet", "modifier": 1}},
                "places": {"room": {"name": "The room"}},
                "tables": [{
                    "id": "omen",
                    "min": 1,
                    "max": 6,
                    "rows": [
                        {"name": "low", "min": 1, "max": 3, "consumer": "search"},
                        {"name": "high", "min": 5, "max": 6, "consumer": "search"}
                    ]
                }]
            });
        }

        {
            let book = studio.open_book_doc().expect("open");
            let source = authored_source(book, &studio.mechanic("procedures").expect("procedures"));
            assert_eq!(source["procedures"]["procedures"][0]["id"], "glance");
            assert_eq!(source["character"]["fields"][0]["id"], "nerve");
            assert_eq!(source["characters"][0]["id"], "ada");
            assert_eq!(source["kit"]["items"]["lamp"]["light"], 2);
            assert_eq!(source["world"]["climates"]["fog"]["severity"], 1);
            assert_eq!(
                source["book"]["advice"][0]["text"],
                "This sentence is not a rule."
            );
            let compiled = compile_bundle(&source);
            assert_eq!(compiled["ok"], json!(false));
            let fields = compiled["draft"]["rules"]["fields"]
                .as_array()
                .expect("fields");
            assert!(fields.iter().any(|field| field["owner"] == "ada"
                && field["id"] == "nerve"
                && field["initial"]["number"] == 2));
            assert!(fields.iter().any(|field| field["owner"] == "lamp"
                && field["id"] == "light"
                && field["initial"]["number"] == 2));
            assert!(
                fields
                    .iter()
                    .any(|field| field["owner"] == "fog" && field["id"] == "severity")
            );
            assert!(
                compiled["draft"]["rules"]["places"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|place| place["id"] == "room")
            );
            assert!(
                compiled["draft"]["rules"]["procedures"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .any(|procedure| procedure["id"] == "gift-send")
            );
        }

        let CompilerView::Faults(faults) = view(&studio) else {
            panic!("a table gap should refuse the plan");
        };
        assert!(
            faults.iter().all(|fault| fault.code != "NOT_EXECUTABLE"),
            "{faults:?}"
        );
        assert!(faults
            .iter()
            .any(|fault| fault.code == "COVERAGE" && fault.message.contains("missing coverage")));

        book_mut(&mut studio).kit.items.insert(
            "lamp".into(),
            json!({"id": "lamp", "name": "Lamp", "plays": [{"name": "Shine", "cost": "one light"}]}),
        );
        let CompilerView::Faults(faults) = view(&studio) else {
            panic!("a prose cost is not a plan");
        };
        assert!(faults.iter().any(|fault| fault.code == "INVALID"
            && fault.path == "kit.items.lamp.plays"
            && fault.message.contains("prose cost")));
    }

    #[test]
    fn compiler_names_a_kit_field_when_the_book_has_no_procedure() {
        let mut studio = open_blank("Compiler Lamp");
        book_mut(&mut studio).kit.items.insert(
            "lamp".into(),
            json!({"id": "lamp", "name": "Lamp", "light": 2}),
        );
        let CompilerView::Ready {
            procedures, values, ..
        } = view(&studio)
        else {
            panic!("a lamp with no procedure is still a definition");
        };
        assert_eq!(procedures, 0);
        assert!(values >= 1, "the lamp's light was dropped");
    }

    fn wave3_score() -> Value {
        json!({
            "version": 1,
            "revision": "studio-1",
            "resources": [
                {"id": "mark", "label": "Mark", "min": 0, "max": 4, "initial": 0, "owner": "personal"}
            ],
            "procedures": [{
                "id": "score",
                "label": "Score",
                "player_action": true,
                "steps": [
                    {"op": "roll", "as": "die", "count": {"lit": 3}, "sides": 10,
                     "mode": "successes", "success_at": {"lit": 6}, "keep": "highest", "keep_n": 2},
                    {"op": "set", "name": "hits", "type": "number",
                     "value": {"read": "die", "reading": "successes"}},
                    {"op": "set", "name": "half", "type": "number",
                     "value": {"calc": "half", "of": [{"ref": "hits"}], "round": "floor"}},
                    {"op": "adjust", "resource": "mark", "set": {"ref": "half"}}
                ]
            }]
        })
    }

    #[test]
    fn compiler_keeps_a_wave3_procedure_document_ready() {
        let mut studio = open_blank("Compiler Wave");
        studio.set_mechanic("procedures", wave3_score());
        let actions = ready_actions(&studio);
        assert_eq!(actions, vec![("score".into(), "Score".into())]);
        let source = authored_source(
            studio.open_book_doc().expect("open"),
            &studio.mechanic("procedures").expect("procedures"),
        );
        let imported = compile_bundle(&source);
        assert_eq!(imported["ok"], json!(true), "{}", imported["diagnostics"]);
        assert_eq!(imported["scope"], json!("procedure_document"));
        let narrow = enedi_core::migration::import_checks(&source).expect("procedure document");
        assert_eq!(narrow["scope"], json!("procedure_document"));
    }

    #[test]
    fn compiler_names_a_procedure_fault_the_runtime_refuses() {
        let mut studio = open_blank("Compiler Fault");
        let mut document = wave3_score();
        document["procedures"][0]["steps"][0]["mode"] = json!("sideways");
        studio.set_mechanic("procedures", document);
        let CompilerView::Faults(faults) = view(&studio) else {
            panic!("an unknown die reading is not a plan");
        };
        assert!(
            faults
                .iter()
                .any(|fault| fault.message.contains("unknown die reading")),
            "{faults:?}"
        );
    }

    #[test]
    fn compiler_reads_a_shipped_book_and_says_what_it_cannot_read() {
        let mut studio = Studio::sample();
        studio.open_rules_book("dicebound");
        let CompilerView::Ready { actions, .. } = view(&studio) else {
            panic!("a shipped book is written in steps: {:?}", view(&studio));
        };
        assert!(!actions.is_empty());

        let mut studio = open_blank("Compiler Kernel");
        book_mut(&mut studio).kernels = Some(json!({}));
        assert!(matches!(view(&studio), CompilerView::Unavailable));

        let mut studio = Studio::sample();
        studio.show_my_rules();
        studio.draft_name = TextEdit::new("Ember Compiler");
        studio.write_ruleset();
        // A book from before books held their steps, which its family's game plays.
        book_mut(&mut studio).family = "ember".into();
        assert!(matches!(view(&studio), CompilerView::Unavailable));
        // With steps of its own it is checked like any other book.
        studio.set_mechanic("procedures", glance());
        assert!(matches!(view(&studio), CompilerView::Ready { .. }));
    }

    fn block(id: &str) -> ScreenBlock {
        ScreenBlock {
            id: id.into(),
            title: id.into(),
        }
    }

    fn zone(id: &str, blocks: &[&str]) -> ScreenZone {
        ScreenZone {
            id: id.into(),
            title: id.into(),
            blocks: blocks.iter().copied().map(block).collect(),
        }
    }

    #[test]
    fn compiler_offers_glance_only_while_the_player_screen_shows_actions() {
        let mut studio = open_blank("Compiler Seats");
        studio.set_mechanic("procedures", glance());
        {
            let book = book_mut(&mut studio);
            book.characters = vec![json!({"id": "ada", "name": "Ada", "nerve": 2})];
            book.screens.player = vec![
                zone("play", &["scene"]),
                zone("off", &["actions", "authored_actions"]),
            ];
            book.screens.gm = vec![zone("scene", &["actions"])];
        }
        assert!(
            !ready_actions(&studio).iter().any(|(id, _)| id == "glance"),
            "a shelved layout does not offer the action to the player seat"
        );
        match view(&studio) {
            CompilerView::Ready { authored, .. } => assert!(
                authored
                    .iter()
                    .any(|(id, label)| id == "glance" && label == "Glance"),
                "the authored action stays in the compiled ruleset"
            ),
            CompilerView::Faults(faults) => panic!("expected a plan, got {faults:?}"),
            CompilerView::Unavailable => panic!("expected a plan, compiler unavailable"),
        }
        let book = studio.open_book_doc().expect("open");
        let shelved = compile_bundle(&authored_source(
            book,
            &studio.mechanic("procedures").expect("procedures"),
        ));
        assert_eq!(shelved["ok"], json!(true), "{}", shelved["diagnostics"]);
        assert!(shelved["report"]["actions"].get("table.seat.gm").is_none());
        assert!(
            shelved["draft"]["rules"]["fields"]
                .as_array()
                .unwrap()
                .iter()
                .any(|field| field["owner"] == "ada" && field["id"] == "nerve")
        );

        book_mut(&mut studio).screens.player = vec![
            zone("play", &["actions"]),
            zone("off", &["authored_actions"]),
        ];
        assert!(
            ready_actions(&studio)
                .iter()
                .any(|(id, label)| id == "glance" && label == "Glance")
        );
        let book = studio.open_book_doc().expect("open");
        let shown = compile_bundle(&authored_source(
            book,
            &studio.mechanic("procedures").expect("procedures"),
        ));
        assert_eq!(
            shown["report"]["actions"]["table.seat.player"],
            json!(["table.action.player-glance"])
        );
        assert!(shown["report"]["actions"].get("table.seat.gm").is_none());
    }
}
