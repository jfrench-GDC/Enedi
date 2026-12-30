//! Typed editor for the version-one rules host and its extensions.

use std::collections::BTreeMap;

use rune::{El, TextEdit, col, row};
use rune_kit::{Button, ButtonVariant, Field, Kit, NumberField, NumberFieldState, TextInput};

use crate::model::{
    Book, DraftEffect, DraftQuorum, DraftRoll, EngineDraft, EngineSpec, KernelSpec, Studio,
    number_edit,
};
use crate::shell;

pub(super) fn runtime_label(book: &Book) -> &'static str {
    match (book.built_in, book.runs, book.runtime_status.as_str()) {
        (true, _, _) if !book.plays_by_steps() => "Built-in engine",
        (_, _, "invalid") => "Invalid engine settings",
        (_, _, "authored") => "Authored engine · runs on this table",
        (_, true, _) => "Runs on this table",
        (_, _, "validated") => "Validated · not live",
        _ if book.kernels.is_some() => "Engine settings · not live",
        _ => "Book only",
    }
}

/// What an authored ruleset's engine is, in the words of the family it runs on.
fn authored_line(book: &Book) -> &'static str {
    match book.older_family() {
        "storyteller" => {
            "Authored Storyteller. Difficulty and sheet lists are on Values. Act rolls Attribute+Ability."
        }
        "pool" => {
            "Authored dice pool. Hit faces and sheet lists are on Values. Act rolls Attribute+Skill."
        }
        "brp" => {
            "Runs the percentile engine: roll under, with hard and extreme successes. Profile values are on Values."
        }
        "d20" | "fourth" | "fifth" => {
            "Runs the d20 engine: roll, add the rating, beat the target. Difficulties and sheet lists are on Values."
        }
        "fate" => {
            "Runs the Fate engine: four Fate dice plus the rating against opposition. Profile values are on Values."
        }
        "osr" => {
            "Runs the old-school engine: saves, chance rolls and reaction tables. Profile values are on Values."
        }
        "gurps" => "Runs the 3d6 roll-under engine. Profile values are on Values.",
        "fitd" | "ore" | "gumshoe" | "icrpg" | "tiny" | "amber" => {
            "Runs this family's own dice engine at the table. Profile values are on Values."
        }
        "dicebound" => {
            "Runs the Dicebound engine: a pool of dice is spent on a d20 check against the room. Profile values are on Values."
        }
        _ => "Runs this family's own engine at the table. Profile values are on Values.",
    }
}

pub(super) fn workspace(s: &Studio, k: &Kit) -> El {
    let Some(book) = s.open_book_doc() else {
        return col();
    };
    let pane = crate::procedure_ui::pane(s);
    let heading = match pane.as_str() {
        "procedures" => "Procedures",
        "values" => "Values",
        _ => "Engine",
    };
    let paper_k = shell::paper_kit();
    if pane == "procedures" {
        let (kicker, title) = if s.design_tool() == Some(crate::model::DesignTool::TryIt) {
            ("Verification  /  Sandbox".into(), "Try It".into())
        } else {
            crate::procedure_ui::hero_title(s)
        };
        let mut body = col()
            .w_full()
            .min_w(0.0)
            .gap(14.0)
            .key(format!("engine-{}", book.id));
        if crate::procedure_ui::shows_switch(s) {
            body = body.child(crate::procedure_ui::pane_switch(s, &paper_k));
        }
        return crate::paper::page(
            &paper_k,
            &crate::procedure_ui::scroll_key(s),
            &kicker,
            &title,
            body.child(crate::procedure_ui::catalog(s, &paper_k)),
        );
    }
    if pane == "values" {
        if let Some(page) = crate::procedure_ui::author::values(s, &paper_k) {
            return page;
        }
        return crate::paper::page(
            &paper_k,
            "engine-values-scroll",
            "Ruleset / Shared inputs",
            "Engine values",
            col()
                .w_full()
                .min_w(0.0)
                .gap(14.0)
                .key(format!("engine-{}", book.id))
                .child(crate::procedure_ui::author::value_tabs(s, &paper_k))
                .child(crate::paper::lead(
                    &paper_k,
                    "Mapped settings are editable. Bound operations read only their selected inputs. The preview uses the sheet for proficiency.",
                ))
                .child(super::profile_fields(s, &paper_k, book, false))
                .child(super::profile_fields(s, &paper_k, book, true)),
        );
    }
    let page = col()
        .key(format!("engine-{}", book.id))
        .w_full()
        .min_w(0.0)
        .padding(24.0)
        .pl(shell::PAGE_INSET)
        .gap(14.0)
        .child(shell::stack_title(k, heading))
        .child(shell::kicker(k, runtime_label(book)))
        .child(crate::procedure_ui::pane_switch(s, k));
    let Some(draft) = s.engine_draft() else {
        let pool = s.can_start_engine();
        let cards = s.can_start_engine_named(KernelSpec::CARD_TEMPLATE);
        let quorum = s.can_start_engine_named(EngineSpec::QUORUM);
        let authored = s.can_enable_authored_pool();
        // Book-only rules compile from the rules the author adds. The dice,
        // pool, card, and quorum starters stay only for a declarative kernel
        // that is already on the book; they are not how a blank book rolls.
        let from_rules = s.compiles_from_rules();
        let kernel_draft = book.kernels.is_some() || book.runtime_status == "declarative";
        let explanation = if book.built_in {
            "Built-in runtime. Procedures and values are the Ruleset rows. Table Designer sets the layout."
        } else if book.runtime_status == "invalid" {
            "Saved engine is invalid."
        } else if book.runtime_status == "authored" || book.runtime_status == "builtin" {
            authored_line(book)
        } else if book.kernels.is_some() {
            "This engine can't be edited here."
        } else if from_rules {
            "Add rules in the book. Compilation writes the plan, and it rolls when a reachable path exists."
        } else if !s.families.iter().any(|family| family.id == book.family) {
            "Reference book. Make a ruleset from a supported family."
        } else if kernel_draft && (authored || pool || cards || quorum) {
            "No engine yet. Pick a starter: Dice pool for attribute+skill hits, or a declarative host."
        } else {
            "No compatible starter."
        };
        let mut starters = buttons();
        if kernel_draft && !from_rules && authored {
            starters = starters.child(button(
                k,
                "Dice pool",
                "engine-start-authored-pool",
                true,
                false,
                |s| s.enable_authored_pool(),
            ));
        }
        if kernel_draft && !from_rules && pool {
            starters = starters.child(button(
                k,
                "Pool & roll",
                "engine-start",
                !authored,
                false,
                |s| s.start_engine(),
            ));
        }
        if kernel_draft && !from_rules && cards {
            starters = starters.child(button(
                k,
                "Card struggle",
                "engine-start-cards",
                false,
                false,
                |s| s.start_engine_named(KernelSpec::CARD_TEMPLATE),
            ));
        }
        if kernel_draft && !from_rules && quorum {
            starters = starters.child(button(
                k,
                "Quorum",
                "engine-start-quorum",
                false,
                false,
                |s| s.start_engine_named(EngineSpec::QUORUM),
            ));
        }
        return shell::scrolling(page.child(shell::prose(k, explanation)).child(starters));
    };

    let dirty = draft.dirty();
    let mut page = page
        .child(shell::prose(
            k,
            if draft.quorum.is_some() {
                "Quorum protocol · version 1"
            } else if draft.struggle.is_some() {
                "Pool, spend, roll, and card struggle · version 1"
            } else {
                "Pool, spend, and roll · version 1"
            },
        ))
        .child(
            buttons()
                .child(button(k, "Save engine", "engine-save", true, !dirty, |s| {
                    s.save_engine()
                }))
                .child(button(
                    k,
                    "Discard draft",
                    "engine-discard",
                    false,
                    !dirty,
                    |s| s.discard_engine(),
                ))
                .child(shell::kicker(
                    k,
                    if dirty {
                        "Unsaved engine draft"
                    } else {
                        "Engine saved"
                    },
                )),
        );
    if book.revision.is_empty() {
        page = page.child(shell::prose(
            k,
            "The first save creates this ruleset and also saves its current Book and Screens.",
        ));
    }
    if !draft.note.is_empty() {
        page = page.child(shell::prose(k, &draft.note).key("engine-note"));
    }
    if let Some(quorum) = &draft.quorum {
        if book.family != "quorum" {
            page = page.child(shell::prose(
                k,
                "Saving this starter changes the ruleset to the Quorum family and enables its protocol screens.",
            ));
        }
        return shell::scrolling(page.child(quorum_editor(s, k, draft, quorum)));
    }

    let mut choices = buttons();
    for action in &draft.actions {
        let id = action.id.clone();
        choices = choices.child(button(
            k,
            label(&action.label, &action.id),
            format!("choose-{id}"),
            draft.action == id,
            false,
            move |s| s.engine_edit().select(&id),
        ));
    }
    page = page
        .child(shell::kicker(k, "Actions"))
        .child(choices)
        .child(button(
            k,
            "Add action",
            "engine-add-action",
            false,
            draft.actions.len() >= 32,
            |s| s.engine_edit().add_action(),
        ));
    if let Some(index) = draft
        .actions
        .iter()
        .position(|action| action.id == draft.action)
    {
        page = page.child(action_editor(s, k, draft, index));
    }
    page = page
        .child(shell::kicker(k, "Resources"))
        .child(shell::prose(
            k,
            "Starting pools. Costs come from the actor.",
        ));
    for (index, resource) in draft.resources.iter().enumerate() {
        let panel = panel(k)
            .key(format!("resource-panel-{}", resource.id))
            .child(shell::kicker(k, &resource.id))
            .child(name_field(
                k,
                &resource.label,
                "Resource name",
                "name",
                move |s| &mut s.engine_edit().resources[index].label,
            ))
            .child(
                buttons()
                    .child(number_field(
                        k,
                        &resource.initial,
                        "Starting amount",
                        "initial",
                        0..=1000,
                        move |s| &mut s.engine_edit().resources[index].initial,
                    ))
                    .child(number_field(
                        k,
                        &resource.maximum,
                        "Maximum",
                        "maximum",
                        1..=1000,
                        move |s| &mut s.engine_edit().resources[index].maximum,
                    )),
            )
            .child(order(
                k,
                index,
                draft.resources.len(),
                draft.struggle.is_none() && draft.resources.len() <= 1,
                move |s, next| {
                    let draft = s.engine_edit();
                    draft.resources.swap(index, next);
                    draft.changed();
                },
                move |s| s.engine_edit().remove_resource(index),
            ));
        page = page.child(panel);
    }
    page = page.child(button(
        k,
        "Add resource",
        "engine-add-resource",
        false,
        draft.resources.len() >= 32,
        |s| s.engine_edit().add_resource(),
    ));
    shell::scrolling(
        page.child(track_editor(s, k, draft))
            .child(struggle_editor(s, k, draft)),
    )
}

pub(super) fn inspector(s: &Studio, k: &Kit) -> El {
    if s.design_tool() == Some(crate::model::DesignTool::TryIt) {
        return crate::procedure_ui::try_inspector(s, k);
    }
    if crate::procedure_ui::pane(s) == "values" {
        let side = if let Some(panel) = crate::procedure_ui::author::value_inspector(s, k) {
            panel
        } else {
            rules_value_side(s, k)
        };
        return col()
            .w_full()
            .min_h(0.0)
            .child(sample_roll(s, k))
            .child(side);
    }
    if crate::procedure_ui::pane(s) == "procedures" {
        return crate::procedure_ui::inspector(s, k);
    }
    if let Some(draft) = s.engine_draft() {
        if let Some(quorum) = &draft.quorum {
            return quorum_inspector(k, draft, quorum);
        }
    }
    let mut panel = col()
        .key("engine-inspector")
        .w_full()
        .min_w(0.0)
        .padding(16.0)
        .gap(10.0)
        .child(shell::stack_title(k, "Sample"))
        .child(shell::prose(k, "Draft preview. Nothing is saved."));
    let Some(draft) = s.engine_draft() else {
        if let Some(book) = s.open_book_doc().filter(|book| !book.mechanics.is_empty()) {
            return shell::scrolling(values_sample(s, k, book));
        }
        let note = s
            .open_book_doc()
            .map(|book| {
                if book.built_in {
                    "Built-in. Open Screens for layout."
                } else if book.runtime_status == "invalid" {
                    "Fix the saved engine first."
                } else if s.compiles_from_rules() {
                    "Add rules. The book compiles a plan when a path can run."
                } else {
                    "Pick a starter to unlock sample rolls."
                }
            })
            .unwrap_or("Open a ruleset.");
        return shell::scrolling(panel.child(shell::prose(k, note)));
    };
    if let Some(preview) = &draft.preview {
        let result = match (preview.roll, &preview.outcome) {
            (Some(face), Some(outcome)) => format!("Rolled {face} · {}", outcome.label),
            (None, Some(outcome)) => format!("Card struggle · {}", outcome.label),
            (Some(face), None) => format!(
                "Rolled {face} · {}",
                if preview.hit == Some(true) {
                    "Hit"
                } else {
                    "Miss"
                },
            ),
            (None, None) => "No roll · automatic hit".into(),
        };
        let target = if preview.target == "player" {
            "acting player"
        } else {
            "sample target"
        };
        panel = panel
            .child(shell::kicker(k, &result))
            .child(shell::prose(k, &format!("Target: {target}")));
        if let Some(contest) = &preview.struggle {
            let card = draft
                .struggle
                .as_ref()
                .and_then(|struggle| struggle.cards.iter().find(|card| card.id == contest.card))
                .map_or(contest.card.as_str(), |card| label(&card.label, &card.id));
            panel = panel.child(shell::prose(
                k,
                &format!(
                    "{card} · {} · committed {} · strength {} vs opposition {}",
                    icon_label(&contest.icon),
                    contest.icon_cost,
                    contest.strength,
                    contest.opposition,
                ),
            ));
        }
        for (id, name) in [
            ("player", "Acting player"),
            ("sample_target", "Sample target"),
        ] {
            panel = panel.child(shell::kicker(k, name));
            let pools = draft
                .resources
                .iter()
                .map(|limit| (limit, &preview.before, &preview.balances));
            let tracks = draft
                .tracks
                .iter()
                .map(|track| (&track.limit, &preview.before_tracks, &preview.tracks));
            for (limit, before, after) in pools.chain(tracks) {
                if let (Some(before), Some(after)) = (
                    before.get(id).and_then(|row| row.get(&limit.id)),
                    after.get(id).and_then(|row| row.get(&limit.id)),
                ) {
                    panel = panel.child(shell::prose(
                        k,
                        &format!("{}: {before} → {after}", label(&limit.label, &limit.id)),
                    ));
                }
            }
            if let (Some(before), Some(after), Some(struggle)) = (
                preview.before_hands.get(id),
                preview.hands.get(id),
                &draft.struggle,
            ) {
                let names = |hand: &[String]| {
                    if hand.is_empty() {
                        return "empty".to_owned();
                    }
                    hand.iter()
                        .map(|id| {
                            struggle
                                .cards
                                .iter()
                                .find(|card| card.id == *id)
                                .map_or(id.as_str(), |card| label(&card.label, &card.id))
                        })
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                panel = panel.child(shell::prose(
                    k,
                    &format!("Hand: {} → {}", names(before), names(after)),
                ));
            }
        }
    } else if !draft.note.is_empty() {
        panel = panel.child(shell::prose(k, &draft.note));
    } else {
        panel = panel.child(shell::prose(
            k,
            "No sample roll yet. Use Preview in the middle pane after you configure the draft.",
        ));
    }
    shell::scrolling(panel)
}

fn rules_value_side(s: &Studio, k: &Kit) -> El {
    let Some(book) = s.open_book_doc() else {
        return col().key("engine-inspector");
    };
    let numbers: Vec<(String, i64)> = book
        .mechanics
        .iter()
        .filter_map(|(key, value)| {
            if key == "procedures" || crate::procedure_ui::family_setting(key) {
                return None;
            }
            value.as_i64().map(|amount| (key.clone(), amount))
        })
        .collect();
    let focus = s
        .drafts
        .get("@engine.rule")
        .map(|edit| edit.text.clone())
        .unwrap_or_default();
    let current = numbers
        .iter()
        .find(|(id, _)| id == &focus)
        .cloned()
        .or_else(|| numbers.first().cloned());
    let title = current
        .as_ref()
        .map(|(id, _)| id.clone())
        .unwrap_or_else(|| "Shared inputs".into());
    let mut panel = col()
        .key("engine-inspector")
        .w_full()
        .min_w(0.0)
        .padding(16.0)
        .gap(10.0)
        .child(shell::kicker(k, "Engine value"))
        .child(crate::paper::side_title(k, &title));
    if let Some((id, amount)) = current {
        let amount_id = id.clone();
        panel = panel
            .child(crate::pickers::number(
                k,
                s,
                &format!("rule-amount-{id}"),
                "Amount",
                amount,
                0..=9999,
                move |studio, next| {
                    studio.set_mechanic(&amount_id, serde_json::json!(next));
                },
            ))
            .child(shell::kicker(k, "Referenced by"));
        let mut linked = false;
        for row in crate::procedure_ui::rows(s) {
            let body = row.to_string();
            if !body.contains(&id) {
                continue;
            }
            linked = true;
            let proc = row
                .get("id")
                .and_then(|value| value.as_str())
                .unwrap_or("")
                .to_string();
            let label = crate::procedure_ui::label_text(&row);
            panel = panel.child(crate::paper::side_button(
                k,
                &label,
                format!("rule-read-{id}-{proc}"),
                false,
                move |studio| {
                    studio.open_named_procedure(&proc);
                    studio.draft_mut("@engine.tab").text = "sources".into();
                },
            ));
        }
        if !linked {
            panel = panel.child(shell::prose(k, "No procedure reads this value yet."));
        }
    } else {
        panel = panel.child(shell::prose(
            k,
            "Add a number on this page. Procedures read it by name.",
        ));
    }
    for (id, _) in &numbers {
        let on = current_is(&title, id);
        let pick = id.clone();
        panel = panel.child(crate::paper::side_button(
            k,
            id,
            format!("rule-value-{id}"),
            on,
            move |studio| {
                studio.draft_mut("@engine.rule").text = pick.clone();
            },
        ));
    }
    shell::scrolling(panel)
}

fn current_is(title: &str, id: &str) -> bool {
    title == id
}

/// The sample roll, kept at the top of the values inspector so it stays on screen.
fn sample_roll(s: &Studio, k: &Kit) -> El {
    let rolls = s
        .open_book_doc()
        .is_some_and(|book| crate::odds::sample(book, 1).is_some());
    if !rolls {
        return col();
    }
    let mut panel = col().w_full().min_w(0.0).px(16.0).pt(16.0).gap(8.0);
    panel = panel.child(
        Button::new("Roll it")
            .variant(ButtonVariant::Outline)
            .on_press(|s: &mut Studio| {
                let seed = web_time::SystemTime::now()
                    .duration_since(web_time::UNIX_EPOCH)
                    .map_or(7, |d| d.as_nanos() as u64);
                s.engine_sample = s
                    .open_book_doc()
                    .and_then(|book| crate::odds::sample(book, seed));
            })
            .build(k)
            .w_full()
            .key("engine-roll-sample"),
    );
    if let Some(line) = &s.engine_sample {
        panel = panel.child(shell::prose(k, line).key("engine-sample-result"));
    }
    panel
}

/// What the engine values do at the table: the odds they give, and a sample roll. It is
/// read from the values on every frame, so changing one changes these.
fn values_sample(s: &Studio, k: &Kit, book: &Book) -> El {
    let mut panel = col()
        .key("engine-inspector")
        .w_full()
        .min_w(0.0)
        .padding(16.0)
        .gap(10.0)
        .child(shell::stack_title(k, "At the table"))
        .child(shell::prose(
            k,
            "Worked out from the values on the left. Change one and these follow.",
        ));
    let blocks = crate::odds::blocks(book);
    if blocks.is_empty() {
        panel = panel.child(shell::prose(
            k,
            "This engine has no single die to work odds from. Its rules are in the book.",
        ));
    }
    for block in blocks {
        panel = panel.child(shell::kicker(k, &block.title));
        for line in block.lines {
            panel = panel.child(shell::prose(k, &line));
        }
    }
    let rolls = crate::odds::sample(book, 1).is_some();
    if rolls {
        panel = panel.child(
            Button::new("Roll it")
                .variant(ButtonVariant::Outline)
                .on_press(|s: &mut Studio| {
                    let seed = web_time::SystemTime::now()
                        .duration_since(web_time::UNIX_EPOCH)
                        .map_or(7, |d| d.as_nanos() as u64);
                    s.engine_sample = s
                        .open_book_doc()
                        .and_then(|book| crate::odds::sample(book, seed));
                })
                .build(k)
                .w_full()
                .key("engine-roll-sample"),
        );
        if let Some(line) = &s.engine_sample {
            panel = panel.child(shell::prose(k, line).key("engine-sample-result"));
        }
    }
    panel
}

fn quorum_edit(s: &mut Studio) -> &mut DraftQuorum {
    s.engine_edit().quorum.as_mut().unwrap()
}

fn quorum_editor(s: &Studio, k: &Kit, draft: &EngineDraft, quorum: &DraftQuorum) -> El {
    // NumberField uses f64 bounds; every displayed integer in this range is exact.
    const MAX: i64 = (1 << 53) - 1;
    let vocabulary = &s.kernel_catalog.protocols[EngineSpec::QUORUM];
    let mut choices = buttons();
    for (index, r#move) in quorum.moves.iter().enumerate() {
        let id = r#move.id.clone();
        choices = choices.child(button(
            k,
            &format!("{}. {}", index + 1, quorum_label(&id)),
            format!("quorum-choose-{id}"),
            draft.action == id,
            false,
            move |s| s.engine_edit().select(&id),
        ));
    }
    let mut group = col()
        .w_full()
        .gap(12.0)
        .child(shell::kicker(k, "Move priority"))
        .child(shell::prose(k, "When several moves are submitted together, Quorum resolves them in this order. All seven moves are required."))
        .child(choices);
    if let Some(index) = quorum.moves.iter().position(|row| row.id == draft.action) {
        let entry = &quorum.moves[index];
        let mut editor = panel(k)
            .key(format!("quorum-move-{index}"))
            .child(shell::kicker(k, &quorum_label(&entry.id)))
            .child(quorum_name_field(k, &entry.id_edit, index))
            .child(shell::prose(
                k,
                "Players type this name. Use a short lowercase key such as lodge. Renaming keeps the same Frame operation.",
            ))
            .child(move_order(k, index, quorum.moves.len(), move |s, next| {
                quorum_edit(s).moves.swap(index, next);
                s.engine_edit().changed();
            }))
            .child(number_field(
                k,
                &entry.attention,
                "Attention cost",
                "quorum-attention",
                0..=MAX,
                move |s| &mut quorum_edit(s).moves[index].attention,
            ));
        let discountable = match entry.op.as_deref() {
            Some(op) => op == "insert_warrant" || op == "open_challenge",
            None => vocabulary.discount_moves.contains(&entry.id),
        };
        if discountable {
            let zero = number_edit(0);
            let mut fields = buttons();
            for role in &vocabulary.roles {
                let id = role.clone();
                fields = fields.child(number_field(
                    k,
                    entry
                        .discounts
                        .as_ref()
                        .and_then(|values| values.get(role))
                        .unwrap_or(&zero),
                    &quorum_label(role),
                    &format!("quorum-discount-{role}"),
                    0..=MAX,
                    move |s| {
                        quorum_edit(s).moves[index]
                            .discounts
                            .get_or_insert_with(BTreeMap::new)
                            .entry(id.clone())
                            .or_insert_with(|| number_edit(0))
                    },
                ));
            }
            editor = editor
                .child(shell::kicker(k, "Role discounts"))
                .child(shell::prose(k, "Subtract this much Attention once per seat per Pulse for this move. A discount cannot exceed the move cost."))
                .child(fields);
        }
        group = group.child(editor);
    }

    let all = quorum.min_seals.is_none();
    let uncapped = quorum.max_open_challenges.is_none();
    let mut win = panel(k)
        .child(shell::kicker(k, "Win · lock the Frame"))
        .child(shell::prose(k, "A grounded Frame needs enough seats to seal its current version. A loss threshold prevents a lock."))
        .child(buttons()
            .child(button(k, "All seats", "quorum-all-seals", all, all, |s| {
                quorum_edit(s).min_seals = None;
                s.engine_edit().changed();
            }))
            .child(button(k, "Minimum count", "quorum-count-seals", !all, !all, |s| {
                quorum_edit(s).min_seals = Some(number_edit(1));
                s.engine_edit().changed();
            })));
    if let Some(count) = &quorum.min_seals {
        win = win.child(number_field(
            k,
            count,
            "Minimum seals",
            "quorum-min-seals",
            1..=MAX,
            |s| quorum_edit(s).min_seals.as_mut().unwrap(),
        ));
    }
    win = win.child(
        buttons()
            .child(button(
                k,
                "No challenge cap",
                "quorum-any-challenges",
                uncapped,
                uncapped,
                |s| {
                    quorum_edit(s).max_open_challenges = None;
                    s.engine_edit().changed();
                },
            ))
            .child(button(
                k,
                "Cap challenges",
                "quorum-cap-challenges",
                !uncapped,
                !uncapped,
                |s| {
                    quorum_edit(s).max_open_challenges = Some(number_edit(0));
                    s.engine_edit().changed();
                },
            )),
    );
    if let Some(count) = &quorum.max_open_challenges {
        win = win.child(number_field(
            k,
            count,
            "Maximum open challenges",
            "quorum-max-challenges",
            0..=MAX,
            |s| quorum_edit(s).max_open_challenges.as_mut().unwrap(),
        ));
    }
    let lose = panel(k)
        .child(shell::kicker(k, "Lose · fail the campaign"))
        .child(shell::prose(
            k,
            "At the end of a Pulse, either threshold can cause a loss.",
        ))
        .child(
            buttons()
                .child(number_field(
                    k,
                    &quorum.ticks_lte,
                    "Ticks at or below",
                    "quorum-ticks-lte",
                    0..=MAX,
                    |s| &mut quorum_edit(s).ticks_lte,
                ))
                .child(number_field(
                    k,
                    &quorum.drift_gte,
                    "Drift at or above",
                    "quorum-drift-gte",
                    1..=MAX,
                    |s| &mut quorum_edit(s).drift_gte,
                )),
        );

    let mut roles = buttons();
    for role in &vocabulary.roles {
        let id = role.clone();
        roles = roles.child(button(
            k,
            &quorum_label(role),
            format!("quorum-role-{role}"),
            quorum.sample_role == *role,
            false,
            move |s| {
                quorum_edit(s).sample_role.clone_from(&id);
                s.engine_edit().changed();
            },
        ));
    }
    group.child(win).child(lose).child(panel(k)
        .child(shell::kicker(k, "Preview this move"))
        .child(shell::prose(k, "The sample seat has 3 Attention and acts last in a two-seat Pulse. Preview shows how this move and the end-of-Pulse rules affect the sample campaign."))
        .child(roles)
        .child(buttons()
            .child(button(k, "Check draft", "quorum-check", false, false, |s| s.check()))
            .child(button(k, "Preview", "engine-preview", false, false, |s| s.preview_engine()))))
}

fn quorum_label(id: &str) -> String {
    match id {
        "challenge" => "Challenge".into(),
        "cite" => "Cite".into(),
        "pass" => "Pass".into(),
        "propose" => "Propose".into(),
        "retrieve" => "Retrieve".into(),
        "revise" => "Revise".into(),
        "seal" => "Seal".into(),
        "composer" => "Composer".into(),
        "critic" => "Critic".into(),
        "scout" => "Scout".into(),
        other => {
            let mut chars = other.chars();
            match chars.next() {
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
                None => String::new(),
            }
        }
    }
}

fn quorum_name_field(k: &Kit, value: &TextEdit, index: usize) -> El {
    Field::new()
        .label("Move name")
        .control(
            TextInput::new(value)
                .label("Move name")
                .width(None)
                .on_edit(move |s: &mut Studio| &mut quorum_edit(s).moves[index].id_edit)
                .on_change(move |s: &mut Studio, _| {
                    let draft = s.engine_edit();
                    let mut action = draft.action.clone();
                    let result = draft
                        .quorum
                        .as_mut()
                        .map(|quorum| quorum.rename_move(index, &mut action))
                        .unwrap_or(Ok(()));
                    draft.action = action;
                    draft.changed();
                    if let Err(error) = result {
                        s.engine_edit().note = error;
                    }
                })
                .build(k),
        )
        .build(k)
        .key("quorum-move-id")
}

fn quorum_inspector(k: &Kit, draft: &EngineDraft, quorum: &DraftQuorum) -> El {
    let mut panel = col()
        .key("engine-inspector")
        .w_full()
        .padding(16.0)
        .gap(10.0)
        .child(shell::stack_title(k, "Sample"))
        .child(shell::prose(k, "Draft preview. Nothing is saved."));
    if let Some(preview) = &quorum.preview {
        panel = panel.child(shell::kicker(
            k,
            &format!(
                "{} · {}",
                quorum_label(&draft.action),
                quorum_label(&quorum.sample_role)
            ),
        ));
        if let Some(blocked) = &preview.blocked {
            panel = panel.child(shell::prose(k, &format!("Move blocked: {blocked}")));
        }
        for (label, before, after) in [
            (
                "Attention",
                preview.before.attention,
                preview.after.attention,
            ),
            ("Ticks", preview.before.ticks, preview.after.ticks),
            ("Drift", preview.before.drift, preview.after.drift),
            ("Seals", preview.before.seals, preview.after.seals),
            (
                "Open challenges",
                preview.before.open_challenges,
                preview.after.open_challenges,
            ),
        ] {
            panel = panel.child(shell::prose(k, &format!("{label}: {before} → {after}")));
        }
        panel = panel.child(shell::prose(
            k,
            &format!(
                "Status: {} → {}",
                preview.before.status, preview.after.status
            ),
        ));
    } else if !draft.note.is_empty() {
        panel = panel.child(shell::prose(k, &draft.note));
    }
    shell::scrolling(panel)
}

fn action_editor(s: &Studio, k: &Kit, draft: &EngineDraft, index: usize) -> El {
    let action = &draft.actions[index];
    let table = action
        .roll
        .as_ref()
        .is_some_and(|roll| roll.outcomes.is_some());
    let mut choices = buttons();
    for target in &s.kernel_catalog.targets {
        let name = match target.as_str() {
            "self" => "Self",
            "actor" => "Another actor",
            _ => continue,
        };
        let id = target.clone();
        choices = choices.child(button(
            k,
            name,
            format!("target-{id}"),
            action.target == id,
            false,
            move |s| {
                let draft = s.engine_edit();
                draft.actions[index].target.clone_from(&id);
                draft.changed();
            },
        ));
    }
    let mut editor = panel(k)
        .key(format!("action-panel-{}", action.id))
        .child(shell::kicker(k, &action.id))
        .child(name_field(
            k,
            &action.label,
            "Action name",
            "name",
            move |s| &mut s.engine_edit().actions[index].label,
        ))
        .child(order(
            k,
            index,
            draft.actions.len(),
            draft.actions.len() <= 1 && (draft.struggle.is_none() || draft.action_count() <= 1),
            move |s, next| {
                let draft = s.engine_edit();
                draft.actions.swap(index, next);
                draft.changed();
            },
            move |s| s.engine_edit().remove_action(index),
        ))
        .child(shell::kicker(k, "Target"))
        .child(choices)
        .child(shell::kicker(k, "Roll"))
        .child(
            buttons()
                .child(button(
                    k,
                    "Automatic",
                    "roll-off",
                    action.roll.is_none(),
                    false,
                    move |s| {
                        let draft = s.engine_edit();
                        draft.actions[index].roll = None;
                        draft.actions[index].miss = None;
                        draft.changed();
                    },
                ))
                .child(button(
                    k,
                    "Hit threshold",
                    "roll-on",
                    action.roll.is_some() && !table,
                    false,
                    move |s| {
                        let draft = s.engine_edit();
                        draft.actions[index]
                            .roll
                            .get_or_insert_with(DraftRoll::default)
                            .outcomes = None;
                        draft.changed();
                    },
                ))
                .child(button(
                    k,
                    "Outcome table",
                    "roll-table",
                    table,
                    table,
                    move |s| s.engine_edit().use_outcome_table(index),
                )),
        );
    if let Some(roll) = &action.roll {
        let mut fields = buttons().child(number_field(
            k,
            &roll.sides,
            "Die sides",
            "sides",
            2..=100,
            move |s| &mut s.engine_edit().actions[index].roll.as_mut().unwrap().sides,
        ));
        if !table {
            fields = fields.child(number_field(
                k,
                &roll.threshold,
                "Hit on this face or higher",
                "threshold",
                1..=100,
                move |s| {
                    &mut s.engine_edit().actions[index]
                        .roll
                        .as_mut()
                        .unwrap()
                        .threshold
                },
            ));
        }
        editor = editor.child(fields);
    }
    editor = editor.child(cost_editor(k, draft, &action.costs, move |s| {
        &mut s.engine_edit().actions[index].costs
    }));
    if let Some(bands) = action.roll.as_ref().and_then(|roll| roll.outcomes.as_ref()) {
        editor = editor
            .child(shell::kicker(k, "Roll outcomes"))
            .child(shell::prose(
                k,
                "Ranges include both ends. Cover every die face exactly once.",
            ));
        for (i, band) in bands.iter().enumerate() {
            editor = editor.child(
                col()
                    .key(format!("band-{}", band.id))
                    .w_full()
                    .gap(8.0)
                    .child(name_field(
                        k,
                        &band.label,
                        "Outcome name",
                        "name",
                        move |s| &mut bands_edit(s, index)[i].label,
                    ))
                    .child(
                        buttons()
                            .child(number_field(
                                k,
                                &band.min,
                                "First face",
                                "min",
                                1..=100,
                                move |s| &mut bands_edit(s, index)[i].min,
                            ))
                            .child(number_field(
                                k,
                                &band.max,
                                "Last face",
                                "max",
                                1..=100,
                                move |s| &mut bands_edit(s, index)[i].max,
                            )),
                    )
                    .child(outcome(
                        s,
                        k,
                        draft,
                        EffectSlot::Band(index, i),
                        "Outcome effect",
                        &band.effect,
                    ))
                    .child(order(
                        k,
                        i,
                        bands.len(),
                        bands.len() <= 1,
                        move |s, next| {
                            bands_edit(s, index).swap(i, next);
                            s.engine_edit().changed();
                        },
                        move |s| {
                            bands_edit(s, index).remove(i);
                            s.engine_edit().changed();
                        },
                    )),
            );
        }
        editor = editor.child(button(
            k,
            "Add outcome",
            "add-band",
            false,
            bands.len() >= 32,
            move |s| {
                s.engine_edit().add_band(index);
            },
        ));
    } else {
        editor = editor.child(outcome(
            s,
            k,
            draft,
            EffectSlot::Hit(index),
            "On hit",
            &action.hit,
        ));
        if action.roll.is_some() {
            editor = editor.child(outcome(
                s,
                k,
                draft,
                EffectSlot::Miss(index),
                "On miss",
                action.miss.as_ref().unwrap_or(&DraftEffect::None),
            ));
        }
    }
    editor.child(preview_controls(k, draft, action.roll.is_some()))
}

fn bands_edit(s: &mut Studio, action: usize) -> &mut Vec<crate::model::DraftBand> {
    s.engine_edit().actions[action]
        .roll
        .as_mut()
        .unwrap()
        .outcomes
        .as_mut()
        .unwrap()
}

fn preview_controls(k: &Kit, draft: &EngineDraft, rolled: bool) -> El {
    let mut sample = buttons();
    if rolled {
        sample = sample.child(number_field(
            k,
            &draft.face,
            "Sample die face",
            "face",
            1..=100,
            |s| &mut s.engine_edit().face,
        ));
    }
    col()
        .gap(8.0)
        .w_full()
        .child(shell::kicker(k, "Preview this action"))
        .child(
            sample.child(button(k, "Preview", "engine-preview", false, false, |s| {
                s.preview_engine()
            })),
        )
        .child(shell::prose(
            k,
            if draft.preview.is_some() {
                "See the result and before/after state in Sample preview."
            } else if !draft.note.is_empty() {
                &draft.note
            } else {
                "Runs against sample actors at their starting state."
            },
        ))
}

#[derive(Clone, Copy)]
enum EffectSlot {
    Hit(usize),
    Miss(usize),
    Band(usize, usize),
    Play(usize, usize, usize),
}

impl EffectSlot {
    fn edit(self, s: &mut Studio) -> &mut DraftEffect {
        match self {
            Self::Hit(action) => &mut s.engine_edit().actions[action].hit,
            Self::Miss(action) => s.engine_edit().actions[action].miss.as_mut().unwrap(),
            Self::Band(action, band) => &mut bands_edit(s, action)[band].effect,
            Self::Play(card, play, branch) => &mut card_edit(s, card).plays[play].effects[branch],
        }
    }

    fn set(self, s: &mut Studio, effect: DraftEffect) {
        match self {
            Self::Miss(action) => {
                s.engine_edit().actions[action].miss =
                    (!matches!(effect, DraftEffect::None)).then_some(effect);
            }
            _ => *self.edit(s) = effect,
        }
        s.engine_edit().changed();
    }
}

fn outcome(
    s: &Studio,
    k: &Kit,
    draft: &EngineDraft,
    slot: EffectSlot,
    title: &str,
    effect: &DraftEffect,
) -> El {
    let mut kinds = buttons();
    for kind in &s.kernel_catalog.effects {
        let (name, selected, new): (_, _, Option<DraftEffect>) = match kind.as_str() {
            "none" => (
                "No change",
                matches!(effect, DraftEffect::None),
                Some(DraftEffect::None),
            ),
            "adjust" => (
                "Adjust a pool",
                matches!(effect, DraftEffect::Adjust { .. }),
                draft
                    .resources
                    .first()
                    .map(|pool| DraftEffect::adjust(pool.id.clone())),
            ),
            "adjust_track" => (
                "Adjust a track or clock",
                matches!(effect, DraftEffect::AdjustTrack { .. }),
                draft
                    .tracks
                    .first()
                    .map(|track| DraftEffect::adjust_track(track.limit.id.clone())),
            ),
            _ => continue,
        };
        let available = new.is_some();
        let seed = match new {
            Some(DraftEffect::Adjust { resource, .. }) => resource,
            Some(DraftEffect::AdjustTrack { track, .. }) => track,
            _ => String::new(),
        };
        let kind_id = kind.clone();
        kinds = kinds.child(button(
            k,
            name,
            kind.clone(),
            selected,
            selected || !available,
            move |s| {
                slot.set(
                    s,
                    match kind_id.as_str() {
                        "adjust" => DraftEffect::adjust(seed.clone()),
                        "adjust_track" => DraftEffect::adjust_track(seed.clone()),
                        _ => DraftEffect::None,
                    },
                );
            },
        ));
    }
    let mut form = col()
        .key(title)
        .gap(8.0)
        .w_full()
        .child(shell::kicker(k, title))
        .child(kinds);
    let (key, amount, limits) = match effect {
        DraftEffect::None => return form,
        DraftEffect::Adjust { resource, amount } => {
            (resource, amount, draft.resources.iter().collect::<Vec<_>>())
        }
        DraftEffect::AdjustTrack { track, amount } => (
            track,
            amount,
            draft.tracks.iter().map(|t| &t.limit).collect(),
        ),
    };
    let mut choices = buttons();
    for pool in limits {
        let id = pool.id.clone();
        choices = choices.child(button(
            k,
            label(&pool.label, &pool.id),
            format!("pool-{id}"),
            key == &id,
            key == &id,
            move |s| {
                match slot.edit(s) {
                    DraftEffect::Adjust { resource, .. } => resource.clone_from(&id),
                    DraftEffect::AdjustTrack { track, .. } => track.clone_from(&id),
                    DraftEffect::None => return,
                }
                s.engine_edit().changed();
            },
        ));
    }
    form = form
        .child(shell::prose(
            k,
            "Choose what to change on the target. Use a negative amount to reduce it.",
        ))
        .child(choices)
        .child(number_field(
            k,
            amount,
            "Adjustment amount",
            "amount",
            -1000..=1000,
            move |s| match slot.edit(s) {
                DraftEffect::Adjust { amount, .. } | DraftEffect::AdjustTrack { amount, .. } => {
                    amount
                }
                DraftEffect::None => unreachable!("number input for an adjustment"),
            },
        ));
    form
}

fn cost_editor(
    k: &Kit,
    draft: &EngineDraft,
    costs: &BTreeMap<String, NumberFieldState>,
    edit: impl Fn(&mut Studio) -> &mut BTreeMap<String, NumberFieldState> + Clone + 'static,
) -> El {
    let zero = number_edit(0);
    let mut fields = buttons();
    for resource in &draft.resources {
        let id = resource.id.clone();
        let edit = edit.clone();
        fields = fields.child(number_field(
            k,
            costs.get(&id).unwrap_or(&zero),
            &format!("{} ({id})", label(&resource.label, &id)),
            &format!("cost-{id}"),
            0..=1000,
            move |s| edit(s).entry(id.clone()).or_insert_with(|| number_edit(0)),
        ));
    }
    col()
        .w_full()
        .gap(8.0)
        .child(shell::kicker(k, "Resource costs"))
        .child(shell::prose(
            k,
            if draft.resources.is_empty() {
                "No resource pools configured."
            } else {
                "Use zero for no cost. A cost cannot exceed the resource maximum."
            },
        ))
        .child(fields)
}

fn track_editor(s: &Studio, k: &Kit, draft: &EngineDraft) -> El {
    let mut group = col()
        .w_full()
        .gap(12.0)
        .child(shell::kicker(k, "Tracks and clocks"))
        .child(shell::prose(
            k,
            "Starting counters. Fill or drain; clocks don't fire actions.",
        ));
    let mut add = buttons();
    for kind in &s.kernel_catalog.track_kinds {
        let add_label = match kind.as_str() {
            "track" => "Add track",
            "clock" => "Add clock",
            _ => continue,
        };
        let kind = kind.clone();
        add = add.child(button(
            k,
            add_label,
            format!("add-{kind}"),
            false,
            draft.tracks.len() >= 32,
            move |s| s.engine_edit().add_track(&kind),
        ));
    }
    group = group.child(add);
    for (i, track) in draft.tracks.iter().enumerate() {
        let limit = &track.limit;
        let mut kinds = buttons();
        for kind in &s.kernel_catalog.track_kinds {
            let title = match kind.as_str() {
                "track" => "Track",
                "clock" => "Clock",
                _ => continue,
            };
            let selected = track.kind == *kind;
            let kind = kind.clone();
            kinds = kinds.child(button(
                k,
                title,
                format!("kind-{kind}"),
                selected,
                selected,
                move |s| {
                    let draft = s.engine_edit();
                    draft.tracks[i].kind.clone_from(&kind);
                    draft.changed();
                },
            ));
        }
        group = group.child(
            panel(k)
                .key(format!("track-{}", limit.id))
                .child(shell::kicker(k, &limit.id))
                .child(name_field(
                    k,
                    &limit.label,
                    "Counter name",
                    "name",
                    move |s| &mut s.engine_edit().tracks[i].limit.label,
                ))
                .child(kinds)
                .child(
                    buttons()
                        .child(number_field(
                            k,
                            &limit.initial,
                            "Starting amount",
                            "initial",
                            0..=1000,
                            move |s| &mut s.engine_edit().tracks[i].limit.initial,
                        ))
                        .child(number_field(
                            k,
                            &limit.maximum,
                            "Maximum",
                            "maximum",
                            1..=1000,
                            move |s| &mut s.engine_edit().tracks[i].limit.maximum,
                        )),
                )
                .child(order(
                    k,
                    i,
                    draft.tracks.len(),
                    false,
                    move |s, next| {
                        s.engine_edit().tracks.swap(i, next);
                        s.engine_edit().changed();
                    },
                    move |s| s.engine_edit().remove_track(i),
                )),
        );
    }
    group
}

fn icon_label(icon: &str) -> &str {
    match icon {
        "skull" => "Skull",
        "elder_sign" => "Elder sign",
        "tentacle" => "Tentacle",
        "scroll" => "Scroll",
        _ => icon,
    }
}

fn struggle_edit(s: &mut Studio) -> &mut crate::model::DraftStruggle {
    s.engine_edit().struggle.as_mut().unwrap()
}

fn card_edit(s: &mut Studio, card: usize) -> &mut crate::model::DraftCard {
    &mut struggle_edit(s).cards[card]
}

fn toggle_member(members: &mut Vec<String>, id: &str) {
    if let Some(i) = members.iter().position(|member| member == id) {
        members.remove(i);
    } else {
        members.push(id.to_owned());
    }
}

fn nonzero(value: &NumberFieldState) -> bool {
    value.text().trim().parse::<i64>() != Ok(0)
}

fn struggle_editor(s: &Studio, k: &Kit, draft: &EngineDraft) -> El {
    let mut group = col()
        .w_full()
        .gap(12.0)
        .child(shell::kicker(k, "Card struggle"));
    let Some(struggle) = &draft.struggle else {
        if let Some(icon) = s.kernel_catalog.icons.first().cloned() {
            group = group.child(button(
                k,
                "Enable card struggle",
                "enable-struggle",
                false,
                false,
                move |s| s.engine_edit().enable_struggle(&icon),
            ));
        }
        return group;
    };
    group = group.child(shell::prose(k, "A play requires enough matching icons to commit and consumes the whole card. Its matching icons contest all matching icons in the target’s hand, with no die roll."));
    let mut icons = buttons();
    for icon in &s.kernel_catalog.icons {
        let enabled = struggle.icons.contains(icon);
        let used = struggle.cards.iter().any(|card| {
            card.icons.get(icon).is_some_and(nonzero)
                || card.plays.iter().any(|play| play.icon == *icon)
        });
        let icon = icon.clone();
        icons = icons.child(button(
            k,
            icon_label(&icon),
            format!("enable-icon-{icon}"),
            enabled,
            enabled && (struggle.icons.len() == 1 || used),
            {
                let icon = icon.clone();
                move |s| {
                    let struggle = struggle_edit(s);
                    toggle_member(&mut struggle.icons, &icon);
                    if !struggle.icons.contains(&icon) {
                        for card in &mut struggle.cards {
                            card.icons.remove(&icon);
                        }
                    }
                    s.engine_edit().changed();
                }
            },
        ));
    }
    group = group
        .child(shell::kicker(k, "Allowed icons"))
        .child(shell::prose(
            k,
            "An icon used by a card or play cannot be turned off.",
        ))
        .child(icons);

    let custom = struggle.opposition_hand.is_some();
    group = group.child(shell::kicker(k, "Target’s starting hand"))
        .child(buttons()
            .child(button(k, "Same as player", "opposition-mirror", !custom, !custom, |s| {
                struggle_edit(s).opposition_hand = None;
                s.engine_edit().changed();
            }))
            .child(button(k, "Custom hand", "opposition-custom", custom, custom, |s| {
                let struggle = struggle_edit(s);
                struggle.opposition_hand = Some(struggle.hand.clone());
                s.engine_edit().changed();
            })))
        .child(shell::prose(k, "Set hand membership on each card below. The player’s hand must have at least one card. A custom target hand can be empty."))
        .child(button(k, "Add card", "add-card", false, struggle.cards.len() >= 32, |s| {
            s.engine_edit().add_card();
        }));

    for (i, card) in struggle.cards.iter().enumerate() {
        let in_hand = struggle.hand.contains(&card.id);
        let mut membership = buttons().child(button(
            k,
            "Player’s hand",
            "player-hand",
            in_hand,
            in_hand && struggle.hand.len() <= 1,
            move |s| {
                let struggle = struggle_edit(s);
                let id = struggle.cards[i].id.clone();
                toggle_member(&mut struggle.hand, &id);
                s.engine_edit().changed();
            },
        ));
        if let Some(opposition) = &struggle.opposition_hand {
            membership = membership.child(button(
                k,
                "Target’s hand",
                "target-hand",
                opposition.contains(&card.id),
                false,
                move |s| {
                    let struggle = struggle_edit(s);
                    let id = struggle.cards[i].id.clone();
                    toggle_member(struggle.opposition_hand.as_mut().unwrap(), &id);
                    s.engine_edit().changed();
                },
            ));
        }
        let mut counts = buttons();
        let zero = number_edit(0);
        for icon in &struggle.icons {
            let icon = icon.clone();
            counts = counts.child(number_field(
                k,
                card.icons.get(&icon).unwrap_or(&zero),
                icon_label(&icon),
                &format!("icon-count-{icon}"),
                0..=9,
                {
                    let icon = icon.clone();
                    move |s| {
                        card_edit(s, i)
                            .icons
                            .entry(icon.clone())
                            .or_insert_with(|| number_edit(0))
                    }
                },
            ));
        }
        let mut choices = buttons();
        for play in &card.plays {
            let id = play.id.clone();
            choices = choices.child(button(
                k,
                label(&play.label, &play.id),
                format!("choose-{id}"),
                draft.action == id,
                false,
                move |s| s.engine_edit().select(&id),
            ));
        }
        let default_icon = struggle
            .icons
            .iter()
            .find(|icon| {
                card.icons
                    .get(*icon)
                    .is_some_and(|count| count.text().trim().parse::<i64>().is_ok_and(|n| n > 0))
            })
            .cloned();
        let mut form = panel(k)
            .key(format!("card-{}", card.id))
            .child(shell::kicker(k, &card.id))
            .child(name_field(k, &card.label, "Card name", "name", move |s| {
                &mut card_edit(s, i).label
            }))
            .child(membership)
            .child(shell::kicker(k, "Icon counts"))
            .child(counts)
            .child(order(
                k,
                i,
                struggle.cards.len(),
                struggle.cards.len() <= 1 || draft.action_count() <= card.plays.len(),
                move |s, next| {
                    struggle_edit(s).cards.swap(i, next);
                    s.engine_edit().changed();
                },
                move |s| s.engine_edit().remove_card(i),
            ))
            .child(shell::kicker(k, "Plays"))
            .child(choices)
            .child(button(
                k,
                "Add play",
                "add-play",
                false,
                default_icon.is_none() || card.plays.len() >= 32,
                move |s| {
                    if let Some(icon) = &default_icon {
                        s.engine_edit().add_play(i, icon);
                    }
                },
            ));
        if let Some(j) = card.plays.iter().position(|play| play.id == draft.action) {
            form = form.child(play_editor(s, k, draft, i, j));
        }
        group = group.child(form);
    }
    group.child(button(
        k,
        "Remove card struggle",
        "remove-struggle",
        false,
        draft.resources.is_empty() || draft.actions.is_empty(),
        |s| s.engine_edit().remove_struggle(),
    ))
}

fn play_editor(s: &Studio, k: &Kit, draft: &EngineDraft, i: usize, j: usize) -> El {
    let struggle = draft.struggle.as_ref().unwrap();
    let card = &struggle.cards[i];
    let play = &card.plays[j];
    let mut icons = buttons();
    for icon in &struggle.icons {
        let selected = play.icon == *icon;
        let available = card.icons.get(icon).is_some_and(nonzero);
        let icon = icon.clone();
        icons = icons.child(button(
            k,
            icon_label(&icon),
            format!("play-icon-{icon}"),
            selected,
            selected || !available,
            {
                let icon = icon.clone();
                move |s| {
                    card_edit(s, i).plays[j].icon.clone_from(&icon);
                    s.engine_edit().changed();
                }
            },
        ));
    }
    let mut form = col()
        .w_full()
        .gap(8.0)
        .key(format!("play-{}", play.id))
        .child(shell::kicker(k, &play.id))
        .child(name_field(k, &play.label, "Play name", "name", move |s| {
            &mut card_edit(s, i).plays[j].label
        }))
        .child(order(
            k,
            j,
            card.plays.len(),
            draft.action_count() <= 1,
            move |s, next| {
                card_edit(s, i).plays.swap(j, next);
                s.engine_edit().changed();
            },
            move |s| s.engine_edit().remove_play(i, j),
        ))
        .child(shell::kicker(k, "Contested icon"))
        .child(icons)
        .child(number_field(
            k,
            &play.icon_cost,
            "Icons committed",
            "icon-cost",
            1..=9,
            move |s| &mut card_edit(s, i).plays[j].icon_cost,
        ))
        .child(cost_editor(k, draft, &play.costs, move |s| {
            &mut card_edit(s, i).plays[j].costs
        }));
    for (branch, name) in ["On win", "On tie", "On loss"].into_iter().enumerate() {
        form = form.child(outcome(
            s,
            k,
            draft,
            EffectSlot::Play(i, j, branch),
            name,
            &play.effects[branch],
        ));
    }
    form.child(preview_controls(k, draft, false))
}

fn order(
    k: &Kit,
    index: usize,
    count: usize,
    keep: bool,
    move_row: impl Fn(&mut Studio, usize) + Clone + 'static,
    remove: impl Fn(&mut Studio) + 'static,
) -> El {
    move_order(k, index, count, move_row).child(shell::icon_action_gated(
        k,
        &crate::icons::TRASH,
        "Remove",
        "remove",
        keep,
        remove,
    ))
}

fn move_order(
    k: &Kit,
    index: usize,
    count: usize,
    move_row: impl Fn(&mut Studio, usize) + Clone + 'static,
) -> El {
    let move_up = move_row.clone();
    buttons()
        .child(shell::icon_action_gated(
            k,
            k.glyph.chevron_up,
            "Move up",
            "move-up",
            index == 0,
            move |s| {
                if index > 0 {
                    move_up(s, index - 1)
                }
            },
        ))
        .child(shell::icon_action_gated(
            k,
            k.glyph.chevron_down,
            "Move down",
            "move-down",
            index + 1 == count,
            move |s| {
                if index + 1 < count {
                    move_row(s, index + 1)
                }
            },
        ))
}

fn label<'a>(edit: &'a TextEdit, fallback: &'a str) -> &'a str {
    let text = edit.text.trim();
    if text.is_empty() { fallback } else { text }
}

fn button(
    k: &Kit,
    text: &str,
    key: impl Into<String>,
    selected: bool,
    disabled: bool,
    press: impl Fn(&mut Studio) + 'static,
) -> El {
    Button::new(text)
        .variant(if selected {
            ButtonVariant::Submit
        } else {
            ButtonVariant::Outline
        })
        .disabled(disabled)
        .on_press(press)
        .build(k)
        .key(key.into())
}

fn buttons() -> El {
    row().w_full().gap(8.0).flex_wrap().items_start()
}

fn panel(k: &Kit) -> El {
    col()
        .w_full()
        .gap(12.0)
        .padding(12.0)
        .radius(8.0)
        .fill(k.c.layer_01)
}

fn name_field(
    k: &Kit,
    value: &TextEdit,
    label: &str,
    key: &str,
    edit: impl Fn(&mut Studio) -> &mut TextEdit + 'static,
) -> El {
    Field::new()
        .label(label)
        .control(
            TextInput::new(value)
                .label(label)
                .width(None)
                .on_edit(edit)
                .on_change(|s: &mut Studio, _| s.engine_edit().changed())
                .build(k),
        )
        .build(k)
        .key(key)
}

fn number_field(
    k: &Kit,
    value: &NumberFieldState,
    label: &str,
    key: &str,
    range: std::ops::RangeInclusive<i64>,
    edit: impl Fn(&mut Studio) -> &mut NumberFieldState + 'static,
) -> El {
    let field = Field::new()
        .label(label)
        .control(
            NumberField::new(value)
                .label(label)
                .integer()
                .range(*range.start() as f64..=*range.end() as f64)
                .width(Some(118.0))
                .on_edit(edit)
                .on_change(|s: &mut Studio, _| s.engine_edit().changed())
                .build(k),
        )
        .build(k)
        .key(key);
    crate::pickers::name_number_focus(field, key)
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Cx, Env, Runtime};

    fn view(s: &Studio, _: &mut Cx<Studio>) -> El {
        workspace(s, &shell::theme())
    }

    #[test]
    fn starter_and_discard_are_available_in_the_workspace() {
        let mut studio = Studio::sample();
        studio.open_rules_book("ember-lite");
        studio.show_engine();
        let env = Env {
            system_dark: true,
            scale: 1.0,
        };
        let mut rt = Runtime::new(studio, view, (800.0, 900.0), env);
        rt.frame(0.0);
        assert!(
            rt.find("engine-start").is_none(),
            "built-in engines are read-only"
        );

        rt.state.show_my_rules();
        rt.state.draft_name = TextEdit::new("Studio Engine Workspace Test");
        rt.state.write_ruleset();
        rt.state.show_engine();
        rt.invalidate();
        rt.frame(0.01);
        let click = |rt: &mut Runtime<Studio>, key| {
            let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(1.0 / 60.0);
        };
        for key in [
            "engine-start-authored-pool",
            "engine-start",
            "engine-start-cards",
            "engine-start-quorum",
        ] {
            assert!(
                rt.find(key).is_none(),
                "{key} is not how a book-only ruleset rolls"
            );
        }
        // The kernel editor still opens when a draft is started on this custom book.
        rt.state.start_engine();
        rt.invalidate();
        rt.frame(1.0 / 60.0);
        assert!(rt.state.engine_draft().is_some());
        assert!(rt.find("choose-strike").is_some());
        click(&mut rt, "choose-strike");
        assert!(rt.find("action-panel-strike").is_some());
        click(&mut rt, "engine-discard");
        assert!(rt.state.engine_draft().is_none());
        assert!(rt.find("engine-start").is_none());
        rt.state.start_engine_named(KernelSpec::CARD_TEMPLATE);
        rt.invalidate();
        rt.frame(1.0 / 60.0);
        assert!(rt.state.engine_draft().unwrap().struggle.is_some());
        click(&mut rt, "choose-survey");
        assert!(rt.find("band-setback").is_some());
        assert!(rt.find("add-clock").is_some());
        assert!(rt.find("card-lantern_notes").is_some());
        rt.state.engine_edit().select("interpret");
        rt.invalidate();
        rt.frame(1.0 / 60.0);
        assert!(rt.find("play-interpret").is_some());
        assert!(rt.find("play-icon-scroll").is_some());
    }

    #[test]
    fn quorum_workspace_uses_fixed_moves_and_typed_predicates() {
        let mut studio = Studio::sample();
        studio.show_my_rules();
        studio.draft_name = TextEdit::new("Studio Quorum Workspace Test");
        studio.write_ruleset();
        studio.show_engine();
        let env = Env {
            system_dark: true,
            scale: 1.0,
        };
        let mut rt = Runtime::new(studio, view, (800.0, 1300.0), env);
        rt.frame(0.0);
        let click = |rt: &mut Runtime<Studio>, key| {
            let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(1.0 / 60.0);
        };
        assert!(rt.find("engine-start-quorum").is_none());
        rt.state.start_engine_named(EngineSpec::QUORUM);
        rt.invalidate();
        rt.frame(1.0 / 60.0);
        assert!(rt.find("engine-add-action").is_none());
        assert!(rt.find("quorum-discount-scout").is_none());
        click(&mut rt, "quorum-choose-propose");
        assert!(rt.find("quorum-discount-scout").is_some());
        assert!(rt.find("quorum-move-id").is_some());
        click(&mut rt, "move-up");
        assert_eq!(
            rt.state
                .engine_draft()
                .unwrap()
                .quorum
                .as_ref()
                .unwrap()
                .moves[2]
                .id,
            "propose"
        );
        click(&mut rt, "quorum-count-seals");
        assert!(rt.find("quorum-min-seals").is_some());
        click(&mut rt, "quorum-cap-challenges");
        assert!(rt.find("quorum-max-challenges").is_some());
        click(&mut rt, "engine-discard");
        assert!(rt.state.engine_draft().is_none());
    }

    #[test]
    fn procedure_catalog_reads_steps_connections_and_values() {
        let mut studio = Studio::sample();
        studio.show_my_rules();
        studio.draft_name = TextEdit::new("Studio Procedure Catalog");
        studio.write_ruleset();
        studio.show_engine();
        studio.set_mechanic(
            "procedures",
            serde_json::json!({
                "version": 1,
                "revision": "ui-1",
                "procedures": [
                    {
                        "id": "opening",
                        "label": "Roll the pool",
                        "outputs": [{"name": "pool", "type": "number"}],
                        "steps": [{"op": "roll", "as": "dice", "count": {"lit": 4}, "sides": 4}]
                    },
                    {
                        "id": "strike",
                        "label": "Strike",
                        "cost": [{"resource": "pool", "amount": 1}],
                        "reads": [{"name": "blow", "type": "roll", "scope": "procedure"}],
                        "outputs": [{"name": "hit", "type": "boolean"}],
                        "steps": [
                            {"op": "roll", "as": "blow", "count": {"lit": 1}, "sides": 20},
                            {"op": "set", "name": "spent", "type": "number", "value": {"ref": "value.pool"}},
                            {"op": "call", "procedure": "riposte", "max_depth": 4}
                        ]
                    },
                    {
                        "id": "riposte",
                        "label": "Riposte",
                        "steps": [{"op": "reroll", "roll": "blow", "count": 1}]
                    }
                ]
            }),
        );
        studio.set_mechanic("pool", serde_json::json!(4));
        let env = Env {
            system_dark: true,
            scale: 1.0,
        };
        let panes = |s: &Studio, _: &mut Cx<Studio>| {
            col()
                .child(workspace(s, &shell::theme()))
                .child(inspector(s, &shell::theme()))
        };
        let mut rt = Runtime::new(studio, panes, (900.0, 1600.0), env);
        rt.frame(0.0);
        let click = |rt: &mut Runtime<Studio>, key| {
            let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(1.0 / 60.0);
        };
        assert!(rt.find("procedure-opening").is_some());
        assert!(rt.find("procedure-strike").is_some());
        click(&mut rt, "procedure-strike");
        assert!(rt.find("engine-steps").is_some());
        assert!(rt.find("procedure-try").is_some());
        click(&mut rt, "engine-tab-connections");
        assert!(rt.find("engine-jump-riposte").is_some());
        click(&mut rt, "engine-jump-riposte");
        assert!(rt.find("engine-procedure-riposte").is_some());
        click(&mut rt, "engine-tab-preview");
        assert!(rt.find("engine-runner").is_some());
        click(&mut rt, "engine-tab-connections");
        assert!(rt.find("engine-sources").is_some());
        click(&mut rt, "engine-proc-back");
        assert!(rt.find("procedure-opening").is_some());
        // Values is its own page now; each value names the procedures that read it.
        rt.state.show_engine_values();
        rt.invalidate();
        rt.frame(1.0 / 60.0);
        assert!(rt.find("engine-read-pool-strike").is_some());
        click(&mut rt, "engine-read-pool-strike");
        assert!(rt.find("engine-sources").is_some());
        // The back link names the group it returns to. A book-only ruleset has no starter tab.
        click(&mut rt, "engine-proc-back");
        assert!(
            rt.find("engine-group-Procedures").is_some(),
            "the group pills show"
        );
        assert!(rt.find("engine-pane-starter").is_none());
        assert!(rt.find("engine-start").is_none());
    }

    #[test]
    fn a_book_only_ruleset_has_no_starter_buttons() {
        let mut studio = Studio::sample();
        studio.show_my_rules();
        studio.draft_name = TextEdit::new("Book Only Plan");
        studio.write_ruleset();
        studio.show_engine();
        let env = Env {
            system_dark: true,
            scale: 1.0,
        };
        let mut rt = Runtime::new(studio, view, (800.0, 900.0), env);
        rt.frame(0.0);
        for key in [
            "engine-start-authored-pool",
            "engine-start",
            "engine-start-cards",
            "engine-start-quorum",
        ] {
            assert!(rt.find(key).is_none(), "{key}");
        }
        assert!(rt.state.compiles_from_rules());
        assert!(
            rt.state.can_start_engine(),
            "a non-blank custom book can still open a kernel draft"
        );
        rt.state.start_engine();
        rt.invalidate();
        rt.frame(1.0 / 60.0);
        assert!(rt.find("choose-strike").is_some());
        assert!(rt.find("engine-start").is_none());
    }

    #[test]
    fn the_save_intent_is_keep_replace_or_clear() {
        let mut studio = Studio::sample();
        studio.show_my_rules();
        studio.draft_name = TextEdit::new("Save Intent");
        studio.write_ruleset();
        studio.show_engine_procedures();
        let env = Env {
            system_dark: true,
            scale: 1.0,
        };
        let mut rt = Runtime::new(studio, view, (800.0, 900.0), env);
        rt.frame(0.0);
        let click = |rt: &mut Runtime<Studio>, key: &str| {
            let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(1.0 / 60.0);
        };
        assert!(rt.find("procedures-origin").is_some());
        assert!(rt.find("procedures-intent-keep").is_some());
        click(&mut rt, "procedures-intent-replace");
        assert_eq!(
            rt.state.open_book_doc().unwrap().procedures_intent,
            "replace"
        );
        click(&mut rt, "procedures-intent-keep");
        assert_eq!(rt.state.open_book_doc().unwrap().procedures_intent, "keep");
        click(&mut rt, "procedures-intent-clear");
        assert_eq!(rt.state.open_book_doc().unwrap().procedures_intent, "clear");
        click(&mut rt, "procedure-new");
        assert_eq!(
            rt.state.open_book_doc().unwrap().procedures_intent,
            "clear",
            "Clear stays until the author chooses another intent"
        );
    }

    #[test]
    fn a_blank_book_does_not_offer_a_published_procedure() {
        let mut studio = Studio::sample();
        studio.show_my_rules();
        studio.draft_name = TextEdit::new("Test Book");
        studio.write_ruleset();
        studio.show_engine_procedures();
        let env = Env {
            system_dark: true,
            scale: 1.0,
        };
        let mut rt = Runtime::new(studio, view, (800.0, 900.0), env);
        rt.frame(0.0);
        assert!(
            rt.find("procedure-fear").is_none(),
            "Resolve Fear is a published procedure"
        );
        assert!(
            rt.find("procedure-new").is_some(),
            "a blank book starts with a check on the Engine"
        );
        assert!(rt.find("blank-open-book").is_none());
    }

    #[test]
    fn a_blank_check_records_who_and_what_it_costs() {
        let odds = crate::procedure_ui::roll_odds(&serde_json::json!({
            "count": {"lit": 1}, "sides": 20, "against": {"lit": 15}
        }));
        assert_eq!(odds, "Roll 1d20 against 15. 6 of 20 faces succeed. 30%.");
        assert!(!odds.contains("Insight") && !odds.contains("fog"));

        let mut studio = Studio::sample();
        studio.show_my_rules();
        studio.draft_name = TextEdit::new("Harbor Bell");
        studio.write_ruleset();
        studio.show_engine_procedures();
        let env = Env {
            system_dark: true,
            scale: 1.0,
        };
        let mut rt = Runtime::new(studio, view, (800.0, 1200.0), env);
        rt.frame(0.0);
        let click = |rt: &mut Runtime<Studio>, key: &str| {
            let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(1.0 / 60.0);
        };
        click(&mut rt, "procedure-new");
        click(&mut rt, "engine-tab-authority");
        assert!(rt.find("engine-who-table").is_some());
        assert!(rt.find("engine-when-called").is_some());
        assert!(rt.find("engine-cost-charge").is_some());
        click(&mut rt, "engine-who-table");
        rt.state.draft_mut("@engine.cost.name").text = "Nerve".into();
        click(&mut rt, "engine-cost-charge");
        let doc = rt.state.mechanic("procedures").expect("procedure document");
        let proc = &doc["procedures"][0];
        assert_eq!(proc["actor"], "table");
        assert_eq!(proc["cost"][0]["resource"], "nerve");
        assert_eq!(proc["cost"][0]["amount"], 1);
        assert_eq!(doc["resources"][0]["id"], "nerve");
        assert_eq!(doc["resources"][0]["initial"], 1);
    }

    #[test]
    fn the_outline_inserts_above_the_selected_step_and_undo_restores_it() {
        let mut studio = Studio::sample();
        studio.show_my_rules();
        studio.draft_name = TextEdit::new("Outline Bell");
        studio.write_ruleset();
        studio.show_engine_procedures();
        let env = Env {
            system_dark: true,
            scale: 1.0,
        };
        let mut rt = Runtime::new(studio, view, (800.0, 1400.0), env);
        rt.frame(0.0);
        let click = |rt: &mut Runtime<Studio>, key: &str| {
            // A changed step list springs to its new height before it takes a click.
            rt.settle_all();
            rt.frame(1.0 / 60.0);
            let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(1.0 / 60.0);
        };
        click(&mut rt, "procedure-new-check");
        click(&mut rt, "engine-step-0");
        assert!(rt.find("procedure-insert-above").is_some());
        click(&mut rt, "procedure-insert-above");
        let steps =
            rt.state.mechanic("procedures").expect("procedures")["procedures"][0]["steps"].clone();
        assert_eq!(steps.as_array().unwrap().len(), 3);
        assert_eq!(steps[0]["sides"], 6);
        assert_eq!(steps[1]["sides"], 20);
        assert_eq!(rt.state.drafts.get("@engine.step").unwrap().text, "0");
        click(&mut rt, "procedure-step-undo");
        let steps =
            rt.state.mechanic("procedures").expect("procedures")["procedures"][0]["steps"].clone();
        assert_eq!(steps.as_array().unwrap().len(), 2);
        assert_eq!(steps[0]["sides"], 20);
        assert_eq!(rt.state.drafts.get("@engine.step").unwrap().text, "0");
        click(&mut rt, "procedure-wrap-step");
        let steps =
            rt.state.mechanic("procedures").expect("procedures")["procedures"][0]["steps"].clone();
        assert_eq!(steps[0]["op"], "branch");
        assert_eq!(steps[0]["then"][0]["sides"], 20);
        click(&mut rt, "procedure-step-undo");
        click(&mut rt, "procedure-extract-step");
        let doc = rt.state.mechanic("procedures").expect("procedures");
        assert_eq!(doc["procedures"][0]["steps"][0]["op"], "call");
        assert_eq!(doc["procedures"].as_array().unwrap().len(), 2);
        assert_eq!(doc["procedures"][1]["steps"][0]["sides"], 20);
    }

    #[test]
    fn a_try_keeps_the_selected_procedure_and_its_draft_digest() {
        let sample = serde_json::json!({
            "procedures": [{"id": "check", "steps": [{"op": "roll", "sides": 20}]}],
            "version": 1
        });
        assert_eq!(
            crate::procedure_ui::draft_digest(&sample),
            "9d91694603093de6a19b3dfcdbf81406a7d2e000531d3a385034a3ea00d82770"
        );
        let mut studio = Studio::sample();
        studio.show_my_rules();
        studio.draft_name = TextEdit::new("Try Digest");
        studio.write_ruleset();
        studio.show_engine_procedures();
        let env = Env {
            system_dark: true,
            scale: 1.0,
        };
        let mut rt = Runtime::new(studio, view, (800.0, 1400.0), env);
        rt.frame(0.0);
        let (x, y) = rt.find("procedure-new-check").expect("new check");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        rt.frame(1.0 / 60.0);
        let shown = rt.find("procedure-try-id");
        assert!(shown.is_some());
        assert!(rt.find("procedure-try-digest").is_some());
        let doc = rt.state.mechanic("procedures").expect("procedures");
        let id = doc["procedures"][0]["id"].as_str().unwrap();
        assert_eq!(crate::procedure_ui::draft_digest(&doc).len(), 64);
        assert!(id.starts_with("check"));
    }

    #[test]
    fn a_call_waits_for_a_named_procedure_and_a_branch_can_gain_a_step() {
        let mut studio = Studio::sample();
        studio.show_my_rules();
        studio.draft_name = TextEdit::new("Call Target");
        studio.write_ruleset();
        studio.show_engine();
        studio.set_mechanic(
            "procedures",
            serde_json::json!({
                "version": 1,
                "revision": "call-1",
                "procedures": [
                    {
                        "id": "search",
                        "label": "Search",
                        "steps": [{"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 20}]
                    },
                    {
                        "id": "helper",
                        "label": "Helper",
                        "inputs": [{"name": "room", "type": "number"}],
                        "steps": [{"op": "set", "name": "found", "type": "number", "value": {"lit": 1}}]
                    }
                ]
            }),
        );
        let env = Env {
            system_dark: true,
            scale: 1.0,
        };
        let panes = |s: &Studio, _: &mut Cx<Studio>| {
            col()
                .child(workspace(s, &shell::theme()))
                .child(inspector(s, &shell::theme()))
        };
        let mut rt = Runtime::new(studio, panes, (900.0, 1800.0), env);
        rt.frame(0.0);
        let click = |rt: &mut Runtime<Studio>, key: &str| {
            // A changed step list springs to its new height before it takes a click.
            rt.settle_all();
            rt.frame(1.0 / 60.0);
            let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(1.0 / 60.0);
        };
        click(&mut rt, "procedure-search");
        click(&mut rt, "procedure-add-call");
        let doc = rt.state.mechanic("procedures").expect("procedures");
        let call = &doc["procedures"][0]["steps"][1];
        assert_eq!(call["op"], "call");
        assert_eq!(
            call["procedure"], "",
            "a new call does not take the first procedure"
        );
        click(&mut rt, "engine-step-1");
        assert!(rt.find("engine-bound-call").is_some());
        click(&mut rt, "engine-call-helper");
        click(&mut rt, "engine-map-room");
        let doc = rt.state.mechanic("procedures").expect("procedures");
        let call = &doc["procedures"][0]["steps"][1];
        assert_eq!(call["procedure"], "helper");
        assert!(call["inputs"].get("room").is_some());
        click(&mut rt, "procedure-add-branch");
        click(&mut rt, "engine-step-2");
        click(&mut rt, "engine-branch-add-then");
        let doc = rt.state.mechanic("procedures").expect("procedures");
        assert_eq!(
            doc["procedures"][0]["steps"][2]["then"]
                .as_array()
                .unwrap()
                .len(),
            2
        );
        click(&mut rt, "procedure-add-loop");
        click(&mut rt, "engine-step-3");
        assert!(rt.find("engine-bound-repeat").is_some());
    }

    #[test]
    fn a_new_ruleset_reads_a_typed_value_and_disables_a_family_setting() {
        let mut studio = Studio::sample();
        studio.show_my_rules();
        studio.draft_name = TextEdit::new("Value Book");
        studio.write_ruleset();
        studio.set_mechanic("target", serde_json::json!(4));
        studio.set_mechanic("reactions_per_round", serde_json::json!(1));
        studio.set_mechanic(
            "procedures",
            serde_json::json!({
                "version": 1,
                "procedures": [
                    {
                        "id": "search",
                        "label": "Search",
                        "steps": [{"op": "set", "name": "total", "type": "number", "value": {"ref": "value.target"}}]
                    },
                    {
                        "id": "decoy",
                        "label": "target",
                        "steps": [{"op": "set", "name": "n", "type": "number", "value": {"lit": 1}}]
                    }
                ]
            }),
        );
        studio.show_engine_values();
        let env = Env {
            system_dark: true,
            scale: 1.0,
        };
        let mut rt = Runtime::new(studio, view, (900.0, 1600.0), env);
        rt.frame(0.0);
        assert!(
            rt.find("engine-read-target-search").is_some(),
            "search reads value.target"
        );
        assert!(
            rt.find("engine-read-target-decoy").is_none(),
            "a label is not a reader"
        );
        assert!(rt.find("value-family-reactions_per_round").is_some());
        assert!(
            rt.find("ev:reactions_per_round").is_none(),
            "the family setting cannot be edited"
        );
        let click = |rt: &mut Runtime<Studio>, key: &str| {
            let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(1.0 / 60.0);
        };
        click(&mut rt, "value-add-switch");
        let added = rt.state.mechanic("value").expect("a switch value");
        assert!(added.as_bool().is_some());
        assert!(rt.find("ev-switch-value").is_some());
    }

    fn characters_page(s: &Studio, _: &mut Cx<Studio>) -> El {
        let mut layer = Vec::new();
        super::super::panes(s, &shell::theme(), &mut layer).1
    }

    #[test]
    fn a_new_ruleset_defines_a_field_a_track_and_a_budget() {
        let mut studio = Studio::sample();
        studio.show_my_rules();
        studio.draft_name = TextEdit::new("Field Book");
        studio.write_ruleset();
        studio.show_characters();
        let env = Env {
            system_dark: true,
            scale: 1.0,
        };
        let mut rt = Runtime::new(studio, characters_page, (900.0, 1400.0), env);
        rt.frame(0.0);
        assert!(
            rt.find("character-budget").is_some(),
            "the creation budget is a control"
        );
        assert!(
            rt.find("character-loadout").is_some(),
            "the loadout is a control"
        );
        let click = |rt: &mut Runtime<Studio>, key: &str| {
            let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
            rt.pointer_down(x, y);
            rt.pointer_up(x, y);
            rt.frame(1.0 / 60.0);
        };
        click(&mut rt, "character-add-field");
        click(&mut rt, "character-add-track");
        let book = rt
            .state
            .books
            .iter()
            .find(|book| book.id == "field-book")
            .expect("field book");
        assert_eq!(book.character["fields"][0]["id"], "nerve");
        assert_eq!(book.character["fields"][0]["owner"], "personal");
        assert_eq!(book.character["fields"][0]["max"], 6);
        assert_eq!(book.character["tracks"][0]["id"], "harm");
        assert_eq!(book.character["tracks"][0]["max"], 3);
        assert_eq!(book.character["tracks"][0]["thresholds"][0]["at"], 3);
        assert_eq!(
            book.character["tracks"][0]["thresholds"][0]["event"],
            "down"
        );
    }
}
