//! What a kit template does, before the face designer.
//!
//! The printed card, the procedure it runs, the template's test values, and a
//! scenario's own copy stay in separate readings.

use rune::{El, col, row};
use rune_kit::{Button, ButtonVariant, Kit};
use serde_json::Value;

use crate::cards::{self, Look};
use crate::model::{Selection, Studio};
use crate::shell;

pub fn workspace(s: &Studio, _k: &Kit) -> El {
    let k = &shell::paper_kit();
    let kind = s.kit_kind.clone();
    let selected = match &s.selection {
        Selection::KitEntry { kind: selected, id } if selected == &kind => Some(id.clone()),
        _ => None,
    };
    let packed = selected.as_ref().and_then(|id| {
        let book = s.open_book_doc()?;
        let row_value = book.kit.table(&kind).get(id)?.clone();
        let name = text_at(&row_value, "name").unwrap_or_else(|| id.clone());
        let twins = book
            .kit
            .table(&kind)
            .iter()
            .filter(|(other, row)| {
                *other != id && text_at(row, "name").as_deref() == Some(name.as_str())
            })
            .count();
        Some((
            book.id.clone(),
            book.forked_from.clone(),
            id.clone(),
            row_value,
            name,
            twins,
        ))
    });
    let mut page = col()
        .w_full()
        .min_w(0.0)
        .gap(14.0)
        .child(super::card_designer::template_strip(s, k, &kind));
    let Some((book_id, forked, id, row_value, name, twins)) = packed else {
        return crate::paper::page(
            k,
            "kit-scroll",
            "Design / Items",
            "Kit",
            page.child(shell::prose(k, "Select a template.")),
        );
    };
    page = page.child(
        row()
            .w_full()
            .gap(8.0)
            .items_center()
            .child(shell::stack_title(k, &name).grow(1.0).min_w(0.0))
            .child(
                Button::new("Open face designer")
                    .variant(ButtonVariant::Outline)
                    .on_press(|s: &mut Studio| {
                        s.draft_mut("@kit.face").text = "open".into();
                    })
                    .build(k)
                    .key("kit-open-face"),
            ),
    );
    page = page.child(
        row()
            .gap(8.0)
            .child(shell::kicker(k, "Template"))
            .child(shell::prose(k, &id).key(format!("kit-template-{id}"))),
    );
    if twins > 0 {
        page = page.child(shell::prose(
            k,
            &format!("Another template shares this name. This one is {id}."),
        ));
    }
    if kind == "items" {
        page = page.child(item_reading(s, k, &book_id, &forked, &id, &row_value));
    }
    let heading = kind.replace('_', " ");
    crate::paper::page(k, "kit-scroll", "Design / Items", "Kit", page)
}

fn item_reading(
    s: &Studio,
    k: &Kit,
    book_id: &str,
    forked: &str,
    id: &str,
    row_value: &Value,
) -> El {
    let face = s
        .open_book_doc()
        .and_then(|book| book.kit.face_for("items").cloned())
        .unwrap_or_else(|| crate::model::default_card_face("items"));
    let look = Look {
        scale: 0.72,
        design: false,
        selected: None,
        art: None,
        health: None,
    };
    let ability = first_ability(row_value);
    let exec = ability
        .as_ref()
        .and_then(|row| text_at(row, "name"))
        .unwrap_or_default();
    let label = ability
        .as_ref()
        .and_then(|row| text_at(row, "label"))
        .filter(|text| !text.is_empty())
        .unwrap_or_else(|| exec.clone());
    let dc = ability.as_ref().and_then(check_dc);
    let partial = ability.as_ref().and_then(check_partial);
    let light = row_value.get("light").and_then(Value::as_i64).unwrap_or(0);
    let mut column = col()
        .w_full()
        .gap(16.0)
        .child(shell::kicker(k, "Card preview"))
        .child(
            row()
                .w_full()
                .gap(16.0)
                .items_start()
                .child(cards::card(k, &face, Some(row_value), &look).key("kit-card-preview"))
                .child(
                    col()
                        .gap(6.0)
                        .child(
                            shell::prose(k, "Printed name")
                                .key(format!("kit-face-label-{}", token(&label))),
                        )
                        .child(
                            shell::prose(
                                k,
                                &dc.map(|n| format!("Face shows DC {n}"))
                                    .unwrap_or_else(|| "No check on the face".into()),
                            )
                            .key(format!(
                                "kit-face-dc-{}",
                                dc.map(|n| n.to_string()).unwrap_or_else(|| "none".into())
                            )),
                        ),
                ),
        )
        .child(shell::kicker(k, "Linked procedure"))
        .child(
            shell::prose(
                k,
                &format!("Execution id {exec}. A label change does not rename it."),
            )
            .key(format!("kit-exec-{}", token(&exec))),
        )
        .child(
            shell::prose(k, &generated_rule(ability.as_ref())).key(format!(
                "kit-rule-dc-{}",
                dc.map(|n| n.to_string()).unwrap_or_else(|| "none".into())
            )),
        );
    if ability.as_ref().and_then(|row| row.get("check")).is_some() {
        column = column.child(
            Button::new("Situational check")
                .variant(ButtonVariant::Outline)
                .on_press(|s: &mut Studio| {
                    crate::find::remember(s);
                    s.show_engine_procedures();
                    crate::procedure_ui::open_procedure(s, "gate");
                })
                .build(k)
                .key("kit-open-procedure"),
        );
    }
    column = column
        .child(shell::kicker(k, "Behaviour"))
        .child(link_row(
            k,
            "Play an item ability",
            "From a ready hand. The pack is out of reach until the next round.",
            "kit-link-hands",
        ))
        .child(link_row(
            k,
            "Commit a cost",
            &cost_sentence(ability.as_ref()),
            "kit-link-payment",
        ))
        .child(cost_keys(k, ability.as_ref()))
        .child(link_row(
            k,
            "Apply the chosen outcome",
            "Success, partial, and failure each keep their own effect.",
            "kit-link-outcome",
        ))
        .child(effects(k, ability.as_ref()))
        .child(link_row(
            k,
            "Manage a light source",
            &format!("Light {light}. The scenario records whether this copy is burning."),
            "kit-link-light",
        ))
        .child(shell::prose(k, &format!("Light {light}")).key(format!("kit-light-{light}")))
        .child(shell::kicker(k, "Test default"))
        .child(
            shell::prose(k, "A test with no scenario copy uses this template.")
                .key("kit-test-default"),
        )
        .child(
            shell::prose(
                k,
                &dc.map(|n| format!("Default target {n}"))
                    .unwrap_or_else(|| "No default target".into()),
            )
            .key(format!(
                "kit-test-dc-{}",
                dc.map(|n| n.to_string()).unwrap_or_else(|| "none".into())
            )),
        )
        .child(
            shell::prose(
                k,
                &partial
                    .map(|n| format!("Partial width {n}"))
                    .unwrap_or_else(|| "No partial band".into()),
            )
            .key(format!(
                "kit-partial-{}",
                partial
                    .map(|n| n.to_string())
                    .unwrap_or_else(|| "none".into())
            )),
        )
        .child(shell::kicker(k, "Scenario override"))
        .child(overrides(s, k, book_id, forked, id));
    column
}

fn link_row(k: &Kit, title: &str, body: &str, key: &str) -> El {
    col()
        .w_full()
        .gap(2.0)
        .child(shell::kicker(k, title))
        .child(shell::prose(k, body))
        .key(key)
}

fn overrides(s: &Studio, k: &Kit, book_id: &str, forked: &str, template_id: &str) -> El {
    let mut column = col().w_full().gap(8.0).key("kit-scenario-override");
    let mut found = 0usize;
    for scene in &s.scenarios {
        if scene.ruleset != book_id && (forked.is_empty() || scene.ruleset != forked) {
            continue;
        }
        for item in &scene.items {
            let tid = if item.template_id.is_empty() {
                item.id.as_str()
            } else {
                item.template_id.as_str()
            };
            if tid != template_id {
                continue;
            }
            found += 1;
            let place = scene
                .places
                .iter()
                .find(|place| place.id == item.at)
                .map(|place| place.name.as_str())
                .filter(|name| !name.is_empty())
                .unwrap_or(item.at.as_str());
            let dc = instance_dc(&item.abilities);
            let lit = if item.lit == Some(false) {
                "Put out"
            } else {
                "Lit"
            };
            column = column.child(
                col()
                    .w_full()
                    .gap(2.0)
                    .child(shell::prose(k, &format!("{place} / {}", item.name)))
                    .child(shell::prose(
                        k,
                        &format!("Instance {} keeps its own Decipher. The template edit does not rewrite it. {lit}.", item.id),
                    ))
                    .child(shell::prose(
                        k,
                        &dc.map(|n| format!("Override target {n}")).unwrap_or_else(|| "This copy does not restate the check".into()),
                    ).key(format!(
                        "kit-override-dc-{}",
                        dc.map(|n| n.to_string()).unwrap_or_else(|| "none".into())
                    )))
                    .key(format!("kit-placed-{}-{}", item.at, item.id)),
            );
        }
    }
    if found == 0 {
        column = column.child(
            shell::prose(k, "No scenario copy carries this template.").key("kit-override-none"),
        );
    }
    column
}

fn effects(k: &Kit, ability: Option<&Value>) -> El {
    let mut column = col().w_full().gap(6.0);
    for (band, field) in [
        ("success", "effect"),
        ("partial", "partial_effect"),
        ("fail", "fail_effect"),
    ] {
        column = column.child(effect_band(k, band, ability.and_then(|row| row.get(field))));
    }
    column
}

fn effect_band(k: &Kit, band: &str, effect: Option<&Value>) -> El {
    let prefix = format!("kit-effect-{band}");
    let mut column = col().w_full().gap(2.0).child(shell::kicker(k, band));
    let Some(effect) = effect
        .and_then(Value::as_object)
        .filter(|map| !map.is_empty())
    else {
        return column.child(shell::prose(k, "No effect authored.").key(format!("{prefix}-none")));
    };
    let mut any = false;
    if effect
        .get("journal")
        .and_then(Value::as_str)
        .is_some_and(|text| !text.is_empty())
    {
        any = true;
        column = column.child(shell::prose(k, "Journal").key(format!("{prefix}-journal")));
    }
    if let Some(facts) = effect.get("learn").and_then(Value::as_array) {
        for fact in facts {
            let Some(id) = fact.as_str().filter(|id| !id.is_empty()) else {
                continue;
            };
            any = true;
            column = column.child(
                shell::prose(k, &format!("Teaches {id}")).key(format!("{prefix}-learn-{id}")),
            );
        }
    }
    if let Some(sanity) = effect
        .get("sanity")
        .and_then(Value::as_i64)
        .filter(|n| *n != 0)
    {
        any = true;
        let (key, line) = if sanity < 0 {
            (
                format!("{prefix}-sanity-down"),
                format!("Lose {} Sanity", -sanity),
            )
        } else {
            (
                format!("{prefix}-sanity-{sanity}"),
                format!("Restore {sanity} Sanity"),
            )
        };
        column = column.child(shell::prose(k, &line).key(key));
    }
    if let Some(damage) = effect
        .get("damage")
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
    {
        any = true;
        column = column
            .child(shell::prose(k, &format!("Damage {damage}")).key(format!("{prefix}-damage")));
    }
    if !any {
        column = column.child(shell::prose(k, "Effect is set.").key(format!("{prefix}-set")));
    }
    column
}

fn cost_keys(k: &Kit, ability: Option<&Value>) -> El {
    let mut row_ = row().w_full().gap(8.0).flex_wrap();
    let Some(cost) = ability
        .and_then(|row| row.get("cost"))
        .and_then(Value::as_object)
    else {
        return row_;
    };
    for (attr, amount) in cost {
        let Some(amount) = amount.as_i64() else {
            continue;
        };
        row_ = row_.child(
            shell::prose(k, &format!("{amount} {attr}")).key(format!("kit-cost-{attr}-{amount}")),
        );
    }
    row_
}

fn cost_sentence(ability: Option<&Value>) -> String {
    let Some(cost) = ability
        .and_then(|row| row.get("cost"))
        .and_then(Value::as_object)
    else {
        return "No cost.".into();
    };
    let parts: Vec<String> = cost
        .iter()
        .filter_map(|(attr, amount)| amount.as_i64().map(|n| format!("{n} {attr}")))
        .collect();
    if parts.is_empty() {
        "No cost.".into()
    } else {
        format!("Pays {} before the check.", parts.join(", "))
    }
}

fn generated_rule(ability: Option<&Value>) -> String {
    let Some(ability) = ability else {
        return "This item has no ability.".into();
    };
    let exec = text_at(ability, "name").unwrap_or_else(|| "ability".into());
    let mut sentence = format!("{exec} spends {}.", spend_phrase(ability));
    if let Some(dc) = check_dc(ability) {
        let ability_name = ability
            .pointer("/check/ability")
            .and_then(Value::as_str)
            .unwrap_or("the check");
        sentence.push_str(&format!(" Then {ability_name} against {dc}"));
        if let Some(partial) = check_partial(ability) {
            sentence.push_str(&format!(", partial within {partial}"));
        }
        sentence.push('.');
    }
    sentence
}

fn spend_phrase(ability: &Value) -> String {
    let Some(cost) = ability.get("cost").and_then(Value::as_object) else {
        return "nothing".into();
    };
    let parts: Vec<String> = cost
        .iter()
        .filter_map(|(attr, amount)| amount.as_i64().map(|n| format!("{n} {attr}")))
        .collect();
    if parts.is_empty() {
        "nothing".into()
    } else {
        parts.join(", ")
    }
}

fn first_ability(row: &Value) -> Option<Value> {
    row.get("abilities")?.as_array()?.first().cloned()
}

fn check_dc(ability: &Value) -> Option<i64> {
    ability.pointer("/check/dc").and_then(Value::as_i64)
}

fn check_partial(ability: &Value) -> Option<i64> {
    ability.pointer("/check/partial").and_then(Value::as_i64)
}

fn text_at(row: &Value, key: &str) -> Option<String> {
    row.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_string)
}

fn instance_dc(abilities: &str) -> Option<i64> {
    let value: Value = serde_json::from_str(abilities).ok()?;
    value.as_array()?.iter().find_map(|ability| {
        let name = ability.get("name").and_then(Value::as_str)?;
        (name.eq_ignore_ascii_case("decipher"))
            .then(|| check_dc(ability))
            .flatten()
    })
}

fn token(text: &str) -> String {
    let mut out = String::new();
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if !out.is_empty() && !out.ends_with('-') {
            out.push('-');
        }
    }
    let token = out.trim_matches('-').to_string();
    if token.is_empty() {
        "none".into()
    } else {
        token
    }
}
