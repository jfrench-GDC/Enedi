//! The rules shelf, and one open book: chapters on the left, entries on the right.
//!
//! Chapters, screen layout, and declarative engine configuration are separate workspaces.

use rune::{El, col, row, text};
use rune_kit::shell::SidebarRow;
use rune_kit::{Button, ButtonVariant, Field, Kit, TextInput};

use crate::model::{ScreenZone, Selection, Studio};
use crate::shell;

#[path = "rules_engine.rs"]
mod engine;

pub fn panes(s: &Studio, k: &Kit) -> (El, El, El) {
    if s.book.is_some() && s.engine {
        (contents(s, k), engine::workspace(s, k), engine::inspector(s, k))
    } else if s.book.is_some() && s.screens {
        (contents(s, k), screens(s, k), screen_inspector(s, k))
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
        .child(chapter_row(k, "Screens", "screens", s.screens, |s, _| {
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

fn screens(s: &Studio, k: &Kit) -> El {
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
    let mut flags = row().gap(6.0);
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
        .padding(24.0)
        .pl(shell::PAGE_INSET)
        .gap(14.0)
        .child(shell::kicker(k, "Screens"))
        .child(shell::prose(
            k,
            "This is a draft preview. Save to publish these settings to the shared player and GM desks. Reference rulesets remain reference-only.",
        ))
        .child(rail)
        .child(shell::kicker(k, "Mechanics and visibility"))
        .child(flags)
        .child(shell::kicker(k, "Player"))
        .child(zone_strip(s, k, "player", &book.screens.player))
        .child(shell::kicker(k, "GM"))
        .child(zone_strip(s, k, "gm", &book.screens.gm))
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
    shell::scrolling(page.child(status(s, k)))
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

fn block_gate(id: &str) -> &'static str {
    match id {
        "scene" | "seen" => "Story column",
        "actions" => "Play strip for this sheet",
        "improvised" => "When objects within reach are on",
        "reactions" => "When reactions are on",
        "conditions" => "When conditions are on",
        "hands" => "When hands are on",
        "sheet" => "The sheet this ruleset names",
        "narration" => "The story on the left",
        _ => "On this tab",
    }
}

fn zone_strip(s: &Studio, k: &Kit, face: &str, zones: &[ScreenZone]) -> El {
    let mut strip = row().w_full().gap(8.0);
    for zone in zones {
        if zone.id == "off" && zone.blocks.is_empty() {
            continue;
        }
        let mut column = col()
            .w(148.0)
            .gap(6.0)
            .padding(8.0)
            .radius(8.0)
            .fill(k.c.layer_01)
            .child(shell::kicker(k, &zone.title));
        if zone.blocks.is_empty() {
            column = column.child(shell::prose(k, "Nothing on this tab."));
        }
        for block in &zone.blocks {
            let id = block.id.clone();
            let face_id = face.to_string();
            let selected = matches!(
                &s.selection,
                Selection::ScreenBlock { face: selected_face, id: selected_id }
                    if selected_face == face && selected_id == &block.id
            );
            let fill = if selected { k.c.layer_02 } else { k.c.layer_01 };
            column = column.child(
                col()
                    .w_full()
                    .padding(12.0)
                    .radius(8.0)
                    .fill(fill)
                    .gap(4.0)
                    .on_press(move |s: &mut Studio| s.select_screen_block(&face_id, &id))
                    .child(shell::prose(k, &block.title))
                    .child(shell::kicker(k, block_gate(&block.id)))
                    .key(format!("block-{face}-{}", block.id)),
            );
        }
        strip = strip.child(column);
    }
    strip
}

fn screen_inspector(s: &Studio, k: &Kit) -> El {
    let mut column = col()
        .key("screen-inspector")
        .w_full()
        .padding(16.0)
        .gap(10.0)
        .child(shell::stack_title(k, "Screen"))
        .child(shell::prose(
            k,
            "Move a block to another tab, or off the screen. On the live desk, Edit writes the current place back to the scenario.",
        ));
    if let Selection::ScreenBlock { face, id } = &s.selection {
        let face = face.clone();
        let id = id.clone();
        let targets: Vec<(String, String)> = s
            .open_book_doc()
            .map(|book| {
                let zones = if face == "gm" {
                    &book.screens.gm
                } else {
                    &book.screens.player
                };
                zones
                    .iter()
                    .map(|zone| (zone.id.clone(), zone.title.clone()))
                    .collect()
            })
            .unwrap_or_default();
        for (zone_id, title) in targets {
            let face_id = face.clone();
            let block_id = id.clone();
            let zone = zone_id.clone();
            column = column.child(
                Button::new(format!("Move to {title}"))
                    .variant(ButtonVariant::Outline)
                    .on_press(move |s: &mut Studio| {
                        s.move_screen_block(&face_id, &block_id, &zone);
                    })
                    .build(k)
                    .key(format!("move-{face}-{zone_id}")),
            );
        }
    }
    shell::scrolling(column)
}

fn status(s: &Studio, k: &Kit) -> El {
    text(s.status.clone())
        .key("status-line")
        .font(k.ty.small)
        .color(k.c.text_muted)
        .wrap()
}
