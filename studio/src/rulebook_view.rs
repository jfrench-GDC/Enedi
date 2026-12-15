use rune::{El, col, row};
use rune_kit::{Button, ButtonVariant, Field, Kit, NumberField, TextArea, TextInput};

use crate::model::{Entry, EntryKind, LANDS_ON, RuleField, SHAPES, Studio};
use crate::pickers;
use crate::shell;

pub(super) fn chapter(s: &Studio, k: &Kit) -> El {
    let Some(book) = s.open_book_doc() else {
        return col();
    };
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
    let mut page = col()
        .w_full()
        .min_w(0.0)
        .padding(24.0)
        .pl(shell::PAGE_INSET)
        .gap(12.0)
        .child(super::status(s, k));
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
            entries = entries.child(shell::prose(
                k,
                "Empty chapter. Add an entry.",
            ));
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
    shell::scrolling(page.child(add))
}

/// One ruleset entry as readable document content (HTML `paintPage` style), not a shelf cover.
fn entry_article(s: &Studio, k: &Kit, entry: &Entry) -> El {
    let id = entry.id.clone();
    let on = s.selected_rule_entry().is_some_and(|row| row.id == id);
    let status = if entry.locked {
        "Run by the engine"
    } else if procedure_runs(s, &entry.id) {
        "Runs"
    } else {
        "Written"
    };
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
        .padding(16.0)
        .radius(2.0)
        .fill(if on {
            shell::color("#243447")
        } else {
            shell::color("#121A24")
        })
        .border(
            if on { 2.0 } else { 1.0 },
            if on {
                shell::color("#C6A15A")
            } else {
                shell::color("#243447")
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
        .radius(2.0)
        .border(1.0, if on { shell::color("#C6A15A") } else { shell::cream().alpha(0.10) })
        .child(shell::kicker_inline(k, "Engine"))
        .child(
            col()
                .grow(1.0)
                .min_w(0.0)
                .child(shell::prose(k, &format!("{} · numbers in {section}", entry.display_title()))),
        )
        .on_press(move |s: &mut Studio| {
            s.select_entry(&id);
            s.inspector.set_open(true);
        })
        .help("Numbers for this rule are set under Engine")
        .key(format!("entry-{}", entry.id))
}

/// Said once at the top of a chapter that has rules the engine runs.
fn engine_note(s: &Studio, k: &Kit, chapter: &crate::model::Chapter) -> El {
    let engine = chapter.entries.iter().filter(|e| e.locked || e.kind == "bound").count();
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
        return column.child(shell::prose(k, "Add a rule and the book will read it back."));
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
        block = block.child(shell::prose(k, &section.generated).key(format!("book-line-{}", section.id)));
    } else {
        block = block.child(shell::prose(k, &sentence).key(format!("book-sentence-{}", section.id)));
    }
    if stale {
        block = block
            .child(
                shell::prose(k, "This sentence is stale. The rule underneath it changed.")
                    .key(format!("book-stale-{}", section.id)),
            )
            .child(shell::prose(k, &section.generated).key(format!("book-generated-{}", section.id)));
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
    s.mechanic("procedures")
        .and_then(|doc| doc.get("procedures").and_then(|value| value.as_array()).cloned())
        .is_some_and(|rows| rows.iter().any(|row| row.get("id").and_then(|value| value.as_str()) == Some(id)))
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

pub(super) fn entry_inspector(s: &Studio, k: &Kit, layer: &mut Vec<El>) -> El {
    let mut page = col()
        .w_full()
        .min_w(0.0)
        .padding(16.0)
        .gap(10.0)
        .clip_soft(0.0);
    let Some((chapter, entry)) = s.current_chapter().zip(s.selected_rule_entry()) else {
        if let Some(book) = s.open_book_doc() {
            return page
                .child(shell::prose(k, "Select an entry to read or edit it."))
                .child(super::ruleset_art(s, k, book, layer));
        }
        return page.child(shell::prose(k, "Select an entry to read or edit it."));
    };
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
                    if locked { "Engine rule · read only" } else { "Entry" },
                ))
                .child(shell::stack_title(k, entry.display_title())),
        )
        .child(tools);
    let entry_id = entry.id.clone();
    let runs = if locked { "Run by the engine".to_string() } else if procedure_runs(s, &entry.id) {
        "Runs".to_string()
    } else {
        "Written".to_string()
    };
    page = page
        .key(format!("entry-inspector-{}", entry.id))
        .child(header)
        .child(shell::kicker(k, &runs))
        .child(
            Button::new("Open in Engine")
                .variant(ButtonVariant::Outline)
                .on_press(move |studio: &mut Studio| studio.open_entry_in_engine(&entry_id))
                .build(k)
                .key("open-in-engine"),
        )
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
            });
        }
        "card" => {
            content = content.child(if locked {
                read_field(k, "Card type", &d.card_type)
            } else {
                let mut options: Vec<String> =
                    CARD_TYPES.iter().map(|value| (*value).to_string()).collect();
                if !d.card_type.is_empty() && !options.contains(&d.card_type) {
                    options.push(d.card_type.clone());
                }
                select(s, k, "entry-card-type", "Card type", &d.card_type, options, |s, value| {
                    write_text(s, RuleField::CardType, value)
                })
            });
            for i in 0..d.plays.len() {
                content = content
                    .child(shell::kicker(k, &format!("Play {}", i + 1)))
                    .child(field(PlayName(i), "Name", false))
                    .child(field(PlayCost(i), "Cost", false))
                    .child(if d.plays[i].effect.is_versioned() {
                        field(PlayTarget(i), "Target", false)
                    } else {
                        field(PlayEffect(i), "Effect", true)
                    })
                    .child(remove_list(k, "plays", i, locked));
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
        }
        _ => {}
    }
    content
}

const CARD_TYPES: &[&str] = &["Item", "Ailment", "Spell", "Boon", "Curse"];
const DICE: &[&str] = &["d4", "d6", "d8", "d10", "d12", "d20", "d100"];

/// Set a field from a picked value, the same way typing it would.
fn write_text(s: &mut Studio, field: RuleField, value: &str) {
    s.drafts.insert(field.key(), rune::TextEdit::new(value));
    s.write_rule_field(field);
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
        if low == high { low.to_string() } else { format!("{low}-{high}") }
    };
    row()
        .w_full()
        .gap(8.0)
        .flex_wrap()
        .child(pickers::number_opt(
            k, s, &format!("band-{i}-low"), "Roll from", low, 1..=100, false,
            move |s, picked| {
                let from = picked.unwrap_or(1);
                write_text(s, RuleField::Band(i), &compose(from, high.unwrap_or(from).max(from)));
            },
        ))
        .child(pickers::number_opt(
            k, s, &format!("band-{i}-high"), "to", high, 1..=100, false,
            move |s, picked| {
                let to = picked.unwrap_or(1);
                write_text(s, RuleField::Band(i), &compose(low.unwrap_or(to).min(to), to));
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
            .child(chapter(s, &shell::theme()))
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
        assert!(rt.find("dice").is_some());
    }
}
