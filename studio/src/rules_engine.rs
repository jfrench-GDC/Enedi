//! Editor for the version-one pool, spend, and roll host.

use rune::{El, TextEdit, col, row};
use rune_kit::{Button, ButtonVariant, Field, Kit, NumberField, NumberFieldState, TextInput};

use crate::model::{Book, DraftEffect, DraftRoll, EngineDraft, Studio};
use crate::shell;

pub(super) fn runtime_label(book: &Book) -> &'static str {
    match (book.built_in, book.runs, book.runtime_status.as_str()) {
        (true, _, _) => "Built-in engine",
        (_, _, "invalid") => "Invalid engine settings",
        (_, true, _) => "Runs on this table",
        (_, _, "validated") => "Validated · not live",
        _ if book.kernels.is_some() => "Engine settings · not live",
        _ => "Book only",
    }
}

pub(super) fn workspace(s: &Studio, k: &Kit) -> El {
    let Some(book) = s.open_book_doc() else {
        return col();
    };
    let page = col()
        .key(format!("engine-{}", book.id))
        .w_full()
        .padding(24.0)
        .pl(shell::PAGE_INSET)
        .gap(14.0)
        .child(shell::stack_title(k, "Engine"))
        .child(shell::kicker(k, runtime_label(book)));
    let Some(draft) = s.engine_draft() else {
        let explanation = if book.built_in {
            "This ruleset uses a built-in engine. Its engine cannot be replaced here. Its existing screen settings are in Screens."
        } else if book.runtime_status == "invalid" {
            "The saved engine settings did not validate. Studio cannot edit them in this workspace."
        } else if book.kernels.is_some() {
            "This saved engine version or host cannot be edited in this version of Studio."
        } else if !s.families.iter().any(|family| family.id == book.family) {
            "This is a reference book. Create a ruleset with a supported family to configure an engine."
        } else if s.can_start_engine() {
            "This ruleset has no configured engine. Start with two resource pools and sample actions, then change them to fit your rules."
        } else {
            "No compatible engine starter is available from the rules catalog."
        };
        let page = page.child(shell::prose(k, explanation));
        return shell::scrolling(if s.can_start_engine() {
            page.child(button(
                k,
                "Use pool, spend, and roll starter",
                "engine-start",
                true,
                false,
                |s| s.start_engine(),
            ))
        } else {
            page
        });
    };

    let dirty = draft.dirty();
    let mut page = page
        .child(shell::prose(k, "Pool, spend, and roll · version 1"))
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
    page = page.child(shell::kicker(k, "Resources"))
        .child(shell::prose(k, "Every actor starts with these pools. Costs are paid by the actor taking the action; adjustments affect its target."));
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
                move |s, next| {
                    let draft = s.engine_edit();
                    draft.resources.swap(index, next);
                    draft.changed();
                },
                move |s| s.engine_edit().remove_resource(index),
            ));
        page = page.child(panel);
    }
    shell::scrolling(page.child(button(
        k,
        "Add resource",
        "engine-add-resource",
        false,
        draft.resources.len() >= 32,
        |s| s.engine_edit().add_resource(),
    )))
}

pub(super) fn inspector(s: &Studio, k: &Kit) -> El {
    let mut panel = col().key("engine-inspector").w_full().padding(16.0).gap(10.0)
        .child(shell::stack_title(k, "Sample preview"))
        .child(shell::prose(k, "Preview uses the unsaved draft and two sample actors. It never writes to a ruleset or campaign."));
    if let Some(draft) = s.engine_draft() {
        if let Some(preview) = &draft.preview {
            let result = match preview.roll {
                Some(face) => format!(
                    "Rolled {face} · {}",
                    if preview.hit { "Hit" } else { "Miss" }
                ),
                None => "No roll · automatic hit".into(),
            };
            let target = if preview.target == "player" {
                "acting player"
            } else {
                "sample target"
            };
            panel = panel
                .child(shell::kicker(k, &result))
                .child(shell::prose(k, &format!("Target: {target}")));
            for (id, name) in [
                ("player", "Acting player"),
                ("sample_target", "Sample target"),
            ] {
                panel = panel.child(shell::kicker(k, name));
                for resource in &draft.resources {
                    let amount = |balances: &std::collections::BTreeMap<
                        String,
                        std::collections::BTreeMap<String, i64>,
                    >| {
                        balances
                            .get(id)
                            .and_then(|row| row.get(&resource.id))
                            .copied()
                    };
                    if let (Some(before), Some(after)) =
                        (amount(&preview.before), amount(&preview.balances))
                    {
                        panel = panel.child(shell::prose(
                            k,
                            &format!(
                                "{}: {before} → {after}",
                                label(&resource.label, &resource.id)
                            ),
                        ));
                    }
                }
            }
        } else if !draft.note.is_empty() {
            panel = panel.child(shell::prose(k, &draft.note));
        }
    }
    shell::scrolling(panel)
}

fn action_editor(s: &Studio, k: &Kit, draft: &EngineDraft, index: usize) -> El {
    let action = &draft.actions[index];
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
                    "Roll a die",
                    "roll-on",
                    action.roll.is_some(),
                    false,
                    move |s| {
                        let draft = s.engine_edit();
                        draft.actions[index]
                            .roll
                            .get_or_insert_with(DraftRoll::default);
                        draft.changed();
                    },
                )),
        );
    if let Some(roll) = &action.roll {
        editor = editor.child(
            buttons()
                .child(number_field(
                    k,
                    &roll.sides,
                    "Die sides",
                    "sides",
                    2..=100,
                    move |s| &mut s.engine_edit().actions[index].roll.as_mut().unwrap().sides,
                ))
                .child(number_field(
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
                )),
        );
    }
    let zero = NumberFieldState::new(Some(0.0));
    let mut costs = buttons();
    for resource in &draft.resources {
        let id = resource.id.clone();
        costs = costs.child(number_field(
            k,
            action.costs.get(&id).unwrap_or(&zero),
            &format!("{} ({id})", label(&resource.label, &id)),
            &format!("cost-{id}"),
            0..=1000,
            move |s| {
                s.engine_edit().actions[index]
                    .costs
                    .entry(id.clone())
                    .or_insert_with(|| NumberFieldState::new(Some(0.0)))
            },
        ));
    }
    editor = editor
        .child(shell::kicker(k, "Costs"))
        .child(shell::prose(
            k,
            "Use zero for no cost. A cost cannot exceed the resource maximum.",
        ))
        .child(costs)
        .child(outcome(s, k, draft, index, false));
    if action.roll.is_some() {
        editor = editor.child(outcome(s, k, draft, index, true));
    }
    let mut sample = buttons();
    if action.roll.is_some() {
        sample = sample.child(number_field(
            k,
            &draft.face,
            "Sample die face",
            "face",
            1..=100,
            |s| &mut s.engine_edit().face,
        ));
    }
    editor
        .child(shell::kicker(k, "Preview this action"))
        .child(
            sample.child(button(k, "Preview", "engine-preview", false, false, |s| {
                s.preview_engine()
            })),
        )
        .child(shell::prose(
            k,
            if draft.preview.is_some() {
                "See the roll and before/after pools in Sample preview."
            } else if !draft.note.is_empty() {
                &draft.note
            } else {
                "Runs against sample actors at their starting balances."
            },
        ))
}

fn outcome(s: &Studio, k: &Kit, draft: &EngineDraft, index: usize, miss: bool) -> El {
    let action = &draft.actions[index];
    let effect = if miss {
        action.miss.as_ref()
    } else {
        Some(&action.hit)
    };
    let mut kinds = buttons();
    for kind in &s.kernel_catalog.effects {
        let (name, adjust) = match kind.as_str() {
            "none" => ("No change", false),
            "adjust" => ("Adjust a pool", true),
            _ => continue,
        };
        let seed = draft.resources.first().map(|pool| pool.id.clone());
        let is_adjust = matches!(effect, Some(DraftEffect::Adjust { .. }));
        kinds = kinds.child(button(
            k,
            name,
            kind.clone(),
            adjust == is_adjust,
            (adjust && seed.is_none()) || adjust == is_adjust,
            move |s| {
                let draft = s.engine_edit();
                let row = &mut draft.actions[index];
                let adjustment =
                    adjust.then(|| DraftEffect::adjust(seed.clone().unwrap_or_default()));
                if miss {
                    row.miss = adjustment;
                } else {
                    row.hit = adjustment.unwrap_or(DraftEffect::None);
                }
                draft.changed();
            },
        ));
    }
    let mut form = col()
        .key(if miss { "miss" } else { "hit" })
        .gap(8.0)
        .w_full()
        .child(shell::kicker(k, if miss { "On miss" } else { "On hit" }))
        .child(kinds);
    if let Some(DraftEffect::Adjust { resource, amount }) = effect {
        let mut pools = buttons();
        for pool in &draft.resources {
            let id = pool.id.clone();
            pools = pools.child(button(
                k,
                label(&pool.label, &pool.id),
                format!("pool-{id}"),
                resource == &id,
                false,
                move |s| {
                    let draft = s.engine_edit();
                    if let DraftEffect::Adjust { resource, .. } = effect_edit(draft, index, miss) {
                        resource.clone_from(&id);
                    }
                    draft.changed();
                },
            ));
        }
        form = form
            .child(shell::prose(
                k,
                "Choose the target’s pool. Use a negative amount to reduce it.",
            ))
            .child(pools)
            .child(number_field(
                k,
                amount,
                "Adjustment amount",
                "amount",
                -1000..=1000,
                move |s| match effect_edit(s.engine_edit(), index, miss) {
                    DraftEffect::Adjust { amount, .. } => amount,
                    DraftEffect::None => unreachable!("number input for a pool adjustment"),
                },
            ));
    }
    form
}

fn effect_edit(draft: &mut EngineDraft, index: usize, miss: bool) -> &mut DraftEffect {
    let action = &mut draft.actions[index];
    if miss {
        action.miss.as_mut().unwrap()
    } else {
        &mut action.hit
    }
}

fn order(
    k: &Kit,
    index: usize,
    count: usize,
    move_row: impl Fn(&mut Studio, usize) + Clone + 'static,
    remove: impl Fn(&mut Studio) + 'static,
) -> El {
    let move_up = move_row.clone();
    buttons()
        .child(button(
            k,
            "Move up",
            "move-up",
            false,
            index == 0,
            move |s| {
                if index > 0 {
                    move_up(s, index - 1)
                }
            },
        ))
        .child(button(
            k,
            "Move down",
            "move-down",
            false,
            index + 1 == count,
            move |s| {
                if index + 1 < count {
                    move_row(s, index + 1)
                }
            },
        ))
        .child(button(k, "Remove", "remove", false, count <= 1, remove))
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
    Field::new()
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
        .key(key)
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
        click(&mut rt, "engine-start");
        assert!(rt.state.engine_draft().is_some());
        assert!(rt.find("choose-strike").is_some());
        click(&mut rt, "choose-strike");
        assert!(rt.find("action-panel-strike").is_some());
        click(&mut rt, "engine-discard");
        assert!(rt.state.engine_draft().is_none());
        assert!(rt.find("engine-start").is_some());
    }
}
