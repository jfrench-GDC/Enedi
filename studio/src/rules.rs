//! The rules shelf, and one open book: chapters on the left, entries on the right.
//!
//! Chapters, screen layout, and declarative engine configuration are separate workspaces.

use rune::{El, col, row, text};
use rune_kit::shell::SidebarRow;
use rune_kit::{Button, ButtonVariant, Field, Kit, TextInput};

use crate::model::{Selection, Studio};
use crate::shell;

#[path = "rules_engine.rs"]
mod engine;
#[path = "table_designer.rs"]
mod designer;

pub fn panes(s: &Studio, k: &Kit) -> (El, El, El) {
    if s.book.is_some() && s.engine {
        (contents(s, k), engine::workspace(s, k), engine::inspector(s, k))
    } else if s.book.is_some() && s.screens {
        (contents(s, k), designer::workspace(s, k), screen_settings(s, k))
    } else if s.book.is_some() {
        (contents(s, k), chapter(s, k), entry_inspector(s, k))
    } else if s.rules_mine {
        (col().w(0.0), shelf(s, k), new_ruleset(s, k))
    } else {
        (col().w(0.0), shelf(s, k), shop_note(k))
    }
}

fn contents(s: &Studio, k: &Kit) -> El {
    let mut column = col()
        .w(200.0)
        .gap(2.0)
        .padding(8.0)
        .pl(shell::PAGE_INSET)
        .child(chapter_row(k, "Table Designer", "screens", s.screens, |s, _| {
            s.show_screens();
        }))
        .child(chapter_row(k, "Engine", "engine", s.engine, |s, _| {
            s.show_engine();
        }));
    if let Some(book) = s.open_book_doc() {
        for chapter in &book.chapters {
            let id = chapter.id.clone();
            let on = !s.screens && !s.engine && s.chapter == chapter.id;
            column = column.child(chapter_row(
                k,
                &chapter.title,
                &format!("chapter-{}", chapter.id),
                on,
                move |s, _| s.open_chapter(&id),
            ));
        }
    }
    column
}

fn chapter_row(
    k: &Kit,
    label: &str,
    key: &str,
    selected: bool,
    on_select: impl Fn(&mut Studio, &mut rune::Tx) + 'static,
) -> El {
    SidebarRow::new(label)
        .selected(selected)
        .on_select(on_select)
        .build(k)
        .key(key)
}

fn shop_note(k: &Kit) -> El {
    col()
        .w(280.0)
        .padding(16.0)
        .gap(12.0)
        .child(shell::prose(
            k,
            "Open a ruleset to see its chapters, screens, and engine status.",
        ))
}

fn shelf(s: &Studio, k: &Kit) -> El {
    let books = s.books.iter().filter(|book| {
        let held = s.book_archived(&book.id);
        held == s.archived_view && (s.archived_view || s.rules_mine || book.runs)
    });
    let mut cards = Vec::new();
    for book in books {
        let family = s.family_name(&book.family);
        let state = engine::runtime_label(book);
        let foot = format!("{family} · {state}");
        let id = book.id.clone();
        let on = s.book.as_deref() == Some(book.id.as_str());
        let archived = s.book_archived(&book.id);
        let restore_id = id.clone();
        let delete_id = id.clone();
        cards.push(
            col()
                .w(260.0)
                .gap(8.0)
                .child(
                    shell::cover(k, &book.name, &foot, on)
                        .on_press(move |s: &mut Studio| s.open_rules_book(&id))
                        .key(format!("book-{}", book.id)),
                )
                .child(shell::file_actions(
                    k,
                    archived,
                    format!("archive-book-{}", book.id),
                    format!("delete-book-{}", book.id),
                    move |s| s.archive_book(&restore_id),
                    move |s| s.delete_book(&delete_id),
                )),
        );
    }
    shell::scrolling(
        col()
            .w_full()
            .padding(16.0)
            .pl(shell::PAGE_INSET)
            .gap(16.0)
            .child({
                let mut header = row().w_full().items_center();
                if !s.rules_mine {
                    header = header.child(shell::kicker(k, "On this machine").grow(1.0));
                } else {
                    header = header.child(rune::el().grow(1.0));
                }
                header.child(shell::archived_pill(k, s.archived_view))
            })
            .child(shell::cover_rows(cards))
            .child(status(s, k)),
    )
}

fn new_ruleset(s: &Studio, k: &Kit) -> El {
    let mut families = col().key("family").w_full().gap(6.0);
    for family in &s.families {
        let id = family.id.clone();
        let selected = s.draft_family == family.id;
        families = families.child(
            Button::new(family.name.clone())
                .variant(if selected {
                    ButtonVariant::Submit
                } else {
                    ButtonVariant::Outline
                })
                .on_press(move |s: &mut Studio| s.draft_family = id.clone())
                .build(k)
                .key(format!("family-{}", family.id)),
        );
    }
    shell::scrolling(
        col()
            .key("new-ruleset")
            .w_full()
            .padding(16.0)
            .gap(14.0)
            .child(shell::stack_title(k, "New ruleset"))
            .child(shell::prose(
                k,
                "The family chooses the starting chapters. To configure mechanics, open Engine in the new book.",
            ))
            .child(
                Field::new()
                    .label("Name")
                    .control(
                        TextInput::new(&s.draft_name)
                            .label("Name")
                            .placeholder("Name the book")
                            .width(None)
                            .on_edit(|s: &mut Studio| &mut s.draft_name)
                            .build(k),
                    )
                    .build(k),
            )
            .child(families)
            .child(
                Button::new("Write it down")
                    .variant(ButtonVariant::Submit)
                    .on_press(|s: &mut Studio| s.write_ruleset())
                    .build(k)
                    .key("write-ruleset"),
            ),
    )
}

fn chapter(s: &Studio, k: &Kit) -> El {
    let Some(chapter) = s.current_chapter() else {
        return col()
            .padding(24.0)
            .child(shell::prose(k, "This book has no such chapter."));
    };
    let mut cards = Vec::new();
    for entry in &chapter.entries {
        let id = entry.id.clone();
        let runs = if entry.runs {
            "Runs on this table"
        } else {
            "Written, not run"
        };
        let on = matches!(&s.selection, Selection::Entry { id: selected, .. } if selected == &entry.id);
        cards.push(
            shell::cover(k, &entry.title, &format!("{} · {runs}", entry.kind), on)
                .on_press(move |s: &mut Studio| s.select_entry(&id))
                .key(format!("entry-{}", entry.id)),
        );
    }
    let entries = if cards.is_empty() {
        shell::prose(k, "This chapter is empty.")
    } else {
        shell::cover_rows(cards).key("entries")
    };
    shell::scrolling(
        col()
            .w_full()
            .padding(24.0)
            .pl(shell::PAGE_INSET)
            .gap(12.0)
            .child(shell::kicker(k, &chapter.title))
            .child(shell::prose(k, &chapter.about))
            .child(entries)
            .child(status(s, k)),
    )
}

fn entry_inspector(s: &Studio, k: &Kit) -> El {
    let runs = s.open_book_doc().map(|b| b.runs).unwrap_or(false);
    let mark = if runs {
        "This book runs on the table. An entry the engine already owns stays marked."
    } else {
        "Writing a chapter does not change mechanics. Open Engine for this ruleset’s runtime status."
    };
    let active = match &s.selection {
        Selection::Entry { chapter, id, .. } => s.open_book_doc()
            .and_then(|book| book.chapters.iter().find(|row| row.id == *chapter))
            .and_then(|chapter| chapter.entries.iter().find(|entry| entry.id == *id)),
        _ => None,
    };
    let inspector = col()
        .key("entry-inspector")
        .w_full()
        .padding(16.0)
        .gap(14.0)
        .child(shell::stack_title(k, "Entry"))
        .child(shell::prose(k, mark));
    if let Some(entry) = active.filter(|entry| entry.locked) {
        inspector.child(shell::kicker(k, "Engine-owned"))
            .child(shell::stack_title(k, &entry.title))
            .child(shell::prose(k, &entry.text))
    } else {
        inspector.child(shell::name_field(k, s, "Title"))
            .child(shell::body_field(k, s, "Text"))
    }
}

fn screen_settings(s: &Studio, k: &Kit) -> El {
    let Some(book) = s.open_book_doc() else {
        return col()
            .padding(24.0)
            .child(shell::prose(k, "Open a ruleset."));
    };
    let mut rail = col().w_full().gap(6.0).child(shell::kicker(k, "Player tab labels"));
    for tab in &book.screens.rail {
        let Some(draft) = s.rules_rail_drafts.get(&tab.id) else { continue };
        let edit = tab.id.clone();
        let change = tab.id.clone();
        let label = format!("{} label", tab.id);
        rail = rail.child(Field::new().label(&label).control(
            TextInput::new(draft).label(&label).width(Some(220.0))
                .on_edit(move |s: &mut Studio| s.edit_rules_rail(&edit))
                .on_change(move |s: &mut Studio, _| s.write_rules_rail(&change))
                .build(k).key(format!("rail-label-{}", tab.id)),
        ).build(k));
    }
    let mut flags = row().gap(6.0).flex_wrap();
    for (key, label) in [("hands", "Hands"), ("reactions", "Reactions"),
        ("improvised", "Improvised"), ("sanity", "Sanity"), ("conditions", "Conditions")] {
        if let Some(on) = book.flags.get(key) {
            flags = flags.child(Button::new(format!("{label}: {}", if *on { "On" } else { "Off" }))
                .variant(if *on { ButtonVariant::Submit } else { ButtonVariant::Outline })
                .on_press(move |s: &mut Studio| s.toggle_rules_flag(key))
                .build(k).key(format!("rules-flag-{key}")));
        }
    }
    let page = col()
        .w_full()
        .padding(16.0)
        .gap(14.0)
        .key("screen-settings")
        .child(shell::stack_title(k, "Table settings"))
        .child(rail)
        .child(shell::kicker(k, "Mechanics and visibility"))
        .child(flags)
        .child(profile_fields(s, k, book));
    let page = if book.built_in {
        let confirm = s.pending_delete.as_deref() == Some(&format!("reset-rules:{}", book.id));
        let mut actions = row().gap(8.0).child(Button::new(if confirm { "Confirm restore defaults" } else { "Restore built-in defaults" })
            .variant(ButtonVariant::Outline).on_press(|s: &mut Studio| s.reset_rules_profile())
            .build(k).key("restore-rules"));
        if confirm {
            actions = actions.child(Button::new("Cancel").variant(ButtonVariant::Outline)
                .on_press(|s: &mut Studio| s.pending_delete = None).build(k));
        }
        page.child(actions)
    } else {
        page
    };
    shell::scrolling(page)
}

fn profile_fields(s: &Studio, k: &Kit, book: &crate::model::Book) -> El {
    let mut group = col().w_full().gap(8.0);
    for (wait, heading) in [(false, "Engine values"), (true, "Waiting lines")] {
        group = group.child(shell::kicker(k, heading));
        if !wait {
            group = group.child(shell::prose(k, "Keep the original value type: numbers, true/false, and lists or maps use JSON. Text values do not need quotes."));
        }
        let keys: Vec<_> = if wait { book.wait_lines.keys().collect() } else { book.mechanics.keys().collect() };
        for key in keys {
            let Some(draft) = s.rules_value_drafts.get(&(wait, key.clone())) else { continue; };
            let id = key.clone();
            let label = key.replace('_', " ");
            group = group.child(Field::new().label(&label).control(
                TextInput::new(draft).label(&label).width(None)
                    .on_edit(move |s: &mut Studio| s.edit_rules_value(wait, &id))
                    .on_change(|s: &mut Studio, _| s.dirty = true)
                    .build(k).key(format!("profile-{wait}-{key}")),
            ).build(k));
        }
    }
    group
}

fn status(s: &Studio, k: &Kit) -> El {
    text(s.status.clone())
        .key("status-line")
        .font(k.ty.small)
        .color(k.c.text_muted)
        .wrap()
}
