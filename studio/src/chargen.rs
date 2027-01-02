//! "Who are you": the start of a run, before the first scene.
//!
//! The table sends `character_choice` while the player character is still open:
//! the ruleset's sheet (its sections, ranges and budgets), the premade cast, and
//! the character the scenario wrote. The player takes one of those, or builds a
//! character on the same sheet. Every rule runs on the table (`/api/character/check`);
//! this screen only draws what the rules say and sends the player's choices.

use std::collections::HashMap;

use rune::{El, Family, ScrollSpec, TextEdit, TextStyle, col, el, row, text};
use rune_kit::{
    Button, ButtonVariant, Kit, NumberField, NumberFieldState, Select, SelectAppearance, TextArea,
    TextInput,
};
use serde_json::{Map, Value, json};

use std::sync::mpsc::Receiver;

use crate::model::{Book, Studio, Surface};
use crate::shell;

const CAST_W: f32 = 290.0;
const LIVE_W: f32 = 320.0;
/// The narrowest form that still sits beside the summary. Below it the summary goes on top.
const FORM_W: f32 = 440.0;
const FORM_PR: f32 = 22.0;
/// A rating list longer than this hides untouched entries in a sheet preview.
const LONG_LIST: usize = 20;

#[derive(Default)]
pub struct Chargen {
    /// The seat and ruleset this choice belongs to. A new one starts over.
    pub key: String,
    pub building: bool,
    /// The premade (or `written`) shown in the preview.
    pub pick: String,
    /// The builder's draft: the player's choices only, in the party-member shape.
    pub draft: Value,
    /// Bumped on every edit; the table echoes it with its check.
    pub rev: i64,
    adopted: i64,
    texts: HashMap<String, TextEdit>,
    numbers: HashMap<String, NumberFieldState>,
    /// Set while the rules editor builds a character for a ruleset's library.
    pub author: Option<Author>,
    /// The table's choice, kept while the rules editor borrows the builder.
    stash: Option<Box<Chargen>>,
}

/// A character being written into a ruleset's library. The rules run in process
/// on a worker thread.
pub struct Author {
    pub book: String,
    /// Which of the ruleset's own characters this replaces; `None` adds one.
    pub index: Option<usize>,
    /// The last check, in the table's `draft` echo shape.
    pub echo: Value,
    job: Option<Receiver<Result<Value, String>>>,
    again: Option<Option<String>>,
    pub note: String,
}

pub fn open(state: &Value) -> bool {
    state.get("character_choice").is_some_and(Value::is_object)
}

/// Keep the builder in step with the table: start over for a new seat or
/// ruleset, and take the dice when a roll comes back.
pub fn sync(s: &mut Studio) {
    if s.chargen.author.is_some() {
        if s.surface == Surface::Rules {
            return;
        }
        leave(s);
    }
    let Some(state) = s.table_state.as_ref() else {
        return;
    };
    let Some(choice) = state.get("character_choice").filter(|c| c.is_object()) else {
        if !s.chargen.key.is_empty() {
            s.chargen = Chargen::default();
        }
        return;
    };
    let key = format!("{}|{}", str_at(state, "/pc/id"), str_of(choice, "ruleset"));
    if key != s.chargen.key {
        let pick = choice
            .get("premades")
            .and_then(Value::as_array)
            .and_then(|rows| rows.first())
            .map(|row| str_of(row, "id"))
            .unwrap_or_else(|| "written".into());
        s.chargen = Chargen {
            key,
            pick,
            draft: json!({}),
            ..Chargen::default()
        };
    }
    let Some(echo) = choice.get("draft").filter(|d| d.is_object()) else {
        return;
    };
    let echo = echo.clone();
    adopt(s, &echo);
}

/// Take the dice when a roll of the latest edit comes back.
fn adopt(s: &mut Studio, echo: &Value) {
    let rev = echo.get("rev").and_then(Value::as_i64).unwrap_or(-1);
    let rolled = echo.get("rolled").and_then(Value::as_bool).unwrap_or(false);
    if rolled && rev == s.chargen.rev && rev > s.chargen.adopted {
        s.chargen.adopted = rev;
        s.chargen.draft = echo.get("sheet").cloned().unwrap_or_else(|| json!({}));
        s.chargen.texts.clear();
        s.chargen.numbers.clear();
    }
}

fn busy(s: &Studio) -> bool {
    match &s.chargen.author {
        Some(author) => author.job.is_some(),
        None => crate::table::busy(),
    }
}

// --------------------------------------------------------------------------- //
// The rules editor's character library
// --------------------------------------------------------------------------- //

const LIBRARY_PICK: &str = "chargen-library-pick";

/// Open the builder for a ruleset's library: a new character, or one of its own.
pub fn author(s: &mut Studio, book: &str, index: Option<usize>, draft: Value) {
    if s.chargen.author.is_none() {
        let table = std::mem::take(&mut s.chargen);
        s.chargen.stash = Some(Box::new(table));
    }
    s.chargen.key = format!("author|{book}");
    s.chargen.author = Some(Author {
        book: book.to_string(),
        index,
        echo: Value::Null,
        job: None,
        again: None,
        note: String::new(),
    });
    start_from(s, draft);
}

/// Put the table's choice back.
pub fn leave(s: &mut Studio) {
    if s.chargen.author.is_none() {
        return;
    }
    let stash = s.chargen.stash.take();
    s.chargen = stash.map(|table| *table).unwrap_or_default();
}

fn spawn_check(s: &mut Studio, roll: Option<String>) {
    let body = json!({
        "id": s.chargen.author.as_ref().map(|a| a.book.clone()).unwrap_or_default(),
        "sheet": s.chargen.draft.clone(),
        "rev": s.chargen.rev,
        "roll": roll,
    });
    let (tx, rx) = std::sync::mpsc::channel();
    crate::net::background(move || {
        let _ = tx.send(crate::catalog::check_character(&body));
    });
    if let Some(author) = s.chargen.author.as_mut() {
        author.job = Some(rx);
    }
}

/// Collect a finished check: (something changed, a check is still running).
pub fn poll(s: &mut Studio) -> (bool, bool) {
    let Some(author) = s.chargen.author.as_mut() else {
        return (false, false);
    };
    let Some(job) = author.job.as_ref() else {
        return (false, false);
    };
    let done = match job.try_recv() {
        Ok(done) => done,
        Err(std::sync::mpsc::TryRecvError::Empty) => return (false, true),
        Err(std::sync::mpsc::TryRecvError::Disconnected) => Err("The rules check stopped.".into()),
    };
    author.job = None;
    let again = author.again.take();
    match done {
        Ok(echo) => {
            author.note.clear();
            author.echo = echo.clone();
            adopt(s, &echo);
        }
        Err(error) => author.note = error,
    }
    if let Some(roll) = again {
        spawn_check(s, roll);
        return (true, true);
    }
    (true, false)
}

/// Wait for the library's rules check (scenes and tests).
pub fn settle(s: &mut Studio) {
    for _ in 0..200 {
        if !poll(s).1 {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(25));
    }
}

/// The draft as a library entry: the player's choices, under a stable id.
fn library_row(s: &Studio, book: &Book, index: Option<usize>) -> Value {
    let mut row = s.chargen.draft.clone();
    let kept = index
        .and_then(|i| book.characters.get(i))
        .map(|r| str_of(r, "id"));
    let id = kept.filter(|id| !id.is_empty()).unwrap_or_else(|| {
        let taken: Vec<String> = book
            .characters
            .iter()
            .chain(rows(&book.character_library, "shipped"))
            .map(|r| str_of(r, "id"))
            .collect();
        let stem = crate::model::slug(&str_of(&row, "name"));
        let stem = if stem.is_empty() {
            "character".to_string()
        } else {
            stem
        };
        let mut id = stem.clone();
        let mut n = 2;
        while taken.contains(&id) {
            id = format!("{stem}-{n}");
            n += 1;
        }
        id
    });
    put(&mut row, "id", Some(json!(id)));
    row
}

fn checked_ok(s: &Studio) -> Option<Value> {
    let author = s.chargen.author.as_ref()?;
    let fresh = author.echo.get("rev").and_then(Value::as_i64) == Some(s.chargen.rev);
    let result = author.echo.get("result")?;
    (fresh && result.get("ok").and_then(Value::as_bool).unwrap_or(false))
        .then(|| result.get("sheet").cloned().unwrap_or(Value::Null))
}

/// Write the builder's character into the ruleset (unsaved until the ruleset is).
fn keep(s: &mut Studio) -> Result<String, String> {
    let Some(author) = s.chargen.author.as_ref() else {
        return Err(String::new());
    };
    let (book_id, index) = (author.book.clone(), author.index);
    let sheet = checked_ok(s).ok_or_else(|| {
        let name = str_of(&s.chargen.draft, "name");
        let name = if name.trim().is_empty() {
            "this character".to_string()
        } else {
            name
        };
        format!("Settle what the rules still ask for on {name}, or cancel the builder.")
    })?;
    let Some(book) = s.books.iter().find(|book| book.id == book_id) else {
        return Err("Ruleset not found.".into());
    };
    let row = library_row(s, book, index);
    let id = str_of(&row, "id");
    let name = str_of(&sheet, "name");
    let Some(book) = s.books.iter_mut().find(|book| book.id == book_id) else {
        return Err("Ruleset not found.".into());
    };
    match index.filter(|i| *i < book.characters.len()) {
        Some(i) => book.characters[i] = row,
        None => book.characters.push(row),
    }
    remember_sheet(book, &id, &name, sheet);
    s.dirty = true;
    leave(s);
    s.draft_mut(LIBRARY_PICK).text = format!("own:{id}");
    Ok(name)
}

/// Keep the checked sheet for the library preview until the catalog reloads.
fn remember_sheet(book: &mut Book, id: &str, name: &str, sheet: Value) {
    if !book.character_library.is_object() {
        book.character_library = json!({});
    }
    let library = book.character_library.as_object_mut().expect("object");
    let own = library.entry("own").or_insert_with(|| json!([]));
    if !own.is_array() {
        *own = json!([]);
    }
    let list = own.as_array_mut().expect("array");
    list.retain(|row| str_of(row, "id") != id);
    list.push(json!({ "id": id, "name": name, "sheet": sheet }));
}

/// Saving the ruleset takes a finished character still open in the builder.
pub fn fold_into_book(s: &mut Studio) -> Result<(), String> {
    if s.chargen.author.is_none() || s.surface != Surface::Rules {
        return Ok(());
    }
    keep(s).map(|_| ())
}

/// A copy of a ruleset starts with the premades it shipped, now its own to edit.
pub fn fork_cast(book: &mut Book) {
    if book.characters.is_empty() {
        book.characters = rows(&book.character_library, "shipped")
            .iter()
            .map(|row| {
                let mut draft = row.get("draft").cloned().unwrap_or_else(|| json!({}));
                put(&mut draft, "id", Some(json!(str_of(row, "id"))));
                draft
            })
            .collect();
        let sheets: Vec<(String, String, Value)> = rows(&book.character_library, "shipped")
            .iter()
            .map(|row| {
                (
                    str_of(row, "id"),
                    str_of(row, "name"),
                    row.get("sheet").cloned().unwrap_or(Value::Null),
                )
            })
            .collect();
        for (id, name, sheet) in sheets {
            remember_sheet(book, &id, &name, sheet);
        }
    }
    if let Some(library) = book.character_library.as_object_mut() {
        library.insert("shipped".into(), json!([]));
    }
}

/// One entry in a ruleset's character library.
struct Entry {
    pick: String,
    id: String,
    name: String,
    concept: String,
    draft: Value,
    sheet: Value,
    /// Position in the ruleset's own list; `None` for a shipped premade or a scenario character.
    own: Option<usize>,
    /// The scenario wrote this character. It is not a ruleset premade.
    scene: bool,
}

/// The scenario's own characters for this ruleset, Charles before the catalogue.
fn scenario_entries(s: &Studio, ruleset: &str) -> Vec<Entry> {
    let mut out = Vec::new();
    for scene in &s.scenarios {
        if scene.ruleset != ruleset {
            continue;
        }
        for sheet in &scene.sheets {
            let dice = if sheet.dice.as_array().is_some() {
                sheet.dice.clone()
            } else {
                json!([])
            };
            if sheet.name.is_empty() && dice.as_array().is_some_and(Vec::is_empty) {
                continue;
            }
            let id = sheet.id.clone();
            out.push(Entry {
                pick: format!("play:{}:{id}", scene.id),
                id: id.clone(),
                name: sheet.name.clone(),
                concept: String::new(),
                draft: json!({}),
                sheet: json!({"name": sheet.name, "dice": dice}),
                own: None,
                scene: true,
            });
        }
    }
    out
}

/// Open the character sheet from a rule that reads it, and remember that rule.
pub fn open_sheet(s: &mut Studio) {
    crate::find::remember(s);
    let ruleset = s.book.clone().unwrap_or_default();
    let pick = scenario_entries(s, &ruleset)
        .into_iter()
        .next()
        .map(|entry| entry.pick);
    s.show_characters();
    if let Some(pick) = pick {
        s.draft_mut(LIBRARY_PICK).text = pick;
    }
}

fn library_entries(s: &Studio, book: &Book) -> Vec<Entry> {
    let lib = &book.character_library;
    let mut out = scenario_entries(s, &book.id);
    out.extend(rows(lib, "shipped").iter().map(|row| Entry {
        pick: format!("ship:{}", str_of(row, "id")),
        id: str_of(row, "id"),
        name: str_of(row, "name"),
        concept: str_of(row, "concept"),
        draft: row.get("draft").cloned().unwrap_or(Value::Null),
        sheet: row.get("sheet").cloned().unwrap_or(Value::Null),
        own: None,
        scene: false,
    }));
    for (i, draft) in book.characters.iter().enumerate() {
        let id = str_of(draft, "id");
        let checked = rows(lib, "own").iter().find(|row| str_of(row, "id") == id);
        let sheet = checked
            .and_then(|row| row.get("sheet").cloned())
            .unwrap_or_else(|| draft.clone());
        let name = Some(str_of(&sheet, "name"))
            .filter(|n| !n.is_empty())
            .unwrap_or_else(|| id.clone());
        out.push(Entry {
            pick: format!("own:{id}"),
            concept: checked
                .map(|row| str_of(row, "concept"))
                .unwrap_or_default(),
            id,
            name,
            draft: draft.clone(),
            sheet,
            own: Some(i),
            scene: false,
        });
    }
    out
}

/// Table settings → Characters: the premades a ruleset offers at the start of
/// every run, and the builder that writes its own.
pub fn library_screen(s: &Studio, _k: &Kit, layer: &mut Vec<El>, book: &Book) -> El {
    let k = &shell::paper_kit();
    let schema = book
        .character_library
        .get("schema")
        .cloned()
        .unwrap_or(Value::Null);
    if !schema.is_object() {
        let mut page = page_frame(k).padding(24.0).gap(16.0);
        if s.compiles_from_rules() && s.book_editable() {
            page = page
                .child(sheet_definition(s, k, book))
                .child(people_author(s, k, book));
        } else {
            page = page.child(shell::prose(
                k,
                "Save this ruleset to give it a character sheet.",
            ));
        }
        return page;
    }
    if let Some(author) = s.chargen.author.as_ref().filter(|a| a.book == book.id) {
        let state = json!({ "character_choice": {
            "ruleset": book.id, "ruleset_name": book.name, "schema": schema,
            "premades": [], "draft": author.echo, "stacked": true,
        }});
        let mut page = page_frame(k)
            .child(library_header(
                k,
                book,
                &schema,
                if author.index.is_some() {
                    "EDITING"
                } else {
                    "NEW CHARACTER"
                },
            ))
            .child(builder(s, k, layer, &state))
            .child(author_actions(s, k));
        if !author.note.is_empty() {
            page = page.child(error_line(k, &author.note));
        }
        return page;
    }
    let entries = library_entries(s, book);
    let current = s
        .drafts
        .get(LIBRARY_PICK)
        .map(|edit| edit.text.clone())
        .unwrap_or_default();
    let picked = entries
        .iter()
        .position(|entry| entry.pick == current)
        .or((!entries.is_empty()).then_some(0));
    let mut list = col().w_full().gap(10.0).padding(14.0).pl(shell::PAGE_INSET);
    let mut seen = "";
    for (i, entry) in entries.iter().enumerate() {
        let role = if entry.scene {
            "scenario"
        } else if entry.own.is_none() {
            "shipped"
        } else {
            "own"
        };
        if role != seen {
            let label = match role {
                "scenario" => "THE SCENARIO",
                "shipped" => "SHIPS WITH THE RULESET",
                _ => "THIS RULESET'S OWN",
            };
            list = list.child(kicker(k, label).pt(if seen.is_empty() { 0.0 } else { 6.0 }));
            seen = role;
        }
        let pick = entry.pick.clone();
        list = list.child(
            card_face(
                k,
                &entry.name,
                &entry.concept,
                &glance(&schema, &entry.sheet),
                picked == Some(i),
            )
            .on_press(move |s: &mut Studio| s.draft_mut(LIBRARY_PICK).text = pick.clone())
            .help(format!("Look at {}", entry.name))
            .key(format!("chargen-library-{}", entry.pick.replace(':', "-"))),
        );
    }
    if !entries.iter().any(|e| e.own.is_some()) {
        list = list.child(kicker(k, "THIS RULESET'S OWN").pt(6.0)).child(faint(
            k,
            "None yet. Characters you build here join the premades every run of this ruleset offers.",
        ));
    }
    let preview = match picked.map(|i| &entries[i]) {
        Some(entry) => col()
            .w_full()
            .gap(16.0)
            .padding(18.0)
            .pr(22.0)
            .pl(shell::PAGE_INSET)
            .border_sides([1.0, 0.0, 0.0, 0.0], shell::bone().alpha(0.10))
            .child(
                col()
                    .w_full()
                    .gap(2.0)
                    .child(display(k, &entry.name, 22.0))
                    .child(lead(k, &entry.concept)),
            )
            .key(format!("chargen-open-{}", entry.id))
            .child(sheet_view(k, &schema, &entry.sheet, 2))
            .child(pool_panel(s, k, &entry.sheet)),
        None => col()
            .padding(18.0)
            .child(faint(k, "No premade characters yet.")),
    };
    let page = page_frame(k).child(library_header(k, book, &schema, "CHARACTERS"));
    let mut cast = col()
        .key("chargen-cast")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .scroll(ScrollSpec {
            stick_bottom: false,
        });
    if s.book_editable() {
        cast = cast.child(
            crate::creation_editor::screen(s, k, layer, book)
                .padding(18.0)
                .pl(shell::PAGE_INSET)
                .pr(22.0),
        );
    }
    if s.compiles_from_rules() && s.book_editable() {
        cast = cast.child(
            sheet_definition(s, k, book)
                .padding(14.0)
                .pl(shell::PAGE_INSET),
        );
    }
    page.child(cast.child(list).child(preview))
        .child(library_actions(s, k, book, picked.map(|i| &entries[i])))
}

/// Fields, tracks, the creation budget, and the loadout. The compiler reads these.
fn sheet_definition(s: &Studio, k: &Kit, book: &Book) -> El {
    let mut panel = col()
        .key("character-sheet")
        .w_full()
        .gap(8.0)
        .child(kicker(k, "SHEET"));
    panel = panel.child(
        row()
            .w_full()
            .gap(12.0)
            .child(limit_field(k, book, "budget", "Creation budget"))
            .child(limit_field(k, book, "loadout", "Loadout")),
    );
    panel = panel
        .child(crate::pickers::text_line(
            k,
            s,
            "@character.field",
            "Field",
            |_, _| {},
        ))
        .child(crate::pickers::text_line(
            k,
            s,
            "@character.track",
            "Track",
            |_, _| {},
        ));
    let id = book.id.clone();
    panel = panel.child(
        row()
            .w_full()
            .gap(8.0)
            .child(
                Button::new("Add a field")
                    .variant(ButtonVariant::Outline)
                    .on_press(move |s: &mut Studio| add_sheet_field(s, &id))
                    .build(k)
                    .h(36.0)
                    .key("character-add-field"),
            )
            .child(
                Button::new("Add a track")
                    .variant(ButtonVariant::Outline)
                    .on_press({
                        let id = book.id.clone();
                        move |s: &mut Studio| add_sheet_track(s, &id)
                    })
                    .build(k)
                    .h(36.0)
                    .key("character-add-track"),
            ),
    );
    if let Some(fields) = book.character.get("fields").and_then(Value::as_array) {
        for field in fields {
            let name = field.get("id").and_then(Value::as_str).unwrap_or("");
            if name.is_empty() {
                continue;
            }
            let low = field.get("min").and_then(Value::as_i64).unwrap_or(0);
            let high = field.get("max").and_then(Value::as_i64).unwrap_or(low);
            panel = panel.child(
                faint(k, &format!("{name}  {low}–{high}")).key(format!("character-field-{name}")),
            );
        }
    }
    if let Some(tracks) = book.character.get("tracks").and_then(Value::as_array) {
        for track in tracks {
            let name = track.get("id").and_then(Value::as_str).unwrap_or("");
            if name.is_empty() {
                continue;
            }
            let high = track.get("max").and_then(Value::as_i64).unwrap_or(0);
            panel = panel.child(
                faint(k, &format!("{name} track, max {high}"))
                    .key(format!("character-track-{name}")),
            );
        }
    }
    panel
}

fn limit_field(k: &Kit, book: &Book, key: &str, label: &str) -> El {
    let current = book.character.get(key).and_then(Value::as_i64).unwrap_or(0);
    let id = book.id.clone();
    let write = key.to_string();
    let state = NumberFieldState::new(Some(current as f64));
    let field = NumberField::new(&state)
        .label(label)
        .integer()
        .stepper(true)
        .step(1.0)
        .range(0.0..=40.0)
        .allow_empty(false)
        .width(Some(140.0))
        .on_change(move |s: &mut Studio, next: Option<f64>| {
            let Some(next) = next else { return };
            set_character_number(s, &id, &write, next.round() as i64);
        })
        .build(k)
        .key(format!("character-{key}"));
    crate::pickers::name_number_focus(field, &format!("character-{key}"))
}

fn character_object(book: &mut Book) -> &mut Map<String, Value> {
    if !book.character.is_object() {
        book.character = json!({});
    }
    book.character.as_object_mut().expect("character sheet")
}

fn set_character_number(s: &mut Studio, id: &str, key: &str, value: i64) {
    if let Some(book) = s.books.iter_mut().find(|book| book.id == id) {
        character_object(book).insert(key.to_string(), json!(value));
    }
    s.dirty = true;
}

fn sheet_name(s: &Studio, key: &str) -> String {
    s.drafts
        .get(key)
        .map(|edit| crate::model::slug(edit.text.trim()))
        .unwrap_or_default()
}

fn people_author(s: &Studio, k: &Kit, book: &Book) -> El {
    let mut panel = col()
        .key("character-people")
        .w_full()
        .gap(8.0)
        .child(kicker(k, "PEOPLE"));
    if book.characters.is_empty() {
        panel = panel.child(faint(
            k,
            "No characters yet. A person starts with the fields and tracks above.",
        ));
    }
    panel = panel.child(crate::pickers::text_line(
        k,
        s,
        "@character.trait",
        "Trait",
        |_, _| {},
    ));
    for person in &book.characters {
        let id = str_of(person, "id");
        let name = str_of(person, "name");
        if id.is_empty() {
            continue;
        }
        panel = panel.child(faint(k, &format!("{name}")).key(format!("character-person-{id}")));
        if let Some(words) = trait_words(person) {
            panel = panel.child(faint(k, &words.join(", ")).key(format!("character-traits-{id}")));
        }
        panel = panel.child(person_numbers(k, book, person));
        let book_id = book.id.clone();
        let who = id.clone();
        panel = panel.child(
            Button::new("Add this trait")
                .variant(ButtonVariant::Outline)
                .on_press(move |s: &mut Studio| add_trait(s, &book_id, &who))
                .build(k)
                .h(36.0)
                .key(format!("character-trait-{id}")),
        );
    }
    let book_id = book.id.clone();
    panel
        .child(crate::pickers::text_line(
            k,
            s,
            "@character.person",
            "Character name",
            |_, _| {},
        ))
        .child(
            Button::new("Add a character")
                .variant(ButtonVariant::Outline)
                .on_press(move |s: &mut Studio| add_person(s, &book_id))
                .build(k)
                .h(36.0)
                .key("character-add-person"),
        )
}

fn trait_words(person: &Value) -> Option<Vec<String>> {
    let words: Vec<String> = person
        .get("traits")
        .and_then(Value::as_array)?
        .iter()
        .filter_map(|row| row.as_str().map(str::to_string))
        .filter(|word| !word.is_empty())
        .collect();
    if words.is_empty() { None } else { Some(words) }
}

fn add_trait(s: &mut Studio, book_id: &str, person_id: &str) {
    let named = s
        .drafts
        .get("@character.trait")
        .map(|edit| edit.text.trim().to_string())
        .unwrap_or_default();
    if named.is_empty() {
        s.status = "Name the trait.".into();
        return;
    }
    let Some(book) = s.books.iter_mut().find(|book| book.id == book_id) else {
        return;
    };
    let Some(person) = book
        .characters
        .iter_mut()
        .find(|person| str_of(person, "id") == person_id)
    else {
        return;
    };
    let Some(object) = person.as_object_mut() else {
        return;
    };
    let traits = object.entry("traits").or_insert_with(|| json!([]));
    let Some(list) = traits.as_array_mut() else {
        return;
    };
    if !list.iter().any(|row| row.as_str() == Some(named.as_str())) {
        list.push(json!(named));
    }
    s.dirty = true;
}

fn person_numbers(k: &Kit, book: &Book, person: &Value) -> El {
    let person_id = str_of(person, "id");
    let mut line = row().w_full().gap(8.0).flex_wrap();
    for key in ["fields", "tracks"] {
        let Some(list) = book.character.get(key).and_then(Value::as_array) else {
            continue;
        };
        for field in list {
            let field_id = field.get("id").and_then(Value::as_str).unwrap_or("");
            if field_id.is_empty() {
                continue;
            }
            let current = person
                .get(field_id)
                .and_then(Value::as_i64)
                .unwrap_or_else(|| field.get("initial").and_then(Value::as_i64).unwrap_or(0));
            let book_id = book.id.clone();
            let who = person_id.clone();
            let stat = field_id.to_string();
            let state = NumberFieldState::new(Some(current as f64));
            let field = NumberField::new(&state)
                .label(field_id)
                .integer()
                .stepper(true)
                .step(1.0)
                .range(0.0..=99.0)
                .allow_empty(false)
                .width(Some(120.0))
                .on_change(move |s: &mut Studio, next: Option<f64>| {
                    let Some(next) = next else { return };
                    set_person_number(s, &book_id, &who, &stat, next.round() as i64);
                })
                .build(k)
                .key(format!("character-{person_id}-{field_id}"));
            line = line.child(crate::pickers::name_number_focus(
                field,
                &format!("character-{person_id}-{field_id}"),
            ));
        }
    }
    line
}

fn set_person_number(s: &mut Studio, book_id: &str, person_id: &str, field: &str, value: i64) {
    if let Some(book) = s.books.iter_mut().find(|book| book.id == book_id) {
        if let Some(person) = book
            .characters
            .iter_mut()
            .find(|person| str_of(person, "id") == person_id)
        {
            if let Some(object) = person.as_object_mut() {
                object.insert(field.to_string(), json!(value));
            }
        }
    }
    s.dirty = true;
}

fn add_person(s: &mut Studio, book_id: &str) {
    let named = s
        .drafts
        .get("@character.person")
        .map(|edit| edit.text.trim().to_string())
        .unwrap_or_default();
    let name = if named.is_empty() {
        "Character".to_string()
    } else {
        named
    };
    let Some(book) = s.books.iter_mut().find(|book| book.id == book_id) else {
        return;
    };
    let mut id = crate::model::slug(&name);
    if id.is_empty() {
        id = "character".into();
    }
    let mut n = 2u32;
    let base = id.clone();
    while book
        .characters
        .iter()
        .any(|person| str_of(person, "id") == id)
    {
        id = format!("{base}-{n}");
        n += 1;
    }
    let mut person = json!({"id": id, "name": name});
    for key in ["fields", "tracks"] {
        let Some(list) = book.character.get(key).and_then(Value::as_array) else {
            continue;
        };
        for field in list {
            let field_id = field.get("id").and_then(Value::as_str).unwrap_or("");
            if field_id.is_empty() {
                continue;
            }
            let initial = field.get("initial").and_then(Value::as_i64).unwrap_or(0);
            person[field_id] = json!(initial);
        }
    }
    book.characters.push(person);
    s.dirty = true;
}

fn add_sheet_field(s: &mut Studio, id: &str) {
    let named = sheet_name(s, "@character.field");
    let field_id = if named.is_empty() {
        "nerve".to_string()
    } else {
        named
    };
    if let Some(book) = s.books.iter_mut().find(|book| book.id == id) {
        let fields = character_object(book)
            .entry("fields")
            .or_insert_with(|| json!([]));
        if let Some(list) = fields.as_array_mut() {
            if !list
                .iter()
                .any(|row| row.get("id").and_then(Value::as_str) == Some(field_id.as_str()))
            {
                list.push(json!({
                    "id": field_id,
                    "type": "number",
                    "owner": "personal",
                    "min": 0,
                    "max": 6,
                    "initial": 1
                }));
            }
        }
    }
    s.dirty = true;
}

fn add_sheet_track(s: &mut Studio, id: &str) {
    let named = sheet_name(s, "@character.track");
    if let Some(book) = s.books.iter_mut().find(|book| book.id == id) {
        let tracks = character_object(book)
            .entry("tracks")
            .or_insert_with(|| json!([]));
        if let Some(list) = tracks.as_array_mut() {
            if named.is_empty() {
                if !list
                    .iter()
                    .any(|row| row.get("id").and_then(Value::as_str) == Some("harm"))
                {
                    list.push(json!({
                        "id": "harm",
                        "owner": "personal",
                        "min": 0,
                        "max": 3,
                        "initial": 0,
                        "thresholds": [{"at": 3, "event": "down"}]
                    }));
                }
            } else if !list
                .iter()
                .any(|row| row.get("id").and_then(Value::as_str) == Some(named.as_str()))
            {
                list.push(json!({
                    "id": named,
                    "owner": "personal",
                    "min": 0,
                    "max": 6,
                    "initial": 1
                }));
            }
        }
    }
    s.dirty = true;
}

fn page_frame(k: &Kit) -> El {
    col()
        .key("chargen-library")
        .w_full()
        .h_full()
        .min_h(0.0)
        .min_w(0.0)
        .fill(crate::paper::paper())
        .child(crate::paper::hero(k, "Design  /  Characters", "Characters"))
}

fn error_line(k: &Kit, message: &str) -> El {
    text(message.to_string())
        .font(TextStyle {
            size: 12.0,
            ..k.ty.small
        })
        .color(shell::color("#F0A090"))
        .wrap()
        .w_full()
        .min_w(0.0)
        .padding(12.0)
}

fn library_header(k: &Kit, book: &Book, schema: &Value, mode: &str) -> El {
    col()
        .key("chargen-header")
        .w_full()
        .gap(6.0)
        .padding(16.0)
        .pl(shell::PAGE_INSET)
        .pr(20.0)
        .pb(12.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], shell::bone().alpha(0.12))
        .child(kicker(k, &format!("{mode} · {}", book.name.to_uppercase())))
        .child(display(k, &str_of(schema, "title"), 24.0))
        .child(faint(
            k,
            "Every run of this ruleset opens with these: players take one, start from one, or build their own on this sheet.",
        ))
}

/// The bar under a character page. It takes the page's own ground: the buttons are drawn
/// for that ground, and on the wrong one they can hardly be seen.
/// The least width of the one button that takes the character to the table. A long name
/// widens it, and in a narrow bar it wraps to a line of its own. The other buttons are
/// as wide as their words, so they do not compete with it.
const MAIN_W: f32 = 220.0;

fn action_bar(k: &Kit) -> El {
    let (fill, edge) = if k.dark {
        (shell::ink_deep(), shell::edge(k))
    } else {
        (shell::bone_2(), crate::paper::rule())
    };
    row()
        .key("chargen-actions")
        .w_full()
        .gap(12.0)
        .flex_wrap()
        .padding(16.0)
        .pl(shell::PAGE_INSET)
        .pr(24.0)
        .fill(fill)
        .border_sides([1.0, 0.0, 0.0, 0.0], edge)
}

fn library_actions(s: &Studio, k: &Kit, book: &Book, entry: Option<&Entry>) -> El {
    let mut bar = action_bar(k);
    if let Some(entry) = entry {
        bar = bar.child(roll_buttons(s, k, &entry.sheet));
    }
    let id = book.id.clone();
    if !s.book_editable() {
        return bar
            .child(
                faint(k, "Catalog rulesets are read-only. Make a copy to add or change characters; the copy keeps these premades.")
                    .grow(1.0),
            )
            .child(
                Button::new("Make a copy").variant(ButtonVariant::Submit)
                    .on_press(move |s: &mut Studio| s.duplicate_ruleset(&id))
                    .build(k)
                    .h(44.0)
                    .key("chargen-library-copy"),
            );
    }
    let ready = !book.revision.is_empty();
    let mut bar = bar;
    if let Some(entry) = entry {
        let draft = entry.draft.clone();
        let (book_id, own) = (id.clone(), entry.own);
        let buildable = s.book_editable()
            && entry.sheet.is_object()
            && book
                .character_library
                .pointer("/schema/buildable")
                .and_then(Value::as_bool)
                .unwrap_or(true);
        if buildable && !entry.scene {
            bar = bar.child(
                Button::new(if own.is_some() {
                    "Edit"
                } else {
                    "Start from this one"
                })
                .variant(ButtonVariant::Outline)
                .disabled(!ready)
                .on_press(move |s: &mut Studio| author(s, &book_id, own, draft.clone()))
                .build(k)
                .grow(1.0)
                .h(44.0)
                .key(if own.is_some() {
                    "chargen-library-edit"
                } else {
                    "chargen-library-start"
                }),
            );
        }
        if let Some(index) = own {
            let (book_id, removed) = (id.clone(), entry.id.clone());
            bar = bar.child(
                Button::new("Remove")
                    .variant(ButtonVariant::GhostMuted)
                    .on_press(move |s: &mut Studio| {
                        if let Some(book) = s.books.iter_mut().find(|b| b.id == book_id) {
                            if index < book.characters.len()
                                && str_of(&book.characters[index], "id") == removed
                            {
                                book.characters.remove(index);
                                s.dirty = true;
                                s.draft_mut(LIBRARY_PICK).text.clear();
                            }
                        }
                    })
                    .build(k)
                    .h(44.0)
                    .key("chargen-library-remove"),
            );
        }
    }
    let book_id = id.clone();
    bar.child(
        Button::new("New character")
            .variant(ButtonVariant::Submit)
            .disabled(!ready)
            .help(if ready {
                "Build a character on this ruleset's sheet".to_string()
            } else {
                "Save this ruleset first".into()
            })
            .on_press(move |s: &mut Studio| author(s, &book_id, None, json!({})))
            .build(k)
            .grow(1.0)
            .h(44.0)
            .key("chargen-library-new"),
    )
}

fn author_actions(s: &Studio, k: &Kit) -> El {
    let ready = checked_ok(s).is_some();
    action_bar(k)
        .child(
            Button::new("Cancel")
                .variant(ButtonVariant::Outline)
                .on_press(leave)
                .build(k)
                .grow(1.0)
                .h(48.0)
                .key("chargen-author-cancel"),
        )
        .child(
            Button::new("Keep in this ruleset")
                .variant(ButtonVariant::Submit)
                .disabled(!ready)
                .help(if ready {
                    "Add this character to the ruleset's premades (saved with the ruleset)"
                        .to_string()
                } else {
                    "Settle everything the rules still ask for".into()
                })
                .on_press(|s: &mut Studio| match keep(s) {
                    Ok(name) => {
                        s.status = format!("{name} joins this ruleset's premades. Save to keep it.")
                    }
                    Err(error) => {
                        if let Some(author) = s.chargen.author.as_mut() {
                            author.note = error;
                        }
                    }
                })
                .build(k)
                .grow(1.0)
                .h(48.0)
                .key("chargen-author-keep"),
        )
}

// --------------------------------------------------------------------------- //
// Reading
// --------------------------------------------------------------------------- //

fn str_of(value: &Value, key: &str) -> String {
    match value.get(key) {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

fn str_at(value: &Value, pointer: &str) -> String {
    match value.pointer(pointer) {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Number(n)) => n.to_string(),
        _ => String::new(),
    }
}

fn rows<'a>(value: &'a Value, key: &str) -> &'a [Value] {
    value
        .get(key)
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[])
}

/// `scores.STR` style paths into a sheet.
fn at<'a>(sheet: &'a Value, path: &str) -> Option<&'a Value> {
    path.split('.')
        .try_fold(sheet, |value, part| value.get(part))
}

fn shown(value: &Value) -> String {
    match value {
        Value::Null => String::new(),
        Value::String(text) => text.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(true) => "Yes".into(),
        Value::Bool(false) => "No".into(),
        Value::Array(items) => items
            .iter()
            .map(shown)
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join(", "),
        Value::Object(map) => map
            .iter()
            .map(|(k, v)| format!("{k} {}", shown(v)))
            .collect::<Vec<_>>()
            .join(", "),
    }
}

fn number(value: Option<&Value>) -> Option<i64> {
    match value? {
        Value::Number(n) => n.as_i64().or_else(|| n.as_f64().map(|f| f.round() as i64)),
        Value::String(text) => text.trim().trim_start_matches('+').parse().ok(),
        _ => None,
    }
}

/// A section or field shows only when the sheet meets its `when`
/// (`{"class": ["Cleric"]}`).
fn applies(when: Option<&Value>, sheet: &Value) -> bool {
    let Some(Value::Object(rules)) = when else {
        return true;
    };
    rules.iter().all(|(key, allowed)| {
        let have = at(sheet, key).map(shown).unwrap_or_default();
        match allowed {
            Value::Array(list) => list.iter().any(|v| shown(v) == have),
            other => shown(other) == have,
        }
    })
}

fn choice_of(state: &Value) -> &Value {
    state.get("character_choice").unwrap_or(&Value::Null)
}

fn schema_of(state: &Value) -> &Value {
    choice_of(state).get("schema").unwrap_or(&Value::Null)
}

/// The table's last check of this draft, and whether it is of the latest edit.
fn checked<'a>(s: &Studio, state: &'a Value) -> Option<(&'a Value, bool)> {
    let echo = choice_of(state).get("draft").filter(|d| d.is_object())?;
    let result = echo.get("result")?;
    let fresh = echo.get("rev").and_then(Value::as_i64) == Some(s.chargen.rev);
    Some((result, fresh))
}

/// The character the scenario wrote, in sheet shape.
fn written_sheet(state: &Value) -> Value {
    let mut sheet = state.get("pc").cloned().unwrap_or_else(|| json!({}));
    if let Some(Value::Object(details)) = state.pointer("/pc/details").cloned() {
        if let Value::Object(map) = &mut sheet {
            for (key, value) in details {
                map.insert(key, value);
            }
        }
    }
    sheet
}

/// The sheet for the premade (or written character) being looked at.
fn picked(s: &Studio, state: &Value) -> (String, String, Value, Value) {
    let choice = choice_of(state);
    if s.chargen.pick != "written" {
        if let Some(row) = rows(choice, "premades")
            .iter()
            .find(|row| str_of(row, "id") == s.chargen.pick)
        {
            return (
                str_of(row, "name"),
                str_of(row, "concept"),
                row.get("sheet").cloned().unwrap_or(Value::Null),
                row.get("draft").cloned().unwrap_or(Value::Null),
            );
        }
    }
    let written = choice.get("written").cloned().unwrap_or(Value::Null);
    let sheet = written_sheet(state);
    (
        str_of(&written, "name"),
        str_of(&written, "concept"),
        sheet.clone(),
        sheet,
    )
}

// --------------------------------------------------------------------------- //
// Acting
// --------------------------------------------------------------------------- //

fn put(draft: &mut Value, path: &str, value: Option<Value>) {
    if !draft.is_object() {
        *draft = json!({});
    }
    let parts: Vec<&str> = path.split('.').collect();
    let mut here = draft;
    for part in &parts[..parts.len() - 1] {
        let map = here.as_object_mut().expect("object");
        let next = map.entry(part.to_string()).or_insert_with(|| json!({}));
        if !next.is_object() {
            *next = json!({});
        }
        here = next;
    }
    let map = here.as_object_mut().expect("object");
    let last = parts[parts.len() - 1].to_string();
    match value {
        Some(value) => {
            map.insert(last, value);
        }
        None => {
            map.remove(&last);
        }
    }
}

fn set(s: &mut Studio, path: &str, value: Option<Value>) {
    put(&mut s.chargen.draft, path, value);
    send(s, None);
}

/// Ask the table to check the draft (and roll a section when asked).
fn send(s: &mut Studio, roll: Option<&str>) {
    s.chargen.rev += 1;
    s.status.clear();
    if let Some(author) = s.chargen.author.as_mut() {
        let roll = roll.map(str::to_string);
        if author.job.is_some() {
            let queued = author.again.take().flatten();
            author.again = Some(roll.or(queued));
        } else {
            spawn_check(s, roll);
        }
        return;
    }
    let mut body = json!({ "sheet": s.chargen.draft.clone(), "rev": s.chargen.rev });
    if let Some(roll) = roll {
        body["roll"] = json!(roll);
    }
    s.desk_act("/api/character/check", body);
}

fn choose(s: &mut Studio, body: Value) {
    s.status.clear();
    s.desk_act("/api/character/choose", body);
}

fn start_from(s: &mut Studio, draft: Value) {
    let mut draft = if draft.is_object() { draft } else { json!({}) };
    if let Value::Object(map) = &mut draft {
        map.remove("id");
    }
    s.chargen.draft = draft;
    s.chargen.texts.clear();
    s.chargen.numbers.clear();
    s.chargen.building = true;
    send(s, None);
}

/// Open the premade being looked at in the builder.
pub fn start_from_pick(s: &mut Studio) {
    let Some(state) = s.table_state.as_ref() else {
        return;
    };
    let (_, _, _, draft) = picked(s, state);
    start_from(s, draft);
}

fn text_edit<'a>(s: &'a mut Studio, id: &str, initial: &str) -> &'a mut TextEdit {
    s.chargen
        .texts
        .entry(id.to_string())
        .or_insert_with(|| TextEdit::new(initial))
}

fn number_edit<'a>(s: &'a mut Studio, id: &str, initial: Option<i64>) -> &'a mut NumberFieldState {
    s.chargen
        .numbers
        .entry(id.to_string())
        .or_insert_with(|| NumberFieldState::new(initial.map(|v| v as f64)))
}

// --------------------------------------------------------------------------- //
// The screen
// --------------------------------------------------------------------------- //

pub fn screen(s: &Studio, k: &Kit, layer: &mut Vec<El>, state: &Value) -> El {
    let choice = choice_of(state);
    let schema = schema_of(state);
    let body = if s.chargen.building {
        builder(s, k, layer, state)
    } else {
        cast(s, k, state)
    };
    let mut page = col()
        .key("chargen-screen")
        .w_full()
        .h_full()
        .min_h(0.0)
        .min_w(0.0)
        .fill(shell::ink_deep())
        .child(header(s, k, choice, schema))
        .child(body)
        .child(actions(s, k, state));
    if !s.status.is_empty() && !s.status.ends_with("is on the table.") {
        page = page.child(
            text(s.status.clone())
                .font(TextStyle {
                    size: 12.0,
                    ..k.ty.small
                })
                .color(shell::color("#F0A090"))
                .wrap()
                .w_full()
                .min_w(0.0)
                .padding(12.0),
        );
    }
    page
}

fn header(s: &Studio, k: &Kit, choice: &Value, schema: &Value) -> El {
    let ruleset = str_of(choice, "ruleset_name");
    let summary = str_of(schema, "summary");
    let tab = |label: &str, on: bool, building: bool, key: &str| {
        Button::new(label)
            .variant(if on {
                ButtonVariant::Contrast
            } else {
                ButtonVariant::GhostMuted
            })
            .on_press(move |s: &mut Studio| {
                if building && s.chargen.draft.as_object().is_none_or(Map::is_empty) {
                    start_from(s, json!({}));
                } else {
                    s.chargen.building = building;
                }
            })
            .build(k)
            .key(key.to_string())
    };
    col()
        .key("chargen-header")
        .w_full()
        .gap(10.0)
        .padding(16.0)
        .pl(shell::PAGE_INSET)
        .pr(20.0)
        .pb(12.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], shell::bone().alpha(0.12))
        .child(
            row()
                .w_full()
                .center_y()
                .gap(12.0)
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(kicker(
                            k,
                            &format!("WHO ARE YOU? · {}", ruleset.to_uppercase()),
                        ))
                        .child(display(k, &str_of(schema, "title"), 24.0)),
                )
                .child(tab(
                    "Premade characters",
                    !s.chargen.building,
                    false,
                    "chargen-tab-cast",
                ))
                .child(tab(
                    "Build a character",
                    s.chargen.building,
                    true,
                    "chargen-tab-build",
                )),
        )
        .child(faint(k, &summary))
}

fn actions(s: &Studio, k: &Kit, state: &Value) -> El {
    let schema = schema_of(state);
    let busy = crate::table::busy();
    let mut bar = row()
        .key("chargen-actions")
        .w_full()
        .gap(12.0)
        .padding(16.0)
        .pl(shell::PAGE_INSET)
        .pr(24.0)
        .fill(shell::ink_deep())
        .border_sides([1.0, 0.0, 0.0, 0.0], shell::bone().alpha(0.14));
    if !s.chargen.building {
        let (name, _, _, draft) = picked(s, state);
        let pick = s.chargen.pick.clone();
        let body = if pick == "written" {
            json!({ "mode": "written" })
        } else {
            json!({ "mode": "premade", "id": pick })
        };
        if schema
            .get("buildable")
            .and_then(Value::as_bool)
            .unwrap_or(true)
            && !schema
                .get("forge")
                .and_then(Value::as_bool)
                .unwrap_or(false)
        {
            bar = bar.child(
                Button::new("Start from this one")
                    .variant(ButtonVariant::Outline)
                    .help("Open this character in the builder and change what you like")
                    .on_press(move |s: &mut Studio| start_from(s, draft.clone()))
                    .build(k)
                    .h(48.0)
                    .key("chargen-customise"),
            );
        }
        bar = bar.child(el().grow(1.0));
        return bar.child(
            Button::new(format!(
                "Play as {}",
                if name.is_empty() {
                    "this character"
                } else {
                    &name
                }
            ))
            .variant(ButtonVariant::Submit)
            .disabled(busy)
            .on_press(move |s: &mut Studio| choose(s, body.clone()))
            .build(k)
            .min_w(MAIN_W)
            .h(48.0)
            .key("chargen-play"),
        );
    }
    if schema
        .get("forge")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        return bar.child(
            Button::new("Forge your dice")
                .variant(ButtonVariant::Submit)
                .disabled(busy)
                .on_press(|s: &mut Studio| choose(s, json!({ "mode": "forge" })))
                .build(k)
                .grow(1.0)
                .h(48.0)
                .key("chargen-forge"),
        );
    }
    let ready = checked(s, state).is_some_and(|(result, fresh)| {
        fresh && result.get("ok").and_then(Value::as_bool).unwrap_or(false)
    });
    let name = str_of(&s.chargen.draft, "name");
    let sheet = s.chargen.draft.clone();
    bar.child(
        Button::new("Start over")
            .variant(ButtonVariant::Outline)
            .on_press(|s: &mut Studio| start_from(s, json!({})))
            .build(k)
            .h(48.0)
            .key("chargen-reset"),
    )
    .child(el().grow(1.0))
    .child(
        Button::new(if name.trim().is_empty() {
            "Play this character".to_string()
        } else {
            format!("Play as {}", name.trim())
        })
        .variant(ButtonVariant::Submit)
        .disabled(busy || !ready)
        .help(if ready {
            "Take this character to the table".to_string()
        } else {
            "Settle everything the rules still ask for".into()
        })
        .on_press(move |s: &mut Studio| {
            choose(s, json!({ "mode": "build", "sheet": sheet.clone() }))
        })
        .build(k)
        .min_w(MAIN_W)
        .h(48.0)
        .key("chargen-build-play"),
    )
}

// --------------------------------------------------------------------------- //
// Premades
// --------------------------------------------------------------------------- //

fn cast(s: &Studio, k: &Kit, state: &Value) -> El {
    let choice = choice_of(state);
    let schema = schema_of(state);
    let written = choice.get("written").cloned().unwrap_or(Value::Null);
    let mut list = col().w_full().gap(10.0).padding(14.0).pl(shell::PAGE_INSET);
    list = list.child(kicker(k, "PREMADE"));
    for row_ in rows(choice, "premades") {
        let id = str_of(row_, "id");
        let sheet = row_.get("sheet").cloned().unwrap_or(Value::Null);
        list = list.child(card(
            k,
            &id,
            &str_of(row_, "name"),
            &preview_blurb(&str_of(row_, "concept"), &sheet),
            &glance(schema, &sheet),
            s.chargen.pick == id,
        ));
    }
    let written_sheet = written_sheet(state);
    list = list
        .child(kicker(k, "THE SCENARIO'S CHARACTER").pt(6.0))
        .child(card(
            k,
            "written",
            &str_of(&written, "name"),
            &preview_blurb(&str_of(&written, "concept"), &written_sheet),
            "As written, with the scenario's sheet",
            s.chargen.pick == "written",
        ));
    let (name, concept, sheet, _) = picked(s, state);
    let blurb = preview_blurb(&concept, &sheet);
    let mut heading = col().w_full().gap(2.0).child(display(k, &name, 22.0));
    if !blurb.is_empty() {
        heading = heading.child(lead(k, &blurb));
    }
    let preview = col()
        .w_full()
        .gap(16.0)
        .padding(18.0)
        .pr(22.0)
        .child(heading)
        .child(sheet_view(k, schema, &sheet, 3));
    two_pane(list, preview)
}

/// Short cast-card / preview line. Skip when it duplicates the sheet background.
fn preview_blurb(concept: &str, sheet: &Value) -> String {
    let concept = concept.trim();
    if concept.is_empty() {
        return String::new();
    }
    let background = str_of(sheet, "background");
    if !background.is_empty() && same_prose(concept, &background) {
        return String::new();
    }
    // Cards stay glanceable; essays belong in Background on the sheet.
    if concept.chars().count() > 120 {
        return String::new();
    }
    concept.to_string()
}

fn same_prose(a: &str, b: &str) -> bool {
    let norm = |raw: &str| {
        raw.split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
            .to_ascii_lowercase()
    };
    let left = norm(a);
    let right = norm(b);
    !left.is_empty() && (left == right || left.contains(&right) || right.contains(&left))
}

fn two_pane(list: El, preview: El) -> El {
    row()
        .key("chargen-cast")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(
            col()
                .key("chargen-cast-list")
                .w(CAST_W)
                .h_full()
                .min_h(0.0)
                .border_sides([0.0, 1.0, 0.0, 0.0], shell::bone().alpha(0.10))
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(list),
        )
        .child(
            col()
                .key("chargen-preview")
                .grow(1.0)
                .min_w(0.0)
                .h_full()
                .min_h(0.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(preview),
        )
}

fn card(k: &Kit, id: &str, name: &str, concept: &str, glance: &str, on: bool) -> El {
    let pick = id.to_string();
    card_face(k, name, concept, glance, on)
        .on_press(move |s: &mut Studio| s.chargen.pick = pick.clone())
        .help(format!("Look at {name}"))
        .key(format!("chargen-card-{id}"))
}

fn card_face(k: &Kit, name: &str, concept: &str, glance: &str, on: bool) -> El {
    let mut body = col()
        .w_full()
        .min_w(0.0)
        .gap(4.0)
        .padding(12.0)
        .radius(6.0)
        .fill(if on {
            if k.dark {
                shell::ink_raise()
            } else {
                shell::bone_2()
            }
        } else if k.dark {
            shell::bone().alpha(0.04)
        } else {
            rune::Color::TRANSPARENT
        })
        .border(1.0, if on { gold(k) } else { shell::muted() })
        .child(display(k, name, 16.0));
    if !concept.is_empty() {
        body = body.child(lead(k, concept));
    }
    if !glance.is_empty() {
        body = body.child(faint(k, glance));
    }
    body
}

/// One line on a card: the first numbers the sheet derives.
fn glance(schema: &Value, sheet: &Value) -> String {
    let mut bits = Vec::new();
    for section in rows(schema, "sections") {
        if str_of(section, "kind") != "derived" || !applies(section.get("when"), sheet) {
            continue;
        }
        for item in rows(section, "items") {
            let value = at(sheet, &str_of(item, "key"))
                .map(shown)
                .unwrap_or_default();
            if !value.is_empty() && value.len() <= 12 {
                bits.push(format!("{} {}", str_of(item, "label"), value));
            }
            if bits.len() == 4 {
                return bits.join(" · ");
            }
        }
    }
    bits.join(" · ")
}

// --------------------------------------------------------------------------- //
// The sheet, read-only
// --------------------------------------------------------------------------- //

/// A finished character drawn on the ruleset's own sheet.
pub fn sheet_view(k: &Kit, schema: &Value, sheet: &Value, columns: usize) -> El {
    let mut page = col().w_full().gap(18.0);
    for section in rows(schema, "sections") {
        if !applies(section.get("when"), sheet) {
            continue;
        }
        let body = match str_of(section, "kind").as_str() {
            "fields" => fields_view(k, section, sheet),
            "ratings" => ratings_view(k, section, sheet, columns),
            "derived" => derived_view(k, section, sheet, columns),
            "picks" => {
                let picked: Vec<String> = at(sheet, &str_of(section, "key"))
                    .and_then(Value::as_array)
                    .map(|items| items.iter().map(shown).collect())
                    .unwrap_or_default();
                (!picked.is_empty()).then(|| chips(k, &picked))
            }
            "list" => list_view(k, section, sheet),
            "table" => table_view(k, section, sheet),
            "dice" => dice_view(k, section, sheet),
            _ => None,
        };
        if let Some(body) = body {
            page = page.child(
                col()
                    .w_full()
                    .gap(8.0)
                    .child(kicker(k, &str_of(section, "title").to_uppercase()))
                    .child(body),
            );
        }
    }
    page
}

/// The parts of a played character that only character creation knows about
/// (feats, disciplines, powers, playbook …), on the ruleset's sheet.
pub fn details_view(k: &Kit, schema: &Value, pc: &Value) -> Option<El> {
    let details = pc
        .get("details")
        .and_then(Value::as_object)
        .filter(|d| !d.is_empty())?;
    let mut sheet = pc.clone();
    if let Value::Object(map) = &mut sheet {
        for (key, value) in details {
            map.insert(key.clone(), value.clone());
        }
    }
    let root = |path: &str| path.split('.').next().unwrap_or("").to_string();
    let mut sections = Vec::new();
    for section in rows(schema, "sections") {
        let mut section = section.clone();
        if str_of(&section, "kind") == "fields" {
            let fields: Vec<Value> = rows(&section, "fields")
                .iter()
                .filter(|f| details.contains_key(&root(&str_of(f, "key"))))
                .cloned()
                .collect();
            if fields.is_empty() {
                continue;
            }
            section["fields"] = Value::Array(fields);
        } else if str_of(&section, "kind") == "derived" && section.get("key").is_none() {
            let items: Vec<Value> = rows(&section, "items")
                .iter()
                .filter(|i| details.contains_key(&root(&str_of(i, "key"))))
                .cloned()
                .collect();
            if items.is_empty() {
                continue;
            }
            section["items"] = Value::Array(items);
        } else if !details.contains_key(&root(&str_of(&section, "key"))) {
            continue;
        }
        sections.push(section);
    }
    if sections.is_empty() {
        return None;
    }
    Some(sheet_view(k, &json!({ "sections": sections }), &sheet, 2))
}

fn fields_view(k: &Kit, section: &Value, sheet: &Value) -> Option<El> {
    let background = str_of(sheet, "background");
    let mut lines = Vec::new();
    for field in rows(section, "fields") {
        if !applies(field.get("when"), sheet) {
            continue;
        }
        let key = str_of(field, "key");
        let raw = at(sheet, &key).cloned().unwrap_or(Value::Null);
        let mut value = shown(&raw);
        if let Some(option) = rows(field, "options")
            .iter()
            .find(|o| str_of(o, "id") == value)
        {
            value = str_of(option, "label");
        }
        // Don't print Concept when it is the same essay as Background.
        if key == "concept" && !background.is_empty() && same_prose(&value, &background) {
            continue;
        }
        if !value.is_empty() {
            lines.push((str_of(field, "label"), value));
        }
    }
    if lines.is_empty() {
        return None;
    }
    let mut out = col().w_full().gap(5.0);
    for (label, value) in lines {
        out = out.child(pair(k, &label, &value));
    }
    Some(out)
}

fn rating_text(section: &Value, value: i64) -> String {
    if section
        .get("dots")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        let max = rows(section, "items")
            .iter()
            .filter_map(|item| number(item.get("max")))
            .max()
            .unwrap_or(5)
            .clamp(1, 10);
        let filled = value.clamp(0, max) as usize;
        return format!(
            "{}{}",
            "●".repeat(filled),
            "○".repeat(max as usize - filled)
        );
    }
    if let Some(ladder) = section.get("ladder").and_then(Value::as_object) {
        if let Some(name) = ladder.get(&value.to_string()).and_then(Value::as_str) {
            return format!("{name} (+{value})");
        }
    }
    if section
        .get("percent")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        return format!("{value}%");
    }
    if section
        .get("dice")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        return format!("{value}d");
    }
    if section
        .get("signed")
        .and_then(Value::as_bool)
        .unwrap_or(false)
        && value > 0
    {
        return format!("+{value}");
    }
    value.to_string()
}

fn ratings_view(k: &Kit, section: &Value, sheet: &Value, columns: usize) -> Option<El> {
    let table = at(sheet, &str_of(section, "key")).and_then(Value::as_object);
    let items = rows(section, "items");
    let long = items.len() > LONG_LIST;
    let mut named: Vec<(String, i64)> = Vec::new();
    for item in items {
        let name = str_of(item, "name");
        let value = table
            .and_then(|t| number(t.get(&name)))
            .or_else(|| number(item.get("base")))
            .unwrap_or(0);
        let untaken = value == 0 && number(item.get("base")).unwrap_or(0) == 0 && items.len() > 6;
        if (long && value == 0) || untaken {
            continue;
        }
        named.push((name, value));
    }
    if let Some(table) = table {
        for (name, value) in table {
            if !items.iter().any(|item| str_of(item, "name") == *name) {
                if let Some(value) = number(Some(value)).filter(|v| !long || *v != 0) {
                    named.push((name.clone(), value));
                }
            }
        }
    }
    if named.is_empty() {
        return None;
    }
    let cells: Vec<(String, String)> = named
        .into_iter()
        .map(|(name, value)| (name, rating_text(section, value)))
        .collect();
    Some(grouped(k, section, cells, columns))
}

/// Ratings laid out under their groups (Physical / Social / Mental …).
fn grouped(k: &Kit, section: &Value, cells: Vec<(String, String)>, columns: usize) -> El {
    let Some(groups) = section.get("groups").and_then(Value::as_object) else {
        return grid(k, &cells, columns);
    };
    let mut out = col().w_full().gap(10.0);
    let mut used = Vec::new();
    for (group, names) in groups {
        let members: Vec<(String, String)> = names
            .as_array()
            .map(|names| {
                names
                    .iter()
                    .filter_map(Value::as_str)
                    .filter_map(|name| cells.iter().find(|(n, _)| n == name).cloned())
                    .collect()
            })
            .unwrap_or_default();
        if members.is_empty() {
            continue;
        }
        used.extend(members.iter().map(|(n, _)| n.clone()));
        out = out.child(
            col()
                .w_full()
                .gap(4.0)
                .child(label(k, group))
                .child(grid(k, &members, columns)),
        );
    }
    let rest: Vec<(String, String)> = cells
        .into_iter()
        .filter(|(n, _)| !used.contains(n))
        .collect();
    if !rest.is_empty() {
        out = out.child(grid(k, &rest, columns));
    }
    out
}

fn grid(k: &Kit, cells: &[(String, String)], columns: usize) -> El {
    let columns = columns.max(1);
    let mut out = col().w_full().gap(3.0);
    for chunk in cells.chunks(columns) {
        let mut line = row().w_full().gap(14.0).equal_columns(columns);
        for (name, value) in chunk {
            line = line.child(cell(k, name, value));
        }
        for _ in chunk.len()..columns {
            line = line.child(col().grow(1.0));
        }
        out = out.child(line);
    }
    out
}

fn cell(k: &Kit, name: &str, value: &str) -> El {
    row()
        .grow(1.0)
        .min_w(0.0)
        .center_y()
        .gap(8.0)
        .py(3.0)
        .border_sides([0.0, 0.0, 1.0, 0.0], shell::bone().alpha(0.06))
        .child(
            text(name.to_string())
                .font(TextStyle {
                    size: 12.5,
                    ..k.ty.small
                })
                .color(shell::muted())
                .grow(1.0)
                .min_w(0.0)
                .nowrap(),
        )
        .child(
            text(value.to_string())
                .font(TextStyle {
                    size: 13.0,
                    weight: 700.0,
                    ..k.ty.small
                })
                .color(shell::cream())
                .nowrap(),
        )
}

fn derived_view(k: &Kit, section: &Value, sheet: &Value, columns: usize) -> Option<El> {
    let items = rows(section, "items");
    if items.is_empty() {
        let value = at(sheet, &str_of(section, "key"))?;
        return match value {
            Value::Object(map) if !map.is_empty() => {
                let cells: Vec<(String, String)> = map
                    .iter()
                    .filter(|(_, v)| !shown(v).is_empty())
                    .map(|(name, v)| (name.clone(), shown(v)))
                    .collect();
                Some(grid(k, &cells, columns))
            }
            Value::Array(list) if !list.is_empty() => {
                Some(bullets(k, &list.iter().map(shown).collect::<Vec<_>>()))
            }
            Value::String(text) if !text.is_empty() => Some(lead(k, text)),
            _ => None,
        };
    }
    let mut cells = Vec::new();
    for item in items {
        let Some(value) = at(sheet, &str_of(item, "key")).filter(|v| !v.is_null()) else {
            continue;
        };
        let mut shown_value = shown(value);
        if let Some(modifier) = item
            .get("modifier")
            .and_then(Value::as_str)
            .and_then(|path| number(at(sheet, path)))
        {
            shown_value = format!(
                "{shown_value} ({}{modifier})",
                if modifier >= 0 { "+" } else { "" }
            );
        }
        if !shown_value.is_empty() {
            cells.push((str_of(item, "label"), shown_value));
        }
    }
    (!cells.is_empty()).then(|| grid(k, &cells, columns))
}

fn list_view(k: &Kit, section: &Value, sheet: &Value) -> Option<El> {
    let items = at(sheet, &str_of(section, "key")).and_then(Value::as_array)?;
    let labels = rows(section, "labels");
    let lines: Vec<String> = items
        .iter()
        .enumerate()
        .filter_map(|(i, item)| {
            let value = match item {
                Value::Object(map) => map.values().next().map(shown).unwrap_or_default(),
                other => shown(other),
            };
            if value.is_empty() {
                return None;
            }
            Some(match labels.get(i).and_then(Value::as_str) {
                Some(label) => format!("{label}: {value}"),
                None => value,
            })
        })
        .collect();
    (!lines.is_empty()).then(|| bullets(k, &lines))
}

fn table_view(k: &Kit, section: &Value, sheet: &Value) -> Option<El> {
    let items = at(sheet, &str_of(section, "key"))
        .and_then(Value::as_array)
        .filter(|r| !r.is_empty())?;
    let columns = rows(section, "columns");
    let mut out = col().w_full().gap(2.0);
    let mut head = row().w_full().gap(8.0).equal_columns(columns.len().max(1));
    for column in columns {
        head = head.child(label(k, &str_of(column, "label")));
    }
    out = out.child(head);
    for item in items {
        let mut line = row()
            .w_full()
            .gap(8.0)
            .equal_columns(columns.len().max(1))
            .py(3.0);
        for column in columns {
            let value = item
                .get(str_of(column, "key"))
                .map(shown)
                .unwrap_or_default();
            line = line.child(
                text(if value.is_empty() {
                    "—".into()
                } else {
                    value
                })
                .font(TextStyle {
                    size: 12.5,
                    ..k.ty.small
                })
                .color(shell::cream())
                .wrap()
                .grow(1.0)
                .min_w(0.0),
            );
        }
        out = out.child(line);
    }
    Some(out)
}

const ROLL: &str = "@chargen.face";

/// A test roll of the selected character. The authored dice stay as they are.
fn pool_panel(s: &Studio, k: &Kit, sheet: &Value) -> El {
    let dice = sheet
        .get("dice")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    if dice.is_empty() {
        return col();
    }
    let face = s
        .drafts
        .get(ROLL)
        .and_then(|edit| edit.text.parse::<usize>().ok())
        .unwrap_or(0);
    let mut panel = col().w_full().gap(6.0).key("chargen-pool");
    for die in &dice {
        let id = str_of(die, "id");
        if !id.is_empty() {
            panel = panel.child(shell::prose(k, &id).key(format!("chargen-die-{id}")));
        }
    }
    if face < 1 {
        return panel;
    }
    let points = showing(&dice, face);
    for (attr, count) in &points {
        panel = panel.child(
            shell::prose(k, &format!("{attr} {count}"))
                .key(format!("chargen-points-{attr}-{count}")),
        );
    }
    let mut attrs = Vec::new();
    for die in &dice {
        for face in rows(die, "faces") {
            if let Value::Object(map) = face {
                for attr in map.keys() {
                    if !attrs.iter().any(|have: &String| have == attr) {
                        attrs.push(attr.clone());
                    }
                }
            }
        }
    }
    attrs.sort();
    for attr in attrs {
        let count = proficiency(&dice, &attr);
        panel = panel.child(
            shell::prose(k, &format!("{attr} proficiency {count}"))
                .key(format!("chargen-proficiency-{attr}-{count}")),
        );
    }
    panel
}

fn roll_buttons(s: &Studio, k: &Kit, sheet: &Value) -> El {
    let Some(dice) = sheet
        .get("dice")
        .and_then(Value::as_array)
        .filter(|rows| !rows.is_empty())
    else {
        return row();
    };
    let span = dice
        .iter()
        .map(|die| {
            die.get("faces")
                .and_then(Value::as_array)
                .map(Vec::len)
                .unwrap_or(0)
        })
        .max()
        .unwrap_or(1)
        .max(1);
    let face = s
        .drafts
        .get(ROLL)
        .and_then(|edit| edit.text.parse::<usize>().ok())
        .unwrap_or(0);
    let mut line = row().gap(8.0).child(
        Button::new("Run the pool")
            .variant(ButtonVariant::Outline)
            .on_press(|s: &mut Studio| s.draft_mut(ROLL).text = "1".into())
            .build(k)
            .key("chargen-run-pool"),
    );
    if face >= 1 {
        line = line.child(
            Button::new("Next test face")
                .variant(ButtonVariant::Outline)
                .on_press(move |s: &mut Studio| {
                    let now = s
                        .drafts
                        .get(ROLL)
                        .and_then(|edit| edit.text.parse::<usize>().ok())
                        .unwrap_or(1);
                    let next = if now >= span { 1 } else { now + 1 };
                    s.draft_mut(ROLL).text = next.to_string();
                })
                .build(k)
                .key("chargen-roll-next"),
        );
    }
    line
}

fn showing(dice: &[Value], index: usize) -> Vec<(String, i64)> {
    let mut totals: Vec<(String, i64)> = Vec::new();
    for die in dice {
        let faces = rows(die, "faces");
        let Some(face) = faces.get(index - 1) else {
            continue;
        };
        let Value::Object(map) = face else { continue };
        for (attr, value) in map {
            let Some(points) = value.as_i64() else {
                continue;
            };
            if let Some((_, total)) = totals.iter_mut().find(|(name, _)| name == attr) {
                *total += points;
            } else {
                totals.push((attr.clone(), points));
            }
        }
    }
    totals.sort();
    totals
}

fn proficiency(dice: &[Value], attribute: &str) -> i64 {
    let mut count = 0;
    for die in dice {
        let locked: Vec<i64> = die
            .get("locked")
            .and_then(Value::as_array)
            .map(|rows| rows.iter().filter_map(|v| v.as_i64()).collect())
            .unwrap_or_default();
        for (index, face) in rows(die, "faces").iter().enumerate() {
            if locked.contains(&((index as i64) + 1)) {
                continue;
            }
            let Value::Object(map) = face else { continue };
            if map.contains_key(attribute) {
                count += 1;
            }
        }
    }
    count
}

fn dice_view(k: &Kit, section: &Value, sheet: &Value) -> Option<El> {
    let dice = at(sheet, &str_of(section, "key"))
        .and_then(Value::as_array)
        .filter(|d| !d.is_empty())?;
    let mut out = col().w_full().gap(4.0);
    for (index, die) in dice.iter().enumerate() {
        let faces: Vec<String> = rows(die, "faces")
            .iter()
            .map(|face| match face {
                Value::Object(marks) if !marks.is_empty() => marks
                    .iter()
                    .map(|(attr, n)| match number(Some(n)) {
                        Some(n) if n > 1 => format!("{attr}×{n}"),
                        _ => attr.clone(),
                    })
                    .collect::<Vec<_>>()
                    .join("+"),
                _ => "blank".into(),
            })
            .collect();
        let id = str_of(die, "id");
        let label = if id.is_empty() {
            format!("Die {}", index + 1)
        } else {
            id
        };
        out = out.child(pair(k, &label, &faces.join(" · ")));
    }
    Some(out)
}

// --------------------------------------------------------------------------- //
// The builder
// --------------------------------------------------------------------------- //

fn builder(s: &Studio, k: &Kit, layer: &mut Vec<El>, state: &Value) -> El {
    // Nothing is measured before the first layout.
    let width = Some(s.chargen_width).filter(|w| *w > 0.0);
    let stacked = choice_of(state)
        .get("stacked")
        .and_then(Value::as_bool)
        .unwrap_or(false)
        || width.is_some_and(|w| w < FORM_W + LIVE_W);
    let form_width = width.map(|w| if stacked { w } else { w - LIVE_W });
    builder_pages(s, k, layer, state, stacked, form_width).on_layout_tx(
        |s: &mut Studio, [_, _, w, _]: [f32; 4], tx| {
            if (s.chargen_width - w).abs() < 0.5 {
                tx.live_only();
            }
            s.chargen_width = w;
        },
    )
}

fn builder_pages(
    s: &Studio,
    k: &Kit,
    layer: &mut Vec<El>,
    state: &Value,
    stacked: bool,
    form_width: Option<f32>,
) -> El {
    // A rulebook's own form can change with the choices, so the last check brings it.
    let latest = checked(s, state).map(|(result, _)| &result["form"]);
    let schema = latest
        .filter(|form| form.is_object())
        .unwrap_or_else(|| schema_of(state));
    if schema
        .get("forge")
        .and_then(Value::as_bool)
        .unwrap_or(false)
    {
        return col()
            .key("chargen-build")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .gap(10.0)
            .padding(20.0)
            .pl(shell::PAGE_INSET)
            .child(display(k, "Forge your own dice", 20.0))
            .child(lead(k, &str_of(schema, "summary")))
            .child(faint(
                k,
                "The forge opens next: mark every face, then split Health and Sanity.",
            ));
    }
    let result = checked(s, state);
    let sheet = result
        .and_then(|(r, _)| r.get("sheet"))
        .cloned()
        .unwrap_or_else(|| s.chargen.draft.clone());
    let mut form = col()
        .w_full()
        .gap(20.0)
        .padding(18.0)
        .pl(shell::PAGE_INSET)
        .pr(FORM_PR);
    for section in rows(schema, "sections") {
        if !applies(section.get("when"), &s.chargen.draft) && !applies(section.get("when"), &sheet)
        {
            continue;
        }
        let body = match str_of(section, "kind").as_str() {
            "fields" => Some(fields_edit(s, k, layer, section, &sheet)),
            "ratings" => {
                let inner = form_width.map(|w| w - shell::PAGE_INSET - FORM_PR);
                Some(ratings_edit(s, k, layer, section, &sheet, inner))
            }
            "picks" => Some(picks_edit(s, k, schema, section, &sheet)),
            "list" => Some(list_edit(s, k, section)),
            "table" => Some(table_edit(s, k, section)),
            _ => None,
        };
        let Some(body) = body else { continue };
        let mut head = row()
            .w_full()
            .center_y()
            .gap(10.0)
            .child(kicker(k, &str_of(section, "title").to_uppercase()).grow(1.0));
        if let Some((result, _)) = result {
            let id = str_of(section, "id");
            for budget in rows(result, "budgets")
                .iter()
                .filter(|b| str_of(b, "section") == id)
            {
                head = head.child(budget_chip(k, budget));
            }
        }
        if section
            .get("roll")
            .and_then(Value::as_bool)
            .unwrap_or(false)
        {
            let id = str_of(section, "id");
            let label = str_of(section, "roll_label");
            head = head.child(
                Button::new(if label.is_empty() {
                    "Roll".to_string()
                } else {
                    label
                })
                .variant(ButtonVariant::Outline)
                .disabled(busy(s))
                .on_press(move |s: &mut Studio| send(s, Some(&id)))
                .build(k)
                .key(format!("chargen-roll-{}", str_of(section, "id"))),
            );
        }
        let mut block = col().w_full().gap(8.0).child(head);
        let help = str_of(section, "help");
        if !help.is_empty() {
            block = block.child(faint(k, &help));
        }
        form = form.child(block.child(body));
    }
    if stacked {
        return col()
            .key("chargen-build")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .scroll(ScrollSpec {
                stick_bottom: false,
            })
            .child(
                col()
                    .key("chargen-live")
                    .w_full()
                    .fill(shell::ink_deep())
                    .border_sides([0.0, 0.0, 1.0, 0.0], shell::bone().alpha(0.10))
                    .child(live(k, schema, result, &sheet)),
            )
            .child(form.key("chargen-form"));
    }
    row()
        .key("chargen-build")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .child(
            col()
                .key("chargen-form")
                .grow(1.0)
                .min_w(0.0)
                .h_full()
                .min_h(0.0)
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(form),
        )
        .child(
            col()
                .key("chargen-live")
                .w(LIVE_W)
                .h_full()
                .min_h(0.0)
                .fill(shell::ink_deep())
                .border_sides([0.0, 0.0, 0.0, 1.0], shell::bone().alpha(0.10))
                .scroll(ScrollSpec {
                    stick_bottom: false,
                })
                .child(live(k, schema, result, &sheet)),
        )
}

/// What the rules say about the draft: budgets, what is still wrong, and the
/// numbers they work out.
fn live(k: &Kit, schema: &Value, result: Option<(&Value, bool)>, sheet: &Value) -> El {
    // The column says what it is for, also while it has nothing to report yet.
    let mut out = col()
        .w_full()
        .gap(14.0)
        .padding(16.0)
        // This panel is ink on the library's paper too, so its heading is the one for ink.
        .child(kicker(k, "READY TO PLAY?").color(shell::dark_kicker()));
    let Some((result, fresh)) = result else {
        return out.child(faint(k, "Checking the rules…"));
    };
    let budgets = rows(result, "budgets");
    if !budgets.is_empty() {
        let mut list = col().w_full().gap(4.0).child(kicker(k, "BUDGETS"));
        for budget in budgets {
            let used = number(budget.get("used")).unwrap_or(0);
            let total = number(budget.get("total")).unwrap_or(0);
            let tone = if used == total { "#7DDBA0" } else { "#F0A090" };
            list = list.child(
                row()
                    .w_full()
                    .gap(8.0)
                    .child(lead(k, &str_of(budget, "label")).grow(1.0))
                    .child(
                        text(format!("{used} / {total}"))
                            .font(TextStyle {
                                size: 13.0,
                                weight: 700.0,
                                ..k.ty.small
                            })
                            .color(shell::color(tone))
                            .nowrap(),
                    ),
            );
        }
        out = out.child(list);
    }
    let issues: Vec<String> = rows(result, "issues").iter().map(shown).collect();
    let ok = result.get("ok").and_then(Value::as_bool).unwrap_or(false);
    out = out.child(if ok {
        text(if fresh {
            "Ready for the table."
        } else {
            "Checking…"
        })
        .font(TextStyle {
            size: 13.0,
            weight: 700.0,
            ..k.ty.small
        })
        .color(shell::color("#7DDBA0"))
    } else {
        col()
            .w_full()
            .gap(4.0)
            .child(kicker(k, "STILL TO SETTLE"))
            .child(bullets(k, &issues))
    });
    let mut derived = col().w_full().gap(14.0);
    for section in rows(schema, "sections") {
        if str_of(section, "kind") != "derived" || !applies(section.get("when"), sheet) {
            continue;
        }
        if let Some(body) = derived_view(k, section, sheet, 1) {
            derived = derived.child(
                col()
                    .w_full()
                    .gap(6.0)
                    .child(kicker(k, &str_of(section, "title").to_uppercase()))
                    .child(body),
            );
        }
    }
    out.child(derived)
}

fn budget_chip(k: &Kit, budget: &Value) -> El {
    let used = number(budget.get("used")).unwrap_or(0);
    let total = number(budget.get("total")).unwrap_or(0);
    let tone = if used == total {
        "#9FC27E"
    } else if used > total {
        "#E7A29B"
    } else {
        "#C6A15A"
    };
    row()
        .px(8.0)
        .py(2.0)
        .radius(8.0)
        .fill(shell::color(tone).alpha(0.14))
        .border(1.0, shell::color(tone).alpha(0.5))
        .child(
            text(format!("{} {used}/{total}", str_of(budget, "label")))
                .font(TextStyle {
                    size: 11.0,
                    weight: 650.0,
                    ..k.ty.small
                })
                .color(shell::color(tone))
                .nowrap(),
        )
        .shrink()
}

fn fields_edit(s: &Studio, k: &Kit, layer: &mut Vec<El>, section: &Value, sheet: &Value) -> El {
    let mut out = col().w_full().gap(10.0);
    let mut line = row().w_full().gap(12.0).flex_wrap();
    for field in rows(section, "fields") {
        if !applies(field.get("when"), &s.chargen.draft) && !applies(field.get("when"), sheet) {
            continue;
        }
        let key = str_of(field, "key");
        let label = str_of(field, "label");
        let kind = str_of(field, "type");
        let current = at(&s.chargen.draft, &key).cloned().unwrap_or(Value::Null);
        let control = match kind.as_str() {
            "choice" => choice_edit(s, k, layer, field, &key, &current),
            "number" => {
                let id = format!("n:{key}");
                let initial = number(Some(&current)).or_else(|| number(at(sheet, &key)));
                let state = s
                    .chargen
                    .numbers
                    .get(&id)
                    .cloned()
                    .unwrap_or_else(|| NumberFieldState::new(initial.map(|v| v as f64)));
                let (lens, path) = (id.clone(), key.clone());
                let mut field_ = NumberField::new(&state)
                    .label(&label)
                    .integer()
                    .stepper(true)
                    .width(Some(120.0));
                if let (Some(min), Some(max)) = (number(field.get("min")), number(field.get("max")))
                {
                    field_ = field_.range(min as f64..=max as f64);
                }
                let built = field_
                    .on_edit(move |s: &mut Studio| number_edit(s, &lens, initial))
                    .on_change(move |s: &mut Studio, value: Option<f64>| {
                        set(s, &path, value.map(|v| json!(v.round() as i64)))
                    })
                    .build(k);
                crate::pickers::name_number_focus(built, &id)
            }
            "longtext" => {
                let id = format!("t:{key}");
                let initial = shown(&current);
                let edit = s
                    .chargen
                    .texts
                    .get(&id)
                    .cloned()
                    .unwrap_or_else(|| TextEdit::new(&initial));
                let (lens, path) = (id.clone(), key.clone());
                TextArea::new(&edit)
                    .label(&label)
                    .width(None)
                    .on_edit(move |s: &mut Studio| text_edit(s, &lens, &initial))
                    .on_change(move |s: &mut Studio, _| {
                        let value = s
                            .chargen
                            .texts
                            .get(&id)
                            .map(|t| t.text.clone())
                            .unwrap_or_default();
                        set(s, &path, Some(json!(value)));
                    })
                    .build(k)
            }
            _ => {
                let id = format!("t:{key}");
                let initial = shown(&current);
                let edit = s
                    .chargen
                    .texts
                    .get(&id)
                    .cloned()
                    .unwrap_or_else(|| TextEdit::new(&initial));
                let (lens, path) = (id.clone(), key.clone());
                TextInput::new(&edit)
                    .label(&label)
                    .placeholder(str_of(field, "placeholder"))
                    .width(Some(240.0))
                    .on_edit(move |s: &mut Studio| text_edit(s, &lens, &initial))
                    .on_change(move |s: &mut Studio, _| {
                        let value = s
                            .chargen
                            .texts
                            .get(&id)
                            .map(|t| t.text.clone())
                            .unwrap_or_default();
                        set(s, &path, Some(json!(value)));
                    })
                    .build(k)
            }
        };
        let mut block =
            col()
                .gap(4.0)
                .min_w(0.0)
                .child(label_el(k, &label))
                .child(if kind == "choice" {
                    crate::pickers::keyed(format!("chargen-field-{key}"), control)
                } else {
                    control.key(format!("chargen-field-{key}"))
                });
        if kind == "longtext" {
            block = block.w(520.0).shrink();
        }
        if kind == "choice" {
            let have = shown(&current);
            if let Some(help) = rows(field, "options")
                .iter()
                .find(|o| str_of(o, "id") == have)
                .map(|o| str_of(o, "help"))
                .filter(|h| !h.is_empty())
            {
                out = out.child(line);
                line = row().w_full().gap(12.0).flex_wrap();
                out = out.child(block.w_full().child(faint(k, &help)));
                continue;
            }
            block = block.w(260.0);
        }
        line = line.child(block);
    }
    out.child(line)
}

fn choice_edit(
    s: &Studio,
    k: &Kit,
    layer: &mut Vec<El>,
    field: &Value,
    key: &str,
    current: &Value,
) -> El {
    let options: Vec<(String, String)> = rows(field, "options")
        .iter()
        .map(|o| match o {
            Value::String(text) => (text.clone(), text.clone()),
            other => (str_of(other, "id"), {
                let label = str_of(other, "label");
                if label.is_empty() {
                    str_of(other, "id")
                } else {
                    label
                }
            }),
        })
        .collect();
    let have = shown(current);
    let shown_label = options
        .iter()
        .find(|(id, _)| *id == have)
        .map(|(_, label)| label.clone());
    let labels: Vec<String> = options.iter().map(|(_, label)| label.clone()).collect();
    let menu = format!("chargen-{key}");
    let (open_id, close_id, path) = (menu.clone(), menu.clone(), key.to_string());
    Select::new(&menu, &labels)
        .appearance(SelectAppearance::Field)
        .fill()
        .label(str_of(field, "label"))
        .placeholder("Choose…")
        .current(shown_label.as_deref())
        .open(s.audio_menu == menu)
        .on_toggle(move |s: &mut Studio| {
            if s.audio_menu == open_id {
                s.audio_menu.clear();
            } else {
                s.audio_menu = open_id.clone();
            }
        })
        .on_close(move |s: &mut Studio| {
            if s.audio_menu == close_id {
                s.audio_menu.clear();
            }
        })
        .on_choose(move |s: &mut Studio, value: &str, _| {
            s.audio_menu.clear();
            if let Some((id, _)) = options.iter().find(|(_, label)| label == value) {
                set(s, &path, Some(json!(id)));
            }
        })
        .build(k, layer)
}

fn ratings_edit(
    s: &Studio,
    k: &Kit,
    layer: &mut Vec<El>,
    section: &Value,
    sheet: &Value,
    width: Option<f32>,
) -> El {
    let key = str_of(section, "key");
    let locked = section
        .get("locked")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let dots = section
        .get("dots")
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let mut out = col().w_full().gap(8.0);
    let methods = rows(section, "methods");
    let method_key = str_of(section, "method_key");
    if !methods.is_empty() && !method_key.is_empty() {
        let field = json!({
            "label": "Method",
            "options": methods.iter().map(|m| json!({"id": str_of(m, "id"), "label": str_of(m, "label")})).collect::<Vec<_>>(),
        });
        let current = at(&s.chargen.draft, &method_key)
            .cloned()
            .unwrap_or(Value::Null);
        out = out.child(choice_edit(s, k, layer, &field, &method_key, &current).w(260.0));
    }
    let mut hints = Vec::new();
    if let Some(priorities) = section.get("priorities").and_then(Value::as_array) {
        hints.push(format!(
            "Spend {} across the groups, most in your primary group. Every rating starts at its first dot.",
            priorities.iter().map(shown).collect::<Vec<_>>().join(" / ")
        ));
    }
    if let Some(pyramid) = section.get("pyramid").and_then(Value::as_object) {
        let ladder = section.get("ladder").and_then(Value::as_object);
        let mut steps: Vec<(i64, i64)> = pyramid
            .iter()
            .filter_map(|(rank, n)| Some((rank.parse().ok()?, number(Some(n))?)))
            .collect();
        steps.sort_by(|a, b| b.0.cmp(&a.0));
        hints.push(format!(
            "Skill pyramid: {}.",
            steps
                .iter()
                .map(|(rank, n)| {
                    let name = ladder
                        .and_then(|l| l.get(&rank.to_string()))
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    format!("{n} at {name} (+{rank})")
                })
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    if let Some(costs) = section.get("costs").and_then(Value::as_object) {
        let mut steps: Vec<(i64, i64)> = costs
            .iter()
            .filter_map(|(score, cost)| Some((score.parse().ok()?, number(Some(cost))?)))
            .collect();
        steps.sort();
        hints.push(format!(
            "Costs: {}.",
            steps
                .iter()
                .map(|(score, cost)| format!("{score} = {cost}"))
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    for hint in hints {
        out = out.child(faint(k, &hint));
    }
    let items = rows(section, "items");
    let checked_table = at(sheet, &key).and_then(Value::as_object);
    let draft_table = at(&s.chargen.draft, &key).and_then(Value::as_object);
    let mut cells: Vec<(String, El)> = Vec::new();
    let mut names: Vec<(String, Value)> = items
        .iter()
        .map(|item| (str_of(item, "name"), item.clone()))
        .collect();
    if let Some(table) = draft_table {
        for name in table.keys() {
            if !names.iter().any(|(n, _)| n == name) {
                names.push((name.clone(), json!({"name": name, "min": 0, "max": 99})));
            }
        }
    }
    for (name, item) in names {
        let value = draft_table
            .and_then(|t| number(t.get(&name)))
            .or_else(|| checked_table.and_then(|t| number(t.get(&name))))
            .or_else(|| number(item.get("base")))
            .or_else(|| number(item.get("min")))
            .unwrap_or(0);
        let min = number(item.get("min")).unwrap_or(0);
        let max = number(item.get("max")).unwrap_or(99).max(min);
        let path = format!("{key}.{name}");
        let control = if locked {
            text(rating_text(section, value))
                .font(TextStyle {
                    size: 14.0,
                    weight: 700.0,
                    ..k.ty.small
                })
                .color(shell::cream())
                .nowrap()
        } else if dots {
            dot_track(k, &path, value, min, max)
        } else {
            let id = format!("n:{path}");
            let state = s
                .chargen
                .numbers
                .get(&id)
                .cloned()
                .unwrap_or_else(|| NumberFieldState::new(Some(value as f64)));
            let step = number(item.get("step")).unwrap_or(1).max(1);
            let (lens, write) = (id.clone(), path.clone());
            let mut field = NumberField::new(&state)
                .label(&name)
                .integer()
                .stepper(true)
                .step(step as f64)
                .range(min as f64..=max as f64)
                .allow_empty(false)
                .width(Some(104.0));
            if section
                .get("percent")
                .and_then(Value::as_bool)
                .unwrap_or(false)
            {
                field = field.suffix("%");
            }
            let built = field
                .on_edit(move |s: &mut Studio| number_edit(s, &lens, Some(value)))
                .on_change(move |s: &mut Studio, next: Option<f64>| {
                    if let Some(next) = next {
                        set(s, &write, Some(json!(next.round() as i64)));
                    }
                })
                .build(k);
            crate::pickers::name_number_focus(built, &id)
        };
        let mut label = row().grow(1.0).min_w(0.0).gap(6.0).center_y().child(
            text(name.clone())
                .font(TextStyle {
                    size: 12.5,
                    ..k.ty.small
                })
                .color(shell::muted())
                .truncate(),
        );
        if let Some(ladder) = section.get("ladder").and_then(Value::as_object) {
            if let Some(word) = ladder.get(&value.to_string()).and_then(Value::as_str) {
                label = label.child(faint(k, word).shrink());
            }
        }
        let help = str_of(&item, "help");
        let mut cell = row()
            .grow(1.0)
            .min_w(0.0)
            .center_y()
            .gap(8.0)
            .py(2.0)
            .child(label)
            .child(control.key(format!("chargen-rate-{path}")));
        if !help.is_empty() {
            cell = cell.help(help);
        }
        cells.push((name, cell));
    }
    // As many columns as leave the longest name clear of its control.
    let control_w = if !dots {
        104.0
    } else {
        let most = items.iter().filter_map(|i| number(i.get("max"))).max();
        most.unwrap_or(5).clamp(1, 10) as f32 * 17.0
    };
    let word_w = |words: Vec<usize>| words.into_iter().max().unwrap_or(0) as f32 * 7.0;
    let ladder_w = section
        .get("ladder")
        .and_then(Value::as_object)
        .map(|l| word_w(l.values().map(|v| shown(v).chars().count()).collect()) + 6.0)
        .unwrap_or(0.0);
    let name_w = word_w(cells.iter().map(|(n, _)| n.chars().count()).collect());
    let cell_w = name_w + ladder_w + 8.0 + control_w;
    let most = if dots { 3 } else { 2 };
    let columns = width.map_or(most, |w| {
        (((w + 18.0) / (cell_w + 18.0)) as usize).clamp(1, most)
    });
    let layout = |cells: Vec<El>| {
        let mut out = col().w_full().gap(4.0);
        let mut iter = cells.into_iter().peekable();
        while iter.peek().is_some() {
            let mut line = row().w_full().gap(18.0).equal_columns(columns);
            let mut n = 0;
            for cell in iter.by_ref().take(columns) {
                line = line.child(cell);
                n += 1;
            }
            for _ in n..columns {
                line = line.child(col().grow(1.0));
            }
            out = out.child(line);
        }
        out
    };
    if let Some(groups) = section.get("groups").and_then(Value::as_object) {
        let mut rest: Vec<(String, El)> = cells;
        for (group, members) in groups {
            let members: Vec<&str> = members
                .as_array()
                .map(|m| m.iter().filter_map(Value::as_str).collect())
                .unwrap_or_default();
            let (inside, outside): (Vec<_>, Vec<_>) = rest
                .into_iter()
                .partition(|(name, _)| members.contains(&name.as_str()));
            rest = outside;
            if !inside.is_empty() {
                out = out
                    .child(label_el(k, group))
                    .child(layout(inside.into_iter().map(|(_, cell)| cell).collect()));
            }
        }
        if !rest.is_empty() {
            out = out.child(layout(rest.into_iter().map(|(_, cell)| cell).collect()));
        }
    } else {
        out = out.child(layout(cells.into_iter().map(|(_, cell)| cell).collect()));
    }
    if section
        .get("open")
        .and_then(Value::as_bool)
        .unwrap_or(false)
        && !locked
    {
        let id = format!("open:{key}");
        let edit = s
            .chargen
            .texts
            .get(&id)
            .cloned()
            .unwrap_or_else(|| TextEdit::new(""));
        let (lens, add, table) = (id.clone(), id.clone(), key.clone());
        let hint = str_of(section, "open_hint");
        out = out.child(
            row()
                .gap(8.0)
                .center_y()
                .child(
                    TextInput::new(&edit)
                        .label("Add")
                        .placeholder(if hint.is_empty() {
                            "Add another".to_string()
                        } else {
                            hint
                        })
                        .width(Some(360.0))
                        .on_edit(move |s: &mut Studio| text_edit(s, &lens, ""))
                        .build(k)
                        .key(format!("chargen-open-{key}")),
                )
                .child(
                    Button::new("Add")
                        .variant(ButtonVariant::Outline)
                        .on_press(move |s: &mut Studio| {
                            let name = s
                                .chargen
                                .texts
                                .get(&add)
                                .map(|t| t.text.trim().to_string())
                                .unwrap_or_default();
                            if name.is_empty() {
                                return;
                            }
                            s.chargen.texts.remove(&add);
                            // The form starts it where the rules say.
                            set(s, &format!("{table}.{name}"), Some(Value::Null));
                        })
                        .build(k)
                        .key(format!("chargen-open-add-{key}")),
                ),
        );
    }
    out
}

fn dot_track(k: &Kit, path: &str, value: i64, min: i64, max: i64) -> El {
    let mut track = row().gap(3.0).center_y();
    for dot in 1..=max.clamp(1, 10) {
        let filled = dot <= value;
        let target = if dot == value {
            (dot - 1).max(min)
        } else {
            dot.max(min)
        };
        let write = path.to_string();
        track = track.child(
            el().size(14.0, 14.0)
                .radius(7.0)
                .fill(if filled { gold(k) } else { shell::ink_raise() })
                .border(1.0, gold(k).alpha(if filled { 1.0 } else { 0.45 }))
                .on_press(move |s: &mut Studio| set(s, &write, Some(json!(target))))
                .key(format!("chargen-dot-{path}-{dot}")),
        );
    }
    let _ = k;
    track
}

fn picks_edit(s: &Studio, k: &Kit, schema: &Value, section: &Value, sheet: &Value) -> El {
    let key = str_of(section, "key");
    let options: Vec<String> = match section.get("options") {
        Some(Value::Array(list)) => list.iter().map(shown).collect(),
        Some(Value::String(from)) => {
            let mut names: Vec<String> = rows(schema, "sections")
                .iter()
                .filter(|sec| str_of(sec, "key") == *from)
                .flat_map(|sec| rows(sec, "items").iter().map(|item| str_of(item, "name")))
                .collect();
            for source in [&s.chargen.draft, sheet] {
                if let Some(table) = at(source, from).and_then(Value::as_object) {
                    for name in table.keys() {
                        if !names.contains(name) {
                            names.push(name.clone());
                        }
                    }
                }
            }
            names
        }
        _ => Vec::new(),
    };
    let chosen: Vec<String> = at(&s.chargen.draft, &key)
        .and_then(Value::as_array)
        .map(|items| items.iter().map(shown).collect())
        .unwrap_or_default();
    let max = number(section.get("max")).unwrap_or(i64::MAX) as usize;
    let min = number(section.get("min")).unwrap_or(0);
    let mut chips = row().w_full().gap(6.0).flex_wrap().items_center();
    for option in options {
        let on = chosen.contains(&option);
        let tone = if on { "#C6A15A" } else { "#BBB0A0" };
        let (pick, path) = (option.clone(), key.clone());
        chips = chips.child(
            row()
                .px(9.0)
                .py(4.0)
                .radius(10.0)
                .fill(shell::color(tone).alpha(if on { 0.22 } else { 0.06 }))
                .border(1.0, shell::color(tone).alpha(if on { 0.9 } else { 0.3 }))
                .child(
                    text(option.clone())
                        .font(TextStyle {
                            size: 12.0,
                            weight: if on { 700.0 } else { 500.0 },
                            ..k.ty.small
                        })
                        .color(if on { shell::cream() } else { shell::muted() })
                        .nowrap(),
                )
                .shrink()
                .on_press(move |s: &mut Studio| {
                    let mut list: Vec<String> = at(&s.chargen.draft, &path)
                        .and_then(Value::as_array)
                        .map(|items| items.iter().map(shown).collect())
                        .unwrap_or_default();
                    if let Some(i) = list.iter().position(|item| *item == pick) {
                        list.remove(i);
                    } else if list.len() < max {
                        list.push(pick.clone());
                    } else if max == 1 {
                        list = vec![pick.clone()];
                    } else {
                        s.status = format!("Choose at most {max}. Drop one first.");
                        return;
                    }
                    set(s, &path, Some(json!(list)));
                })
                .key(format!("chargen-pick-{key}-{option}")),
        );
    }
    let count = if max == usize::MAX {
        format!("{} chosen", chosen.len())
    } else if min as usize == max {
        format!("{} of {max} chosen", chosen.len())
    } else {
        format!("{} chosen ({min}–{max})", chosen.len())
    };
    col().w_full().gap(6.0).child(faint(k, &count)).child(chips)
}

fn list_edit(s: &Studio, k: &Kit, section: &Value) -> El {
    let key = str_of(section, "key");
    let items: Vec<String> = at(&s.chargen.draft, &key)
        .and_then(Value::as_array)
        .map(|items| {
            items
                .iter()
                .map(|item| match item {
                    Value::Object(map) => map.values().next().map(shown).unwrap_or_default(),
                    other => shown(other),
                })
                .collect()
        })
        .unwrap_or_default();
    let labels = rows(section, "labels");
    let min = number(section.get("min")).unwrap_or(0).max(0) as usize;
    let max = number(section.get("max")).unwrap_or(8).max(1) as usize;
    let shown_rows = (items.len() + 1).max(min).max(labels.len()).min(max).max(1);
    let mut out = col().w_full().gap(6.0);
    for i in 0..shown_rows {
        let id = format!("l:{key}:{i}");
        let initial = items.get(i).cloned().unwrap_or_default();
        let edit = s
            .chargen
            .texts
            .get(&id)
            .cloned()
            .unwrap_or_else(|| TextEdit::new(&initial));
        let label = labels.get(i).and_then(Value::as_str).map(str::to_owned);
        let (lens, read, path) = (id.clone(), id.clone(), key.clone());
        let input = TextInput::new(&edit)
            .label(
                label
                    .clone()
                    .unwrap_or_else(|| format!("{} {}", str_of(section, "title"), i + 1)),
            )
            .placeholder(if i == 0 {
                str_of(section, "help")
            } else {
                String::new()
            })
            .width(None)
            .on_edit(move |s: &mut Studio| text_edit(s, &lens, &initial))
            .on_change(move |s: &mut Studio, _| {
                let value = s
                    .chargen
                    .texts
                    .get(&read)
                    .map(|t| t.text.clone())
                    .unwrap_or_default();
                let mut list: Vec<Value> = at(&s.chargen.draft, &path)
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default()
                    .into_iter()
                    .map(|item| match item {
                        Value::Object(map) => map.values().next().cloned().unwrap_or(Value::Null),
                        other => other,
                    })
                    .collect();
                while list.len() <= i {
                    list.push(json!(""));
                }
                list[i] = json!(value);
                while list
                    .last()
                    .is_some_and(|last| shown(last).trim().is_empty())
                {
                    list.pop();
                }
                set(s, &path, Some(Value::Array(list)));
            })
            .build(k)
            .key(format!("chargen-list-{key}-{i}"))
            .max_w(520.0)
            .shrink();
        let mut line = row().w_full().gap(10.0).center_y();
        if let Some(label) = label {
            line = line.child(label_el(k, &label).w(110.0));
        }
        out = out.child(line.child(input));
    }
    out
}

fn table_edit(s: &Studio, k: &Kit, section: &Value) -> El {
    let key = str_of(section, "key");
    let columns = rows(section, "columns").to_vec();
    let items: Vec<Value> = at(&s.chargen.draft, &key)
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut out = col().w_full().gap(6.0);
    for (i, item) in items.iter().enumerate() {
        let mut line = row().w_full().gap(6.0).center_y();
        for column in &columns {
            let field = str_of(column, "key");
            let id = format!("tb:{key}:{i}:{field}");
            let initial = item.get(&field).map(shown).unwrap_or_default();
            let edit = s
                .chargen
                .texts
                .get(&id)
                .cloned()
                .unwrap_or_else(|| TextEdit::new(&initial));
            let (lens, read, path, cell) = (id.clone(), id.clone(), key.clone(), field.clone());
            line = line.child(
                TextInput::new(&edit)
                    .label(str_of(column, "label"))
                    .placeholder(str_of(column, "label"))
                    .width(Some(if field == "name" { 150.0 } else { 92.0 }))
                    .on_edit(move |s: &mut Studio| text_edit(s, &lens, &initial))
                    .on_change(move |s: &mut Studio, _| {
                        let value = s
                            .chargen
                            .texts
                            .get(&read)
                            .map(|t| t.text.clone())
                            .unwrap_or_default();
                        let mut list = at(&s.chargen.draft, &path)
                            .and_then(Value::as_array)
                            .cloned()
                            .unwrap_or_default();
                        if let Some(Value::Object(row)) = list.get_mut(i) {
                            row.insert(cell.clone(), json!(value));
                        }
                        set(s, &path, Some(Value::Array(list)));
                    })
                    .build(k)
                    .key(format!("chargen-table-{key}-{i}-{field}")),
            );
        }
        let path = key.clone();
        line = line.child(
            Button::new("Remove")
                .variant(ButtonVariant::GhostMuted)
                .on_press(move |s: &mut Studio| {
                    let mut list = at(&s.chargen.draft, &path)
                        .and_then(Value::as_array)
                        .cloned()
                        .unwrap_or_default();
                    if i < list.len() {
                        list.remove(i);
                    }
                    s.chargen
                        .texts
                        .retain(|id, _| !id.starts_with(&format!("tb:{path}:")));
                    set(s, &path, Some(Value::Array(list)));
                })
                .build(k)
                .key(format!("chargen-table-remove-{key}-{i}")),
        );
        out = out.child(line);
    }
    let path = key.clone();
    out.child(
        Button::new("Add a row")
            .variant(ButtonVariant::Outline)
            .on_press(move |s: &mut Studio| {
                let mut list = at(&s.chargen.draft, &path)
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                list.push(json!({}));
                set(s, &path, Some(Value::Array(list)));
            })
            .build(k)
            .key(format!("chargen-table-add-{key}")),
    )
}

// --------------------------------------------------------------------------- //
// Type
// --------------------------------------------------------------------------- //

fn display(k: &Kit, value: &str, size: f32) -> El {
    text(value.to_owned())
        .font(TextStyle {
            family: Family::Named("IM FELL English"),
            size,
            weight: 400.0,
            ..k.ty.body_medium
        })
        .color(if k.dark {
            shell::cream()
        } else {
            crate::paper::ink()
        })
        .wrap()
        .w_full()
        .min_w(0.0)
}

/// The mark of something chosen or filled: gold that reads on ink and on paper.
fn gold(k: &Kit) -> rune::Color {
    shell::color(if k.dark { "#E6C27A" } else { "#6B4A1E" })
}

fn kicker(k: &Kit, value: &str) -> El {
    text(value.to_owned())
        .font(TextStyle {
            weight: 650.0,
            size: 13.0,
            ..k.ty.small
        })
        // The red is a text colour on paper only. On ink it is under 2 to 1.
        .color(if k.dark {
            shell::dark_kicker()
        } else {
            shell::brass()
        })
        .wrap()
        .w_full()
        .min_w(0.0)
}

fn label(k: &Kit, value: &str) -> El {
    text(value.to_owned())
        .font(TextStyle {
            weight: 700.0,
            size: 13.0,
            ..k.ty.small
        })
        // The sheet is drawn on the table's ink and on the library's paper.
        .color(if k.dark {
            shell::dark_kicker()
        } else {
            shell::color("#715F4D")
        })
        .nowrap()
}

fn label_el(k: &Kit, value: &str) -> El {
    label(k, &value.to_uppercase())
}

fn lead(k: &Kit, value: &str) -> El {
    text(value.to_owned())
        .font(TextStyle {
            size: 13.0,
            ..k.ty.small
        })
        .color(if k.dark {
            shell::muted()
        } else {
            crate::paper::soft()
        })
        .wrap()
        .w_full()
        .min_w(0.0)
}

fn faint(k: &Kit, value: &str) -> El {
    text(value.to_owned())
        .font(TextStyle {
            size: 11.5,
            ..k.ty.small
        })
        .color(if k.dark {
            shell::muted()
        } else {
            crate::paper::soft()
        })
        .wrap()
        .w_full()
        .min_w(0.0)
}

fn pair(k: &Kit, name: &str, value: &str) -> El {
    row()
        .w_full()
        .gap(10.0)
        .child(label(k, &name.to_uppercase()).w(130.0))
        .child(
            text(value.to_owned())
                .font(TextStyle {
                    size: 13.0,
                    ..k.ty.small
                })
                .color(shell::cream())
                .wrap()
                .grow(1.0)
                .min_w(0.0),
        )
}

fn chips(k: &Kit, values: &[String]) -> El {
    let mut line = row().w_full().gap(6.0).flex_wrap().items_center();
    for value in values {
        line = line.child(
            row()
                .px(8.0)
                .py(3.0)
                .radius(9.0)
                .fill(gold(k).alpha(0.12))
                .border(1.0, gold(k).alpha(0.4))
                .child(
                    text(value.clone())
                        .font(TextStyle {
                            size: 12.0,
                            weight: 600.0,
                            ..k.ty.small
                        })
                        .color(shell::cream())
                        .nowrap(),
                )
                .shrink(),
        );
    }
    line
}

fn bullets(k: &Kit, values: &[String]) -> El {
    let mut out = col().w_full().gap(4.0);
    for value in values.iter().filter(|v| !v.is_empty()) {
        out = out.child(
            row()
                .w_full()
                .gap(8.0)
                .child(
                    text("•")
                        .font(TextStyle {
                            size: 13.0,
                            ..k.ty.small
                        })
                        .color(gold(k)),
                )
                .child(lead(k, value).grow(1.0)),
        );
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paths_write_into_nested_tables() {
        let mut draft = json!({});
        put(&mut draft, "skills.Spot Hidden", Some(json!(60)));
        put(&mut draft, "name", Some(json!("Ruth")));
        assert_eq!(
            draft,
            json!({"skills": {"Spot Hidden": 60}, "name": "Ruth"})
        );
        put(&mut draft, "skills.Spot Hidden", None);
        assert_eq!(draft, json!({"skills": {}, "name": "Ruth"}));
    }

    #[test]
    fn when_reads_the_sheet() {
        let sheet = json!({"class": "Cleric"});
        assert!(applies(
            Some(&json!({"class": ["Cleric", "Paladin"]})),
            &sheet
        ));
        assert!(!applies(Some(&json!({"class": ["Thief"]})), &sheet));
        assert!(applies(None, &sheet));
    }

    fn library_book(s: &mut Studio) -> String {
        let mut book = s.books.first().cloned().expect("a sample ruleset");
        book.id = "library-test".into();
        book.built_in = false;
        book.characters.clear();
        book.character_library = json!({
            "schema": {"title": "Investigator", "sections": []},
            "shipped": [{"id": "ruth", "name": "Ruth", "draft": {"name": "Ruth"}, "sheet": {"name": "Ruth", "hp": 11}}],
        });
        s.books.push(book);
        "library-test".into()
    }

    fn authoring(s: &mut Studio, book: &str, index: Option<usize>, draft: Value, ok: bool) {
        if s.chargen.author.is_none() {
            let table = std::mem::take(&mut s.chargen);
            s.chargen.stash = Some(Box::new(table));
        }
        s.chargen.draft = draft.clone();
        s.chargen.rev = 3;
        s.chargen.author = Some(Author {
            book: book.into(),
            index,
            echo: json!({"rev": 3, "rolled": false, "sheet": draft.clone(),
                         "result": {"ok": ok, "sheet": draft, "issues": [], "budgets": []}}),
            job: None,
            again: None,
            note: String::new(),
        });
    }

    #[test]
    fn a_copy_takes_the_shipped_cast_as_its_own() {
        let mut s = Studio::sample();
        let id = library_book(&mut s);
        let book = s.books.iter_mut().find(|b| b.id == id).unwrap();
        fork_cast(book);
        assert_eq!(book.characters, vec![json!({"name": "Ruth", "id": "ruth"})]);
        assert_eq!(book.character_library["shipped"], json!([]));
        assert_eq!(book.character_library["own"][0]["sheet"]["hp"], 11);
    }

    #[test]
    fn keeping_a_character_writes_the_ruleset_and_gives_back_the_table() {
        let mut s = Studio::sample();
        let id = library_book(&mut s);
        s.chargen.key = "pc|coc7".into();
        s.chargen.pick = "eleanor-vance".into();
        authoring(&mut s, &id, None, json!({"name": "Ruth Ashby"}), false);
        assert!(keep(&mut s).unwrap_err().contains("Ruth Ashby"));
        assert!(s.chargen.author.is_some());

        authoring(&mut s, &id, None, json!({"name": "Ruth Ashby"}), true);
        s.dirty = false;
        assert_eq!(keep(&mut s).unwrap(), "Ruth Ashby");
        assert!(s.dirty);
        assert!(s.chargen.author.is_none());
        assert_eq!(
            s.chargen.pick, "eleanor-vance",
            "the table's choice comes back"
        );
        let book = s.books.iter().find(|b| b.id == id).unwrap();
        assert_eq!(
            book.characters,
            vec![json!({"name": "Ruth Ashby", "id": "ruth-ashby"})]
        );

        authoring(
            &mut s,
            &id,
            Some(0),
            json!({"name": "Ruth Ashby", "age": 40}),
            true,
        );
        keep(&mut s).unwrap();
        let book = s.books.iter().find(|b| b.id == id).unwrap();
        assert_eq!(book.characters.len(), 1);
        assert_eq!(book.characters[0]["id"], "ruth-ashby");
        assert_eq!(book.characters[0]["age"], 40);
    }

    #[test]
    fn leaving_the_rules_editor_hands_the_builder_back() {
        let mut s = Studio::sample();
        let id = library_book(&mut s);
        s.chargen.key = "pc|coc7".into();
        authoring(&mut s, &id, None, json!({}), false);
        s.surface = Surface::Desk;
        sync(&mut s);
        assert!(s.chargen.author.is_none());
    }

    #[test]
    fn ratings_read_like_their_ruleset() {
        let dots = json!({"dots": true, "items": [{"max": 5}]});
        assert_eq!(rating_text(&dots, 3), "●●●○○");
        let fate = json!({"ladder": {"4": "Great"}});
        assert_eq!(rating_text(&fate, 4), "Great (+4)");
        assert_eq!(rating_text(&json!({"percent": true}), 55), "55%");
        assert_eq!(rating_text(&json!({"signed": true}), 2), "+2");
    }

    #[test]
    fn a_choice_opens_and_closes_the_screen() {
        assert!(open(&json!({"character_choice": {"premades": []}})));
        assert!(!open(&json!({"character_choice": null})));
        assert!(!open(&json!({})));
    }

    #[test]
    fn the_cast_preview_does_not_reprint_the_background_essay() {
        let background = "I stand as a man haunted, yet driven—a seeker of truths that most would flee from. I wear the weight of London's shadows upon me, an ever-growing burden of memories better left buried.\n\nIt began under the city.";
        let sheet = json!({"name": "Charles Mayhew", "background": background});
        assert!(preview_blurb(background, &sheet).is_empty());
        assert!(preview_blurb(&background.replace('\n', " "), &sheet).is_empty());
        assert_eq!(preview_blurb("Antiquarian", &sheet), "Antiquarian");
        assert!(preview_blurb(&"word ".repeat(40), &sheet).is_empty());
    }
}
