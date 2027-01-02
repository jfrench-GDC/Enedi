//! The Engine procedure catalog.
//!
//! A ruleset opens as a list of procedures. One procedure is read four ways:
//! the steps, the procedures it calls, the runner operations it uses, and the
//! values it reads. Try It resolves the open procedure. Profile values live on
//! their own list and name the procedures that mention them.

use std::sync::Mutex;

use rune::{El, col, row, text};
use rune_kit::{Button, ButtonVariant, Kit};
use serde_json::{Value, json};

use crate::model::Studio;
use crate::shell;

#[path = "procedure_author.rs"]
pub(crate) mod author;
#[path = "procedure_dice.rs"]
pub(super) mod dice;
#[path = "procedure_journeys.rs"]
pub(crate) mod journeys_page;
#[path = "procedure_core.rs"]
mod native_check;
#[path = "procedure_piles.rs"]
pub(super) mod piles;
#[path = "procedure_wave3.rs"]
mod wave3;
#[cfg(test)]
pub(crate) use wave3::{fresh_step, step_fields};

const PANE: &str = "@engine.pane";
const OPEN: &str = "@engine.proc";
const TAB: &str = "@engine.tab";
const GROUP: &str = "@engine.group";
const STEP: &str = "@engine.step";
const BRANCH: &str = "@engine.branch";

static TRANSCRIPT: Mutex<String> = Mutex::new(String::new());

pub(crate) fn family_setting(key: &str) -> bool {
    matches!(
        key,
        "reactions_per_round"
            | "failed_counter_resolves"
            | "die_count"
            | "die_sides"
            | "face_cap"
            | "point_budget"
            | "prof_divisor"
            | "prof_cap"
            | "crit_face"
            | "fumble_face"
            | "crit_multiplier"
            | "verb_phase"
            | "again"
            | "botch"
            | "marginal_at"
            | "complete_at"
            | "exceptional_at"
    )
}

const OPS: &[&str] = &[
    "roll",
    "read",
    "compare",
    "set",
    "adjust",
    "condition",
    "choice",
    "unseal",
    "each_answer",
    "wait",
    "call",
    "repeat",
    "branch",
    "commit",
    "cancel",
    "draw",
    "shuffle",
    "move",
    "reveal",
    "search",
    "exchange",
    "exhaust",
    "ready",
    "token_draw",
    "token_transfer",
    "token_face",
    "token_return",
    "effect",
    "emit",
    "end",
    "advance",
    "unlock",
    "target",
    "reroll",
    "turn",
    "board",
    "seat",
    "trick",
    "shift",
    "register",
    "draft",
    "refill",
    "perform",
    "slide",
    "pull",
    "prove",
    "send",
    "attach",
    "climb",
    "lay",
    "gather",
    "select",
    "recheck",
    "contest",
    "grade",
    "spin",
    "pay",
    "pot",
    "respond",
    "affect",
];

pub fn pane(s: &Studio) -> String {
    if let Some(edit) = s.drafts.get(PANE) {
        if matches!(edit.text.as_str(), "procedures" | "values" | "starter") {
            return edit.text.clone();
        }
    }
    if procedures(s).is_empty() && s.open_book_doc().is_some_and(|b| !b.holds_its_rules()) {
        "starter".into()
    } else {
        "procedures".into()
    }
}

/// The Procedures and Starter switch is for authors starting an engine. A reader of a
/// finished ruleset goes straight to its procedures.
pub fn shows_switch(s: &Studio) -> bool {
    // One tab is no choice: a ruleset that compiles from its own rules has only procedures.
    open_id(s).is_empty()
        && !s.compiles_from_rules()
        && (s.book_editable() || procedures(s).is_empty())
}

pub fn pane_switch(s: &Studio, k: &Kit) -> El {
    let current = pane(s);
    let mut rail = row()
        .w_full()
        .gap(6.0)
        .flex_wrap()
        .role("tablist")
        .label("Engine");
    let mut tabs = vec![(
        "procedures",
        "Procedures",
        "When the ruleset runs, what it costs, and what it passes on",
    )];
    if !s.compiles_from_rules() {
        tabs.push(("starter", "Starter", "Pool, cards, or a protocol draft"));
    }
    for (id, label, help) in tabs {
        let on = current == id;
        rail = rail.child(
            Button::new(label)
                .variant(if on {
                    ButtonVariant::Submit
                } else {
                    ButtonVariant::Outline
                })
                .on_press(move |studio: &mut Studio| remember(studio, PANE, id))
                .build(k)
                .key(format!("engine-pane-{id}"))
                .role("tab")
                .label(label)
                .checked(on)
                .help(help),
        );
    }
    rail
}

/// The rows of the open ruleset, filed by group in the order the document gives them.
pub fn grouped(rows: &[Value]) -> Vec<(String, Vec<Value>)> {
    let mut out: Vec<(String, Vec<Value>)> = Vec::new();
    for row in rows {
        let name = group_name(row);
        match out.iter_mut().find(|(have, _)| *have == name) {
            Some((_, list)) => list.push(row.clone()),
            None => out.push((name, vec![row.clone()])),
        }
    }
    out
}

pub(crate) fn group_name(row: &Value) -> String {
    row.get("group")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .unwrap_or("Procedures")
        .to_string()
}

/// Opens the list at a group. Going into a procedure and back returns here.
pub fn show_group(s: &mut Studio, name: &str) {
    remember(s, PANE, "procedures");
    remember(s, GROUP, name);
    remember(s, OPEN, "");
}

/// The page header: where the author is, and the name of what is open.
pub fn hero_title(s: &Studio) -> (String, String) {
    let rows = procedures(s);
    let open = open_id(s);
    if let Some(proc) = rows.iter().find(|row| pid(row) == open) {
        return (format!("Engine / {}", group_name(proc)), label_of(proc));
    }
    ("Engine / Catalogue".into(), "Procedures".into())
}

/// A procedure can run when it has a step that is not only a note.
pub fn is_runnable(row: &Value) -> bool {
    row.get("steps")
        .and_then(Value::as_array)
        .is_some_and(|steps| {
            steps.iter().any(|step| {
                step.get("op")
                    .and_then(Value::as_str)
                    .is_some_and(|op| !op.eq_ignore_ascii_case("note"))
            })
        })
}

fn list_mode(s: &Studio) -> String {
    s.drafts
        .get(GROUP)
        .map(|edit| edit.text.clone())
        .unwrap_or_default()
}

fn listed<'a>(s: &Studio, rows: &'a [Value]) -> Vec<&'a Value> {
    let mode = list_mode(s);
    let query = s
        .drafts
        .get("@engine.filter")
        .map(|edit| edit.text.to_lowercase())
        .unwrap_or_default();
    rows.iter()
        .filter(|row| match mode.as_str() {
            "" | "All" => true,
            "Runnable" => is_runnable(row),
            "Reference" => !is_runnable(row),
            name => group_name(row) == name,
        })
        .filter(|row| {
            if query.trim().is_empty() {
                return true;
            }
            let steps = row
                .get("steps")
                .and_then(Value::as_array)
                .map(|steps| {
                    steps
                        .iter()
                        .map(step_sentence)
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .unwrap_or_default();
            format!(
                "{} {} {} {}",
                label_of(row),
                group_name(row),
                when_line(row),
                steps
            )
            .to_lowercase()
            .contains(query.trim())
        })
        .collect()
}

fn current_entry(s: &Studio) -> Option<(String, String, String)> {
    let book = s.open_book_doc()?;
    if let crate::model::Selection::Entry { chapter, id, .. } = &s.selection {
        if let Some(found) = book.chapters.iter().find(|row| &row.id == chapter) {
            if let Some(entry) = found.entries.iter().find(|entry| &entry.id == id) {
                let title = entry.display_title().to_string();
                if !title.trim().is_empty() {
                    return Some((found.id.clone(), entry.id.clone(), title));
                }
            }
        }
    }
    let chapter = book.chapters.iter().find(|row| {
        row.entries
            .iter()
            .any(|entry| !entry.display_title().trim().is_empty())
    })?;
    let entry = chapter
        .entries
        .iter()
        .find(|entry| !entry.display_title().trim().is_empty())?;
    Some((
        chapter.id.clone(),
        entry.id.clone(),
        entry.display_title().to_string(),
    ))
}

fn open_book_entry(s: &mut Studio, chapter: &str, id: &str) {
    s.show_book_nav();
    s.open_chapter(chapter);
    s.select_entry(id);
}

/// The book entry the catalogue was opened from, and the other bindings.
fn from_the_book(s: &Studio, k: &Kit) -> El {
    let mut head = row().w_full().gap(8.0).center_y();
    head = head.child(crate::paper::section_title(k, "From the Book").grow(1.0));
    if s.book_editable() {
        head = head.child(press(k, "+ Entry", "engine-book-new", false, |studio| {
            studio.show_book_nav();
        }));
    }
    let mut body = col().w_full().gap(8.0).child(head);
    if let Some((chapter, id, title)) = current_entry(s) {
        let kind = s
            .open_book_doc()
            .and_then(|book| book.chapters.iter().find(|row| row.id == chapter))
            .and_then(|row| row.entries.iter().find(|entry| entry.id == id))
            .map(|entry| entry.kind.clone())
            .unwrap_or_default();
        body = body.child(crate::paper::entry(
            k,
            "engine-book-current".into(),
            "B",
            &title,
            &format!("Current draft · {kind}"),
            "Open",
            false,
            move |studio| open_book_entry(studio, &chapter, &id),
        ));
    }
    let bindings: Vec<(String, String, String, String)> = s
        .open_book_doc()
        .map(|book| {
            book.chapters
                .iter()
                .flat_map(|chapter| {
                    chapter.entries.iter().filter_map(|entry| {
                        let title = entry.display_title().trim().to_string();
                        if title.is_empty() {
                            return None;
                        }
                        Some((
                            chapter.id.clone(),
                            entry.id.clone(),
                            title,
                            chapter.title.clone(),
                        ))
                    })
                })
                .collect()
        })
        .unwrap_or_default();
    if !bindings.is_empty() {
        let open = s
            .drafts
            .get("@engine.book-bindings")
            .is_some_and(|edit| edit.text == "open");
        body = body.child(
            row()
                .w_full()
                .py(8.0)
                .gap(8.0)
                .center_y()
                .child(
                    text(if open { "▾" } else { "▸" }.to_owned())
                        .font(shell::serif(k, 16.0))
                        .color(shell::brass()),
                )
                .child(
                    text("All Book bindings".to_owned())
                        .font(shell::sans(k, 16.0))
                        .color(crate::paper::ink()),
                )
                .role("button")
                .label("All Book bindings")
                .key("engine-book-bindings")
                .on_press(|studio: &mut Studio| {
                    let next = if studio
                        .drafts
                        .get("@engine.book-bindings")
                        .is_some_and(|edit| edit.text == "open")
                    {
                        ""
                    } else {
                        "open"
                    };
                    studio.draft_mut("@engine.book-bindings").text = next.into();
                }),
        );
        if open {
            for (chapter, id, title, chapter_title) in bindings {
                body = body.child(crate::paper::entry(
                    k,
                    format!("engine-book-{id}"),
                    "B",
                    &title,
                    &chapter_title,
                    "",
                    false,
                    move |studio| open_book_entry(studio, &chapter, &id),
                ));
            }
        }
    }
    body
}

/// Which procedures the list shows: every one, the ones that run, or one group.
fn group_tabs(s: &Studio, k: &Kit, rows: &[Value]) -> El {
    let groups = grouped(rows);
    let mut choices = vec!["All", "Runnable", "Reference"];
    for (name, _) in &groups {
        // One group holds everything, so its tab would repeat All.
        if groups.len() > 1 && !choices.contains(&name.as_str()) {
            choices.push(name);
        }
    }
    let mode = list_mode(s);
    let current = if mode.is_empty() || !choices.contains(&mode.as_str()) {
        "All"
    } else {
        &mode
    };
    let tabs: Vec<(&str, &str)> = choices.iter().map(|name| (*name, *name)).collect();
    crate::paper::underline_tabs(k, "engine-group", &tabs, current, show_group)
}

/// A procedure is open, so there are details to show beside it.
pub fn inspects(s: &Studio) -> bool {
    let open = open_id(s);
    !open.is_empty() && procedures(s).iter().any(|row| pid(row) == open)
}

pub fn catalog(s: &Studio, k: &Kit) -> El {
    let rows = procedures(s);
    let open = open_id(s);
    if let Some(proc) = rows.iter().find(|row| pid(row) == open) {
        return col()
            .w_full()
            .gap(8.0)
            .child(crate::compiler_status::faults(s, k, "engine"))
            .child(reading(s, k, &rows, proc));
    }
    let mut page = col().w_full().gap(12.0).key("engine-procedures");
    page = page.child(crate::compiler_status::faults(s, k, "engine"));
    page = page.child(from_the_book(s, k));
    let mut procedures_bar = row().w_full().gap(8.0).center_y();
    procedures_bar =
        procedures_bar.child(crate::paper::section_title(k, "All procedures").grow(1.0));
    if s.book_editable() {
        procedures_bar = procedures_bar.child(crate::paper::command(
            k,
            "+ Procedure",
            "procedure-new",
            true,
            false,
            |studio| {
                add_procedure(studio);
            },
        ));
        procedures_bar = procedures_bar.child(crate::paper::command(
            k,
            "+ Check",
            "procedure-new-check",
            false,
            false,
            |studio| {
                add_check(studio);
            },
        ));
    }
    page = page.child(procedures_bar).child(group_tabs(s, k, &rows));
    page = page.child(crate::pickers::text_line(
        k,
        s,
        "@engine.filter",
        "Find by name, group or step…",
        |_, _| {},
    ));
    let visible = listed(s, &rows);
    if visible.is_empty() {
        let message = if rows.is_empty() && s.compiles_from_rules() {
            "No procedures yet. A check starts from a roll. The odds sit beside it."
        } else if rows.is_empty() {
            "No procedures on this ruleset yet. Start with a blank action or a check. Resolve Fear is a published procedure a copy can begin from."
        } else {
            "No procedures in this group yet."
        };
        page = page.child(shell::prose(k, message));
    } else {
        for row in visible {
            let id = pid(row);
            let key_id = id.clone();
            let tag = if is_runnable(row) {
                let count = row
                    .get("steps")
                    .and_then(Value::as_array)
                    .map(|steps| steps.len())
                    .unwrap_or(0);
                format!("{count} steps")
            } else {
                "Reference".into()
            };
            page = page.child(crate::paper::entry(
                k,
                format!("procedure-{key_id}"),
                if is_runnable(row) { "▶" } else { "R" },
                &label_of(row),
                &group_name(row),
                &tag,
                false,
                move |studio| note_open(studio, &id),
            ));
        }
    }
    page = page.child(document_intent(s, k));
    if s.book_editable() {
        let mut actions = row().w_full().gap(8.0).flex_wrap();
        actions = actions.child(press(
            k,
            "+ Blank action",
            "procedure-create",
            false,
            author::new_plain,
        ));
        if s.compiles_from_rules() {
            actions = actions.child(press(
                k,
                "Search a room",
                "procedure-search",
                false,
                |studio| {
                    author_room_search(studio);
                },
            ));
        }
        if rows.is_empty() && !s.compiles_from_rules() {
            actions = actions.child(press(
                k,
                "Resolve Fear",
                "procedure-fear",
                false,
                |studio| {
                    insert_template(studio, "fear");
                },
            ));
        }
        page = page.child(actions);
    }
    page
}

/// A link row for the dark inspector.
fn follow(k: &Kit, key: String, label: &str, open: impl Fn(&mut Studio) + 'static) -> El {
    Button::new(label.to_string())
        .variant(ButtonVariant::Outline)
        .on_press(move |studio: &mut Studio| open(studio))
        .build(k)
        .w_full()
        .key(key)
        .press_on_return()
}

pub fn inspector(s: &Studio, k: &Kit) -> El {
    let rows = procedures(s);
    let open = open_id(s);
    let mut panel = col()
        .key("engine-inspector")
        .w_full()
        .min_w(0.0)
        .padding(16.0)
        .gap(10.0);
    let Some(proc) = rows.iter().find(|row| pid(row) == open) else {
        return panel;
    };
    let id = pid(proc);
    let ruleset = s.book.clone().unwrap_or_default();
    let procedure = id.clone();
    let try_procedure = move |studio: &mut Studio| try_it(studio, &ruleset, &procedure);
    match tab(s) {
        "write" => {
            let execution = if proc["player_action"] == true {
                "Player action"
            } else {
                "Internal call"
            };
            panel = panel
                .child(shell::kicker(k, "Procedure"))
                .child(crate::paper::side_title(k, "Identity"))
                .child(inspector_pair(k, "Stable ID", &id))
                .child(inspector_pair(k, "Execution", execution))
                .child(crate::paper::side_button(
                    k,
                    "Edit steps",
                    "engine-side-steps",
                    false,
                    |studio| {
                        remember(studio, TAB, "steps");
                    },
                ))
                .child(crate::paper::command(
                    k,
                    "Try procedure",
                    "procedure-try",
                    true,
                    true,
                    try_procedure,
                ));
        }
        "connections" => {
            panel = panel
                .child(shell::kicker(k, "Input fields"))
                .child(crate::paper::side_title(k, "Ruleset"));
            let calls = calls_of(proc);
            for callee in calls {
                if let Some(other) = rows.iter().find(|row| pid(row) == callee) {
                    let jump = callee.clone();
                    panel = panel.child(crate::paper::side_button(
                        k,
                        &label_of(other),
                        format!("engine-side-{callee}"),
                        false,
                        move |studio| {
                            note_open(studio, &jump);
                        },
                    ));
                }
            }
            for other in rows
                .iter()
                .filter(|row| pid(row) != id && calls_of(row).iter().any(|callee| callee == &id))
            {
                let jump = pid(other);
                panel = panel.child(crate::paper::side_button(
                    k,
                    &label_of(other),
                    format!("engine-side-by-{jump}"),
                    false,
                    move |studio| {
                        note_open(studio, &jump);
                    },
                ));
            }
            panel = panel
                .child(crate::paper::side_button(
                    k,
                    "All engine values",
                    "engine-side-values",
                    false,
                    |studio| {
                        crate::find::remember(studio);
                        studio.show_engine_values();
                    },
                ))
                .child(crate::paper::command(
                    k,
                    "Try procedure",
                    "procedure-try",
                    true,
                    true,
                    try_procedure,
                ));
        }
        "authority" => {
            let execution = if proc["player_action"] == true {
                "Player"
            } else {
                "Engine"
            };
            panel = panel
                .child(shell::kicker(k, "Authority"))
                .child(crate::paper::side_title(k, "Decision policy"))
                .child(inspector_pair(k, "Answered by", execution))
                .child(inspector_pair(k, "Stable ID", &id))
                .child(crate::paper::command(
                    k,
                    "Try procedure",
                    "procedure-try",
                    true,
                    true,
                    try_procedure,
                ));
        }
        "preview" => {
            panel = panel
                .child(shell::kicker(k, "Try It"))
                .child(crate::paper::side_title(k, "Test inputs"))
                .child(crate::paper::command(
                    k,
                    "Run",
                    "procedure-try",
                    true,
                    true,
                    try_procedure,
                ))
                .child(crate::paper::side_button(
                    k,
                    "Saved cases",
                    "engine-side-sources",
                    false,
                    |studio| {
                        remember(studio, TAB, "sources");
                    },
                ));
        }
        _ => {
            if let Some(step) = selected_step(s, proc) {
                let count = proc["steps"].as_array().map(Vec::len).unwrap_or(0);
                let op = step.1.get("op").and_then(Value::as_str).unwrap_or("Step");
                let title = if op == "wait"
                    && matches!(
                        step.1.get("kind").and_then(Value::as_str),
                        Some("before") | Some("after") | Some("reaction")
                    ) {
                    "Window"
                } else {
                    op
                };
                panel = panel
                    .child(
                        shell::kicker(k, &format!("Edit step {:02}  /  {count}", step.0 + 1))
                            .color(shell::muted()),
                    )
                    .child(crate::paper::side_title(k, title))
                    .child(wave3::inspector(s, k, proc, step.0, &step.1))
                    .child(if s.book_editable() {
                        let at = step.0;
                        piles::step_controls(
                            s,
                            k,
                            &format!("pile-step-{}-{at}", pid(proc)),
                            &step.1,
                            &wave3::earlier(s, k, proc, at),
                            move |s, field, value| {
                                edit_selected(s, |row| {
                                    if value.is_null() {
                                        row.remove(field);
                                    } else {
                                        row.insert(field.into(), value);
                                    }
                                });
                            },
                        )
                    } else {
                        col()
                    })
                    .child(shell::kicker(k, "Current reading").color(shell::muted()))
                    .child(shell::prose(k, &step_sentence(&step.1)))
                    .key("engine-inspector-step");
                if step.1.get("op").and_then(Value::as_str) == Some("roll") {
                    panel = panel.child(check_study(s, k, &step.1));
                }
                panel = panel
                    .child(crate::paper::side_button(
                        k,
                        "Move up",
                        "engine-side-up",
                        false,
                        |studio| move_selected(studio, -1),
                    ))
                    .child(crate::paper::side_button(
                        k,
                        "Move down",
                        "engine-side-down",
                        false,
                        |studio| move_selected(studio, 1),
                    ))
                    .child(crate::paper::side_button(
                        k,
                        "Copy",
                        "engine-side-copy",
                        false,
                        copy_step,
                    ))
                    .child(crate::paper::side_button(
                        k,
                        "Remove",
                        "engine-side-remove",
                        false,
                        remove_selected,
                    ))
                    .child(crate::paper::command(
                        k,
                        "Try procedure",
                        "procedure-try",
                        true,
                        true,
                        try_procedure,
                    ))
                    .child(crate::paper::side_button(
                        k,
                        "View in Book",
                        "engine-side-book",
                        false,
                        |studio| {
                            studio.show_book_nav();
                        },
                    ));
            } else {
                let count = proc["steps"].as_array().map(Vec::len).unwrap_or(0);
                let authority = if proc["player_action"] == true {
                    "Player"
                } else {
                    "Engine"
                };
                panel = panel
                    .child(shell::kicker(k, "Procedure"))
                    .child(crate::paper::side_title(k, &label_of(proc)))
                    .child(crate::paper::command(
                        k,
                        "Try procedure",
                        "procedure-try",
                        true,
                        true,
                        try_procedure,
                    ))
                    .child(crate::paper::side_button(
                        k,
                        "Edit details",
                        "engine-side-details",
                        false,
                        |studio| {
                            remember(studio, TAB, "details");
                        },
                    ))
                    .child(inspector_pair(k, "Authority", authority))
                    .child(inspector_pair(k, "Operations", &count.to_string()))
                    .child(crate::paper::side_button(
                        k,
                        "Implementation",
                        "engine-side-sources",
                        false,
                        |studio| {
                            remember(studio, TAB, "sources");
                        },
                    ));
            }
        }
    }
    if let Some(check) = native_check::controls(s, k, proc) {
        panel = panel.child(check);
    }
    let transcript = TRANSCRIPT
        .lock()
        .ok()
        .map(|text| text.clone())
        .unwrap_or_default();
    if !transcript.is_empty() {
        panel = panel.child(shell::kicker(k, "Last try"));
        for (index, line) in transcript.lines().take(16).enumerate() {
            let owned = line.to_string();
            panel = panel.child(crate::paper::side_button(
                k,
                line,
                format!("procedure-line-{index}"),
                false,
                move |studio| {
                    open_control(studio, &owned);
                },
            ));
        }
    }
    shell::scrolling(panel)
}

fn inspector_pair(k: &Kit, name: &str, value: &str) -> El {
    row()
        .w_full()
        .center_y()
        .child(
            text(name.to_owned())
                .font(shell::sans(k, 15.0))
                .color(shell::muted())
                .grow(1.0),
        )
        .child(
            text(value.to_owned())
                .font(shell::sans(k, 15.0))
                .color(shell::bone()),
        )
}

/// Try It inspector: the procedure, the actor, the climate, and Run.
pub fn try_inspector(s: &Studio, k: &Kit) -> El {
    let rows = procedures(s);
    let runnable: Vec<&Value> = rows
        .iter()
        .filter(|row| {
            row.get("steps")
                .and_then(Value::as_array)
                .is_some_and(|steps| !steps.is_empty())
        })
        .collect();
    let open = open_id(s);
    let mut panel = col()
        .key("try-inspector")
        .w_full()
        .min_w(0.0)
        .padding(16.0)
        .gap(10.0)
        .child(shell::kicker(k, "Try It"))
        .child(crate::paper::side_title(k, "Examples"));
    if runnable.is_empty() {
        panel = panel
            .child(shell::kicker(k, "Examples"))
            .child(shell::prose(
                k,
                "Add a procedure with steps, then run it here.",
            ))
            .child(crate::paper::side_button(
                k,
                "Open Engine",
                "try-open-engine",
                false,
                |studio| {
                    studio.show_engine_procedures();
                },
            ));
        return shell::scrolling(panel);
    }
    panel = panel.child(shell::kicker(k, "Procedure"));
    for row in &runnable {
        let id = pid(row);
        let on = id == open;
        let ruleset = s.book.clone().unwrap_or_default();
        let pick = id.clone();
        panel = panel.child(crate::paper::side_button(
            k,
            &label_of(row),
            format!("try-procedure-{id}"),
            on,
            move |studio| {
                note_open(studio, &pick);
                let _ = ruleset;
            },
        ));
    }
    if let Some(book) = s.open_book_doc() {
        let people: Vec<(String, String)> = book
            .characters
            .iter()
            .filter_map(|person| {
                let id = person.get("id").and_then(Value::as_str)?.to_string();
                let name = person
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or(&id)
                    .to_string();
                Some((id, name))
            })
            .collect();
        if !people.is_empty() {
            let actor = s
                .drafts
                .get("@try.actor")
                .map(|edit| edit.text.clone())
                .unwrap_or_default();
            panel = panel.child(shell::kicker(k, "Actor"));
            for (id, name) in people {
                let on = actor == id;
                panel = panel.child(crate::paper::side_button(
                    k,
                    &name,
                    format!("try-actor-{id}"),
                    on,
                    move |studio| {
                        studio.draft_mut("@try.actor").text = id.clone();
                    },
                ));
            }
        }
    }
    if let Some(climates) = s.world_view().get("climates").and_then(Value::as_object) {
        if !climates.is_empty() {
            let current = s.world_test().0;
            panel = panel.child(shell::kicker(k, "Climate"));
            for (id, row) in climates {
                let label = row.get("label").and_then(Value::as_str).unwrap_or(id);
                let on = current == *id;
                let pick = id.clone();
                panel = panel.child(crate::paper::side_button(
                    k,
                    label,
                    format!("try-climate-{id}"),
                    on,
                    move |studio| {
                        studio.world_test_set("status", &pick);
                        studio.draft_mut("@try.weather").text = pick.clone();
                    },
                ));
            }
        }
    }
    let ruleset = s.book.clone().unwrap_or_default();
    let procedure = if runnable.iter().any(|row| pid(row) == open) {
        open
    } else {
        pid(runnable[0])
    };
    if let Some(check) = runnable
        .iter()
        .find(|p| pid(p) == procedure)
        .and_then(|p| native_check::controls(s, k, p))
    {
        panel = panel.child(check);
    }
    let aims_other = runnable.iter().any(|row| {
        pid(row) == procedure && row.get("target").and_then(Value::as_str) == Some("other_actor")
    });
    if aims_other {
        let actor = s
            .drafts
            .get("@try.actor")
            .map(|edit| edit.text.clone())
            .unwrap_or_default();
        let chosen = s
            .drafts
            .get("@try.target")
            .map(|edit| edit.text.clone())
            .unwrap_or_default();
        panel = panel.child(shell::kicker(k, "Target"));
        let people: Vec<(String, String)> = s
            .open_book_doc()
            .map(|book| {
                book.characters
                    .iter()
                    .filter_map(|person| {
                        let id = person.get("id").and_then(Value::as_str)?.to_string();
                        let name = person
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or(&id)
                            .to_string();
                        Some((id, name))
                    })
                    .collect()
            })
            .unwrap_or_default();
        if people.iter().all(|(id, _)| id == &actor) {
            panel = panel.child(shell::prose(
                k,
                "Add another character before this action can choose a target.",
            ));
        }
        for (id, name) in people {
            if id == actor {
                continue;
            }
            let on = chosen == id;
            panel = panel.child(crate::paper::side_button(
                k,
                &name,
                format!("try-target-{id}"),
                on,
                move |studio| {
                    studio.draft_mut("@try.target").text = id.clone();
                },
            ));
        }
    }
    panel = panel
        .child(inspector_pair(k, "Decision mode", "Declared"))
        .child(crate::paper::command(
            k,
            "Run",
            "procedure-try",
            true,
            true,
            move |studio| {
                try_it(studio, &ruleset, &procedure);
            },
        ))
        .child(crate::paper::side_button(
            k,
            "Saved cases",
            "try-saved-cases",
            false,
            |studio| {
                studio.show_rules_review();
            },
        ));
    shell::scrolling(panel)
}

fn check_study(s: &Studio, k: &Kit, step: &Value) -> El {
    if s.compiles_from_rules() || step.get("again").is_some() || step["explode"] == true {
        return plain_roll_study(s, k, step);
    }
    let reading = s.check_study.reading();
    let mut panel = col()
        .w_full()
        .min_w(0.0)
        .gap(8.0)
        .key("check-study")
        .child(shell::kicker(k, "This roll").color(shell::muted()))
        .child(shell::prose(k, &reading.explanation).key("check-odds"))
        .child(shell::prose(k, &reading.trace).key("check-trace"))
        .child(shell::prose(k, &s.check_study.reroll_line()).key("check-reroll"))
        .child(press(k, "Target 15", "check-target", false, |studio| {
            studio.check_study.edit(15, studio.dirty);
            write_roll_target(studio, 15);
        }));
    panel = if s.check_study.book_open {
        panel
            .child(shell::prose(k, &reading.book).key("check-book-text"))
            .child(press(k, "Return", "check-book-back", false, |studio| {
                studio.check_study.book_open = false;
            }))
    } else {
        panel.child(press(k, "Book text", "check-book", false, |studio| {
            studio.check_study.book_open = true;
        }))
    };
    panel.child(press(k, "Undo", "check-undo", false, undo_check))
}

fn write_roll_target(s: &mut Studio, target: i64) {
    let Some(open) = current_id(s) else {
        return;
    };
    let Some(at) = s
        .drafts
        .get(STEP)
        .and_then(|edit| edit.text.parse::<usize>().ok())
    else {
        return;
    };
    let mut doc = document_map(s);
    let Some(rows) = doc.get_mut("procedures").and_then(Value::as_array_mut) else {
        return;
    };
    let Some(proc) = rows
        .iter_mut()
        .find(|row| row.get("id").and_then(Value::as_str) == Some(open.as_str()))
    else {
        return;
    };
    let Some(step) = proc
        .get_mut("steps")
        .and_then(Value::as_array_mut)
        .and_then(|steps| steps.get_mut(at))
    else {
        return;
    };
    if step.get("op").and_then(Value::as_str) != Some("roll") {
        return;
    }
    if let Some(object) = step.as_object_mut() {
        object.insert("against".into(), json!({ "lit": target }));
    }
    let studio_dirty = s.dirty;
    save_document(s, doc);
    s.dirty = studio_dirty || s.check_study.dirty;
}

fn undo_check(s: &mut Studio) {
    let Some(studio_dirty) = s.check_study.undo() else {
        return;
    };
    write_roll_target(s, s.check_study.target);
    s.dirty = studio_dirty;
}

/// The step the author selected in the open procedure, if it still exists.
fn selected_step(s: &Studio, proc: &Value) -> Option<(usize, Value)> {
    let at: usize = s.drafts.get(STEP)?.text.parse().ok()?;
    let step = proc.get("steps")?.as_array()?.get(at)?.clone();
    Some((at, step))
}

/// Procedures whose text names this profile value.
pub fn read_by(s: &Studio, k: &Kit, key: &str) -> Option<El> {
    if key == "procedures" || key.is_empty() {
        return None;
    }
    let hits: Vec<Value> = procedures(s)
        .into_iter()
        .filter(|row| reads_setting(row, key))
        .collect();
    if hits.is_empty() {
        return None;
    }
    let mut line = row()
        .w_full()
        .gap(6.0)
        .flex_wrap()
        .items_start()
        .child(shell::kicker_inline(k, "Read by"));
    for row in hits {
        let id = pid(&row);
        let key_id = id.clone();
        let label = label_of(&row);
        let step_index = row["steps"].as_array().and_then(|items| {
            items.iter().position(|step| {
                value_ref(step, key)
                    || mentions(step, key)
                    || (key == "reactions_per_round" && mentions(step, "reaction"))
            })
        });
        line = line.child(
            Button::new(label)
                .variant(ButtonVariant::Outline)
                .on_press(move |studio: &mut Studio| {
                    crate::find::remember(studio);
                    note_open(studio, &id);
                    remember(studio, TAB, "sources");
                    if let Some(i) = step_index {
                        remember(studio, STEP, &i.to_string());
                    }
                })
                .build(k)
                .key(format!("engine-read-{key}-{key_id}")),
        );
    }
    Some(line)
}

fn reading(s: &Studio, k: &Kit, rows: &[Value], proc: &Value) -> El {
    let id = pid(proc);
    let mode = tab(s);
    let mut page = col()
        .w_full()
        .gap(12.0)
        .key(format!("engine-procedure-{id}"))
        .child(press(
            k,
            &format!("‹ {}", group_name(proc)),
            "engine-proc-back",
            false,
            |studio| {
                remember(studio, OPEN, "");
            },
        ));
    if let Some(back) = author::back_to_entry(s, k, &id) {
        page = page.child(back);
    }
    if s.book_editable() {
        page = page
            .child(crate::pickers::text_line(
                k,
                s,
                "@engine.label",
                "Name",
                |studio, value| {
                    rename_open(studio, value);
                },
            ))
            .child(press(
                k,
                "Keep this name",
                "procedure-rename",
                false,
                |studio| {
                    let value = studio
                        .drafts
                        .get("@engine.label")
                        .map(|edit| edit.text.clone())
                        .unwrap_or_default();
                    rename_open(studio, value);
                },
            ));
    }
    if reads_sheet(proc) {
        page = page.child(press(
            k,
            "Character sheet",
            "engine-sheet",
            false,
            |studio| {
                crate::chargen::open_sheet(studio);
            },
        ));
    }
    page = page.child(tabs(k, mode));
    page = match mode {
        "write" => page.child(write_page(s, k, proc)),
        "connections" => page
            .child(author::dependencies(s, k, proc))
            .child(connections(k, rows, proc))
            .child(sources(s, k, proc))
            .child(author::binding_report(s, k, "engine")),
        "authority" => {
            // "+ Effect or call" opens this tab. The picker authors a step;
            // it is not a free-text procedure document.
            if s.drafts.get(TAB).is_some_and(|edit| edit.text == "effects") {
                page.child(author::effects(s, k))
            } else {
                page.child(who_editor(s, k, proc))
                    .child(acts_on_editor(s, k, proc))
                    .child(automation_editor(k, proc))
                    .child(wave3::played_in_answer(s, k, proc))
                    .child(when_editor(s, k, proc))
                    .child(wave3::availability(s, k, proc))
                    .child(wave3::to_finish(s, k, proc))
                    .child(cost_editor(s, k, proc))
                    .child(author::details(s, k, proc))
            }
        }
        "timing" => page.child(timing_page(k, proc)),
        "preview" => page
            .child(document_intent(s, k))
            .child(runner(s, k, proc))
            .child(preview_path(k, proc)),
        _ => page.child(steps(s, k, proc)),
    };
    page
}

fn tabs(k: &Kit, mode: &str) -> El {
    crate::paper::underline_tabs(
        k,
        "engine-tab",
        &[
            ("steps", "Steps"),
            ("write", "Details"),
            ("authority", "Automation"),
            ("timing", "Timing"),
            ("connections", "Connections"),
            ("preview", "Table preview"),
        ],
        mode,
        |studio, id| {
            if id == "write" {
                seed_wording(studio);
            }
            remember(studio, TAB, id);
        },
    )
}

fn seed_wording(s: &mut Studio) {
    if s.drafts.get("@engine.when").is_some() {
        return;
    }
    let wording = procedures(s)
        .iter()
        .find(|row| pid(row) == open_id(s))
        .and_then(|row| row.get("when").and_then(Value::as_str))
        .unwrap_or("")
        .to_string();
    remember(s, "@engine.when", &wording);
}

fn write_page(s: &Studio, k: &Kit, proc: &Value) -> El {
    let fallback = rune::TextEdit::new(proc.get("when").and_then(Value::as_str).unwrap_or(""));
    let edit = s.drafts.get("@engine.when").unwrap_or(&fallback);
    let mut page = col()
        .w_full()
        .gap(12.0)
        .key("engine-write")
        .child(crate::paper::label(k, "Book wording"))
        .child(shell::prose(
            k,
            "Wording and title changes leave the linked operations intact.",
        ));
    if s.book_editable() {
        page = page.child(
            rune_kit::Field::new()
                .label("Book wording")
                .control(
                    rune_kit::TextArea::new(edit)
                        .label("Book wording")
                        .width(None)
                        .rows(6)
                        .on_edit(|studio: &mut Studio| studio.draft_mut("@engine.when"))
                        .on_change(|studio: &mut Studio, _| {
                            let value = studio
                                .drafts
                                .get("@engine.when")
                                .map(|edit| edit.text.clone())
                                .unwrap_or_default();
                            set_when(studio, value);
                        })
                        .build(k)
                        .key("engine-write-body"),
                )
                .build(k),
        );
    } else {
        page = page.child(shell::prose(
            k,
            proc.get("when").and_then(Value::as_str).unwrap_or(""),
        ));
    }
    page.child(crate::paper::command(
        k,
        "Edit mechanics",
        "engine-write-steps",
        true,
        false,
        |studio| {
            remember(studio, TAB, "steps");
        },
    ))
}

fn set_when(s: &mut Studio, text: String) {
    if !s.book_editable() {
        return;
    }
    let mut doc = document_map(s);
    let id = open_id(s);
    let Some(proc) = doc
        .get_mut("procedures")
        .and_then(Value::as_array_mut)
        .and_then(|rows| rows.iter_mut().find(|row| pid(row) == id))
    else {
        return;
    };
    proc["when"] = json!(text);
    save_document(s, doc);
}

fn preview_path(k: &Kit, proc: &Value) -> El {
    let mut page = col()
        .w_full()
        .gap(8.0)
        .pt(8.0)
        .child(crate::paper::label(k, "Illustrative path"));
    let steps = proc.get("steps").and_then(Value::as_array);
    if steps.is_none_or(|rows| rows.is_empty()) {
        return page.child(shell::prose(
            k,
            "Add steps and the table shows this procedure as an action.",
        ));
    }
    for (index, step) in steps.into_iter().flatten().enumerate() {
        page = page.child(shell::prose(
            k,
            &format!("{:02}  {}", index + 1, step_sentence(step)),
        ));
    }
    page
}

fn timing_page(k: &Kit, proc: &Value) -> El {
    let mut page = col()
        .w_full()
        .gap(8.0)
        .key("engine-timing")
        .child(crate::paper::label(k, "Fixed stops per round"));
    let steps = proc.get("steps").and_then(Value::as_array);
    let stops: Vec<String> = steps
        .into_iter()
        .flatten()
        .filter(|step| {
            matches!(
                step.get("op").and_then(Value::as_str),
                Some("window" | "repeat")
            )
        })
        .map(step_sentence)
        .collect();
    if stops.is_empty() {
        page = page.child(shell::prose(
            k,
            "No fixed window in this procedure. Optional decisions add no fixed delay.",
        ));
    } else {
        for (index, line) in stops.iter().enumerate() {
            page = page.child(shell::prose(k, &format!("{}. {line}", index + 1)));
        }
    }
    page
}

fn steps(s: &Studio, k: &Kit, proc: &Value) -> El {
    let digest = draft_digest(&s.mechanic("procedures").unwrap_or(json!({})));
    let mut page = col()
        .w_full()
        .gap(8.0)
        .key("engine-steps")
        .child(shell::prose(k, &pid(proc)).key("procedure-try-id"))
        .child(shell::prose(k, &format!("Draft {}", &digest[..12])).key("procedure-try-digest"));
    let mut resolution = row().w_full().gap(8.0).center_y();
    resolution = resolution.child(crate::paper::label(k, "Resolution").grow(1.0));
    resolution = resolution.child(press(
        k,
        "Edit details",
        "engine-edit-details",
        false,
        |studio| {
            remember(studio, TAB, "write");
        },
    ));
    page = page.child(resolution).child(shell::prose(
        k,
        "Select a step to edit its inputs. Try It reads this draft.",
    ));
    let list = proc.get("steps").and_then(Value::as_array);
    if let Some(list) = list {
        for (index, step) in list.iter().enumerate() {
            let selected = s
                .drafts
                .get(STEP)
                .is_some_and(|edit| edit.text == index.to_string());
            page = page.child(step_row(s, k, index, step));
            if selected && step.get("op").and_then(Value::as_str) != Some("note") {
                page = page.child(step_controls(s, k, index, step));
            }
            if step.get("op").and_then(Value::as_str) == Some("branch") && branch_open(s, index) {
                page = page.child(branch_children(k, index, step));
            }
        }
    } else {
        page = page.child(shell::prose(k, "This procedure has no steps yet."));
    }
    page = page
        .child(shell::kicker(k, "Add an operation"))
        .child(shell::kicker(k, "Outputs"))
        .child(shell::prose(
            k,
            &join_names(proc.get("outputs"), "name", "Nothing is passed on."),
        ));
    if s.book_editable() && proc.get("reference") != Some(&json!(true)) {
        let mut actions = row().w_full().gap(8.0).flex_wrap();
        actions = actions
            .child(press(k, "+ Effect or call", "procedure-add-effect", true, author::add_effect))
            .child(press(k, "Compare to a value", "procedure-add-compare", false, add_compare))
            .child(press(k, "Keep a result", "procedure-add-hold", false, add_hold))
            .child(press(k, "Branch on a held result", "procedure-add-held-branch", false, add_held_branch))
            .child(press(k, "Draw a card", "procedure-add-draw", false, add_draw))
            .child(press(k, "Move a card", "procedure-add-move", false, add_move))
            .child(press(k, "Draw a token", "procedure-add-token", false, add_token))
            .child(press(k, "Add a roll", "procedure-add-roll", false, |studio| {
                let name = format!("roll_{}", procedures(studio).iter().find(|p| pid(p) == open_id(studio))
                    .and_then(|p| p["steps"].as_array()).map_or(1, |a| a.len() + 1));
                add_step(studio, json!({"op": "roll", "as": name, "count": {"lit": 1}, "sides": 20, "against":{"lit":12}}));
            }))
            .child(press(k, "Player choice", "procedure-add-choice", false, |studio| {
                let names = procedures(studio).into_iter().find(|p| pid(p) == open_id(studio))
                    .and_then(|p| p["steps"].as_array().cloned()).unwrap_or_default();
                let mut index = 1;
                while names.iter().any(|step| step["as"] == format!("answer_{index}").as_str()) {
                    index += 1;
                }
                let name = format!("answer_{index}");
                add_step(studio, json!({
                    "op": "choice", "as": name, "type": "boolean", "prompt":"Accept or refuse?",
                    "options": [
                        {"id": "accept", "label": "Accept", "value": true},
                        {"id": "refuse", "label": "Refuse", "value": false}
                    ]
                }));
                add_step(studio, json!({"op":"branch","when":{"ref":name},
                    "then":[{"op":"commit"}],"else":[]}));
            }))
            .child(press(k, "Simultaneous choice", "procedure-add-simultaneous", false, |studio| {
                let names = procedures(studio).into_iter().find(|p| pid(p) == open_id(studio))
                    .and_then(|p| p["steps"].as_array().cloned()).unwrap_or_default();
                let mut index = 1;
                while names.iter().any(|step| step["as"] == format!("votes_{index}").as_str()) {
                    index += 1;
                }
                add_step(studio, json!({
                    "op": "choice",
                    "as": format!("votes_{index}"),
                    "prompt": "Choose at the same time.",
                    "participants": [],
                    "options": [
                        {"id": "yes", "label": "Yes"},
                        {"id": "no", "label": "No"}
                    ]
                }));
            }))
            .child(press(k, "Add a call", "procedure-add-call", false, |studio| add_call(studio)))
            .child(press(k, "Before this step", "procedure-add-before", false, |studio| {
                add_window(studio, "before");
            }))
            .child(press(k, "After this step", "procedure-add-after", false, |studio| {
                add_window(studio, "after");
            }))
            .child(press(k, "Wait for a reaction", "procedure-add-reaction", false, |studio| {
                add_window(studio, "reaction");
            }))
            .child(press(k, "Add a loop", "procedure-add-loop", false, |studio| {
                add_step(studio, json!({"op": "repeat", "max": 2, "steps": []}));
            }))
            .child(press(k, "Add a branch", "procedure-add-branch", false, |studio| {
                add_step(studio, json!({
                    "op": "branch",
                    "when": {"lit": true, "type": "boolean"},
                    "then": [{"op": "set", "name": "held", "type": "number", "value": {"lit": 1}}],
                    "else": []
                }));
            }))
            .child(press(k, "Route result", "procedure-route-result", false, author::insert_outcome))
            .child(press(k, "Insert above", "procedure-insert-above", false, |studio| {
                insert_step(studio, blank_roll(6), false);
            }))
            .child(press(k, "Insert below", "procedure-insert-below", false, |studio| {
                insert_step(studio, blank_roll(20), true);
            }))
            .child(press(k, "Copy step", "procedure-copy-step", false, |studio| copy_step(studio)))
            .child(press(k, "Wrap", "procedure-wrap-step", false, |studio| wrap_step(studio)))
            .child(press(k, "Extract", "procedure-extract-step", false, |studio| extract_step(studio)))
            .child(press(k, "Undo", "procedure-step-undo", false, |studio| undo_outline(studio)))
            .child(press(k, "Duplicate", "procedure-duplicate", false, |studio| duplicate_selected(studio)))
            .child(press(k, "Move up", "procedure-move-up", false, |studio| move_selected(studio, -1)))
            .child(press(k, "Remove step", "procedure-remove-step", false, remove_step));
        page = page
            .child(actions)
            .child(wave3::add_controls(s, k, proc))
            .child(piles::operations(s, k));
    }
    page
}

/// Odds for the roll the procedure stores. A blank book has no Insight and no fog.
fn plain_roll_study(_s: &Studio, k: &Kit, step: &Value) -> El {
    col()
        .w_full()
        .gap(8.0)
        .key("check-study")
        .child(shell::kicker(k, "This roll").color(shell::muted()))
        .child(shell::prose(k, &roll_odds(step)).key("check-odds"))
}

/// What a stored roll succeeds on. `against` is the face the die must meet.
pub(crate) fn roll_odds(step: &Value) -> String {
    if let Some(n) = step["again"].as_i64() {
        return format!(
            "On {n} or higher, roll again and add the new face. Repeat until a face falls below {n}. Compare the sum with the difficulty."
        );
    }
    if step["explode"] == true {
        return "Each highest face adds another roll. Compare the sum with the difficulty.".into();
    }
    if step.get("instrument").is_some() {
        return "The selected die uses its authored faces and weights. Test it in Try It.".into();
    }
    let count = step
        .get("count")
        .and_then(|value| value.get("lit"))
        .and_then(Value::as_i64)
        .unwrap_or(1)
        .max(1);
    let sides = step
        .get("sides")
        .and_then(Value::as_i64)
        .unwrap_or(0)
        .max(0);
    let against = step
        .get("against")
        .and_then(|value| value.get("lit"))
        .and_then(Value::as_i64);
    if let Some(source) = step["against"]["ref"].as_str() {
        let label = if source.starts_with("gm_target_") {
            "the GM’s difficulty"
        } else {
            source.strip_prefix("value.").unwrap_or(source)
        };
        return format!("Roll {count}d{sides} against {label}.");
    }
    let Some(against) = against else {
        return format!("Roll {count}d{sides}. Nothing is set for it to meet.");
    };
    if count != 1 || step["modifiers"].as_array().is_some_and(|v| !v.is_empty()) {
        return format!("Roll {count}d{sides} and compare the adjusted total with {against}.");
    }
    if sides == 0 {
        return format!("Roll {count} dice against {against}.");
    }
    let faces = if against <= 1 {
        sides
    } else if against > sides {
        0
    } else {
        sides - against + 1
    };
    let percent = faces * 100 / sides;
    format!("Roll {count}d{sides} against {against}. {faces} of {sides} faces succeed. {percent}%.")
}

fn automation_editor(k: &Kit, proc: &Value) -> El {
    let level = proc
        .get("automation_level")
        .and_then(Value::as_str)
        .unwrap_or("automated");
    let mut choices = row().w_full().gap(8.0).flex_wrap();
    for (id, label) in [
        ("automated", "Automated"),
        ("assisted", "Assisted"),
        ("adjudicated", "Adjudicated"),
        ("manual", "Manual"),
    ] {
        let pick = id.to_string();
        let on = level == id;
        choices = choices.child(press(
            k,
            label,
            format!("engine-automation-{id}"),
            on,
            move |studio| {
                set_automation(studio, &pick);
            },
        ));
    }
    col()
        .w_full()
        .gap(6.0)
        .key("engine-automation")
        .child(shell::kicker(k, "Automation"))
        .child(shell::prose(k, "Automated runs at the table. Assisted and Manual wait for the acting player. Adjudicated waits for the GM. The procedure runs after they continue."))
        .child(choices)
}

fn set_automation(s: &mut Studio, level: &str) {
    let level = level.to_string();
    map_open(s, move |proc| {
        if level == "automated" {
            proc.remove("automation_level");
        } else {
            proc.insert("automation_level".into(), json!(level));
        }
    });
}

fn who_editor(s: &Studio, k: &Kit, proc: &Value) -> El {
    let actor = proc.get("actor").and_then(Value::as_str).unwrap_or("self");
    let mut choices = row().w_full().gap(8.0).flex_wrap();
    choices = choices.child(press(
        k,
        "Whoever starts it",
        "engine-who-self",
        actor == "self",
        |studio| {
            set_actor(studio, "self");
        },
    ));
    choices = choices.child(press(
        k,
        "The table",
        "engine-who-table",
        actor == "table",
        |studio| {
            set_actor(studio, "table");
        },
    ));
    if let Some(book) = s.open_book_doc() {
        for row in &book.characters {
            let Some(id) = row.get("id").and_then(Value::as_str).map(str::to_string) else {
                continue;
            };
            if id.is_empty() {
                continue;
            }
            let name = row
                .get("name")
                .and_then(Value::as_str)
                .filter(|text| !text.is_empty())
                .unwrap_or(&id);
            let label = name.to_string();
            let selected = actor == id;
            let pick = id.clone();
            choices = choices.child(press(
                k,
                &label,
                format!("engine-who-{id}"),
                selected,
                move |studio| {
                    set_actor(studio, &pick);
                },
            ));
        }
    }
    col()
        .w_full()
        .gap(6.0)
        .key("engine-who")
        .child(shell::kicker(k, "Who"))
        .child(choices)
}

fn acts_on_editor(_s: &Studio, k: &Kit, proc: &Value) -> El {
    let other = proc.get("target").and_then(Value::as_str) == Some("other_actor");
    col()
        .w_full()
        .gap(6.0)
        .key("engine-acts-on")
        .child(shell::kicker(k, "Acts on"))
        .child(press(
            k,
            "Acting character",
            "engine-acts-self",
            !other,
            |studio| set_target(studio, None),
        ))
        .child(press(
            k,
            "Another scene actor",
            "engine-acts-other",
            other,
            |studio| set_target(studio, Some("other_actor")),
        ))
        .child(shell::prose(
            k,
            if other {
                "This action needs another actor in the scene."
            } else {
                "This action stays with the acting character."
            },
        ))
}

fn set_target(s: &mut Studio, target: Option<&str>) {
    let mut doc = document_map(s);
    let Some(current) = current_id(s) else {
        return;
    };
    if let Some(proc) = doc
        .get_mut("procedures")
        .and_then(Value::as_array_mut)
        .and_then(|rows| {
            rows.iter_mut()
                .find(|row| row.get("id").and_then(Value::as_str) == Some(current.as_str()))
        })
        .and_then(Value::as_object_mut)
    {
        match target {
            Some(value) => {
                proc.insert("target".into(), json!(value));
            }
            None => {
                proc.remove("target");
            }
        }
        save_document(s, doc);
    }
}

fn when_editor(s: &Studio, k: &Kit, proc: &Value) -> El {
    let after = proc
        .get("available")
        .and_then(|value| value.get("after"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let open = pid(proc);
    let mut choices = row().w_full().gap(8.0).flex_wrap();
    choices = choices.child(press(
        k,
        "When it is called",
        "engine-when-called",
        after.is_empty(),
        |studio| {
            set_after(studio, None);
        },
    ));
    for other in procedures(s) {
        let id = pid(&other);
        if id.is_empty() || id == open {
            continue;
        }
        let label = format!("After {}", label_of(&other));
        let selected = after == id;
        let pick = id.clone();
        choices = choices.child(press(
            k,
            &label,
            format!("engine-when-after-{id}"),
            selected,
            move |studio| {
                set_after(studio, Some(pick.clone()));
            },
        ));
    }
    col()
        .w_full()
        .gap(6.0)
        .key("engine-when")
        .child(shell::kicker(k, "When"))
        .child(choices)
}

fn cost_editor(s: &Studio, k: &Kit, proc: &Value) -> El {
    let resources = resource_rows(s);
    let mut block = col()
        .w_full()
        .gap(6.0)
        .key("engine-cost")
        .child(shell::kicker(k, "Cost"))
        .child(shell::prose(k, &cost_line(proc)));
    if resources.is_empty() {
        block = block
            .child(crate::pickers::text_line(
                k,
                s,
                "@engine.cost.name",
                "Resource",
                |_, _| {},
            ))
            .child(press(
                k,
                "Charge 1",
                "engine-cost-charge",
                false,
                |studio| charge_named(studio),
            ));
    } else {
        let chosen = s
            .drafts
            .get("@engine.cost.resource")
            .map(|edit| edit.text.clone())
            .unwrap_or_default();
        let mut picks = row().w_full().gap(8.0).flex_wrap();
        for (id, label) in resources {
            let pick = id.clone();
            let on = chosen == id;
            picks = picks.child(press(
                k,
                &label,
                format!("engine-cost-resource-{id}"),
                on,
                move |studio| {
                    remember(studio, "@engine.cost.resource", &pick);
                },
            ));
        }
        block = block
            .child(picks)
            .child(crate::pickers::text_line(
                k,
                s,
                "@engine.cost.amount",
                "Amount",
                |_, _| {},
            ))
            .child(press(k, "Charge", "engine-cost-charge", false, |studio| {
                charge_chosen(studio)
            }))
            .child(press(k, "No cost", "engine-cost-clear", false, |studio| {
                set_cost(studio, None, 1)
            }));
    }
    let reaction = proc
        .get("cost")
        .and_then(Value::as_array)
        .is_some_and(|rows| {
            rows.iter()
                .any(|row| row.get("resource").and_then(Value::as_str) == Some("reaction"))
        });
    if reaction {
        block = block.child(press(
            k,
            "Reaction allowance",
            "engine-cost-reaction",
            false,
            |studio| {
                crate::find::remember(studio);
                author::open_definitions(studio, "resources", "reaction");
            },
        ));
    }
    block
}

fn set_actor(s: &mut Studio, actor: &str) {
    let actor = actor.to_string();
    map_open(s, move |proc| {
        if actor == "self" {
            proc.remove("actor");
        } else {
            proc.insert("actor".into(), json!(actor));
        }
    });
}

fn set_after(s: &mut Studio, after: Option<String>) {
    map_open(s, move |proc| {
        proc.remove("when");
        match after {
            Some(id) => {
                proc.insert("available".into(), json!({ "after": id }));
            }
            None => {
                proc.remove("available");
            }
        }
    });
}

fn charge_named(s: &mut Studio) {
    let name = s
        .drafts
        .get("@engine.cost.name")
        .map(|edit| edit.text.trim().to_string())
        .unwrap_or_default();
    let id = crate::model::slug(&name);
    if id.is_empty() {
        s.status = "Name the resource this costs.".into();
        return;
    }
    let label = name;
    ensure_resource(s, &id, &label, 1);
    set_cost(s, Some(&id), 1);
}

fn charge_chosen(s: &mut Studio) {
    let id = s
        .drafts
        .get("@engine.cost.resource")
        .map(|edit| edit.text.clone())
        .unwrap_or_default();
    if id.is_empty() {
        s.status = "Choose the resource this costs.".into();
        return;
    }
    let amount = s
        .drafts
        .get("@engine.cost.amount")
        .and_then(|edit| edit.text.trim().parse::<i64>().ok())
        .filter(|amount| *amount >= 1)
        .unwrap_or(1);
    ensure_resource(s, &id, &id, amount);
    set_cost(s, Some(&id), amount);
}

fn set_cost(s: &mut Studio, resource: Option<&str>, amount: i64) {
    let resource = resource.map(str::to_string);
    map_open(s, move |proc| match resource {
        Some(id) => {
            proc.insert("cost".into(), json!([{ "resource": id, "amount": amount }]));
        }
        None => {
            proc.remove("cost");
        }
    });
}

/// A cost can only name a resource on the document. The pool starts able to pay it.
fn ensure_resource(s: &mut Studio, id: &str, label: &str, amount: i64) {
    let id = id.to_string();
    let label = if label.trim().is_empty() {
        id.clone()
    } else {
        label.to_string()
    };
    let amount = amount.max(1);
    let mut doc = document_map(s);
    let rows = doc.entry("resources").or_insert_with(|| json!([]));
    let Some(list) = rows.as_array_mut() else {
        return;
    };
    if let Some(found) = list
        .iter_mut()
        .find(|row| row.get("id").and_then(Value::as_str) == Some(id.as_str()))
    {
        if let Some(object) = found.as_object_mut() {
            let max = object.get("max").and_then(Value::as_i64).unwrap_or(0);
            if max < amount {
                object.insert("max".into(), json!(amount));
            }
            let initial = object.get("initial").and_then(Value::as_i64).unwrap_or(0);
            if initial < amount {
                object.insert("initial".into(), json!(amount));
            }
        }
    } else {
        list.push(json!({
            "id": id,
            "label": label,
            "min": 0,
            "max": amount,
            "initial": amount,
            "owner": "personal"
        }));
    }
    save_document(s, doc);
}

pub(crate) fn resource_choices(s: &Studio) -> Vec<(String, String)> {
    resource_rows(s)
}

pub(crate) fn catalogued_operations() -> &'static [&'static str] {
    OPS
}

pub(crate) fn number_value_choices(s: &Studio) -> Vec<(String, String)> {
    s.mechanic("procedures")
        .and_then(|value| value.get("values").cloned())
        .and_then(|value| value.as_array().cloned())
        .unwrap_or_default()
        .into_iter()
        .filter_map(|row| {
            let kind = row.get("type").and_then(Value::as_str).unwrap_or("number");
            if kind != "number" {
                return None;
            }
            let id = row.get("id").and_then(Value::as_str)?.to_string();
            if id.is_empty() {
                return None;
            }
            let label = row
                .get("label")
                .and_then(Value::as_str)
                .filter(|text| !text.is_empty())
                .unwrap_or(&id)
                .to_string();
            Some((id, label))
        })
        .collect()
}

pub(crate) fn zone_choices(s: &Studio) -> Vec<(String, String)> {
    s.mechanic("procedures")
        .and_then(|value| value.get("zones").cloned())
        .and_then(|value| value.as_array().cloned())
        .unwrap_or_default()
        .into_iter()
        .filter_map(|row| {
            let id = row.get("id").and_then(Value::as_str)?.to_string();
            if id.is_empty() {
                return None;
            }
            let label = row
                .get("label")
                .and_then(Value::as_str)
                .filter(|text| !text.is_empty())
                .unwrap_or(&id)
                .to_string();
            Some((id, label))
        })
        .collect()
}

fn resource_rows(s: &Studio) -> Vec<(String, String)> {
    s.mechanic("procedures")
        .and_then(|value| value.get("resources").cloned())
        .and_then(|value| value.as_array().cloned())
        .unwrap_or_default()
        .into_iter()
        .filter_map(|row| {
            let id = row.get("id").and_then(Value::as_str)?.to_string();
            if id.is_empty() {
                return None;
            }
            let label = row
                .get("label")
                .and_then(Value::as_str)
                .filter(|text| !text.is_empty())
                .unwrap_or(&id)
                .to_string();
            Some((id, label))
        })
        .collect()
}

fn map_open(s: &mut Studio, edit: impl FnOnce(&mut serde_json::Map<String, Value>)) {
    let Some(current) = current_id(s) else { return };
    let mut doc = document_map(s);
    if let Some(rows) = doc.get_mut("procedures").and_then(Value::as_array_mut) {
        if let Some(proc) = rows
            .iter_mut()
            .find(|row| row.get("id").and_then(Value::as_str) == Some(current.as_str()))
        {
            if let Some(object) = proc.as_object_mut() {
                edit(object);
            }
        }
    }
    save_document(s, doc);
}

fn cost_block(k: &Kit, proc: &Value) -> El {
    let mut block = col()
        .w_full()
        .gap(6.0)
        .child(shell::prose(k, &cost_line(proc)));
    let reaction = proc
        .get("cost")
        .and_then(Value::as_array)
        .is_some_and(|rows| {
            rows.iter()
                .any(|row| row.get("resource").and_then(Value::as_str) == Some("reaction"))
        });
    if reaction {
        block = block.child(press(
            k,
            "Reaction allowance",
            "engine-cost-reaction",
            false,
            |studio| {
                crate::find::remember(studio);
                author::open_definitions(studio, "resources", "reaction");
            },
        ));
    }
    block
}

fn branch_open(s: &Studio, index: usize) -> bool {
    s.drafts
        .get(BRANCH)
        .is_some_and(|edit| edit.text.split(',').any(|part| part == index.to_string()))
}

fn toggle_branch(s: &mut Studio, index: usize) {
    let mut open: Vec<String> = s
        .drafts
        .get(BRANCH)
        .map(|edit| {
            edit.text
                .split(',')
                .filter(|part| !part.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    let key = index.to_string();
    if let Some(at) = open.iter().position(|part| part == &key) {
        open.remove(at);
    } else {
        open.push(key);
    }
    remember(s, BRANCH, &open.join(","));
}

fn branch_children(k: &Kit, index: usize, step: &Value) -> El {
    let mut nest = col()
        .w_full()
        .gap(4.0)
        .key(format!("engine-branch-{index}"));
    for (side, label) in [("then", "Then"), ("else", "Else")] {
        let rows = step.get(side).and_then(Value::as_array);
        match rows {
            Some(rows) if !rows.is_empty() => {
                for (child, step) in rows.iter().enumerate() {
                    nest = nest.child(
                        shell::prose(k, &format!("{label}. {}", step_sentence(step)))
                            .key(format!("engine-branch-{index}-{side}-{child}")),
                    );
                }
            }
            _ => {
                nest = nest.child(
                    shell::prose(k, &format!("{label} does nothing."))
                        .key(format!("engine-branch-{index}-{side}-empty")),
                );
            }
        }
    }
    nest
}

fn step_row(s: &Studio, k: &Kit, index: usize, step: &Value) -> El {
    let on = s
        .drafts
        .get(STEP)
        .is_some_and(|edit| edit.text == index.to_string());
    let op = step.get("op").and_then(Value::as_str).unwrap_or("step");
    let seeded = step
        .get("against")
        .and_then(|value| value.get("lit"))
        .and_then(Value::as_i64);
    let roll_count = step
        .get("count")
        .and_then(|value| value.get("lit"))
        .and_then(Value::as_i64)
        .unwrap_or(1);
    let roll_sides = step.get("sides").and_then(Value::as_i64).unwrap_or(20);
    let roll = op == "roll";
    let branch = op == "branch";
    let mut sentence = step_sentence(step);
    if op == "branch" {
        let then_n = step
            .get("then")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or(0);
        let else_n = step
            .get("else")
            .and_then(Value::as_array)
            .map(Vec::len)
            .unwrap_or(0);
        sentence = format!("{sentence} Then {then_n} steps. Else {else_n} steps.");
    }
    let tail = if op == "note" {
        "Reference".to_string()
    } else {
        pretty(op)
    };
    crate::paper::entry(
        k,
        format!("engine-step-{index}"),
        &format!("{}", index + 1),
        &sentence,
        "",
        &tail,
        on,
        move |studio| {
            remember(studio, STEP, &index.to_string());
            if branch {
                toggle_branch(studio, index);
            }
            if roll && studio.check_study.untouched() {
                if let Some(target) = seeded {
                    studio.check_study.target = target;
                }
            }
            if roll {
                studio.draft_mut("@engine.roll.count").text = roll_count.to_string();
                studio.draft_mut("@engine.roll.sides").text = roll_sides.to_string();
                if let Some(target) = seeded {
                    studio.draft_mut("@engine.roll.target").text = target.to_string();
                }
            }
        },
    )
}

/// A roll whose family call names another procedure. The step index is the source.
fn settlement_edges(rows: &[Value]) -> Vec<(String, usize, String)> {
    let ids: Vec<String> = rows.iter().map(pid).filter(|id| !id.is_empty()).collect();
    let mut edges = Vec::new();
    for row in rows {
        let from = pid(row);
        let Some(steps) = row.get("steps").and_then(Value::as_array) else {
            continue;
        };
        for (index, step) in steps.iter().enumerate() {
            if step.get("op").and_then(Value::as_str) != Some("roll") {
                continue;
            }
            let Some(call) = step.get("call").and_then(Value::as_str) else {
                continue;
            };
            if call != from && ids.iter().any(|id| id == call) {
                edges.push((from.clone(), index, call.to_string()));
            }
        }
    }
    edges
}

fn connections(k: &Kit, rows: &[Value], proc: &Value) -> El {
    let id = pid(proc);
    let mut page = col()
        .w_full()
        .gap(8.0)
        .key("engine-connections")
        .child(shell::kicker(k, "Calls"));
    let calls = calls_of(proc);
    if calls.is_empty() {
        page = page.child(shell::prose(k, "This procedure calls no other procedure."));
    }
    for callee in &calls {
        if let Some(other) = rows.iter().find(|row| pid(row) == *callee) {
            let jump = callee.clone();
            page = page.child(
                Button::new(label_of(other))
                    .variant(ButtonVariant::Outline)
                    .on_press(move |studio: &mut Studio| note_open(studio, &jump))
                    .build(k)
                    .w_full()
                    .key(format!("engine-jump-{callee}")),
            );
        } else {
            page = page.child(shell::prose(
                k,
                &format!("{callee} is named, and it is not in this ruleset."),
            ));
        }
    }
    page = page.child(shell::kicker(k, "Called by"));
    let callers: Vec<&Value> = rows
        .iter()
        .filter(|row| pid(row) != id && calls_of(row).iter().any(|callee| callee == &id))
        .collect();
    if callers.is_empty() {
        page = page.child(shell::prose(
            k,
            "No other procedure in this ruleset calls it.",
        ));
    }
    for other in callers {
        let jump = pid(other);
        let key_id = jump.clone();
        page = page.child(
            Button::new(label_of(other))
                .variant(ButtonVariant::Outline)
                .on_press(move |studio: &mut Studio| note_open(studio, &jump))
                .build(k)
                .w_full()
                .key(format!("engine-caller-{key_id}")),
        );
    }
    let edges = settlement_edges(rows);
    page = page.child(shell::kicker(k, "Settlement"));
    let outgoing: Vec<_> = edges
        .iter()
        .filter(|(from, _, _)| from == &id)
        .cloned()
        .collect();
    if outgoing.is_empty() {
        page = page.child(shell::prose(
            k,
            "This procedure does not settle through another rule.",
        ));
    }
    for (_, step, to) in outgoing {
        let Some(other) = rows.iter().find(|row| pid(row) == to) else {
            continue;
        };
        let jump = to.clone();
        let name = label_of(other);
        page = page.child(
            Button::new(format!("Step {} settles through {name}", step + 1))
                .variant(ButtonVariant::Outline)
                .on_press(move |studio: &mut Studio| {
                    crate::find::remember(studio);
                    note_open(studio, &jump);
                    remember(studio, TAB, "connections");
                })
                .build(k)
                .w_full()
                .key(format!("engine-settle-{to}-{step}")),
        );
    }
    page = page.child(shell::kicker(k, "Settled by"));
    let incoming: Vec<_> = edges
        .iter()
        .filter(|(_, _, to)| to == &id)
        .cloned()
        .collect();
    if incoming.is_empty() {
        page = page.child(shell::prose(k, "No other rule settles through this one."));
    }
    for (from, step, _) in incoming {
        let Some(other) = rows.iter().find(|row| pid(row) == from) else {
            continue;
        };
        let jump = from.clone();
        let name = label_of(other);
        page = page.child(
            Button::new(format!("{name}, step {}", step + 1))
                .variant(ButtonVariant::Outline)
                .on_press(move |studio: &mut Studio| {
                    crate::find::remember(studio);
                    note_open(studio, &jump);
                    remember(studio, STEP, &step.to_string());
                })
                .build(k)
                .w_full()
                .key(format!("engine-settled-by-{from}-{step}")),
        );
    }
    page
}

fn rename_open(s: &mut Studio, label: String) {
    let label = label.trim().to_string();
    if label.is_empty() {
        return;
    }
    let Some(open) = current_id(s) else {
        return;
    };
    let mut doc = document_map(s);
    let Some(rows) = doc.get_mut("procedures").and_then(Value::as_array_mut) else {
        return;
    };
    let Some(proc) = rows
        .iter_mut()
        .find(|row| row.get("id").and_then(Value::as_str) == Some(open.as_str()))
    else {
        return;
    };
    if let Some(object) = proc.as_object_mut() {
        object.insert("label".into(), Value::String(label));
    }
    save_document(s, doc);
}

#[derive(Clone, Debug)]
pub struct PoolCounts {
    pub brawn: i64,
    pub finesse: i64,
    pub vision: i64,
    pub insight: i64,
}

#[derive(Clone, Debug)]
pub struct PoolReading {
    pub inputs: PoolCounts,
    pub outputs: PoolCounts,
}

#[derive(Clone, Debug)]
pub struct PoolProbe {
    pub face: i64,
    pub recorded: Option<PoolReading>,
    pub draft: Option<PoolReading>,
}

impl Default for PoolProbe {
    fn default() -> Self {
        Self {
            face: 3,
            recorded: None,
            draft: None,
        }
    }
}

fn preview_key(s: &Studio, id: &str, field: &str) -> String {
    format!("@try.{}.{}.{field}", s.book.as_deref().unwrap_or(""), id)
}

fn preview_number(s: &Studio, key: &str) -> Option<i64> {
    s.drafts.get(key)?.text.parse().ok()
}

fn preview_controls(s: &Studio, k: &Kit, proc: &Value) -> El {
    let id = pid(proc);
    let mut panel = col()
        .w_full()
        .gap(8.0)
        .child(crate::paper::label(k, "Test this working copy"))
        .child(
            crate::paper::support(
                k,
                if proc["steps"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .any(|step| step["op"] == "roll")
                {
                    "Use the starting balances and choose a roll. Each try begins fresh."
                } else {
                    "Use the starting balances. Each try begins fresh."
                },
            )
            .key("try-starting-balances"),
        );
    for step in proc["steps"].as_array().into_iter().flatten() {
        if step["op"] == "roll" && step["count"]["lit"] == 1 {
            let Some(sides) = step["sides"].as_i64().filter(|v| *v >= 2) else {
                continue;
            };
            let Some(name) = step["as"].as_str() else {
                continue;
            };
            let key = preview_key(s, &id, &format!("face-{name}"));
            let draft = key.clone();
            let number = preview_number(s, &key).filter(|v| (1..=sides).contains(v));
            panel = panel.child(crate::pickers::number_opt(
                k,
                s,
                &format!("{key}-input"),
                &format!("{} · fixed d{sides} face", pretty(name)),
                number,
                1..=sides,
                true,
                move |s, value| {
                    remember(s, &draft, &value.map(|v| v.to_string()).unwrap_or_default())
                },
            ));
        }
        if step["op"] == "choice" && step["participant"].is_null() {
            let key = preview_key(s, &id, "choice");
            for option in step["options"].as_array().into_iter().flatten() {
                let Some(value) = option["id"].as_str().map(str::to_owned) else {
                    continue;
                };
                let draft = key.clone();
                let selected = s.drafts.get(&key).is_some_and(|d| d.text == value);
                panel = panel.child(press(
                    k,
                    &pretty(&value),
                    format!("option-{value}"),
                    selected,
                    move |s| remember(s, &draft, if selected { "" } else { &value }),
                ));
            }
            break;
        }
        if step["op"] == "choice" && step["participant"] == "gm" && step["type"] == "number" {
            let key = preview_key(s, &id, "gm");
            let draft = key.clone();
            let domain = &step["external"]["domain"];
            let low = domain["min"].as_i64().unwrap_or(-9999);
            let high = domain["max"].as_i64().unwrap_or(9999);
            if low <= high {
                panel = panel.child(crate::pickers::number_opt(
                    k,
                    s,
                    &format!("{key}-input"),
                    "GM answer · leave empty to pause",
                    preview_number(s, &key),
                    low..=high,
                    true,
                    move |s, value| {
                        remember(s, &draft, &value.map(|v| v.to_string()).unwrap_or_default())
                    },
                ));
            }
        }
    }
    let ruleset = s.book.clone().unwrap_or_default();
    let tested = s.try_evidence(&id);
    panel = panel.child(press(k, "Run this case", "try-case", true, move |s| {
        try_it(s, &ruleset, &id)
    }));
    if let Some((result, current)) = tested {
        panel = panel
            .child(crate::paper::hairline())
            .child(crate::paper::label(k, "Last result"));
        if !current {
            panel = panel.child(
                crate::paper::support(k, "The rule changed after this test. Run it again.")
                    .key("try-result-stale"),
            );
        }
        for line in result.lines() {
            panel = panel.child(crate::paper::support(k, line));
        }
    }
    panel
}

fn runner(s: &Studio, k: &Kit, proc: &Value) -> El {
    let mut used = Vec::new();
    let mut unknown = Vec::new();
    if let Some(list) = proc.get("steps").and_then(Value::as_array) {
        walk_steps(list, &mut |step| {
            let Some(op) = step.get("op").and_then(Value::as_str) else {
                return;
            };
            if !used.iter().any(|have: &String| have == op) {
                used.push(op.to_string());
            }
            if !OPS.contains(&op) && !unknown.iter().any(|have: &String| have == op) {
                unknown.push(op.to_string());
            }
        });
    }
    let ops_line = if used.is_empty() {
        "This procedure has no steps yet.".to_string()
    } else {
        used.iter()
            .map(|op| pretty(op))
            .collect::<Vec<_>>()
            .join("  ·  ")
    };
    let mut page = col()
        .w_full()
        .gap(8.0)
        .key("engine-runner")
        .child(preview_controls(s, k, proc))
        .child(shell::kicker(k, "Operations"))
        .child(shell::prose(k, &ops_line));
    if unknown.is_empty() {
        page = page.child(shell::prose(
            k,
            "Each of these is a runner operation. Try It resolves the open procedure and keeps the result beside it.",
        ));
    } else {
        page = page.child(shell::prose(
            k,
            &format!(
                "The runner has no operation for {}.",
                unknown
                    .iter()
                    .map(|op| pretty(op))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        ));
    }
    if pid(proc) == "open_pool" {
        page = page.child(pool_fixture(s, k));
    }
    page
}

fn pool_fixture(s: &Studio, k: &Kit) -> El {
    let mut page = col()
        .w_full()
        .gap(8.0)
        .key("pool-fixture")
        .child(shell::kicker(k, "Recorded"))
        .child(press(
            k,
            "Open the pool fixture",
            "pool-fixture-open",
            false,
            open_pool_fixture,
        ));
    if let Some(recorded) = &s.pool_probe.recorded {
        page = page
            .child(shell::prose(k, "Recorded").key("pool-recorded-label"))
            .child(count_line(
                k,
                "Inputs",
                "pool-recorded-in",
                &recorded.inputs,
            ))
            .child(count_line(
                k,
                "Outputs",
                "pool-recorded-out",
                &recorded.outputs,
            ))
            .child(shell::kicker(k, "Draft"))
            .child(
                shell::prose(k, &format!("Brawn faces {}", s.pool_probe.face))
                    .key(format!("pool-face-{}", s.pool_probe.face)),
            )
            .child(press(
                k,
                "Brawn faces 2",
                "pool-edit-face",
                false,
                |studio| {
                    studio.pool_probe.face = 2;
                },
            ))
            .child(press(k, "Run this face", "pool-run", true, run_pool_face));
        if let Some(draft) = &s.pool_probe.draft {
            page = page
                .child(shell::prose(k, "Draft").key("pool-draft-label"))
                .child(count_line(k, "Inputs", "pool-draft-in", &draft.inputs))
                .child(count_line(k, "Outputs", "pool-draft-out", &draft.outputs));
        }
    }
    page
}

fn count_line(k: &Kit, label: &str, key: &str, counts: &PoolCounts) -> El {
    col()
        .gap(4.0)
        .child(
            shell::prose(
                k,
                &format!(
                    "{label}. Brawn {}, Finesse {}, Vision {}, Insight {}.",
                    counts.brawn, counts.finesse, counts.vision, counts.insight
                ),
            )
            .key(format!("{key}-brawn-{}", counts.brawn)),
        )
        .child(
            shell::prose(k, &format!("Vision {}", counts.vision))
                .key(format!("{key}-vision-{}", counts.vision)),
        )
}

fn open_pool_fixture(s: &mut Studio) {
    let Some(body) = ask_pool(s, None) else {
        return;
    };
    let Some(reading) = reading_of(&body, true, None) else {
        note("The pool fixture did not resolve.");
        return;
    };
    if s.pool_probe.draft.is_none() {
        s.pool_probe.face = reading.inputs.brawn;
    }
    s.pool_probe.recorded = Some(reading);
}

fn run_pool_face(s: &mut Studio) {
    let Some(recorded) = s.pool_probe.recorded.clone() else {
        return;
    };
    let inputs = json!({
        "brawn": s.pool_probe.face,
        "finesse": recorded.inputs.finesse,
        "vision": recorded.inputs.vision,
        "insight": recorded.inputs.insight,
    });
    let Some(body) = ask_pool(s, Some(inputs.clone())) else {
        return;
    };
    if body.get("fixture").is_some() {
        note("A draft run came back as the recorded fixture.");
        return;
    }
    let Some(reading) = reading_of(&body, false, Some(&inputs)) else {
        note("The draft run did not resolve.");
        return;
    };
    s.pool_probe.draft = Some(reading);
}

fn ask_pool(s: &Studio, inputs: Option<Value>) -> Option<Value> {
    let mut payload = json!({
        "command": "sample",
        "ruleset": s.book.clone().unwrap_or_default(),
        "procedure": "open_pool",
    });
    if let Some(document) = s.mechanic("procedures") {
        if document
            .get("procedures")
            .and_then(Value::as_array)
            .is_some_and(|rows| !rows.is_empty())
        {
            payload["document"] = document;
        }
    }
    match inputs {
        Some(inputs) => payload["inputs"] = inputs,
        None => payload["fixture"] = json!("shown-faces"),
    }
    match ask(&payload) {
        Ok(body) => Some(body),
        Err(error) => {
            note(&error);
            None
        }
    }
}

fn reading_of(body: &Value, recorded: bool, sent: Option<&Value>) -> Option<PoolReading> {
    let outputs = counts_of(body.get("result")?.get("pool")?)?;
    let inputs = if recorded {
        let fixture = body.get("fixture")?;
        if fixture.get("label").and_then(Value::as_str) != Some("Recorded") {
            return None;
        }
        counts_of(fixture.get("inputs")?)?
    } else {
        counts_of(sent?)?
    };
    Some(PoolReading { inputs, outputs })
}

fn counts_of(pool: &Value) -> Option<PoolCounts> {
    Some(PoolCounts {
        brawn: pool.get("brawn")?.as_i64()?,
        finesse: pool.get("finesse")?.as_i64()?,
        vision: pool.get("vision")?.as_i64()?,
        insight: pool.get("insight")?.as_i64()?,
    })
}

#[derive(Clone, Debug)]
pub struct SourceHit {
    pub id: String,
    pub path: String,
    pub symbol: String,
    pub identity: String,
    pub index: i64,
    pub stale: bool,
}

fn sources(s: &Studio, k: &Kit, proc: &Value) -> El {
    let mut page = col()
        .w_full()
        .gap(8.0)
        .key("engine-sources")
        .child(shell::kicker(k, "Inputs"))
        .child(shell::prose(
            k,
            &join_names(proc.get("inputs"), "name", "No inputs."),
        ))
        .child(shell::kicker(k, "Captures it reads"))
        .child(shell::prose(k, &reads_line(proc)))
        .child(shell::kicker(k, "Resources and tracks"))
        .child(shell::prose(k, &stores_line(proc)))
        .child(shell::prose(
            k,
            "A value named here is listed under Values, with this procedure beside it.",
        ))
        .child(shell::kicker(k, "Source"))
        .child(press(
            k,
            "Read source",
            "engine-source-read",
            false,
            read_source,
        ));
    if let Some(hit) = &s.source_hit {
        if hit.id == pid(proc) {
            page = page
                .child(shell::prose(k, &hit.id).key(format!("engine-source-id-{}", hit.id)))
                .child(shell::prose(k, &hit.path).key("engine-source-path"))
                .child(
                    shell::prose(k, &hit.symbol)
                        .key(format!("engine-source-symbol-{}", hit.symbol)),
                );
            if !hit.identity.is_empty() {
                page = page.child(
                    shell::prose(k, &format!("Step {}.", hit.index + 1))
                        .key(format!("engine-source-at-{}", hit.index)),
                );
            }
            page = if hit.stale {
                page.child(
                    shell::prose(k, "Stale. The recorded symbol still names the rule.")
                        .key("engine-source-stale"),
                )
            } else {
                page.child(shell::prose(k, "The recorded hash matches.").key("engine-source-fresh"))
            };
        }
    }
    page
}

fn read_source(s: &mut Studio) {
    let Some(procedure) = current_id(s) else {
        return;
    };
    let held = s.source_hit.clone().filter(|hit| hit.id == procedure);
    let mut payload = json!({
        "command": "source",
        "procedure": procedure,
        "document": s.mechanic("procedures").unwrap_or(json!({})),
        "mechanics": {"reactions_per_round": s.mechanic("reactions_per_round").unwrap_or(json!(null))},
    });
    if let Some(hit) = &held {
        if !hit.identity.is_empty() {
            payload["step"] = json!(hit.identity);
        }
    }
    let body = enedi_core::source::resolve_source(
        payload.get("document").unwrap_or(&json!({})),
        &procedure,
        payload.get("mechanics").unwrap_or(&json!({})),
        payload.get("step").and_then(Value::as_str),
    );
    if body.get("error").is_some() {
        note("This procedure has no source.");
        return;
    }
    let path = body.get("path").and_then(Value::as_str).unwrap_or("");
    if path.starts_with('/') || path.contains("Users") {
        note("A source path has to stay relative.");
        return;
    }
    let mut identity = held
        .as_ref()
        .map(|hit| hit.identity.clone())
        .unwrap_or_default();
    let mut index = held.as_ref().map(|hit| hit.index).unwrap_or(0);
    if identity.is_empty() {
        if let Some(row) = body
            .get("steps")
            .and_then(Value::as_array)
            .and_then(|rows| {
                rows.iter()
                    .find(|row| row.get("resource").and_then(Value::as_str) == Some("reaction"))
            })
        {
            identity = row
                .get("identity")
                .and_then(Value::as_str)
                .unwrap_or("")
                .to_string();
            index = row.get("index").and_then(Value::as_i64).unwrap_or(0);
        }
    } else if let Some(step) = body.get("step").filter(|step| !step.is_null()) {
        if let Some(kept) = step.get("identity").and_then(Value::as_str) {
            identity = kept.to_string();
        }
        index = step.get("index").and_then(Value::as_i64).unwrap_or(index);
    }
    s.source_hit = Some(SourceHit {
        id: body
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or(&procedure)
            .to_string(),
        path: path.to_string(),
        symbol: body
            .get("symbol")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string(),
        identity,
        index,
        stale: body.get("stale").and_then(Value::as_bool).unwrap_or(false),
    });
}

fn remove_selected(s: &mut Studio) {
    snapshot(s);
    let Some(open) = current_id(s) else {
        return;
    };
    let Some(at) = s
        .drafts
        .get(STEP)
        .and_then(|edit| edit.text.parse::<usize>().ok())
    else {
        return;
    };
    let mut doc = document_map(s);
    let Some(steps) = doc
        .get_mut("procedures")
        .and_then(Value::as_array_mut)
        .and_then(|rows| {
            rows.iter_mut()
                .find(|row| row.get("id").and_then(Value::as_str) == Some(open.as_str()))
        })
        .and_then(|proc| proc.get_mut("steps"))
        .and_then(Value::as_array_mut)
    else {
        return;
    };
    if at < steps.len() {
        steps.remove(at);
    }
    save_document(s, doc);
    remember(s, STEP, "");
}

fn move_selected(s: &mut Studio, delta: isize) {
    snapshot(s);
    let Some(open) = current_id(s) else {
        return;
    };
    let Some(at) = s
        .drafts
        .get(STEP)
        .and_then(|edit| edit.text.parse::<usize>().ok())
    else {
        return;
    };
    let next = at as isize + delta;
    if next < 0 {
        return;
    }
    let mut doc = document_map(s);
    let Some(rows) = doc.get_mut("procedures").and_then(Value::as_array_mut) else {
        return;
    };
    let Some(proc) = rows
        .iter_mut()
        .find(|row| row.get("id").and_then(Value::as_str) == Some(open.as_str()))
    else {
        return;
    };
    let Some(steps) = proc.get_mut("steps").and_then(Value::as_array_mut) else {
        return;
    };
    let next = next as usize;
    if at >= steps.len() || next >= steps.len() {
        return;
    }
    steps.swap(at, next);
    save_document(s, doc);
    remember(s, STEP, &next.to_string());
}

fn press(
    k: &Kit,
    label: &str,
    key: impl Into<String>,
    selected: bool,
    on_press: impl Fn(&mut Studio) + 'static,
) -> El {
    Button::new(label)
        .variant(if selected {
            ButtonVariant::Submit
        } else {
            ButtonVariant::Outline
        })
        .on_press(on_press)
        .build(k)
        .key(key.into())
        .press_on_return()
}

/// The procedures of the open ruleset, in document order.
pub fn rows(s: &Studio) -> Vec<Value> {
    procedures(s)
}

pub fn label_text(row: &Value) -> String {
    label_of(row)
}

pub fn when_text(row: &Value) -> String {
    when_line(row)
}

pub(crate) fn procedures(s: &Studio) -> Vec<Value> {
    let written = s
        .mechanic("procedures")
        .and_then(|doc| doc.get("procedures")?.as_array().cloned())
        .unwrap_or_default();
    let mut rows = Vec::new();
    let mut seen = std::collections::BTreeSet::new();
    for row in written {
        let Some(id) = row
            .get("id")
            .and_then(Value::as_str)
            .filter(|id| !id.is_empty())
        else {
            continue;
        };
        if seen.insert(id.to_string()) {
            rows.push(row);
        }
    }
    rows
}

fn pid(row: &Value) -> String {
    row.get("id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string()
}

fn label_of(row: &Value) -> String {
    row.get("label")
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        .unwrap_or(&pid(row))
        .to_string()
}

// Each destination owns its scroll offset. A deep link from Connections
// must leave the selected procedure's name and first steps reachable.
pub(crate) fn scroll_key(s: &Studio) -> String {
    format!(
        "engine-scroll-{}-{}-{}",
        s.book.as_deref().unwrap_or(""),
        open_id(s),
        tab(s)
    )
}

fn open_id(s: &Studio) -> String {
    s.drafts
        .get(OPEN)
        .map(|edit| edit.text.clone())
        .unwrap_or_default()
}

fn tab(s: &Studio) -> &'static str {
    match s.drafts.get(TAB).map(|edit| edit.text.as_str()) {
        Some("write") | Some("details") => "write",
        Some("connections") | Some("sources") => "connections",
        Some("authority") | Some("effects") | Some("automation") => "authority",
        Some("timing") => "timing",
        Some("preview") | Some("runner") => "preview",
        _ => "steps",
    }
}

fn remember(s: &mut Studio, key: &str, value: &str) {
    s.draft_mut(key).text = value.to_string();
}

/// Opens one procedure, remembering its group so Back returns to the list it came from.
pub fn open_procedure(s: &mut Studio, id: &str) {
    note_open(s, id);
}

fn note_open(s: &mut Studio, id: &str) {
    let group = procedures(s)
        .iter()
        .find(|row| pid(row) == id)
        .and_then(|row| row.get("group").and_then(Value::as_str))
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_string);
    remember(s, PANE, "procedures");
    if let Some(group) = group {
        remember(s, GROUP, &group);
    }
    remember(s, OPEN, id);
    let label = procedures(s)
        .iter()
        .find(|p| pid(p) == id)
        .map(label_of)
        .unwrap_or_default();
    remember(s, "@engine.label", &label);
    let wording = procedures(s)
        .iter()
        .find(|row| pid(row) == id)
        .and_then(|row| row.get("when").and_then(Value::as_str))
        .unwrap_or("")
        .to_string();
    remember(s, "@engine.when", &wording);
    remember(s, TAB, "steps");
    let has_steps = procedures(s)
        .iter()
        .find(|row| pid(row) == id)
        .and_then(|row| row.get("steps").and_then(Value::as_array))
        .is_some_and(|steps| !steps.is_empty());
    remember(s, STEP, if has_steps { "0" } else { "" });
    s.inspector.set_open(true);
}

fn current_id(s: &Studio) -> Option<String> {
    let id = open_id(s);
    procedures(s).iter().any(|row| pid(row) == id).then_some(id)
}

fn when_line(proc: &Value) -> String {
    if let Some(when) = proc
        .get("when")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|t| !t.is_empty())
    {
        return when.to_string();
    }
    if let Some(available) = proc.get("available") {
        return available_line(available);
    }
    let cost = cost_line(proc);
    if cost != "None" {
        return format!("Spends {cost} when it runs.");
    }
    "When it is called.".into()
}

fn who_line(proc: &Value) -> String {
    proc.get("actor")
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        .map(|actor| pretty(actor))
        .unwrap_or_else(|| "Whoever starts it.".into())
}

fn cost_line(proc: &Value) -> String {
    let Some(costs) = proc.get("cost").and_then(Value::as_array) else {
        return "None".into();
    };
    if costs.is_empty() {
        return "None".into();
    }
    costs
        .iter()
        .map(|cost| {
            let amount = cost.get("amount").and_then(Value::as_i64).unwrap_or(1);
            let resource = cost
                .get("resource")
                .and_then(Value::as_str)
                .unwrap_or("resource");
            format!("{amount} {resource}")
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn available_line(node: &Value) -> String {
    if let Some(text) = node.as_str() {
        return text.to_string();
    }
    if let Some(id) = node
        .get("after")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty())
    {
        return format!("After {id} has finished.");
    }
    if let Some(fact) = node.get("fact").and_then(Value::as_str) {
        return format!("When {fact} holds.");
    }
    if node.get("not").is_some() {
        return "When its condition is clear.".into();
    }
    "When the procedure says it is available.".into()
}

pub(crate) fn step_sentence(step: &Value) -> String {
    let op = step.get("op").and_then(Value::as_str).unwrap_or("step");
    let named = step
        .get("as")
        .or_else(|| step.get("name"))
        .and_then(Value::as_str)
        .unwrap_or("");
    match op {
        "roll" => {
            let count = value_brief(step.get("count"));
            let sides = step.get("sides").and_then(Value::as_i64).unwrap_or(0);
            let tail = if named.is_empty() {
                String::new()
            } else {
                format!(", kept as {named}")
            };
            let dc = step
                .get("against")
                .map(|v| format!(" against {}", value_brief(Some(v))))
                .unwrap_or_default();
            let extra = if let Some(n) = step["again"].as_i64() {
                format!(", roll again on {n}+")
            } else if step["explode"] == true {
                ", roll again on the highest face".into()
            } else {
                String::new()
            };
            let scored = match step["mode"].as_str() {
                Some("highest") => ", highest face",
                Some("lowest") => ", lowest face",
                Some("successes") => ", count successes",
                Some("pool") => ", dice pool",
                _ => "",
            };
            let kept = match (step["keep"].as_str(), step["keep_n"].as_i64()) {
                (Some("highest"), Some(n)) => format!(", keep highest {n}"),
                (Some("lowest"), Some(n)) => format!(", keep lowest {n}"),
                (Some("highest"), None) => ", keep highest".into(),
                (Some("lowest"), None) => ", keep lowest".into(),
                _ => String::new(),
            };
            format!("Roll {count}d{sides}{dc}{scored}{kept}{extra}{tail}")
        }
        "set" => format!(
            "Set {}",
            step.get("name")
                .and_then(Value::as_str)
                .unwrap_or("a value")
        ),
        "call" => format!(
            "Call {}",
            step.get("procedure")
                .and_then(Value::as_str)
                .unwrap_or("a procedure")
        ),
        "wait" => match step.get("kind").and_then(Value::as_str) {
            Some("before") => "Play before this step or pass".into(),
            Some("after") => "Play after this step or pass".into(),
            Some("reaction") if step.get("optional") == Some(&json!(false)) => {
                "Play a reaction".into()
            }
            Some("reaction") => "Play a reaction or pass".into(),
            Some(kind) => format!("Wait for a {kind}"),
            None => "Wait for a reply".into(),
        },
        "choice" if step["participant"] == "gm" => format!(
            "GM ruling · {}",
            step["prompt"].as_str().unwrap_or("Difficulty")
        ),
        "choice" => step["prompt"]
            .as_str()
            .unwrap_or("Offer a choice")
            .to_owned(),
        "branch" if step["label"].is_string() => {
            step["label"].as_str().unwrap_or_default().to_owned()
        }
        "branch" if step["when"]["ref"] == "success" => "Route success and failure".into(),
        "branch" => "Branch on a result already held".into(),
        "compare" => {
            if named.is_empty() {
                "Compare two values".into()
            } else {
                format!("Compare two values, kept as {named}")
            }
        }
        "adjust" => format!(
            "Adjust {}{}",
            if step["target"] == "other" {
                "another character’s "
            } else {
                ""
            },
            step.get("resource")
                .and_then(Value::as_str)
                .unwrap_or("a resource")
        ),
        "reroll" => format!(
            "Reroll {}",
            step.get("roll")
                .and_then(Value::as_str)
                .unwrap_or("the roll")
        ),
        "condition" => format!(
            "Apply {}",
            step.get("id")
                .and_then(Value::as_str)
                .unwrap_or("a condition")
        ),
        "emit" if step["event"] == "learn" => format!(
            "Teach the actor {}",
            step["payload"]["fact"].as_str().unwrap_or("a fact")
        ),
        "emit" => format!(
            "Publish {}",
            step.get("event")
                .and_then(Value::as_str)
                .unwrap_or("an event")
        ),
        "read" => format!(
            "Read {}",
            step.get("roll")
                .and_then(Value::as_str)
                .unwrap_or("a result")
        ),
        "commit" => "Commit what this procedure has staged".into(),
        "cancel" => "Cancel and refund the named group".into(),
        "repeat" => "Repeat a bound number of times".into(),
        "target" => format!(
            "Choose {}",
            step.get("who")
                .and_then(Value::as_str)
                .unwrap_or("a target")
        ),
        "note" => step
            .get("text")
            .and_then(Value::as_str)
            .unwrap_or("Reference")
            .to_string(),
        "end" => "End the procedure".into(),
        "advance" => format!(
            "Advance {}",
            step.get("track")
                .and_then(Value::as_str)
                .unwrap_or("a track")
        ),
        "place" if step["new"] == true => "Make a new card".into(),
        "place" => "Place a card".into(),
        "amend" => "Change a card".into(),
        "pool" => "Roll the character’s own dice".into(),
        "face" if step["new"] == true => "Add a blank die".into(),
        "face" if step["clear"] == true => "Rub the chosen face blank".into(),
        "face" => format!(
            "Add {} to a die face",
            step["attribute"].as_str().unwrap_or("a mark")
        ),
        "draw" => "Draw cards".into(),
        "shuffle" => "Shuffle a zone".into(),
        "move" => "Move a card".into(),
        "reveal" => "Reveal a card".into(),
        "search" => "Search a zone".into(),
        "exchange" => "Exchange two cards".into(),
        "exhaust" => "Exhaust a card".into(),
        "ready" => "Ready a card".into(),
        "token_draw" => "Draw a token".into(),
        "token_transfer" => "Transfer a token".into(),
        "token_face" => "Turn a token".into(),
        "token_return" => "Return a token".into(),
        "effect" => "Keep an effect for later procedures".into(),
        "unlock" => "Unlock an ability".into(),
        "board" => match step["do"].as_str().unwrap_or("") {
            "crossing" => "Open or close a crossing".into(),
            "put" => "Put a piece on a board".into(),
            "take" => "Take pieces off a board".into(),
            "become" => "Turn a piece into another kind".into(),
            "push" => "Push a piece on a board".into(),
            "jump" => "Jump over a piece on a board".into(),
            "lay" => "Lay a tile on a board".into(),
            "turn" => "Turn a tile on a board".into(),
            "shift" => "Move a tile on a board".into(),
            "lift" => "Take a tile off a board".into(),
            "reveal" => "Turn a tile face up".into(),
            "show" => "Show where a hidden piece is".into(),
            "conceal" => "Hide a piece".into(),
            "expose" => "Bring a piece out of hiding".into(),
            "seek" => "Look for hidden pieces".into(),
            "aim" => "Aim at a piece".into(),
            "sweep" => "Hit everything in an area".into(),
            "face" => "Turn a piece to face another way".into(),
            "drive" => "Send a piece a set way".into(),
            _ => "Move a piece on a board".into(),
        },
        "seat" => match step["do"].as_str().unwrap_or("") {
            "out" => "Leave the game".into(),
            "back" => "Come back into the game".into(),
            "team" => "Join a team".into(),
            "role" => "Get a role".into(),
            "show" => "Show a role to the table".into(),
            "give" => "Hand over a character".into(),
            "take" => "Play another character as well".into(),
            _ => "Give a character back".into(),
        },
        "unseal" | "each_answer" => wave3::joint::sentence(step).unwrap_or_default(),
        "trick" => "Play a card to a trick".into(),
        "shift" => "Move a card between columns".into(),
        "register" => "Check a list a player built".into(),
        "draft" => "Draft cards from packs".into(),
        "refill" => "Fill an offer again".into(),
        "perform" => "Use a part of each card".into(),
        "slide" => "Move cards along a line".into(),
        "pull" => "Draw with bonus cards".into(),
        "prove" => "Prove nobody can beat these cards".into(),
        "send" => "Send cards to a pile".into(),
        "attach" => "Put a card with another in play".into(),
        "climb" if step["pass"] == true => "Pass in a climb".into(),
        "climb" => "Play cards in a climb".into(),
        "lay" => "Lay cards down in a group".into(),
        "turn" => match step["do"].as_str().unwrap_or("") {
            "skip" => "Miss the next turn".into(),
            "more" => "Get more actions of a kind".into(),
            "choose_phase" => "Choose a phase to play".into(),
            "first" => "Go first the next time round".into(),
            "done" => "End this turn with the action".into(),
            "end_phase" => "End the phase after this turn".into(),
            "end_round" => "End the round after this turn".into(),
            _ => "Give another turn".into(),
        },
        "gather" => "Find some characters, cards or dice".into(),
        "select" => match step["prompt"].as_str().filter(|words| !words.is_empty()) {
            Some(words) => format!("Pick: {words}"),
            None => "Ask a player to pick".into(),
        },
        "recheck" => "Check a pick again".into(),
        "contest" => "Several characters roll against each other".into(),
        "grade" => "Turn a number into a result".into(),
        "spin" => "Turn a spinner".into(),
        "respond" => match step["label"].as_str().filter(|words| !words.is_empty()) {
            Some(words) => format!("Let others answer: {words}"),
            None => "Let others answer before it happens".into(),
        },
        "affect" => match step["do"].as_str().unwrap_or("") {
            "make" => "Change how much of it there is".into(),
            "counter" => "Stop all of what this answers".into(),
            "redirect" => "Turn what this answers on somebody else".into(),
            _ => "Stop some of what this answers".into(),
        },
        "pay" => "Pay a price, one way or another".into(),
        "pot" => match step["do"].as_str().unwrap_or("") {
            "take_back" => "Take a share back out of a pot".into(),
            "return" => "Give a pot back to everyone".into(),
            "lock" => "Lock a pot".into(),
            "settle" => "Settle a pot".into(),
            _ => "Put something into a pot".into(),
        },
        other => pretty(other),
    }
}

fn value_brief(node: Option<&Value>) -> String {
    let Some(node) = node else {
        return "1".into();
    };
    if let Some(n) = node.get("lit").and_then(Value::as_i64) {
        return n.to_string();
    }
    if let Some(name) = node.get("ref").and_then(Value::as_str) {
        return name.trim_start_matches("input.").to_string();
    }
    if node.as_i64().is_some() {
        return node.to_string();
    }
    "a count".into()
}

fn join_names(node: Option<&Value>, field: &str, empty: &str) -> String {
    let Some(rows) = node.and_then(Value::as_array) else {
        return empty.into();
    };
    let names: Vec<String> = rows
        .iter()
        .filter_map(|row| row.get(field).and_then(Value::as_str))
        .filter(|name| !name.is_empty())
        .map(|name| name.to_string())
        .collect();
    if names.is_empty() {
        empty.into()
    } else {
        names.join("  ·  ")
    }
}

fn reads_line(proc: &Value) -> String {
    let Some(rows) = proc.get("reads").and_then(Value::as_array) else {
        return "It reads only what its own steps capture.".into();
    };
    if rows.is_empty() {
        return "It reads only what its own steps capture.".into();
    }
    rows.iter()
        .filter_map(|row| {
            let name = row.get("name").and_then(Value::as_str)?;
            let scope = row
                .get("scope")
                .and_then(Value::as_str)
                .unwrap_or("procedure");
            Some(format!("{name} ({scope})"))
        })
        .collect::<Vec<_>>()
        .join("  ·  ")
}

fn stores_line(proc: &Value) -> String {
    let mut names = Vec::new();
    if let Some(costs) = proc.get("cost").and_then(Value::as_array) {
        for cost in costs {
            if let Some(resource) = cost.get("resource").and_then(Value::as_str) {
                push_unique(&mut names, resource);
            }
        }
    }
    if let Some(list) = proc.get("steps").and_then(Value::as_array) {
        walk_steps(list, &mut |step| {
            for key in ["resource", "track"] {
                if let Some(name) = step.get(key).and_then(Value::as_str) {
                    push_unique(&mut names, name);
                }
            }
        });
    }
    if names.is_empty() {
        "None named.".into()
    } else {
        names.join("  ·  ")
    }
}

fn calls_of(proc: &Value) -> Vec<String> {
    let mut ids = Vec::new();
    if let Some(list) = proc.get("steps").and_then(Value::as_array) {
        walk_steps(list, &mut |step| {
            if !matches!(
                step.get("op").and_then(Value::as_str),
                Some("call") | Some("wait")
            ) {
                return;
            }
            if let Some(id) = step.get("procedure").and_then(Value::as_str) {
                push_unique(&mut ids, id);
            }
        });
    }
    ids
}

fn walk_steps(steps: &[Value], visit: &mut impl FnMut(&Value)) {
    for step in steps {
        visit(step);
        for key in ["steps", "then", "else"] {
            if let Some(nested) = step.get(key).and_then(Value::as_array) {
                walk_steps(nested, visit);
            }
        }
    }
}

fn push_unique(names: &mut Vec<String>, name: &str) {
    if !name.is_empty() && !names.iter().any(|have| have == name) {
        names.push(name.to_string());
    }
}

fn reads_sheet(proc: &Value) -> bool {
    fn step(value: &Value) -> bool {
        let resource = value.get("resource").and_then(Value::as_str).unwrap_or("");
        if matches!(resource, "brawn" | "finesse" | "vision" | "insight") {
            return true;
        }
        ["steps", "then", "else"].iter().any(|key| {
            value
                .get(*key)
                .and_then(Value::as_array)
                .is_some_and(|rows| rows.iter().any(step))
        })
    }
    proc.get("steps")
        .and_then(Value::as_array)
        .is_some_and(|rows| rows.iter().any(step))
}

fn value_ref_input(row: &Value, key: &str) -> bool {
    row["inputs"].as_array().is_some_and(|inputs| {
        // A chosen source is a typed reference, so `value_ref` already finds it.
        inputs.iter().any(|slot| {
            slot["type"] == "number" && slot["name"] == key && slot.get("source").is_none()
        })
    })
}

fn reads_setting(row: &Value, key: &str) -> bool {
    value_ref(row, key)
        || value_ref_input(row, key)
        || (key == "reactions_per_round" && uses_reaction(row))
}

/// Any string in the step that is exactly this id, including a resource or a track.
fn mentions(value: &Value, key: &str) -> bool {
    match value {
        Value::String(text) => text == key,
        Value::Array(rows) => rows.iter().any(|row| mentions(row, key)),
        Value::Object(map) => map.values().any(|row| mentions(row, key)),
        _ => false,
    }
}

/// A typed `value.<id>` reference. A label that happens to contain the name is not a read.
fn value_ref(value: &Value, key: &str) -> bool {
    let wanted = format!("value.{key}");
    match value {
        Value::Object(map) => {
            map.get("ref").and_then(Value::as_str) == Some(wanted.as_str())
                || map.values().any(|child| value_ref(child, key))
        }
        Value::Array(rows) => rows.iter().any(|child| value_ref(child, key)),
        _ => false,
    }
}

/// The built-in reaction allowance is stored as the reaction resource.
fn uses_reaction(value: &Value) -> bool {
    match value {
        Value::Object(map) => {
            map.get("resource").and_then(Value::as_str) == Some("reaction")
                || map.get("track").and_then(Value::as_str) == Some("reaction")
                || map.values().any(uses_reaction)
        }
        Value::Array(rows) => rows.iter().any(uses_reaction),
        _ => false,
    }
}

fn pretty(text: &str) -> String {
    let spaced = text.replace(['_', '-'], " ");
    let mut chars = spaced.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

fn document_map(s: &Studio) -> serde_json::Map<String, Value> {
    s.mechanic("procedures")
        .and_then(|value| value.as_object().cloned())
        .unwrap_or_else(|| {
            json!({"version": 1, "binding_version": 2, "revision": "1", "procedures": []})
                .as_object()
                .cloned()
                .unwrap_or_default()
        })
}

fn save_document(s: &mut Studio, mut doc: serde_json::Map<String, Value>) {
    // An explicit Engine edit owns this revision. Recompiling the source Book
    // on save must not discard the edits.
    if doc
        .get("revision")
        .and_then(Value::as_str)
        .is_some_and(|v| v.starts_with("book-plan"))
    {
        doc.insert("revision".into(), json!("studio-1"));
    }
    author::apply_sheet(s, &mut doc);
    s.set_mechanic("procedures", Value::Object(doc));
    // Editing the document is the explicit submission. Keep and Clear stay
    // until the author chooses them.
    if s.open_book_doc()
        .is_some_and(|book| book.procedures_intent != "clear")
    {
        s.set_procedures_intent("replace");
    }
}

fn origin_label(origin: &str) -> &'static str {
    match origin {
        "authored" => "Authored",
        "book" => "Compiled from the book",
        "generated" => "Generated preview",
        _ => "No stored document",
    }
}

fn intent_sentence(intent: &str) -> &'static str {
    match intent {
        "replace" => "Save will store this procedure document.",
        "clear" => "Save will remove the stored procedure document. A copy is kept.",
        _ => "Save will keep the stored procedure document.",
    }
}

fn document_intent(s: &Studio, k: &Kit) -> El {
    let origin = s
        .open_book_doc()
        .map(|book| book.procedures_origin.as_str())
        .unwrap_or("none");
    let revision = s
        .open_book_doc()
        .map(|book| book.procedures_revision.clone())
        .unwrap_or_default();
    let intent = s
        .open_book_doc()
        .map(|book| book.procedures_intent.as_str())
        .unwrap_or("");
    let mut block = col()
        .w_full()
        .gap(6.0)
        .key("procedures-document")
        .child(shell::kicker(k, "Document"))
        .child(shell::prose(k, origin_label(origin)).key("procedures-origin"));
    if !revision.is_empty() {
        block = block
            .child(shell::kicker(k, "Revision"))
            .child(shell::prose(k, &revision).key("procedures-revision"));
    }
    block = block.child(shell::prose(k, intent_sentence(intent)));
    if s.book_editable() {
        block = block.child(
            row()
                .w_full()
                .gap(8.0)
                .flex_wrap()
                .child(press(
                    k,
                    "Keep",
                    "procedures-intent-keep",
                    false,
                    |studio| {
                        studio.set_procedures_intent("keep");
                    },
                ))
                .child(press(
                    k,
                    "Replace",
                    "procedures-intent-replace",
                    false,
                    |studio| {
                        studio.set_procedures_intent("replace");
                    },
                ))
                .child(press(
                    k,
                    "Clear",
                    "procedures-intent-clear",
                    false,
                    |studio| {
                        studio.set_procedures_intent("clear");
                    },
                )),
        );
    }
    block
}

pub(crate) fn add_procedure(s: &mut Studio) {
    let mut doc = document_map(s);
    let rows = doc.entry("procedures").or_insert_with(|| json!([]));
    let Some(list) = rows.as_array_mut() else {
        return;
    };
    let id = author::next_id(list, "procedure");
    list.push(json!({
        "id": id,
        "label": "Procedure",
        "player_action": true,
        "inputs": [{"name": "actor", "type": "entity"}],
        "outputs": [],
        "steps": []
    }));
    save_document(s, doc);
    note_open(s, &id);
}

pub(crate) fn add_check(s: &mut Studio) {
    let mut doc = document_map(s);
    let rows = doc.entry("procedures").or_insert_with(|| json!([]));
    let Some(list) = rows.as_array_mut() else {
        return;
    };
    let id = author::next_id(list, "check");
    list.push(json!({
        "id": id,
        "label": "Check", "player_action": true,
        "inputs": [{"name": "actor", "type": "entity"}],
        "outputs": [{"name": "success", "type": "boolean"}],
        "steps": [
            {"op": "roll", "as": "roll", "count": {"lit": 1}, "sides": 20, "against": {"lit": 14}, "source": "Character"},
            {"op": "set", "name": "success", "type": "boolean",
             "value": {"calc": "gte", "of": [{"read": "roll", "reading": "margin"}, {"lit": 0}]}}
        ]
    }));
    save_document(s, doc);
    note_open(s, &id);
}

fn duplicate_selected(s: &mut Studio) {
    let mut doc = document_map(s);
    let Some(current) = current_id(s) else {
        return;
    };
    let Some(rows) = doc
        .get("procedures")
        .and_then(|value| value.as_array())
        .cloned()
    else {
        return;
    };
    let Some(mut copy) = rows
        .into_iter()
        .find(|row| row.get("id").and_then(Value::as_str) == Some(current.as_str()))
    else {
        return;
    };
    let id = author::next_id(doc["procedures"].as_array().unwrap(), "copy");
    if let Some(object) = copy.as_object_mut() {
        object.insert("id".into(), json!(id));
        object.insert("label".into(), json!(format!("{current} copy")));
    }
    doc.get_mut("procedures")
        .and_then(Value::as_array_mut)
        .map(|list| list.push(copy));
    save_document(s, doc);
    note_open(s, &id);
}

const UNDO: &str = "@engine.step.undo";
const UNDO_AT: &str = "@engine.step.undo.at";

fn blank_roll(sides: i64) -> Value {
    json!({"op": "roll", "as": "roll", "count": {"lit": 1}, "sides": sides})
}

fn snapshot(s: &mut Studio) {
    if let Some(doc) = s.mechanic("procedures") {
        remember(s, UNDO, &doc.to_string());
    }
    let at = s
        .drafts
        .get(STEP)
        .map(|edit| edit.text.clone())
        .unwrap_or_default();
    remember(s, UNDO_AT, &at);
}

/// One outline gesture. The previous document and the selected step come back.
pub(crate) fn undo_outline(s: &mut Studio) {
    let Some(raw) = s.drafts.get(UNDO).map(|edit| edit.text.clone()) else {
        return;
    };
    let Ok(value) = serde_json::from_str::<Value>(&raw) else {
        return;
    };
    let Some(doc) = value.as_object().cloned() else {
        return;
    };
    let at = s
        .drafts
        .get(UNDO_AT)
        .map(|edit| edit.text.clone())
        .unwrap_or_default();
    s.drafts.remove(UNDO);
    save_document(s, doc);
    if !at.is_empty() {
        remember(s, STEP, &at);
    }
}

/// Insert a catalogue step above or below the selected step. No selection appends.
pub(crate) fn insert_step(s: &mut Studio, step: Value, below: bool) {
    snapshot(s);
    let mut doc = document_map(s);
    let Some(current) = current_id(s) else {
        return;
    };
    let Some(rows) = doc.get_mut("procedures").and_then(Value::as_array_mut) else {
        return;
    };
    let Some(proc) = rows
        .iter_mut()
        .find(|row| row.get("id").and_then(Value::as_str) == Some(current.as_str()))
    else {
        return;
    };
    let Some(steps) = proc
        .as_object_mut()
        .and_then(|object| object.get_mut("steps"))
        .and_then(Value::as_array_mut)
    else {
        return;
    };
    let selected = s
        .drafts
        .get(STEP)
        .and_then(|edit| edit.text.parse::<usize>().ok())
        .filter(|at| *at < steps.len());
    let index = match selected {
        Some(at) if below => at + 1,
        Some(at) => at,
        None => steps.len(),
    };
    let index = index.min(steps.len());
    steps.insert(index, step);
    save_document(s, doc);
    remember(s, STEP, &index.to_string());
}

pub(crate) fn copy_step(s: &mut Studio) {
    let Some(current) = current_id(s) else {
        return;
    };
    let doc = document_map(s);
    let Some(step) = doc
        .get("procedures")
        .and_then(Value::as_array)
        .and_then(|rows| {
            rows.iter()
                .find(|row| row.get("id").and_then(Value::as_str) == Some(current.as_str()))
        })
        .and_then(|proc| {
            let at = s
                .drafts
                .get(STEP)
                .and_then(|edit| edit.text.parse::<usize>().ok())?;
            proc.get("steps")
                .and_then(Value::as_array)
                .and_then(|steps| steps.get(at))
                .cloned()
        })
    else {
        return;
    };
    insert_step(s, step, true);
}

pub(crate) fn wrap_step(s: &mut Studio) {
    snapshot(s);
    let Some(current) = current_id(s) else {
        return;
    };
    let at = s
        .drafts
        .get(STEP)
        .and_then(|edit| edit.text.parse::<usize>().ok());
    let Some(at) = at else {
        return;
    };
    let mut doc = document_map(s);
    let Some(rows) = doc.get_mut("procedures").and_then(Value::as_array_mut) else {
        return;
    };
    let Some(proc) = rows
        .iter_mut()
        .find(|row| row.get("id").and_then(Value::as_str) == Some(current.as_str()))
    else {
        return;
    };
    let Some(steps) = proc
        .as_object_mut()
        .and_then(|object| object.get_mut("steps"))
        .and_then(Value::as_array_mut)
    else {
        return;
    };
    if at >= steps.len() {
        return;
    }
    let step = steps[at].clone();
    steps[at] = json!({
        "op": "branch",
        "when": {"lit": true, "type": "boolean"},
        "then": [step],
        "else": []
    });
    save_document(s, doc);
    remember(s, STEP, &at.to_string());
}

pub(crate) fn extract_step(s: &mut Studio) {
    snapshot(s);
    let Some(current) = current_id(s) else {
        return;
    };
    let at = s
        .drafts
        .get(STEP)
        .and_then(|edit| edit.text.parse::<usize>().ok());
    let Some(at) = at else {
        return;
    };
    let new_id = format!("{current}-part");
    let mut doc = document_map(s);
    let Some(rows) = doc.get_mut("procedures").and_then(Value::as_array_mut) else {
        return;
    };
    if rows
        .iter()
        .any(|row| row.get("id").and_then(Value::as_str) == Some(new_id.as_str()))
    {
        return;
    }
    let Some(index) = rows
        .iter()
        .position(|row| row.get("id").and_then(Value::as_str) == Some(current.as_str()))
    else {
        return;
    };
    let step = {
        let Some(steps) = rows[index].get_mut("steps").and_then(Value::as_array_mut) else {
            return;
        };
        if at >= steps.len() {
            return;
        }
        let step = steps[at].clone();
        steps[at] = json!({"op": "call", "procedure": new_id, "max_depth": 4});
        step
    };
    rows.push(json!({
        "id": new_id,
        "label": new_id,
        "steps": [step]
    }));
    save_document(s, doc);
    remember(s, STEP, &at.to_string());
}

fn add_step(s: &mut Studio, mut step: Value) {
    piles::name_pile_read(s, &mut step);
    snapshot(s);
    let mut doc = document_map(s);
    let Some(current) = current_id(s) else {
        return;
    };
    let Some(rows) = doc.get_mut("procedures").and_then(Value::as_array_mut) else {
        return;
    };
    if let Some(proc) = rows
        .iter_mut()
        .find(|row| row.get("id").and_then(Value::as_str) == Some(current.as_str()))
    {
        let steps = proc
            .as_object_mut()
            .and_then(|object| object.get_mut("steps"))
            .and_then(Value::as_array_mut);
        if let Some(steps) = steps {
            steps.push(step);
            remember(s, STEP, &(steps.len() - 1).to_string());
            remember(s, TAB, "steps");
            s.inspector.set_open(true);
        }
    }
    save_document(s, doc);
}

fn add_call(s: &mut Studio) {
    add_step(
        s,
        json!({"op": "call", "procedure": "", "inputs": {}, "max_depth": 4}),
    );
}

fn add_window(s: &mut Studio, kind: &str) {
    let prompt = match kind {
        "after" => "Play after this step or pass.",
        "reaction" => "Play a reaction or pass.",
        _ => "Play before this step or pass.",
    };
    add_step(
        s,
        json!({
            "op": "wait",
            "kind": kind,
            "procedure": "",
            "optional": true,
            "prompt": prompt
        }),
    );
}

fn named_seats(step: &Value) -> Vec<String> {
    step.get("participants")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .filter(|name| !name.is_empty())
        .map(str::to_string)
        .collect()
}

fn character_seats(s: &Studio) -> Vec<(String, String)> {
    s.open_book_doc()
        .map(|book| {
            book.characters
                .iter()
                .filter_map(|person| {
                    let id = person.get("id").and_then(Value::as_str)?.to_string();
                    if id.is_empty() {
                        return None;
                    }
                    let name = person
                        .get("name")
                        .and_then(Value::as_str)
                        .filter(|text| !text.is_empty())
                        .unwrap_or(&id)
                        .to_string();
                    Some((id, name))
                })
                .collect()
        })
        .unwrap_or_default()
}

fn write_choice_seats(s: &mut Studio, at: usize, seats: Vec<String>) {
    let mut doc = document_map(s);
    let Some(current) = current_id(s) else {
        return;
    };
    let Some(step) = doc
        .get_mut("procedures")
        .and_then(Value::as_array_mut)
        .and_then(|rows| {
            rows.iter_mut()
                .find(|row| row.get("id").and_then(Value::as_str) == Some(current.as_str()))
        })
        .and_then(|proc| proc.get_mut("steps"))
        .and_then(Value::as_array_mut)
        .and_then(|steps| steps.get_mut(at))
    else {
        return;
    };
    if seats.is_empty() {
        if let Some(object) = step.as_object_mut() {
            object.remove("participants");
        }
    } else {
        step["participants"] = json!(seats);
    }
    save_document(s, doc);
}

/// Name the seats that answer this choice. The buttons show character names.
pub(crate) fn choice_seats(s: &Studio, k: &Kit, at: usize, step: &Value) -> El {
    let people = character_seats(s);
    let chosen = named_seats(step);
    let mut body = col().w_full().gap(6.0).key("engine-choice-seats");
    body = body.child(shell::kicker(k, "Who answers"));
    if people.len() < 2 {
        return body.child(shell::prose(
            k,
            "Add two characters before this choice can name the seats that answer together.",
        ));
    }
    body = body.child(shell::prose(
        k,
        "Leave every name off for one player. Name two or more to wait until each of them answers.",
    ));
    let mut choices = row().w_full().gap(8.0).flex_wrap();
    for (id, name) in people {
        let on = chosen.iter().any(|seat| seat == &id);
        let pick = id.clone();
        let current = chosen.clone();
        choices = choices.child(press(
            k,
            &name,
            format!("engine-choice-seat-{id}"),
            on,
            move |studio| {
                let mut next = current.clone();
                if let Some(index) = next.iter().position(|seat| seat == &pick) {
                    next.remove(index);
                } else {
                    next.push(pick.clone());
                }
                write_choice_seats(studio, at, next);
            },
        ));
    }
    body = body.child(choices);
    if chosen.len() == 1 {
        body = body.child(shell::prose(
            k,
            "Name at least two seats, or leave this as one player's choice.",
        ));
    }
    if chosen.len() >= 2 {
        if let Some(proc) = procedures(s).into_iter().find(|row| pid(row) == open_id(s)) {
            let follows = proc["steps"]
                .as_array()
                .and_then(|steps| steps.get(at + 1))
                .is_some_and(|next| next["op"] == "branch" && next["when"]["ref"] == step["as"]);
            if follows {
                body = body.child(shell::prose(
                    k,
                    "A simultaneous choice continues after every seat answers. Remove the following branch, or leave this as one player's choice.",
                ));
            }
        }
    }
    body
}

fn edit_selected(s: &mut Studio, edit: impl FnOnce(&mut serde_json::Map<String, Value>)) {
    let Some(current) = current_id(s) else { return };
    let Some(at) = s
        .drafts
        .get(STEP)
        .and_then(|row| row.text.parse::<usize>().ok())
    else {
        return;
    };
    let mut doc = document_map(s);
    let Some(step) = doc
        .get_mut("procedures")
        .and_then(Value::as_array_mut)
        .and_then(|rows| {
            rows.iter_mut()
                .find(|row| row.get("id").and_then(Value::as_str) == Some(current.as_str()))
        })
        .and_then(|proc| proc.get_mut("steps"))
        .and_then(Value::as_array_mut)
        .and_then(|steps| steps.get_mut(at))
    else {
        return;
    };
    let Some(object) = step.as_object_mut() else {
        return;
    };
    edit(object);
    save_document(s, doc);
}

fn push_nested(s: &mut Studio, side: &'static str) {
    edit_selected(s, move |object| {
        let list = object.entry(side).or_insert_with(|| json!([]));
        if let Some(rows) = list.as_array_mut() {
            rows.push(json!({"op": "set", "name": "held", "type": "number", "value": {"lit": 1}}));
        }
    });
}

fn choice_row(
    k: &Kit,
    choices: &[(String, String)],
    prefix: &str,
    current: &str,
    write: impl Fn(&mut serde_json::Map<String, Value>, &str) + Clone + 'static,
) -> El {
    let mut line = row().w_full().gap(6.0).flex_wrap();
    for (id, label) in choices {
        let on = current == id;
        let pick = id.clone();
        let write = write.clone();
        line = line.child(press(
            k,
            label,
            format!("{prefix}-{id}"),
            on,
            move |studio| {
                let pick = pick.clone();
                let write = write.clone();
                edit_selected(studio, move |object| write(object, &pick));
            },
        ));
    }
    line
}

fn step_controls(s: &Studio, k: &Kit, at: usize, step: &Value) -> El {
    let op = step.get("op").and_then(Value::as_str).unwrap_or("step");
    let mut panel = col().w_full().gap(6.0).key(format!("engine-bound-{op}"));
    if !s.book_editable() {
        return panel;
    }
    match op {
        "call" => panel = panel.child(call_controls(s, k, step)),
        "wait" => panel = panel.child(window_controls(s, k, step)),
        "branch" => {
            panel = panel
                .child(press(
                    k,
                    "Add to then",
                    "engine-branch-add-then",
                    false,
                    |studio| push_nested(studio, "then"),
                ))
                .child(press(
                    k,
                    "Add to else",
                    "engine-branch-add-else",
                    false,
                    |studio| push_nested(studio, "else"),
                ));
        }
        "repeat" => {
            panel = panel.child(crate::pickers::text_line(
                k,
                s,
                "@engine.repeat.max",
                "Times",
                |studio, value| {
                    let Ok(max) = value.trim().parse::<i64>() else {
                        return;
                    };
                    if (1..=32).contains(&max) {
                        edit_selected(studio, |object| {
                            object.insert("max".into(), json!(max));
                        });
                    }
                },
            ));
        }
        "choice" => {
            // A player who writes or picks from their own things answers alone.
            if step["ask"].is_null()
                && !matches!(step["type"].as_str(), Some("text" | "card" | "face"))
            {
                panel = panel.child(choice_seats(s, k, at, step));
            }
        }
        "commit" => {
            panel = panel.child(shell::prose(k, "Commit stores the changes made so far."));
        }
        "adjust" => {
            let resources = resource_choices(s);
            if resources.is_empty() {
                panel = panel.child(
                    shell::prose(k, "Add a resource before this step can name one.")
                        .key("engine-adjust-needs-resource"),
                );
            }
            let current = step.get("resource").and_then(Value::as_str).unwrap_or("");
            panel = panel.child(choice_row(
                k,
                &resources,
                "engine-adjust-resource",
                current,
                |object, id| {
                    object.insert("resource".into(), json!(id));
                },
            ));
            let amount = step
                .pointer("/amount/lit")
                .and_then(Value::as_i64)
                .unwrap_or(0);
            panel = panel.child(crate::pickers::number(
                k,
                s,
                "engine-adjust-amount",
                "Amount",
                amount,
                -12..=12,
                |studio, next| {
                    edit_selected(studio, move |object| {
                        object.insert("amount".into(), json!({"lit": next}));
                    });
                },
            ));
        }
        "compare" => {
            let values = compare_choices(s);
            if values.is_empty() {
                panel = panel.child(
                    shell::prose(
                        k,
                        "Nothing to compare yet. Add a number on the Tracks tab, or a card with a symbol on the Cards tab.",
                    )
                    .key("engine-compare-needs-value"),
                );
            }
            let left = compare_choice_id(step.get("left"));
            let right = compare_choice_id(step.get("right"));
            panel = panel
                .child(shell::kicker(k, "Left"))
                .child(compare_side_note(k, "left", &step["left"], &left, &values))
                .child(choice_row(
                    k,
                    &values,
                    "engine-compare-left",
                    &left,
                    |object, id| {
                        object.insert("left".into(), compare_ref(id));
                    },
                ))
                .child(shell::kicker(k, "Right"))
                .child(compare_side_note(
                    k,
                    "right",
                    &step["right"],
                    &right,
                    &values,
                ))
                .child(choice_row(
                    k,
                    &values,
                    "engine-compare-right",
                    &right,
                    |object, id| {
                        object.insert("right".into(), compare_ref(id));
                    },
                ));
        }
        "set" => {
            let name = step.get("name").and_then(Value::as_str).unwrap_or("");
            panel = panel.child(shell::prose(k, &format!("Keeps the result as {name}.")));
        }
        "draw" => {
            let zones = zone_choices(s);
            if zones.is_empty() {
                panel = panel.child(
                    shell::prose(k, "Add a zone before a draw can name one.")
                        .key("engine-draw-needs-zone"),
                );
            }
            let from = step.get("from").and_then(Value::as_str).unwrap_or("");
            let to = step.get("to").and_then(Value::as_str).unwrap_or("");
            panel = panel
                .child(shell::kicker(k, "From"))
                .child(choice_row(
                    k,
                    &zones,
                    "engine-draw-from",
                    from,
                    |object, id| {
                        object.insert("from".into(), json!(id));
                    },
                ))
                .child(shell::kicker(k, "To"))
                .child(choice_row(k, &zones, "engine-draw-to", to, |object, id| {
                    object.insert("to".into(), json!(id));
                }));
        }
        "move" => {
            let cards = engine_card_choices(s);
            let zones = zone_choices(s);
            if cards.is_empty() {
                panel = panel.child(
                    shell::prose(k, "Add a card in Engine values before a move can name one.")
                        .key("engine-move-needs-card"),
                );
            }
            if zones.is_empty() {
                panel = panel.child(
                    shell::prose(k, "Add a pile before a move can name one.")
                        .key("engine-move-needs-zone"),
                );
            }
            let card = step.get("card").and_then(Value::as_str).unwrap_or("");
            let from = step.get("from").and_then(Value::as_str).unwrap_or("");
            let to = step.get("to").and_then(Value::as_str).unwrap_or("");
            panel = panel
                .child(shell::kicker(k, "Card"))
                .child(choice_row(
                    k,
                    &cards,
                    "engine-move-card",
                    card,
                    |object, id| {
                        object.insert("card".into(), json!(id));
                    },
                ))
                .child(shell::kicker(k, "From"))
                .child(choice_row(
                    k,
                    &zones,
                    "engine-move-from",
                    from,
                    |object, id| {
                        object.insert("from".into(), json!(id));
                    },
                ))
                .child(shell::kicker(k, "To"))
                .child(choice_row(k, &zones, "engine-move-to", to, |object, id| {
                    object.insert("to".into(), json!(id));
                }));
        }
        _ => {}
    }
    panel
}

pub(crate) fn window_controls(s: &Studio, k: &Kit, step: &Value) -> El {
    let kind = step.get("kind").and_then(Value::as_str).unwrap_or("");
    let chosen = step.get("procedure").and_then(Value::as_str).unwrap_or("");
    let open = open_id(s);
    let others: Vec<Value> = procedures(s)
        .into_iter()
        .filter(|row| {
            let id = pid(row);
            !id.is_empty() && id != open
        })
        .collect();
    let mut body = col().w_full().gap(6.0).key("engine-window");
    body = body.child(shell::kicker(k, "When"));
    let mut when = row().w_full().gap(8.0).flex_wrap();
    for (id, label) in [
        ("before", "Before this step"),
        ("after", "After this step"),
        ("reaction", "Reaction"),
    ] {
        when = when.child(press(
            k,
            label,
            format!("engine-window-{id}"),
            kind == id,
            move |studio| {
                edit_selected(studio, move |object| {
                    object.insert("kind".into(), json!(id));
                    object.insert(
                        "prompt".into(),
                        json!(match id {
                            "after" => "Play after this step or pass.",
                            "reaction" => "Play a reaction or pass.",
                            _ => "Play before this step or pass.",
                        }),
                    );
                    object.insert("optional".into(), json!(true));
                });
            },
        ));
    }
    body = body.child(when);
    if kind == "reaction" {
        let optional = step.get("optional") != Some(&json!(false));
        body = body.child(press(
            k,
            if optional {
                "Can be passed"
            } else {
                "Must be played"
            },
            "engine-window-optional",
            optional,
            move |studio| {
                edit_selected(studio, move |object| {
                    let next = object.get("optional") == Some(&json!(false));
                    object.insert("optional".into(), json!(next));
                    object.insert(
                        "prompt".into(),
                        json!(if next {
                            "Play a reaction or pass."
                        } else {
                            "Play a reaction."
                        }),
                    );
                });
            },
        ));
    }
    if others.is_empty() {
        return body.child(shell::prose(
            k,
            "Add another procedure this window can play.",
        ));
    }
    body = body.child(shell::kicker(k, "Procedure"));
    let mut choices = row().w_full().gap(8.0).flex_wrap();
    for other in &others {
        let id = pid(other);
        let selected = chosen == id;
        let pick = id.clone();
        let label = label_of(other);
        choices = choices.child(press(
            k,
            &label,
            format!("engine-window-procedure-{id}"),
            selected,
            move |studio| {
                let pick = pick.clone();
                edit_selected(studio, move |object| {
                    object.insert("procedure".into(), json!(pick));
                    object.insert("optional".into(), json!(true));
                });
            },
        ));
    }
    body = body.child(choices);
    if chosen.is_empty() {
        return body.child(shell::prose(k, "Choose the procedure this window plays."));
    }
    let Some(helper) = others.iter().find(|row| pid(row) == chosen) else {
        return body.child(shell::prose(
            k,
            "Choose a procedure that is still on this ruleset.",
        ));
    };
    if helper
        .get("steps")
        .and_then(Value::as_array)
        .is_none_or(|steps| steps.is_empty())
    {
        body = body.child(shell::prose(k, "Choose a procedure that still has a step."));
    }
    body
}

fn call_controls(s: &Studio, k: &Kit, step: &Value) -> El {
    let chosen = step.get("procedure").and_then(Value::as_str).unwrap_or("");
    let open = open_id(s);
    let mut choices = row().w_full().gap(8.0).flex_wrap();
    for other in procedures(s) {
        let id = pid(&other);
        if id.is_empty() || id == open {
            continue;
        }
        let selected = chosen == id;
        let pick = id.clone();
        let label = label_of(&other);
        choices = choices.child(press(
            k,
            &label,
            format!("engine-call-{id}"),
            selected,
            move |studio| {
                let pick = pick.clone();
                edit_selected(studio, move |object| {
                    object.insert("procedure".into(), json!(pick));
                    if !object.get("inputs").is_some_and(Value::is_object) {
                        object.insert("inputs".into(), json!({}));
                    }
                });
            },
        ));
    }
    let mut panel = col()
        .w_full()
        .gap(6.0)
        .child(shell::kicker(k, "Procedure"))
        .child(choices);
    let Some(callee) = procedures(s).into_iter().find(|row| pid(row) == chosen) else {
        return panel.child(shell::prose(k, "Choose the procedure this step runs."));
    };
    let Some(inputs) = callee.get("inputs").and_then(Value::as_array) else {
        return panel;
    };
    let mapped = step.get("inputs").cloned().unwrap_or_else(|| json!({}));
    for spec in inputs {
        let Some(name) = spec.get("name").and_then(Value::as_str).map(str::to_string) else {
            continue;
        };
        if name.is_empty() {
            continue;
        }
        let on = mapped.get(&name).is_some();
        let key = name.clone();
        panel = panel.child(press(
            k,
            &format!("Map {name}"),
            format!("engine-map-{name}"),
            on,
            move |studio| {
                let key = key.clone();
                edit_selected(studio, move |object| {
                    let inputs = object.entry("inputs").or_insert_with(|| json!({}));
                    if let Some(map) = inputs.as_object_mut() {
                        map.insert(key, json!({"lit": 1}));
                    }
                });
            },
        ));
    }
    panel
}

fn insert_template(s: &mut Studio, template: &str) {
    match ask(&json!({"command": "template", "template": template})) {
        Ok(doc) => {
            if let Some(object) = doc.as_object().cloned() {
                save_document(s, object);
                if let Some(row) = procedures(s).into_iter().next() {
                    note_open(s, &pid(&row));
                }
            }
        }
        Err(error) => note(&error),
    }
}

pub fn try_it(s: &mut Studio, ruleset: &str, procedure: &str) {
    let result = match sample_procedure(s, ruleset, procedure) {
        Ok(body) => render_sample(&body),
        Err(error) => error,
    };
    s.keep_try_evidence(procedure, &result);
    note(&result);
}

/// Try the open procedure. Engine values and the character sheet are read now,
/// so a changed target changes this play.
pub fn sample_procedure(s: &Studio, ruleset: &str, procedure: &str) -> Result<Value, String> {
    let owned = journeys_page::dealt(s, prepared_document(s));
    let mut payload = if owned
        .get("procedures")
        .and_then(Value::as_array)
        .is_some_and(|rows| !rows.is_empty())
    {
        json!({
            "command": "sample",
            "ruleset": ruleset,
            "document": owned,
            "procedure": procedure,
            "seed": 1
        })
    } else {
        json!({"command": "sample", "ruleset": ruleset, "procedure": procedure, "seed": 1})
    };
    if let Some(actor) = s
        .drafts
        .get("@try.actor")
        .map(|edit| edit.text.clone())
        .filter(|text| !text.is_empty())
    {
        payload["actor"] = json!(actor);
        payload["seat"] = json!(actor);
    }
    if let Some(target) = s
        .drafts
        .get("@try.target")
        .map(|edit| edit.text.clone())
        .filter(|text| !text.is_empty())
    {
        payload["target"] = json!(target);
    }
    if let Some(row) = owned["procedures"]
        .as_array()
        .and_then(|rows| rows.iter().find(|p| pid(p) == procedure))
    {
        for step in row["steps"].as_array().into_iter().flatten() {
            if step["op"] != "roll" || step["count"]["lit"] != 1 {
                continue;
            }
            let Some(name) = step["as"].as_str() else {
                continue;
            };
            let key = preview_key(s, procedure, &format!("face-{name}"));
            if let Some(face) = preview_number(s, &key)
                .filter(|v| (1..=step["sides"].as_i64().unwrap_or(0)).contains(v))
            {
                payload["force"][name] = json!([face]);
            }
        }
        if let Some(option) = s.drafts.get(&preview_key(s, procedure, "choice")) {
            payload["player_option"] = json!(option.text);
        }
        if let Some(number) = preview_number(s, &preview_key(s, procedure, "gm")) {
            payload["gm_value"] = json!(number);
        }
    }
    ask(&payload)
}

/// A number from Engine values, stored where a procedure's `value.` reference can read it.
pub fn bind_number_value(s: &mut Studio, id: &str, amount: i64) {
    if id.is_empty() || id == "procedures" || family_setting(id) {
        return;
    }
    let mut doc = document_map(s);
    ensure_row(
        &mut doc,
        "values",
        json!({"id": id, "label": id, "type": "number", "initial": amount}),
    );
    save_document(s, doc);
}

/// Keep an existing procedure value's starting amount with the Engine number control.
pub fn sync_number_value(s: &mut Studio, id: &str, amount: i64) {
    if id.is_empty() || id == "procedures" || family_setting(id) {
        return;
    }
    let mut doc = document_map(s);
    let Some(values) = doc.get_mut("values").and_then(Value::as_array_mut) else {
        return;
    };
    let mut found = false;
    for row in values {
        if row.get("id").and_then(Value::as_str) == Some(id) {
            if let Some(map) = row.as_object_mut() {
                map.insert("initial".into(), json!(amount));
                found = true;
            }
        }
    }
    if found {
        save_document(s, doc);
    }
}

fn pile(s: &Studio, kind: &str) -> Vec<Value> {
    s.open_book_doc()
        .map(|book| {
            book.kit
                .table(kind)
                .iter()
                .map(|(id, row)| {
                    let name = row
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or(id.as_str());
                    json!({"id": id, "name": name})
                })
                .collect()
        })
        .unwrap_or_default()
}

fn ensure_zone(doc: &mut serde_json::Map<String, Value>, id: &str, initial: Vec<Value>) {
    let zones = doc.entry("zones").or_insert_with(|| json!([]));
    let Some(list) = zones.as_array_mut() else {
        return;
    };
    if let Some(zone) = list
        .iter_mut()
        .find(|zone| zone.get("id").and_then(Value::as_str) == Some(id))
    {
        let empty = zone
            .get("initial")
            .and_then(Value::as_array)
            .is_none_or(|rows| rows.is_empty());
        if empty && !initial.is_empty() {
            if let Some(object) = zone.as_object_mut() {
                object.insert("initial".into(), json!(initial));
            }
        }
    } else {
        list.push(json!({"id": id, "initial": initial}));
    }
}

fn compare_choices(s: &Studio) -> Vec<(String, String)> {
    let mut choices = number_value_choices(s);
    if let Some(cards) = s
        .mechanic("procedures")
        .and_then(|doc| doc.get("cards").and_then(Value::as_array).cloned())
    {
        for card in cards {
            let id = pid(&card);
            if id.is_empty() {
                continue;
            }
            let icons = card
                .get("icons")
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            if icons.is_empty() {
                choices.push((format!("card.{id}"), label_of(&card)));
            }
            for icon in icons.keys() {
                choices.push((
                    format!("card.{id}.{icon}"),
                    format!("{} · {}", label_of(&card), pretty(icon)),
                ));
            }
        }
    }
    let icons = card_icon_names(s);
    let zones = s.mechanic("procedures").map(|doc| doc["zones"].clone());
    let zones = zones
        .as_ref()
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    for (id, label) in zone_choices(s) {
        choices.push((format!("zone.{id}"), format!("{label} count")));
        // A target answers only with the symbols its pile opposes.
        let answers = zones
            .iter()
            .find(|zone| pid(zone) == id)
            .map(|zone| zone["opposed_icons"].clone())
            .unwrap_or_default();
        for icon in &icons {
            choices.push((
                format!("zone.{id}.{icon}"),
                format!("{label} · {}", pretty(icon)),
            ));
            if answers
                .as_array()
                .is_some_and(|rows| rows.iter().any(|row| row == icon.as_str()))
            {
                choices.push((
                    format!("aim.zone.{id}.{icon}"),
                    format!("Target {label} · {}", pretty(icon)),
                ));
            }
        }
    }
    choices
}

/// What a side holds when none of the choices below it is lit.
fn compare_side_note(
    k: &Kit,
    side: &str,
    node: &Value,
    chosen: &str,
    values: &[(String, String)],
) -> El {
    if values.iter().any(|(id, _)| id == chosen) {
        return col();
    }
    let text = if let Some(fixed) = node["lit"].as_i64() {
        format!("This side is the number {fixed}. Choose something below to use it instead.")
    } else if node["read"].is_string() {
        "This side is the roll above. Choose something below to use it instead.".into()
    } else if chosen.starts_with("aim.zone.") {
        "The target no longer answers with this symbol. Turn the symbol on under Opposed icons for that pile, or choose another below.".into()
    } else if chosen.is_empty() {
        "This side is worked out from other values. Choose something below to replace it.".into()
    } else {
        "This side names something that was removed. Choose another below.".into()
    };
    shell::prose(k, &text).key(format!("engine-compare-{side}-note"))
}

fn card_icon_names(s: &Studio) -> Vec<String> {
    let mut icons = Vec::new();
    if let Some(cards) = s
        .mechanic("procedures")
        .and_then(|doc| doc.get("cards").and_then(Value::as_array).cloned())
    {
        for card in cards {
            if let Some(map) = card.get("icons").and_then(Value::as_object) {
                for icon in map.keys() {
                    if !icons.iter().any(|have| have == icon) {
                        icons.push(icon.clone());
                    }
                }
            }
        }
    }
    icons
}

fn compare_choice_id(node: Option<&Value>) -> String {
    let Some(node) = node else {
        return String::new();
    };
    let refer = node.get("ref").and_then(Value::as_str).unwrap_or("");
    if refer.is_empty() {
        return String::new();
    }
    if let Some(id) = refer.strip_prefix("value.") {
        return id.to_string();
    }
    if let Some(icon) = node.get("at").and_then(|at| {
        at.get("lit")
            .and_then(Value::as_str)
            .or_else(|| at.as_str())
    }) {
        return format!("{refer}.{icon}");
    }
    refer.to_string()
}

fn compare_ref(id: &str) -> Value {
    if let Some(rest) = id.strip_prefix("card.") {
        if let Some((card, icon)) = rest.split_once('.') {
            return json!({"ref": format!("card.{card}"), "reading": "icons", "at": {"lit": icon}});
        }
        return json!({"ref": format!("card.{rest}"), "reading": "icons"});
    }
    if let Some(rest) = id.strip_prefix("aim.zone.") {
        if let Some((zone, icon)) = rest.split_once('.') {
            return json!({"ref": format!("aim.zone.{zone}"), "reading": "icons", "at": {"lit": icon}});
        }
        return json!({"ref": format!("aim.zone.{rest}"), "reading": "icons"});
    }
    if let Some(rest) = id.strip_prefix("zone.") {
        if let Some((zone, icon)) = rest.split_once('.') {
            return json!({"ref": format!("zone.{zone}"), "reading": "icons", "at": {"lit": icon}});
        }
        return json!({"ref": format!("zone.{rest}"), "reading": "count"});
    }
    if let Some(rest) = id.strip_prefix("value.") {
        return json!({"ref": format!("value.{rest}")});
    }
    json!({"ref": format!("value.{id}")})
}

fn add_hold(s: &mut Studio) {
    add_step(
        s,
        json!({
            "op": "set",
            "name": "ahead",
            "type": "boolean",
            "value": {"calc": "gt", "of": [{"ref": "margin"}, {"lit": 0}]}
        }),
    );
}

fn add_held_branch(s: &mut Studio) {
    add_step(
        s,
        json!({"op": "branch", "when": {"ref": "ahead"}, "then": [], "else": []}),
    );
}

fn add_compare(s: &mut Studio) {
    let mut doc = document_map(s);
    author::apply_sheet(s, &mut doc);
    save_document(s, doc);
    let (left, right) = compare_defaults(s);
    add_step(
        s,
        json!({"op": "compare", "as": "margin", "left": left, "right": right}),
    );
    keep_output(s, "margin", "number");
}

fn compare_defaults(s: &Studio) -> (Value, Value) {
    if let Some(sides) = authored_card_and_pile(s) {
        return sides;
    }
    let right = s
        .mechanic("procedures")
        .and_then(|doc| doc.get("values").and_then(Value::as_array).cloned())
        .and_then(|rows| {
            rows.into_iter()
                .find(|row| row.get("type").and_then(Value::as_str) == Some("number"))
        })
        .and_then(|row| row.get("id").and_then(Value::as_str).map(str::to_string))
        .map(|id| json!({"ref": format!("value.{id}")}))
        .unwrap_or_else(|| json!({"lit": 10}));
    if procedure_has_roll(s) {
        return (json!({"read": "roll", "reading": "sum"}), right);
    }
    if let Some(id) = right.get("ref").and_then(Value::as_str) {
        return (json!({"ref": id}), right);
    }
    (json!({"lit": 0}), right)
}

fn procedure_has_roll(s: &Studio) -> bool {
    let open = open_id(s);
    procedures(s)
        .into_iter()
        .find(|row| pid(row) == open)
        .and_then(|row| row.get("steps").and_then(Value::as_array).cloned())
        .into_iter()
        .flatten()
        .any(|step| step.get("op").and_then(Value::as_str) == Some("roll"))
}

fn authored_card_and_pile(s: &Studio) -> Option<(Value, Value)> {
    let doc = s.mechanic("procedures")?;
    let cards = doc.get("cards").and_then(Value::as_array)?;
    let zones = doc.get("zones").and_then(Value::as_array)?;
    let (card_id, icon) = cards.iter().find_map(|card| {
        let id = pid(card);
        let icon = card
            .get("icons")
            .and_then(Value::as_object)
            .and_then(|icons| icons.keys().next().cloned())?;
        if id.is_empty() {
            None
        } else {
            Some((id, icon))
        }
    })?;
    let zone = zones
        .iter()
        .find(|zone| {
            zone.get("opposed_icons")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .any(|row| row.as_str() == Some(icon.as_str()))
        })
        .or_else(|| zones.first())?;
    let zone_id = pid(zone);
    if zone_id.is_empty() {
        return None;
    }
    let opposed = zone
        .get("opposed_icons")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .any(|row| row.as_str() == Some(icon.as_str()));
    let right_id = if opposed {
        format!("aim.zone.{zone_id}.{icon}")
    } else {
        format!("zone.{zone_id}.{icon}")
    };
    Some((
        compare_ref(&format!("card.{card_id}.{icon}")),
        compare_ref(&right_id),
    ))
}

pub(crate) fn add_draw(s: &mut Studio) {
    let engine = engine_card_ids(s);
    let cards = if engine.is_empty() {
        pile(s, "cards")
    } else {
        engine.iter().map(|id| json!(id)).collect()
    };
    let waiting = cards.is_empty();
    let mut doc = document_map(s);
    if !engine.is_empty() {
        let zones = doc.entry("zones").or_insert_with(|| json!([]));
        if let Some(list) = zones.as_array_mut() {
            if let Some(zone) = list
                .iter_mut()
                .find(|zone| zone.get("id").and_then(Value::as_str) == Some("draw"))
            {
                if let Some(object) = zone.as_object_mut() {
                    object.insert("initial".into(), json!(cards.clone()));
                }
            }
        }
    }
    ensure_zone(&mut doc, "draw", cards);
    ensure_zone(&mut doc, "hand", Vec::new());
    ensure_zone(&mut doc, "discard", Vec::new());
    save_document(s, doc);
    add_step(
        s,
        json!({
            "op": "draw", "as": "drawn", "from": "draw", "to": "hand", "count": 1, "reshuffle_from": "discard"
        }),
    );
    if waiting {
        s.status = "Add a card in Engine values. They fill the draw pile.".into();
    }
}

fn engine_card_ids(s: &Studio) -> Vec<String> {
    engine_card_choices(s)
        .into_iter()
        .map(|(id, _)| id)
        .collect()
}

fn engine_card_choices(s: &Studio) -> Vec<(String, String)> {
    s.mechanic("procedures")
        .and_then(|doc| doc.get("cards").and_then(Value::as_array).cloned())
        .unwrap_or_default()
        .into_iter()
        .filter_map(|card| {
            let id = pid(&card);
            if id.is_empty() {
                return None;
            }
            Some((id, label_of(&card)))
        })
        .collect()
}

pub(crate) fn add_move(s: &mut Studio) {
    let cards = engine_card_choices(s);
    let zones = zone_choices(s);
    if cards.is_empty() {
        s.status = "Add a card in Engine values before moving one.".into();
        return;
    }
    if zones.len() < 2 {
        s.status = "Add two piles before moving a card.".into();
        return;
    }
    add_step(
        s,
        json!({
            "op": "move",
            "card": cards[0].0,
            "from": zones[0].0,
            "to": zones[1].0
        }),
    );
}

fn remove_step(s: &mut Studio) {
    snapshot(s);
    let Some(current) = current_id(s) else {
        return;
    };
    let at = s
        .drafts
        .get(STEP)
        .and_then(|edit| edit.text.parse::<usize>().ok());
    let Some(at) = at else {
        return;
    };
    let mut doc = document_map(s);
    let Some(rows) = doc.get_mut("procedures").and_then(Value::as_array_mut) else {
        return;
    };
    let Some(proc) = rows
        .iter_mut()
        .find(|row| row.get("id").and_then(Value::as_str) == Some(current.as_str()))
    else {
        return;
    };
    let Some(steps) = proc.get_mut("steps").and_then(Value::as_array_mut) else {
        return;
    };
    if at >= steps.len() {
        return;
    }
    steps.remove(at);
    let next = at.min(steps.len().saturating_sub(1));
    save_document(s, doc);
    prune_outputs(s);
    if steps_len(s) == 0 {
        s.drafts.remove(STEP);
    } else {
        remember(s, STEP, &next.to_string());
    }
}

fn produced_names(steps: &[Value]) -> Vec<String> {
    let mut names = Vec::new();
    for step in steps {
        if let Some(name) = step.get("as").and_then(Value::as_str) {
            names.push(name.to_string());
        }
        if step.get("op").and_then(Value::as_str) == Some("set") {
            if let Some(name) = step.get("name").and_then(Value::as_str) {
                names.push(name.to_string());
            }
        }
        for side in ["then", "else", "steps"] {
            if let Some(rows) = step.get(side).and_then(Value::as_array) {
                names.extend(produced_names(rows));
            }
        }
    }
    names
}

fn prune_outputs(s: &mut Studio) {
    let Some(current) = current_id(s) else {
        return;
    };
    let mut doc = document_map(s);
    let Some(proc) = doc
        .get_mut("procedures")
        .and_then(Value::as_array_mut)
        .and_then(|rows| {
            rows.iter_mut()
                .find(|row| row.get("id").and_then(Value::as_str) == Some(current.as_str()))
        })
    else {
        return;
    };
    let produced = produced_names(
        proc.get("steps")
            .and_then(Value::as_array)
            .map(Vec::as_slice)
            .unwrap_or(&[]),
    );
    if let Some(outputs) = proc.get_mut("outputs").and_then(Value::as_array_mut) {
        outputs.retain(|row| {
            row.get("name")
                .and_then(Value::as_str)
                .is_some_and(|name| produced.iter().any(|have| have == name))
        });
    }
    save_document(s, doc);
}

fn keep_output(s: &mut Studio, name: &str, kind: &str) {
    let Some(current) = current_id(s) else {
        return;
    };
    let mut doc = document_map(s);
    let Some(proc) = doc
        .get_mut("procedures")
        .and_then(Value::as_array_mut)
        .and_then(|rows| {
            rows.iter_mut()
                .find(|row| row.get("id").and_then(Value::as_str) == Some(current.as_str()))
        })
    else {
        return;
    };
    let outputs = proc
        .as_object_mut()
        .map(|object| object.entry("outputs").or_insert_with(|| json!([])));
    if let Some(outputs) = outputs.and_then(Value::as_array_mut) {
        if !outputs
            .iter()
            .any(|row| row.get("name").and_then(Value::as_str) == Some(name))
        {
            outputs.push(json!({"name": name, "type": kind}));
        }
    }
    save_document(s, doc);
}

fn steps_len(s: &Studio) -> usize {
    let Some(current) = current_id(s) else {
        return 0;
    };
    procedures(s)
        .into_iter()
        .find(|row| pid(row) == current)
        .and_then(|row| row.get("steps").and_then(Value::as_array).map(Vec::len))
        .unwrap_or(0)
}

pub(crate) fn add_token(s: &mut Studio) {
    let tokens = pile(s, "tokens");
    let waiting = tokens.is_empty();
    let mut doc = document_map(s);
    ensure_zone(&mut doc, "bag", tokens);
    save_document(s, doc);
    add_step(
        s,
        json!({"op": "token_draw", "as": "token", "from": "bag", "reveal": true}),
    );
    if waiting {
        s.status = "Add tokens in Kit. They fill the bag.".into();
    }
}

fn prepared_document(s: &Studio) -> Value {
    let mut doc = s.mechanic("procedures").unwrap_or(json!({}));
    let Some(object) = doc.as_object_mut() else {
        return doc;
    };
    author::apply_sheet(s, object);
    author::preview_sheet(s, object);
    if let Some(rows) = object.get_mut("values").and_then(Value::as_array_mut) {
        for row in rows {
            let Some(id) = row.get("id").and_then(Value::as_str).map(str::to_string) else {
                continue;
            };
            if let Some(number) = s.mechanic(&id).and_then(|value| value.as_i64()) {
                if let Some(map) = row.as_object_mut() {
                    map.insert("initial".into(), json!(number));
                }
            }
        }
    }
    doc
}

fn sheet_initial(s: &Studio, kind: &str, id: &str) -> Option<i64> {
    s.open_book_doc()?
        .character
        .get(kind)?
        .as_array()?
        .iter()
        .find(|row| row.get("id").and_then(Value::as_str) == Some(id))?
        .get("initial")?
        .as_i64()
}

/// Spend 1 Light, roll a d6, add Insight, and beat the target. A tie succeeds.
pub fn author_room_search(s: &mut Studio) {
    if !s.compiles_from_rules() || !s.book_editable() {
        return;
    }
    if procedures(s).iter().any(|p| pid(p) == "search") {
        note_open(s, "search");
        return;
    }
    let target = s
        .mechanic("target")
        .and_then(|value| value.as_i64())
        .unwrap_or(4);
    if s.mechanic("target").is_none() {
        s.set_mechanic("target", json!(target));
    }
    let insight = sheet_initial(s, "fields", "insight").unwrap_or(1);
    let light = sheet_initial(s, "tracks", "light").unwrap_or(1);
    let mut doc = document_map(s);
    doc.insert("version".into(), json!(1));
    let revision = doc.get("revision").and_then(Value::as_str).unwrap_or("");
    if revision.is_empty() || revision == "1" {
        doc.insert("revision".into(), json!("paper-109"));
    }
    ensure_row(
        &mut doc,
        "resources",
        json!({
            "id": "light", "label": "Light", "min": 0, "max": 6, "initial": light, "owner": "personal", "sheet":{"track":"light"}
        }),
    );
    ensure_row(
        &mut doc,
        "resources",
        json!({
            "id": "insight", "label": "Insight", "min": 0, "max": 6, "initial": insight, "owner": "personal", "sheet":{"field":"insight"}
        }),
    );
    ensure_row(
        &mut doc,
        "resources",
        json!({
            "id": "clue", "label": "Clue", "min": 0, "max": 99, "initial": 0, "owner": "personal"
        }),
    );
    ensure_row(
        &mut doc,
        "values",
        json!({"id": "target", "type": "number", "initial": target}),
    );
    let search = json!({
        "id": "search",
        "label": "Search a room",
        "player_action": true,
        "cost": [{"resource": "light", "amount": 1}],
        "outputs": [
            {"name": "total", "type": "number"},
            {"name": "success", "type": "boolean"},
            {"name": "clues", "type": "number"}
        ],
        "steps": [
            {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 6, "mode": "sum"},
            {"op": "set", "name": "total", "type": "number", "value": {
                "calc": "add", "of": [
                    {"read": "die", "reading": "sum"},
                    {"ref": "resource.insight"}
                ]
            }},
            {"op": "compare", "as": "margin", "left": {"ref": "total"}, "right": {"ref": "value.target"}},
            {"op": "set", "name": "success", "type": "boolean", "value": {
                "calc": "gte", "of": [{"ref": "margin"}, {"lit": 0}]
            }},
            {"op": "branch", "when": {"ref": "success"}, "then": [
                {"op": "adjust", "resource": "clue", "amount": {"lit": 1}}
            ]},
            {"op": "set", "name": "clues", "type": "number", "value": {"ref": "resource.clue"}},
            {"op": "commit"}
        ]
    });
    ensure_row(&mut doc, "procedures", search);
    save_document(s, doc);
    note_open(s, "search");
}

fn ensure_row(doc: &mut serde_json::Map<String, Value>, key: &str, row: Value) {
    let id = row
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .to_string();
    let rows = doc.entry(key).or_insert_with(|| json!([]));
    let Some(list) = rows.as_array_mut() else {
        return;
    };
    if !list.iter().any(|item| pid(item) == id) {
        list.push(row);
    }
}

/// The draft digest. Same bytes as the host: sorted keys, no spaces, UTF-8.
pub(crate) fn draft_digest(value: &Value) -> String {
    use sha2::{Digest, Sha256};
    let mut hasher = Sha256::new();
    hasher.update(canonical(value).as_bytes());
    format!("{:x}", hasher.finalize())
}

fn canonical(value: &Value) -> String {
    match value {
        Value::Null => "null".into(),
        Value::Bool(on) => {
            if *on {
                "true".into()
            } else {
                "false".into()
            }
        }
        Value::Number(number) => number.to_string(),
        Value::String(text) => serde_json::to_string(text).unwrap_or_else(|_| "\"\"".into()),
        Value::Array(rows) => {
            let parts: Vec<String> = rows.iter().map(canonical).collect();
            format!("[{}]", parts.join(","))
        }
        Value::Object(map) => {
            let mut keys: Vec<&String> = map.keys().collect();
            keys.sort();
            let parts: Vec<String> = keys
                .into_iter()
                .map(|key| {
                    format!(
                        "{}:{}",
                        serde_json::to_string(key).unwrap_or_else(|_| "\"\"".into()),
                        canonical(&map[key])
                    )
                })
                .collect();
            format!("{{{}}}", parts.join(","))
        }
    }
}

fn render_sample(body: &Value) -> String {
    let mut lines = Vec::new();
    if let Some(rows) = body.get("diagnostics").and_then(Value::as_array) {
        for row in rows {
            let path = row
                .get("path")
                .and_then(Value::as_str)
                .unwrap_or("procedures");
            let message = row
                .get("message")
                .and_then(Value::as_str)
                .unwrap_or("invalid");
            lines.push(format!("{path}  {message}"));
        }
    }
    if let Some(result) = body.get("result") {
        if let Some(status) = result.get("status").and_then(Value::as_str) {
            lines.push(match status {
                "completed" => "Resolved.".into(),
                "suspended" | "waiting_choice" => "Waiting for a choice.".into(),
                "waiting_participant" => "Waiting for a participant to answer.".into(),
                other => format!("Stopped: {other}."),
            });
        }
        if let Some(changes) = result.get("changes").and_then(Value::as_array) {
            for item in changes {
                if let Some(line) = item.as_str() {
                    lines.push(line.to_string());
                }
            }
        }
        if let Some(outputs) = result.get("outputs") {
            lines.push(passed_on(outputs));
        }
        if let Some(rows) = result.get("explanation").and_then(Value::as_array) {
            for row in rows {
                let text = row.get("text").and_then(Value::as_str).unwrap_or("");
                let source = row.get("source").and_then(Value::as_str).unwrap_or("");
                lines.push(format!("{text}  {source}"));
            }
        }
    }
    if lines.is_empty() {
        lines.push("Nothing to resolve.".into());
    }
    lines.join("\n")
}

fn passed_on(outputs: &Value) -> String {
    let Some(map) = outputs.as_object() else {
        return "Passed on.".into();
    };
    if map.is_empty() {
        return "Nothing is passed on.".into();
    }
    let parts: Vec<String> = map
        .iter()
        .map(|(key, value)| {
            let shown = match value {
                Value::String(text) => text.clone(),
                Value::Bool(on) => {
                    if *on {
                        "yes".into()
                    } else {
                        "no".into()
                    }
                }
                other => other.to_string(),
            };
            format!("{key} {shown}")
        })
        .collect();
    format!("Passed on {}.", parts.join(", "))
}

fn open_control(s: &mut Studio, line: &str) {
    let path = line.split_whitespace().next().unwrap_or("");
    if let Some(id) = path.strip_prefix("procedures.") {
        let id = id.split('.').next().unwrap_or(id);
        if !id.is_empty() && procedures(s).iter().any(|row| pid(row) == id) {
            crate::find::remember(s);
            note_open(s, id);
        }
    }
}

fn note(text: &str) {
    if let Ok(mut slot) = TRANSCRIPT.lock() {
        *slot = text.to_string();
    }
}

fn ask(payload: &Value) -> Result<Value, String> {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = payload;
        return Err("Try It runs in the desktop app.".into());
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        let body = enedi_core::try_it::dispatch(payload);
        if let Some(error) = body.get("error").and_then(Value::as_str) {
            return Err(error.to_string());
        }
        Ok(body)
    }
}
