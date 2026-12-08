//! Rules editor World chapter — climates, surfaces, triggers, clock types/ops.

use rune::{El, col, text};
use rune_kit::{Field, Kit, TextArea};

use crate::model::Studio;
use crate::shell;

const SECTIONS: &[(&str, &str, &str)] = &[
    (
        "climates",
        "Climates",
        "Named lighting/weather bands. Each id maps to severity, vision, sanity, and entry_heal.",
    ),
    (
        "surfaces",
        "Surfaces",
        "Walking surface ids for footstep beds (JSON string array).",
    ),
    (
        "unlock_triggers",
        "Unlock triggers",
        "Journal unlock verbs (JSON string array).",
    ),
    (
        "npc_line_keys",
        "NPC line keys",
        "Standard spoken-line keys for NPCs (JSON string array).",
    ),
    (
        "trigger_kinds",
        "Trigger kinds",
        "Open-ended clock when/advance kinds. Each entry: label + params array.",
    ),
    (
        "clock_types",
        "Clock types",
        "Attach targets and default_when for place/battle/item/status/narrative clocks.",
    ),
    (
        "clock_ops",
        "Clock ops",
        "Named ops fired by beats and on_fill (note, climate, break_item, …).",
    ),
];

pub fn workspace(s: &Studio, k: &Kit) -> El {
    let mut column = col()
        .w_full()
        .min_w(0.0)
        .gap(16.0)
        .padding(16.0)
        .child(shell::stack_title(k, "World"))
        .child(shell::prose(
            k,
            "Climates, surfaces, trigger kinds, and clock ops for this ruleset. Entity inspectors read these catalogs.",
        ));
    if s.open_book_doc().is_some_and(|book| book.built_in) {
        column = column.child(shell::prose(
            k,
            "Catalog ruleset — make a copy to edit the world catalog.",
        ));
    }
    for &(key, title, blurb) in SECTIONS {
        column = column.child(section(s, k, key, title, blurb));
    }
    column
}

pub fn inspector(s: &Studio, k: &Kit) -> El {
    let mut column = col()
        .w(280.0)
        .padding(16.0)
        .gap(12.0)
        .child(shell::stack_title(k, "World catalog"))
        .child(shell::prose(
            k,
            "Save the ruleset to persist world JSON onto the profile. Dicebound ships full defaults; overlays merge on load.",
        ));
    let world = s.bound_world();
    let climates = world
        .get("climates")
        .and_then(|v| v.as_object())
        .map(|m| m.len())
        .unwrap_or(0);
    let triggers = world
        .get("trigger_kinds")
        .and_then(|v| v.as_object())
        .map(|m| m.len())
        .unwrap_or(0);
    let ops = world
        .get("clock_ops")
        .and_then(|v| v.as_object())
        .map(|m| m.len())
        .unwrap_or(0);
    column = column.child(
        text(format!("{climates} climates · {triggers} triggers · {ops} ops"))
            .font(k.ty.small)
            .color(shell::cream().alpha(0.7))
            .wrap()
            .w_full()
            .min_w(0.0),
    );
    column
}

fn section(s: &Studio, k: &Kit, key: &str, title: &str, blurb: &str) -> El {
    let draft_key = format!("@world.{key}");
    let Some(draft) = s.drafts.get(&draft_key) else {
        return col()
            .w_full()
            .gap(6.0)
            .child(shell::kicker(k, title))
            .child(shell::prose(k, blurb));
    };
    let draft_key = draft_key.clone();
    let control = TextArea::new(draft)
        .label(title)
        .width(None)
        .rows(8)
        .on_edit(move |s: &mut Studio| s.draft_mut(&draft_key))
        .on_change(|s: &mut Studio, _| s.dirty = true)
        .build(k)
        .key(format!("world-{key}"));
    col()
        .w_full()
        .min_w(0.0)
        .gap(6.0)
        .padding(12.0)
        .radius(4.0)
        .border(1.0, shell::cream().alpha(0.10))
        .child(shell::stack_title(k, title))
        .child(shell::prose(k, blurb))
        .child(Field::new().label(title).control(control).build(k))
}
