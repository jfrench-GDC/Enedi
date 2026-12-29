use rune::{El, col, row};
use rune_kit::{Button, ButtonVariant, Field, Kit, NumberField, TextArea, TextInput};

use crate::model::{Entry, EntryKind, LANDS_ON, RuleField, SHAPES, Studio};
use crate::pickers;
use crate::shell;

const BOOK_TABS: &[(&str, &str)] = &[
    ("entry", "Entry"),
    ("write", "Write"),
    ("connections", "Connections"),
    ("authority", "Authority"),
    ("preview", "Table preview"),
];

pub(super) fn workspace(s: &Studio, _k: &Kit) -> El {
    let k = &shell::paper_kit();
    let page_id = s.book_page();
    let (kicker, title) = chapter_hero(s);
    let body = match page_id {
        "write" => write_page(s, k),
        "connections" => connections_page(s, k),
        "authority" => kind_page(s, k, "decisions"),
        "preview" => preview_page(s, k),
        _ => chapters_page(s, k),
    };
    let tabs = crate::paper::underline_tabs(k, "book-tab", BOOK_TABS, page_id, |studio, id| {
        studio.set_book_page(id);
    });
    crate::paper::page(
        k,
        "book-scroll",
        &kicker,
        &title,
        col().w_full().min_w(0.0).gap(16.0).child(tabs).child(body),
    )
}

fn chapter_hero(s: &Studio) -> (String, String) {
    let Some(book) = s.open_book_doc() else {
        return ("Book".into(), "Book".into());
    };
    let total = book.chapters.len().max(1);
    let (index, title) = s
        .current_chapter()
        .and_then(|chapter| {
            book.chapters
                .iter()
                .position(|row| row.id == chapter.id)
                .map(|at| (at + 1, chapter.title.clone()))
        })
        .unwrap_or((1, book.name.clone()));
    (format!("Book / Chapter {index:02} of {total:02}"), title)
}

fn write_page(s: &Studio, k: &Kit) -> El {
    let Some(entry) = s.selected_rule_entry() else {
        return shell::prose(k, "Select an entry to edit its wording.");
    };
    let mut page = col()
        .w_full()
        .min_w(0.0)
        .gap(12.0)
        .key("book-write")
        .child(shell::stack_title(k, entry.display_title()));
    if entry.locked {
        page = page.child(shell::prose(
            k,
            "The engine runs this rule, so its wording is fixed. Change how it plays under Engine.",
        ));
        if !entry.text.trim().is_empty() {
            page = page.child(shell::prose(k, entry.text.trim()));
        }
        return page;
    }
    page.child(shell::body_field(k, s, "Wording"))
}

fn connections_page(s: &Studio, k: &Kit) -> El {
    let mut page = col()
        .w_full()
        .min_w(0.0)
        .gap(8.0)
        .key("book-connections")
        .child(crate::paper::label(k, "Connected procedures"));
    let rows = crate::procedure_ui::rows(s);
    let linked: Vec<_> = rows
        .iter()
        .filter(|row| {
            let id = row.get("id").and_then(|value| value.as_str()).unwrap_or("");
            crate::procedure_ui::author::procedure_on_chapter(s, id)
        })
        .collect();
    if linked.is_empty() {
        page = page.child(shell::prose(
            k,
            "No procedures are bound to this chapter yet.",
        ));
    }
    for row in linked {
        let id = row
            .get("id")
            .and_then(|value| value.as_str())
            .unwrap_or("")
            .to_string();
        let title = crate::procedure_ui::label_text(row);
        let open = id.clone();
        page = page.child(crate::paper::entry(
            k,
            format!("book-connection-{id}"),
            "→",
            &title,
            "Open in Engine",
            "Engine",
            false,
            move |studio| studio.open_named_procedure(&open),
        ));
    }
    page = page.child(crate::procedure_ui::author::binding_report(s, k, "book"));
    page.child(crate::paper::command(
        k,
        "Open in Engine",
        "book-open-engine",
        true,
        false,
        |studio| {
            studio.show_engine_procedures();
        },
    ))
}

fn chapters_page(s: &Studio, k: &Kit) -> El {
    let Some(book) = s.open_book_doc() else {
        return col();
    };
    let query = s
        .drafts
        .get("@book.find")
        .map(|edit| edit.text.to_lowercase())
        .unwrap_or_default();
    let find = s.drafts.get("@book.find");
    let mut index = col().w_full().min_w(0.0).gap(2.0).key("book-chapters");
    if let Some(find) = find {
        index = index.child(
            TextInput::new(find)
                .label("Search chapters")
                .placeholder("Search chapters and entries")
                .width(None)
                .on_edit(|studio: &mut Studio| studio.draft_mut("@book.find"))
                .build(k)
                .key("book-find"),
        );
    }
    for (at, chapter) in book.chapters.iter().enumerate() {
        let hay = format!(
            "{} {} {}",
            chapter.title,
            chapter.about,
            chapter
                .entries
                .iter()
                .map(|entry| entry.display_title())
                .collect::<Vec<_>>()
                .join(" ")
        );
        if !query.is_empty() && !hay.to_lowercase().contains(query.trim()) {
            continue;
        }
        let id = chapter.id.clone();
        let on = s.chapter == chapter.id;
        let count = chapter.entries.len();
        index = index.child(crate::paper::entry(
            k,
            format!("chapter-{id}"),
            &format!("{}", at + 1),
            &chapter.title,
            &format!("{count} {}", if count == 1 { "entry" } else { "entries" }),
            if chapter.audience == "gm" { "GM" } else { "" },
            on,
            move |studio| studio.open_chapter(&id),
        ));
    }
    if s.book_editable() {
        index = index.child(button(
            k,
            "New chapter",
            "book-new-chapter",
            false,
            Studio::add_blank_chapter,
        ));
    }
    let unplaced = s.unplaced_procedures();
    if !unplaced.is_empty() {
        index = index.child(shell::kicker(k, "Unplaced rules"));
        for (id, title) in unplaced {
            let place = id.clone();
            index = index.child(button(
                k,
                &format!("Place {title}"),
                &format!("book-place-{id}"),
                !s.book_editable(),
                move |studio| studio.place_procedure(&place),
            ));
        }
    }
    let missing = s.available_chapters();
    let mut add = col().w_full().min_w(0.0).gap(6.0);
    if !missing.is_empty() {
        let mut choices = row().w_full().min_w(0.0).gap(6.0).flex_wrap();
        for candidate in missing {
            let id = candidate.id.clone();
            choices = choices.child(button(
                k,
                &format!("+ {}", candidate.title),
                &format!("add-chapter-{id}"),
                false,
                move |s| s.add_rule_chapter(&id),
            ));
        }
        add = add.child(shell::kicker(k, "Add chapter")).child(choices);
    }
    let mut page = col().w_full().min_w(0.0).gap(12.0);
    if !s.page_status().is_empty() {
        page = page.child(crate::paper::support(k, s.page_status()).key("status-line"));
    }
    page = page.child(crate::compiler_status::notice(s, k, "book"));
    if s.compiles_from_rules() {
        page = page.child(reading_panel(s, k));
    }
    if let Some(chapter) = s.current_chapter() {
        let position = book
            .chapters
            .iter()
            .position(|row| row.id == chapter.id)
            .unwrap_or(0);
        let confirm =
            s.pending_delete.as_deref() == Some(&format!("remove-chapter:{}", chapter.id));
        let mut tools = row()
            .gap(6.0)
            .flex_wrap()
            .child(button(k, "Chapter up", "chapter-up", position == 0, |s| {
                s.move_rule_chapter(-1)
            }))
            .child(button(
                k,
                "Chapter down",
                "chapter-down",
                position + 1 == book.chapters.len(),
                |s| s.move_rule_chapter(1),
            ));
        if chapter.may_remove() {
            tools = tools.child(button(
                k,
                if confirm {
                    "Confirm remove chapter and entries"
                } else {
                    "Remove chapter"
                },
                "remove-chapter",
                false,
                Studio::remove_rule_chapter,
            ));
            if confirm {
                tools = tools.child(button(k, "Cancel", "cancel-remove-chapter", false, |s| {
                    s.pending_delete = None
                }));
            }
        }
        let mut entries = col().w_full().max_w(720.0).gap(18.0).key("chapter-entries");
        if chapter.entries.is_empty() {
            entries = entries.child(shell::prose(k, "Empty chapter. Add an entry."));
        } else {
            for entry in &chapter.entries {
                entries = entries.child(entry_article(s, k, entry));
            }
        }
        let mut choices = row().gap(6.0).flex_wrap();
        for kind in EntryKind::ALL {
            choices = choices.child(button(
                k,
                &format!("+ {}", kind.label()),
                &format!("add-entry-{}", kind.label()),
                chapter.entries.len() >= 60,
                move |s| s.add_rule_entry(kind),
            ));
        }
        page = page
            .child(shell::kicker(k, "Chapter"))
            .child(shell::stack_title(k, &chapter.title))
            .child(shell::prose(k, &chapter.about))
            .child(engine_note(s, k, chapter))
            .child(tools)
            .child(entries)
            .child(shell::kicker(k, "Add entry"))
            .child(choices);
    } else {
        page = page.child(shell::stack_title(k, "Empty"));
    }
    index.child(page.child(add))
}

fn kind_page(s: &Studio, k: &Kit, page: &'static str) -> El {
    let listed = s.open_book_doc().map(|book| {
        let mut rows = Vec::new();
        for chapter in &book.chapters {
            for entry in &chapter.entries {
                if entry_on_page(entry, page) {
                    rows.push((
                        chapter.id.clone(),
                        chapter.title.clone(),
                        entry.id.clone(),
                        entry.display_title().to_string(),
                        entry.locked,
                        entry.details.resolved,
                        page_tag(entry),
                    ));
                }
            }
        }
        rows
    });
    let Some(listed) = listed else {
        return col();
    };
    let selected = s.selected_rule_entry().map(|entry| entry.id.clone());
    let mut body = col()
        .w_full()
        .min_w(0.0)
        .gap(8.0)
        .key(format!("book-page-{page}"));
    let count = listed.len();
    for (at, (chapter_id, chapter_title, id, title, locked, resolved, tag)) in
        listed.into_iter().enumerate()
    {
        let status = run_label(s, &id, locked, resolved);
        let on = selected.as_deref() == Some(id.as_str());
        let open_chapter = chapter_id.clone();
        let open_id = id.clone();
        body = body.child(crate::paper::entry(
            k,
            format!("book-row-{id}"),
            &format!("{}", at + 1),
            &title,
            &format!("{chapter_title} · {status}"),
            tag,
            on,
            move |studio| {
                studio.open_chapter(&open_chapter);
                studio.set_book_page(page);
                studio.select_entry(&open_id);
                studio.inspector.set_open(true);
            },
        ));
    }
    if count == 0 {
        body = body.child(shell::prose(k, empty_page(page)));
    }
    if s.book_editable() {
        let full = s
            .current_chapter()
            .is_some_and(|chapter| chapter.entries.len() >= 60);
        body = body.child(add_for_page(k, page, full));
    }
    body
}

fn preview_page(s: &Studio, k: &Kit) -> El {
    let audience = s.book_preview();
    let mut switch = row().gap(8.0).flex_wrap();
    for (id, label) in [("player", "Player edition"), ("gm", "GM edition")] {
        let on = audience == id;
        switch = switch.child(
            Button::new(label)
                .variant(if on {
                    ButtonVariant::Submit
                } else {
                    ButtonVariant::Outline
                })
                .on_press(move |studio: &mut Studio| studio.set_book_preview(id))
                .build(k)
                .key(format!("book-preview-{id}")),
        );
    }
    let mut body = col()
        .w_full()
        .min_w(0.0)
        .gap(12.0)
        .key("book-preview")
        .child(shell::prose(
            k,
            "The player edition hides GM-only chapters and entries. The wording is the book; the mechanical summary is read from the rules.",
        ))
        .child(switch);
    let Some(book) = s.open_book_doc() else {
        return body;
    };
    for chapter in &book.chapters {
        if audience == "player" && chapter.audience == "gm" {
            continue;
        }
        let mut shown = Vec::new();
        for entry in &chapter.entries {
            if audience == "player" && entry.details.audience == "gm" {
                continue;
            }
            shown.push(entry);
        }
        if shown.is_empty() {
            continue;
        }
        body = body.child(shell::kicker(k, &chapter.title));
        for entry in shown {
            let id = entry.id.clone();
            let chapter_id = chapter.id.clone();
            body = body.child(
                col()
                    .w_full()
                    .gap(4.0)
                    .key(format!("preview-{id}"))
                    .on_press(move |studio: &mut Studio| {
                        studio.open_chapter(&chapter_id);
                        studio.set_book_page("preview");
                        studio.select_entry(&id);
                    })
                    .child(shell::stack_title(k, entry.display_title()))
                    .child(shell::prose(
                        k,
                        if entry.text.trim().is_empty() {
                            "No wording yet."
                        } else {
                            entry.text.trim()
                        },
                    )),
            );
        }
    }
    body.child(reading_panel(s, k))
}

fn entry_on_page(entry: &Entry, page: &str) -> bool {
    let decision = entry.details.authority == "decision";
    match page {
        "rule" => entry.kind == "rule" && !decision,
        "resolution" => entry.kind == "resolution",
        "stats" => matches!(entry.kind.as_str(), "stats" | "track"),
        "clock" => matches!(entry.kind.as_str(), "clock" | "card"),
        "table" => matches!(entry.kind.as_str(), "table" | "bound"),
        "decisions" => decision,
        _ => false,
    }
}

fn page_tag(entry: &Entry) -> &'static str {
    match entry.details.authority.as_str() {
        "binding" => "Binding",
        "decision" => "Decision",
        "guidance" => "Guidance",
        _ => "",
    }
}

fn empty_page(page: &str) -> &'static str {
    match page {
        "rule" => "No rules yet. Add guidance, a binding, or leave the question on Decisions.",
        "resolution" => "No resolution yet. Bind an instrument and its result bands.",
        "stats" => "No stats or tracks yet.",
        "clock" => "No clocks or cards yet.",
        "table" => "No tables or bound operations yet.",
        "decisions" => "No open decisions. A rule becomes a decision when its authority is set.",
        _ => "Nothing on this page.",
    }
}

fn add_for_page(k: &Kit, page: &str, full: bool) -> El {
    match page {
        "rule" => button(k, "+ Rule", "book-add-rule", full, |s| {
            s.add_rule_entry(EntryKind::Rule)
        }),
        "resolution" => button(k, "+ Resolution", "book-add-resolution", full, |s| {
            s.add_rule_entry(EntryKind::Resolution)
        }),
        "stats" => row()
            .gap(6.0)
            .flex_wrap()
            .child(button(k, "+ Stats", "book-add-stats", full, |s| {
                s.add_rule_entry(EntryKind::Stats)
            }))
            .child(button(k, "+ Track", "book-add-track", full, |s| {
                s.add_rule_entry(EntryKind::Track)
            })),
        "clock" => row()
            .gap(6.0)
            .flex_wrap()
            .child(button(k, "+ Clock", "book-add-clock", full, |s| {
                s.add_rule_entry(EntryKind::Clock)
            }))
            .child(button(k, "+ Card", "book-add-card", full, |s| {
                s.add_rule_entry(EntryKind::Card)
            })),
        "table" => button(k, "+ Table", "book-add-table", full, |s| {
            s.add_rule_entry(EntryKind::Table)
        }),
        "decisions" | "authority" => button(
            k,
            "+ Decision",
            "book-add-decision",
            full,
            Studio::add_book_decision,
        ),
        _ => col(),
    }
}

/// One ruleset entry as readable document content (HTML `paintPage` style), not a shelf cover.
fn entry_article(s: &Studio, k: &Kit, entry: &Entry) -> El {
    let id = entry.id.clone();
    let on = s.selected_rule_entry().is_some_and(|row| row.id == id);
    let status = run_label(s, &entry.id, entry.locked, false);
    let kind = match entry.kind.as_str() {
        "rule" => "Rule",
        "resolution" => "Resolution",
        "stats" => "Stats",
        "track" => "Track",
        "clock" => "Clock",
        "card" => "Card",
        "table" => "Table",
        "bound" => "Bound",
        other => other,
    };
    if entry.kind == "bound" {
        return bound_row(k, entry, on);
    }
    let mut block = col()
        .w_full()
        .gap(8.0)
        .padding(14.0)
        .fill(if on {
            shell::color("#FFF6E4")
        } else {
            rune::Color::TRANSPARENT
        })
        .border_sides(
            [0.0, 0.0, 1.0, if on { 3.0 } else { 0.0 }],
            if on {
                shell::brass()
            } else {
                shell::color("#CBB498")
            },
        )
        .child(shell::kicker(k, &format!("{kind} · {status}")))
        .child(shell::stack_title(k, entry.display_title()));
    if !entry.text.trim().is_empty() {
        block = block.child(shell::prose(k, &entry.text));
    }
    block = block.child(entry_summary(k, entry));
    block
        .on_press(move |s: &mut Studio| {
            s.select_entry(&id);
            s.inspector.set_open(true);
        })
        .help("Select to edit in the inspector")
        .key(format!("entry-{}", entry.id))
}

/// An entry that only points at engine values: one quiet line, not a card.
fn bound_row(k: &Kit, entry: &Entry, on: bool) -> El {
    let id = entry.id.clone();
    let section = if entry.details.section.is_empty() {
        "engine values".to_string()
    } else {
        entry.details.section.replace('_', " ")
    };
    row()
        .w_full()
        .gap(8.0)
        .items_center()
        .padding(10.0)
        .fill(if on {
            shell::color("#FFF6E4")
        } else {
            rune::Color::TRANSPARENT
        })
        .border_sides(
            [0.0, 0.0, 1.0, if on { 3.0 } else { 0.0 }],
            shell::color("#CBB498"),
        )
        .child(shell::kicker_inline(k, "Engine"))
        .child(col().grow(1.0).min_w(0.0).child(shell::prose(
            k,
            &format!("{} · numbers in {section}", entry.display_title()),
        )))
        .on_press(move |s: &mut Studio| {
            s.select_entry(&id);
            s.inspector.set_open(true);
        })
        .help("Numbers for this rule are set under Engine")
        .key(format!("entry-{}", entry.id))
}

/// Said once at the top of a chapter that has rules the engine runs.
fn engine_note(s: &Studio, k: &Kit, chapter: &crate::model::Chapter) -> El {
    let engine = chapter
        .entries
        .iter()
        .filter(|e| e.locked || e.kind == "bound")
        .count();
    if engine == 0 {
        return col();
    }
    let written = chapter.entries.len() - engine;
    let line = if written == 0 {
        "Every entry here describes a rule the engine runs. The wording is fixed; the numbers are under Engine."
    } else {
        "Entries marked Engine describe rules the engine runs: the wording is fixed and the numbers are under Engine. Written entries are yours to edit."
    };
    let _ = s;
    col()
        .w_full()
        .max_w(720.0)
        .gap(6.0)
        .child(shell::prose(k, line))
        .child(
            Button::new("Open Engine values")
                .variant(ButtonVariant::Outline)
                .on_press(|s: &mut Studio| s.open_bound_editor("Engine"))
                .build(k)
                .key("chapter-open-engine"),
        )
}

fn reading_panel(s: &Studio, k: &Kit) -> El {
    let mut column = col().w_full().max_w(720.0).gap(14.0).key("book-reading");
    column = column
        .child(shell::kicker(k, "Generated from the rules"))
        .child(shell::prose(
            k,
            "Each section is read from the rule that owns it. A sentence you write here is advice, and it is not compiled.",
        ));
    let sections = s.generated_reading();
    if sections.is_empty() {
        return column.child(shell::prose(
            k,
            "Add a rule and the book will read it back.",
        ));
    }
    for section in sections {
        column = column.child(reading_section(s, k, &section));
    }
    column
}

fn reading_section(s: &Studio, k: &Kit, section: &crate::model::ReadingSection) -> El {
    let sentence = s.advice_text(&section.id);
    let stale = s.advice_is_stale(&section.id);
    let id = section.id.clone();
    let kind = section.kind.clone();
    let draft_key = format!("@book.note.{}", section.id);
    let mut block = col()
        .w_full()
        .gap(6.0)
        .key(format!("book-section-{}", section.id))
        .child(shell::kicker(k, &section.owner).key(format!("book-owner-{}", section.id)))
        .child(shell::stack_title(k, &section.title));
    if sentence.trim().is_empty() {
        block = block
            .child(shell::prose(k, &section.generated).key(format!("book-line-{}", section.id)));
    } else {
        block =
            block.child(shell::prose(k, &sentence).key(format!("book-sentence-{}", section.id)));
    }
    if stale {
        block = block
            .child(
                shell::prose(k, "This sentence is stale. The rule underneath it changed.")
                    .key(format!("book-stale-{}", section.id)),
            )
            .child(
                shell::prose(k, &section.generated).key(format!("book-generated-{}", section.id)),
            );
        if s.book_editable() {
            let fits = section.id.clone();
            block = block.child(
                Button::new("The advice still fits")
                    .variant(ButtonVariant::Outline)
                    .on_press(move |studio: &mut Studio| studio.confirm_advice(&fits))
                    .build(k)
                    .key(format!("book-confirm-{}", section.id)),
            );
        }
    }
    let tested = matches!(section.kind.as_str(), "procedure" | "derived")
        .then(|| s.try_evidence(&section.id));
    if let Some((result, current)) = tested.flatten() {
        let case = section.id.clone();
        let line = if current {
            format!("Last test: {}", result.lines().next().unwrap_or(""))
        } else {
            "The rule changed after its last test.".into()
        };
        let state = if current { "tested" } else { "untested" };
        block = block
            .child(shell::prose(k, &line).key(format!("book-{state}-{}", section.id)))
            .child(
                Button::new("Test again")
                    .variant(ButtonVariant::Outline)
                    .on_press(move |studio: &mut Studio| {
                        let ruleset = studio.book.clone().unwrap_or_default();
                        crate::procedure_ui::try_it(studio, &ruleset, &case);
                    })
                    .build(k)
                    .key(format!("book-test-{}", section.id)),
            );
    }
    block = block.child(
        Button::new("Open")
            .variant(ButtonVariant::Outline)
            .on_press(move |studio: &mut Studio| studio.open_reading(&kind, &id))
            .build(k)
            .key(format!("book-open-{}", section.id)),
    );
    if let Some(edit) = s.drafts.get(&draft_key) {
        let write_id = section.id.clone();
        let edit_key = draft_key.clone();
        block = block.child(
            Field::new()
                .label("Advice")
                .control(
                    TextArea::new(edit)
                        .label("Advice")
                        .width(None)
                        .rows(3)
                        .on_edit(move |studio: &mut Studio| studio.draft_mut(&edit_key))
                        .on_change(move |studio: &mut Studio, _| studio.write_book_note(&write_id))
                        .build(k),
                )
                .build(k)
                .key(format!("book-note-{}", section.id)),
        );
    }
    block
}

fn procedure_runs(s: &Studio, id: &str) -> bool {
    let Some(actions) = crate::compiler_status::offered(s) else {
        return false;
    };
    if actions.iter().any(|(action, _)| action == id) {
        return true;
    }
    crate::procedure_ui::procedures(s).iter().any(|row| {
        let procedure = row.get("id").and_then(|value| value.as_str()).unwrap_or("");
        !procedure.is_empty()
            && actions.iter().any(|(action, _)| action == procedure)
            && crate::procedure_ui::author::entry_linked(s, id, procedure)
    })
}

fn run_label(s: &Studio, id: &str, locked: bool, resolved: bool) -> &'static str {
    if locked {
        return "Run by the engine";
    }
    if procedure_runs(s, id) {
        return "Runs";
    }
    let linked = crate::procedure_ui::author::linked(s, id);
    match crate::compiler_status::view(s) {
        crate::compiler_status::CompilerView::Unavailable if linked => "Compiler unavailable",
        crate::compiler_status::CompilerView::Faults(_) if linked => "Not compiled",
        _ if resolved => "Resolved",
        _ => "Written",
    }
}

fn entry_summary(k: &Kit, entry: &Entry) -> El {
    let d = &entry.details;
    let mut lines = Vec::new();
    match entry.kind.as_str() {
        "bound" if !d.section.is_empty() => {
            lines.push(format!("Bound to {}", d.section));
        }
        "resolution" => {
            if !d.shape.is_empty() {
                let shape = SHAPES
                    .iter()
                    .find(|(id, _)| *id == d.shape)
                    .map_or(d.shape.as_str(), |(_, label)| *label);
                lines.push(format!("Shape: {shape}"));
            }
            if !d.dice.is_empty() {
                lines.push(format!("Dice: {}", d.dice));
            }
            if !d.job.is_empty() {
                lines.push(format!("Decides: {}", d.job));
            }
        }
        "stats" => {
            if !d.rating.is_empty() {
                lines.push(format!("Rating: {}", d.rating));
            }
            let names: Vec<_> = d
                .names
                .iter()
                .map(|name| name.trim())
                .filter(|name| !name.is_empty())
                .collect();
            if !names.is_empty() {
                lines.push(format!("Names: {}", names.join(", ")));
            }
        }
        "track" => lines.push(format!("{} boxes", d.size)),
        "clock" => lines.push(format!("{} segments", d.size)),
        "card" => {
            if !d.card_type.is_empty() {
                lines.push(d.card_type.clone());
            }
            if !d.plays.is_empty() {
                lines.push(format!(
                    "{} play{}",
                    d.plays.len(),
                    if d.plays.len() == 1 { "" } else { "s" }
                ));
            }
        }
        "table" => {
            if !d.die.is_empty() {
                lines.push(format!("Die: {}", d.die));
            }
            if !d.when.is_empty() {
                lines.push(format!("When: {}", d.when));
            }
            if !d.rows.is_empty() {
                lines.push(format!(
                    "{} result{}",
                    d.rows.len(),
                    if d.rows.len() == 1 { "" } else { "s" }
                ));
            }
        }
        _ => {}
    }
    if lines.is_empty() {
        return col();
    }
    shell::prose(k, &lines.join(" · "))
}

fn page_controls(s: &Studio, k: &Kit) -> El {
    let page = s.book_page();
    let mut controls = col().w_full().min_w(0.0).gap(8.0).key("book-inspector");
    controls = controls
        .child(shell::kicker(k, "Book"))
        .child(crate::paper::side_title(
            k,
            match page {
                "write" => "Write",
                "connections" => "Connections",
                "authority" => "Authority",
                "preview" => "Table preview",
                _ => "In this chapter",
            },
        ));
    if page == "entry" {
        if s.book_editable() {
            if let Some(draft) = s.drafts.get("@book.chapter-title") {
                controls = controls.child(
                    Field::new()
                        .label("Title")
                        .control(
                            TextInput::new(draft)
                                .label("Chapter title")
                                .width(None)
                                .on_edit(|studio: &mut Studio| {
                                    studio.draft_mut("@book.chapter-title")
                                })
                                .on_change(|studio: &mut Studio, _| studio.write_chapter_title())
                                .build(k),
                        )
                        .build(k)
                        .key("book-chapter-title"),
                );
            }
        } else if let Some(chapter) = s.current_chapter() {
            controls = controls.child(read_field(k, "Title", &chapter.title));
        }
        controls = controls.child(audience_row(
            k,
            s.current_chapter()
                .map(|chapter| chapter.audience.as_str())
                .unwrap_or(""),
            |studio, audience| {
                studio.set_chapter_audience(audience);
            },
        ));
    }
    if page == "rule" {
        let current = s
            .selected_rule_entry()
            .map(|entry| entry.details.authority.as_str())
            .unwrap_or("");
        controls = controls
            .child(shell::kicker(k, "Authority"))
            .child(choice_row(
                k,
                &[
                    ("guidance", "Guidance"),
                    ("binding", "Executable binding"),
                    ("decision", "Bounded decision"),
                ],
                current,
                "book-authority",
                |studio, id| studio.set_entry_authority(id),
            ));
    }
    if page == "authority" {
        let role = s
            .selected_rule_entry()
            .map(|entry| entry.details.job.as_str())
            .unwrap_or("");
        let resolved = s
            .selected_rule_entry()
            .is_some_and(|entry| entry.details.resolved);
        controls = controls
            .child(shell::kicker(k, "Who can answer"))
            .child(choice_row(
                k,
                &[("player", "Player"), ("gm", "GM"), ("author", "Author")],
                role,
                "book-decision-role",
                |studio, id| studio.set_decision_role(id),
            ))
            .child(button(
                k,
                if resolved { "Resolved" } else { "Unresolved" },
                "book-decision-resolved",
                s.selected_rule_entry().is_none(),
                move |studio| studio.set_decision_resolved(!resolved),
            ));
    }
    if page == "stats" {
        controls = controls.child(
            Button::new("Open in Engine Values")
                .variant(ButtonVariant::Outline)
                .on_press(|studio: &mut Studio| studio.show_engine_values())
                .build(k)
                .key("book-open-values"),
        );
    }
    if let Some(entry) = s.selected_rule_entry() {
        if page != "chapters" {
            let audience = entry.details.audience.clone();
            controls = controls
                .child(shell::kicker(k, "Who can read this"))
                .child(choice_row(
                    k,
                    &[("", "Everyone"), ("player", "Players"), ("gm", "GM")],
                    &audience,
                    "book-entry-audience",
                    |studio, id| studio.set_entry_audience(id),
                ));
        }
    }
    if page == "preview" {
        if let Some(entry) = s.selected_rule_entry() {
            if s.passage_is_stale(&s.chapter, &entry.id) {
                controls = controls.child(shell::prose(
                    k,
                    "The wording was written against an older rule.",
                ));
            }
        }
    }
    controls
}

fn audience_row(k: &Kit, current: &str, pick: impl Fn(&mut Studio, &str) + Clone + 'static) -> El {
    choice_row(
        k,
        &[("", "Everyone"), ("player", "Players"), ("gm", "GM")],
        current,
        "book-audience",
        pick,
    )
}

fn choice_row(
    k: &Kit,
    options: &'static [(&'static str, &'static str)],
    current: &str,
    key: &str,
    pick: impl Fn(&mut Studio, &str) + Clone + 'static,
) -> El {
    let mut row = row().w_full().gap(6.0).flex_wrap();
    for (id, label) in options {
        let on = *id == current;
        let chosen = *id;
        let action = pick.clone();
        row = row.child(
            Button::new(*label)
                .variant(if on {
                    ButtonVariant::Submit
                } else {
                    ButtonVariant::Outline
                })
                .on_press(move |studio: &mut Studio| action(studio, chosen))
                .build(k)
                .key(format!("{key}-{id}")),
        );
    }
    row
}

pub(super) fn entry_inspector(s: &Studio, k: &Kit, layer: &mut Vec<El>) -> El {
    let mut page = col()
        .w_full()
        .min_w(0.0)
        .padding(16.0)
        .gap(10.0)
        .clip_soft(0.0);
    page = page.child(page_controls(s, k));
    let Some((chapter, entry)) = s.current_chapter().zip(s.selected_rule_entry()) else {
        if let Some(book) = s.open_book_doc() {
            return page
                .child(shell::prose(k, "Select an entry to read or edit it."))
                .child(super::ruleset_art(s, k, book, layer));
        }
        return page.child(shell::prose(k, "Select an entry to read or edit it."));
    };
    page = page
        .child(crate::paper::command(
            k,
            "Table preview",
            "chapter-table-preview",
            true,
            true,
            |studio| {
                studio.show_table_designer();
            },
        ))
        .child(crate::paper::side_button(
            k,
            "Connections",
            "chapter-connections",
            false,
            |studio| {
                studio.show_engine_procedures();
            },
        ))
        .child(shell::prose(
            k,
            "Pick a procedure in this chapter. The outline is generated. Guidance stays editable.",
        ));
    let index = chapter
        .entries
        .iter()
        .position(|row| row.id == entry.id)
        .unwrap_or(0);
    let last = index + 1 == chapter.entries.len();
    let mut tools = row()
        .gap(4.0)
        .shrink()
        .items_center()
        .child(shell::icon_action_gated(
            k,
            k.glyph.chevron_up,
            "Move entry up",
            "entry-up",
            index == 0,
            |s| s.move_rule_entry(-1),
        ))
        .child(shell::icon_action_gated(
            k,
            k.glyph.chevron_down,
            "Move entry down",
            "entry-down",
            last,
            |s| s.move_rule_entry(1),
        ));
    if chapter.may_remove_entry(entry) {
        tools = tools.child(shell::icon_action(
            k,
            &crate::icons::TRASH,
            "Remove entry",
            "remove-entry",
            Studio::remove_rule_entry,
        ));
    }
    let locked = entry.locked;
    let header = row()
        .w_full()
        .min_w(0.0)
        .gap(8.0)
        .items_start()
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .gap(4.0)
                .child(shell::kicker(
                    k,
                    if locked {
                        "Engine rule · read only"
                    } else {
                        "Entry"
                    },
                ))
                .child(shell::stack_title(k, entry.display_title())),
        )
        .child(tools);
    let runs = run_label(s, &entry.id, locked, false).to_string();
    page = page
        .key(format!("entry-inspector-{}", entry.id))
        .child(header)
        .child(shell::kicker(k, &runs))
        .child(crate::procedure_ui::author::book_link(s, k, entry));
    if locked {
        if !entry.text.trim().is_empty() {
            page = page.child(shell::prose(k, &entry.text));
        }
        if entry.kind != "bound" {
            page = page
                .child(shell::prose(
                    k,
                    "The engine runs this rule, so its wording is fixed. Change how it plays under Engine.",
                ))
                .child(
                    Button::new("Open Engine values")
                        .variant(ButtonVariant::Outline)
                        .on_press(|s: &mut Studio| s.open_bound_editor("Engine"))
                        .build(k)
                        .w_full()
                        .key("entry-open-engine"),
                );
        }
    } else {
        page = page
            .child(shell::name_field(k, s, "Title"))
            .child(shell::body_field(k, s, "Text"));
    }
    shell::scrolling(page.child(details(s, k, entry)))
}

fn details(s: &Studio, k: &Kit, entry: &Entry) -> El {
    use RuleField::*;
    let d = &entry.details;
    let locked = entry.locked;
    let field = |key, label: &str, multiline| edit_field(s, k, entry, key, label, multiline);
    let mut content = col().w_full().gap(10.0);
    match entry.kind.as_str() {
        "bound" => {
            let section = if d.section.is_empty() {
                "engine values".to_string()
            } else {
                d.section.replace('_', " ")
            };
            // Bound entries are profile mechanics — edited under Engine, not layout.
            content = content
                .child(shell::kicker(k, "Engine reference"))
                .child(shell::prose(
                    k,
                    &format!("Linked to {section}. Tune the numbers under Engine."),
                ))
                .child(
                    Button::new("Open Engine values")
                        .variant(ButtonVariant::Submit)
                        .on_press(|s: &mut Studio| s.open_bound_editor("Engine"))
                        .build(k)
                        .w_full()
                        .key("bound-settings"),
                )
        }
        "resolution" => {
            let shape = SHAPES
                .iter()
                .find(|(id, _)| *id == d.shape)
                .map_or(d.shape.as_str(), |(_, label)| *label);
            let shape = if locked {
                read_field(k, "Shape", shape)
            } else {
                select(
                    s,
                    k,
                    "entry-shape",
                    "Shape",
                    shape,
                    SHAPES.iter().map(|(_, label)| (*label).into()).collect(),
                    |s, value| {
                        if let Some((id, _)) = SHAPES.iter().find(|(_, label)| *label == value) {
                            s.set_rule_shape(id);
                        }
                    },
                )
            };
            content = content.child(shape);
            if !d.dice.trim().is_empty() && d.die_sides.trim().is_empty() {
                content = content.child(read_field(k, "Kept dice phrase", &d.dice));
            }
            content = content
                .child(field(DieSides, "Die", false))
                .child(field(DieCount, "Count", false))
                .child(field(Rating, "Rating", false))
                .child(field(Target, "Target", false))
                .child(field(Job, "What it decides", false));
            if d.bands.is_empty() {
                content = content.child(shell::prose(
                    k,
                    "With no result bands, this check passes or fails against its target.",
                ));
            } else {
                for (at, band) in d.bands.iter().enumerate() {
                    if band.consumer.trim().is_empty() {
                        content = content.child(
                            shell::prose(k, &format!("Band {} has no effect.", at + 1))
                                .key(format!("band-gap-{at}")),
                        );
                    }
                }
            }
        }
        "stats" => {
            content = content.child(field(Rating, "Rating", false));
            for i in 0..d.names.len() {
                content = content
                    .child(field(Stat(i), &format!("Name {}", i + 1), false))
                    .child(remove_list(k, "names", i, locked));
            }
            if !locked {
                content = content.child(add_list(k, "Add name", "names", d.names.len() >= 40));
            }
        }
        "track" | "clock" => {
            let (range, label) = if entry.kind == "track" {
                (0.0..=40.0, "Boxes")
            } else {
                (2.0..=24.0, "Segments")
            };
            content = content.child(if locked {
                read_field(k, label, &d.size.to_string())
            } else {
                pickers::name_number_focus(
                    Field::new()
                        .label(label)
                        .control(
                            NumberField::new(&s.rule_size_edit)
                                .label(label)
                                .integer()
                                .range(range)
                                .on_edit(|s: &mut Studio| &mut s.rule_size_edit)
                                .on_change(|s: &mut Studio, _| s.write_rule_size())
                                .build(k),
                        )
                        .build(k)
                        .key("rule-size"),
                    "rule-size",
                )
            });
        }
        "card" => {
            content = content.child(if locked {
                read_field(k, "Card type", &d.card_type)
            } else {
                let mut options: Vec<String> = CARD_TYPES
                    .iter()
                    .map(|value| (*value).to_string())
                    .collect();
                if !d.card_type.is_empty() && !options.contains(&d.card_type) {
                    options.push(d.card_type.clone());
                }
                select(
                    s,
                    k,
                    "entry-card-type",
                    "Card type",
                    &d.card_type,
                    options,
                    |s, value| write_text(s, RuleField::CardType, value),
                )
            });
            for i in 0..d.plays.len() {
                content = content
                    .child(shell::kicker(k, &format!("Play {}", i + 1)))
                    .child(field(PlayName(i), "Name", false));
                if s.blank_authoring() && !locked {
                    content = content
                        .child(blank_play_cost(s, k, i))
                        .child(blank_play_effect(s, k, i));
                } else {
                    content = content.child(field(PlayCost(i), "Cost", false)).child(
                        if d.plays[i].effect.is_versioned() {
                            field(PlayTarget(i), "Target", false)
                        } else {
                            field(PlayEffect(i), "Effect", true)
                        },
                    );
                }
                content = content.child(remove_list(k, "plays", i, locked));
            }
            if !locked {
                content = content.child(add_list(k, "Add play", "plays", d.plays.len() >= 12));
            }
            content = content.child(field(Cure, "Cure", true));
        }
        "table" => {
            content = content
                .child(if locked {
                    read_field(k, "Die", &d.die)
                } else {
                    let mut options: Vec<String> =
                        DICE.iter().map(|value| (*value).to_string()).collect();
                    if !d.die.is_empty() && !options.contains(&d.die) {
                        options.push(d.die.clone());
                    }
                    select(s, k, "entry-die", "Die", &d.die, options, |s, value| {
                        write_text(s, RuleField::Die, value)
                    })
                })
                .child(field(When, "When", false));
            if !locked {
                content = content.child(button(
                    k,
                    if d.ailments {
                        "Results are ailments: On"
                    } else {
                        "Results are ailments: Off"
                    },
                    "entry-ailments",
                    false,
                    Studio::toggle_rule_ailments,
                ));
            }
            for (i, result) in d.rows.iter().enumerate() {
                content = content
                    .child(shell::kicker(k, &format!("Result {}", i + 1)))
                    .child(roll_band(s, k, i, &result.band, locked))
                    .child(field(Result(i), "Result", true));
                if d.ailments {
                    content = content.child(if locked {
                        read_field(k, "Lands on", &result.to)
                    } else {
                        let label = if result.to.is_empty() {
                            "None"
                        } else {
                            &result.to
                        };
                        select(
                            s,
                            k,
                            &format!("entry-lands-{i}"),
                            "Lands on",
                            label,
                            LANDS_ON
                                .iter()
                                .map(|value| {
                                    if value.is_empty() { "None" } else { value }.to_string()
                                })
                                .collect(),
                            move |s, value| {
                                s.set_rule_destination(i, if value == "None" { "" } else { value })
                            },
                        )
                    });
                }
                content = content.child(field(Effect(i), "Effect", true));
                if d.ailments {
                    content = content.child(field(RowCure(i), "Cure", true));
                }
                content = content.child(remove_list(k, "rows", i, locked));
            }
            if !locked {
                content = content.child(add_list(k, "Add row", "rows", d.rows.len() >= 40));
            }
            let issues = table_issues(entry);
            if issues.is_empty() {
                content = content.child(
                    shell::prose(k, "Ranges meet, and every row names an effect.")
                        .key("table-coverage"),
                );
            } else {
                for (at, issue) in issues.iter().enumerate() {
                    content =
                        content.child(shell::prose(k, issue).key(format!("table-coverage-{at}")));
                }
            }
        }
        _ => {}
    }
    content
}

const CARD_TYPES: &[&str] = &["Item", "Ailment", "Spell", "Boon", "Curse"];
const DICE: &[&str] = &["d4", "d6", "d8", "d10", "d12", "d20", "d100"];

/// A blank ruleset spends a resource it already has. Prose is not a cost.
fn blank_play_cost(s: &Studio, k: &Kit, index: usize) -> El {
    let resources = crate::procedure_ui::resource_choices(s);
    let mut column = col().w_full().gap(6.0).key(format!("play-{index}-cost"));
    column = column.child(shell::kicker(k, "Cost"));
    if resources.is_empty() {
        return column.child(
            shell::prose(
                k,
                "Add a resource in Engine values before this play can spend one.",
            )
            .key(format!("play-{index}-cost-needs-resource")),
        );
    }
    let play = s
        .selected_rule_entry()
        .and_then(|entry| entry.details.plays.get(index));
    let (chosen, amount) = play
        .and_then(|play| play.spend())
        .map(|(resource, amount)| (resource.to_string(), amount))
        .unwrap_or_else(|| (String::new(), 0));
    let mut choices = row().w_full().gap(6.0).flex_wrap();
    for (id, label) in resources {
        let on = chosen == id;
        let pick = id.clone();
        let keep = amount.max(1);
        choices = choices.child(
            Button::new(label)
                .variant(if on {
                    ButtonVariant::Submit
                } else {
                    ButtonVariant::Outline
                })
                .on_press(move |studio: &mut Studio| studio.set_play_spend(index, &pick, keep))
                .build(k)
                .key(format!("play-{index}-cost-{id}")),
        );
    }
    column = column.child(choices);
    let mut amounts = row().w_full().gap(6.0).flex_wrap();
    for n in 1i64..=6 {
        let on = amount == n;
        let resource = chosen.clone();
        amounts = amounts.child(
            Button::new(n.to_string())
                .variant(if on {
                    ButtonVariant::Submit
                } else {
                    ButtonVariant::Outline
                })
                .on_press(move |studio: &mut Studio| {
                    if resource.is_empty() {
                        studio.status = "Choose the resource this costs.".into();
                        return;
                    }
                    studio.set_play_spend(index, &resource, n);
                })
                .build(k)
                .key(format!("play-{index}-amount-{n}")),
        );
    }
    column.child(amounts)
}

/// An effect is one operation the procedure editor already lists.
fn blank_play_effect(s: &Studio, k: &Kit, index: usize) -> El {
    let current = s
        .selected_rule_entry()
        .and_then(|entry| entry.details.plays.get(index))
        .and_then(|play| play.effect.operation().map(str::to_string))
        .unwrap_or_default();
    let mut choices = row().w_full().gap(6.0).flex_wrap();
    for op in crate::procedure_ui::catalogued_operations() {
        let on = current == *op;
        let pick = (*op).to_string();
        choices = choices.child(
            Button::new(*op)
                .variant(if on {
                    ButtonVariant::Submit
                } else {
                    ButtonVariant::Outline
                })
                .on_press(move |studio: &mut Studio| studio.set_play_operation(index, &pick))
                .build(k)
                .key(format!("play-{index}-effect-{op}")),
        );
    }
    col()
        .w_full()
        .gap(6.0)
        .key(format!("play-{index}-effect"))
        .child(shell::kicker(k, "Effect"))
        .child(choices)
}

/// Set a field from a picked value, the same way typing it would.
fn write_text(s: &mut Studio, field: RuleField, value: &str) {
    s.drafts.insert(field.key(), rune::TextEdit::new(value));
    s.write_rule_field(field);
}

fn table_issues(entry: &Entry) -> Vec<String> {
    let mut spans = Vec::new();
    let mut issues = Vec::new();
    for (index, row) in entry.details.rows.iter().enumerate() {
        match band_span(&row.band) {
            Some((low, high)) if low <= high => spans.push((index, low, high)),
            Some(_) => issues.push(format!("Result {} runs backwards.", index + 1)),
            None => issues.push(format!("Result {} needs a number or a range.", index + 1)),
        }
        if row.effect.trim().is_empty() {
            issues.push(format!("Result {} has no effect.", index + 1));
        }
    }
    spans.sort_by_key(|span| span.1);
    for pair in spans.windows(2) {
        let (left, right) = (pair[0], pair[1]);
        if right.1 <= left.2 {
            issues.push(format!(
                "Results {} and {} overlap.",
                left.0 + 1,
                right.0 + 1
            ));
        } else if right.1 > left.2 + 1 {
            issues.push(format!("Gap from {} to {}.", left.2 + 1, right.1 - 1));
        }
    }
    issues
}

fn band_span(band: &str) -> Option<(i64, i64)> {
    let band = band.trim();
    if band.is_empty() {
        return None;
    }
    if let Some((low, high)) = band.split_once('-') {
        Some((low.trim().parse().ok()?, high.trim().parse().ok()?))
    } else {
        let one = band.parse().ok()?;
        Some((one, one))
    }
}

/// A result row's roll: one number, or a span of numbers.
fn roll_band(s: &Studio, k: &Kit, i: usize, band: &str, locked: bool) -> El {
    if locked {
        return read_field(k, "Roll", band);
    }
    let (low, high) = match band.trim().split_once('-') {
        Some((a, b)) => (a.trim().parse::<i64>().ok(), b.trim().parse::<i64>().ok()),
        None => {
            let one = band.trim().parse::<i64>().ok();
            (one, one)
        }
    };
    let compose = |low: i64, high: i64| {
        if low == high {
            low.to_string()
        } else {
            format!("{low}-{high}")
        }
    };
    row()
        .w_full()
        .gap(8.0)
        .flex_wrap()
        .child(pickers::number_opt(
            k,
            s,
            &format!("band-{i}-low"),
            "Roll from",
            low,
            1..=100,
            false,
            move |s, picked| {
                let from = picked.unwrap_or(1);
                write_text(
                    s,
                    RuleField::Band(i),
                    &compose(from, high.unwrap_or(from).max(from)),
                );
            },
        ))
        .child(pickers::number_opt(
            k,
            s,
            &format!("band-{i}-high"),
            "to",
            high,
            1..=100,
            false,
            move |s, picked| {
                let to = picked.unwrap_or(1);
                write_text(
                    s,
                    RuleField::Band(i),
                    &compose(low.unwrap_or(to).min(to), to),
                );
            },
        ))
}

fn button(
    k: &Kit,
    label: &str,
    key: &str,
    disabled: bool,
    action: impl Fn(&mut Studio) + 'static,
) -> El {
    Button::new(label)
        .variant(ButtonVariant::Outline)
        .disabled(disabled)
        .on_press(action)
        .build(k)
        .key(key)
}

fn add_list(k: &Kit, label: &str, list: &'static str, disabled: bool) -> El {
    button(k, label, &format!("add-{list}"), disabled, move |s| {
        s.update_rule_list(list, None)
    })
}

fn remove_list(k: &Kit, list: &'static str, i: usize, locked: bool) -> El {
    if locked {
        return col();
    }
    let label = match list {
        "names" => "Remove name",
        "plays" => "Remove play",
        _ => "Remove row",
    };
    button(k, label, &format!("remove-{list}-{i}"), false, move |s| {
        s.update_rule_list(list, Some(i))
    })
}

fn read_field(k: &Kit, label: &str, value: &str) -> El {
    if value.is_empty() {
        return col();
    }
    col()
        .gap(2.0)
        .child(shell::kicker(k, label))
        .child(shell::prose(k, value))
}

fn edit_field(
    s: &Studio,
    k: &Kit,
    entry: &Entry,
    field: RuleField,
    label: &str,
    multiline: bool,
) -> El {
    if entry.locked {
        return read_field(k, label, field.get(entry));
    }
    let key = field.key();
    let Some(edit) = s.drafts.get(&key) else {
        return col();
    };
    let edit_key = key.clone();
    let control = if multiline {
        TextArea::new(edit)
            .label(label)
            .width(None)
            .rows(2)
            .on_edit(move |s: &mut Studio| s.draft_mut(&edit_key))
            .on_change(move |s: &mut Studio, _| s.write_rule_field(field))
            .build(k)
    } else {
        TextInput::new(edit)
            .label(label)
            .width(None)
            .on_edit(move |s: &mut Studio| s.draft_mut(&edit_key))
            .on_change(move |s: &mut Studio, _| s.write_rule_field(field))
            .build(k)
    };
    Field::new().label(label).control(control).build(k).key(key)
}

fn select(
    s: &Studio,
    k: &Kit,
    key: &str,
    label: &str,
    current: &str,
    options: Vec<String>,
    choose: impl Fn(&mut Studio, &str) + 'static,
) -> El {
    let toggle = key.to_owned();
    let mut group = col()
        .w_full()
        .gap(4.0)
        .key(key)
        .child(shell::kicker(k, label))
        .child(button(k, current, "toggle-options", false, move |s| {
            if s.editor_menu == toggle {
                s.editor_menu.clear();
            } else {
                s.editor_menu.clone_from(&toggle);
            }
        }));
    if s.editor_menu == key {
        let choose = std::rc::Rc::new(choose);
        let mut choices = row().gap(4.0).flex_wrap();
        for (i, option) in options.into_iter().enumerate() {
            let value = option.clone();
            let choose = choose.clone();
            choices = choices.child(button(
                k,
                &option,
                &format!("option-{i}"),
                option == current,
                move |s| {
                    s.editor_menu.clear();
                    choose(s, &value);
                },
            ));
        }
        group = group.child(choices);
    }
    group
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Cx, Env, Runtime};

    fn view(s: &Studio, _: &mut Cx<Studio>) -> El {
        let mut layer = Vec::new();
        row()
            .w_full()
            .h_full()
            .child(workspace(s, &shell::theme()))
            .child(entry_inspector(s, &shell::theme(), &mut layer))
            .children(layer)
    }

    #[test]
    fn typed_inspector_replaces_the_read_only_reference_controls() {
        let mut s = Studio::sample();
        s.open_rules_book("dicebound");
        s.open_chapter("resolution");
        let mut rt = Runtime::new(
            s,
            view,
            (1200.0, 900.0),
            Env {
                system_dark: true,
                scale: 1.0,
            },
        );
        rt.frame(0.0);
        assert!(rt.find("remove-entry").is_none());
        assert!(rt.find("entry-shape").is_none());
        rt.state.add_rule_entry(EntryKind::Resolution);
        rt.invalidate();
        rt.frame(1.0 / 60.0);
        assert!(rt.find("remove-entry").is_some());
        assert!(rt.find("entry-shape").is_some());
        assert!(rt.find("die-sides").is_some());
    }
}
