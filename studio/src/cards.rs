//! Kit cards: a ruleset's card face (Rules Editor → Kit) painted for one template row.
//! The designer, the desk's enemy strip, and the journal all draw through here.

use rune::{Align, El, Family, Pixels, SurfaceFit, TextStyle, col, el, row, text};
use rune_kit::Kit;
use serde_json::Value;

use crate::model::{CardFace, CardSlot, Studio, default_card_face};
use crate::shell;

pub struct Look<'a> {
    /// Points per design unit (faces are authored at roughly 240 × 336).
    pub scale: f32,
    /// Rules Editor canvas: outlined, labelled, pressable slots.
    pub design: bool,
    pub selected: Option<&'a str>,
    pub art: Option<&'a Pixels>,
    /// Live health for a foe in the fight: (hp, max_hp).
    pub health: Option<(i64, i64)>,
}

/// The ruleset's face for `kind` from a profile's `kit.faces`, else the built-in layout.
pub fn face_from(system: &Value, kind: &str) -> CardFace {
    let faces = system.pointer("/kit/faces");
    let raw = faces.and_then(|faces| faces.get(kind)).or_else(|| {
        faces.and_then(Value::as_object).and_then(|map| {
            map.values()
                .find(|face| face.get("kind").and_then(Value::as_str) == Some(kind))
        })
    });
    raw.and_then(|value| serde_json::from_value::<CardFace>(value.clone()).ok())
        .filter(|face| !face.slots.is_empty())
        .unwrap_or_else(|| default_card_face(kind))
}

/// Red that reads on a bone card.
fn gilt() -> rune::Color {
    shell::color("#8A6A2E")
}

fn ui(k: &Kit, size: f32, weight: f32) -> TextStyle {
    TextStyle {
        family: Family::Named("Alegreya"),
        size,
        weight,
        line_height: size * 1.28,
        ..k.ty.body
    }
}

pub fn card(k: &Kit, face: &CardFace, row: Option<&Value>, look: &Look) -> El {
    let s = look.scale;
    let (cw, ch) = (face.w * s, face.h * s);
    let mut card = el()
        .size(cw, ch)
        .radius(12.0 * s)
        .fill(shell::bone())
        .border((1.5 * s).max(1.0), gilt().alpha(0.7))
        .clip_soft(0.0)
        .child(
            el().pin(Some(5.0 * s), Some(5.0 * s), Some(5.0 * s), Some(5.0 * s))
                .radius(8.0 * s)
                .fill(shell::bone_2())
                .border(1.0, gilt().alpha(0.28))
                .a11y_hidden(),
        );
    if let Some(name) = row.and_then(|row| row.get("name")).and_then(Value::as_str) {
        card = card.label(name.to_string());
    }
    for slot in &face.slots {
        card = card.child(region(k, slot, row, look, cw, ch));
    }
    card
}

fn region(k: &Kit, slot: &CardSlot, row: Option<&Value>, look: &Look, cw: f32, ch: f32) -> El {
    let s = look.scale;
    let left = slot.x.clamp(0.0, 1.0) * cw;
    let top = slot.y.clamp(0.0, 1.0) * ch;
    let width = (slot.w * cw).max(8.0).min(cw - left);
    let height = (slot.h * ch).max(6.0).min(ch - top);
    let inner = (width - 4.0 * s).max(4.0);
    let fill = Fill {
        k,
        row,
        look,
        w: inner,
        h: (height - 2.0 * s).max(4.0),
    };
    let mut region = col()
        .pin(Some(left), Some(top), None, None)
        .size(width, height)
        .px(2.0 * s)
        .py(1.0 * s)
        .clip_soft(0.0)
        .child(fill.content(slot));
    if look.design {
        let selected = look.selected == Some(slot.id.as_str());
        let id = slot.id.clone();
        region = region
            .radius(4.0 * s)
            .fill(if selected {
                shell::brass().alpha(0.16)
            } else {
                shell::ink().alpha(0.0)
            })
            .border(
                if selected { 1.5 } else { 1.0 },
                if selected {
                    gilt()
                } else {
                    shell::ink().alpha(0.14)
                },
            )
            .child(
                text(slot.label.to_uppercase())
                    .font(TextStyle {
                        tracking: 0.6,
                        ..ui(k, 7.5, 650.0)
                    })
                    .color(shell::bone_2())
                    .pin(None, Some(-1.0), Some(-1.0), None)
                    .px(4.0)
                    .radius(3.0)
                    .fill(if selected {
                        gilt()
                    } else {
                        shell::ink().alpha(0.42)
                    })
                    .a11y_hidden(),
            )
            .label(format!("{} slot", slot.label))
            .on_press(move |s: &mut Studio| s.select_card_slot(&id))
            .key(format!("card-region-{}", slot.id));
    } else {
        region = region.key(format!("card-slot-{}", slot.id));
    }
    region
}

struct Fill<'a> {
    k: &'a Kit,
    row: Option<&'a Value>,
    look: &'a Look<'a>,
    w: f32,
    h: f32,
}

impl Fill<'_> {
    fn scale(&self) -> f32 {
        self.look.scale
    }

    fn content(&self, slot: &CardSlot) -> El {
        match slot.bind.as_str() {
            "art" => self.art(),
            "name" => self.title(),
            "tier" | "kind" | "type" | "tags" => self.kicker(&slot.bind),
            "id" => self.footer(),
            "stats" => self.stats(),
            "resist" | "vuln" => self.tags(&slot.bind, &slot.label),
            "attack_table" => self.attacks(&slot.label),
            "weak_points" => self.marks(&slot.label),
            "abilities" | "plays" => self.abilities(&slot.bind, &slot.label),
            "hp" | "ac" | "damage" | "to_hit" => self.stat_one(&slot.bind, &slot.label),
            bind if bind.ends_with(".cost") => self.cost(bind),
            bind => self.body(bind),
        }
    }

    fn sample(&self) -> bool {
        self.row.is_none()
    }

    fn value(&self, bind: &str) -> Option<&Value> {
        let row = self.row?;
        let mut cur = row;
        for part in bind.split('.') {
            cur = match part.parse::<usize>() {
                Ok(index) => cur.as_array()?.get(index)?,
                Err(_) => cur.get(part)?,
            };
        }
        (!cur.is_null()).then_some(cur)
    }

    fn string(&self, bind: &str) -> String {
        match self.value(bind) {
            Some(Value::String(text)) => text.trim().to_string(),
            Some(Value::Number(n)) => n.to_string(),
            Some(Value::Bool(flag)) => if *flag { "Yes" } else { "No" }.into(),
            Some(Value::Array(rows)) => rows
                .iter()
                .filter_map(|row| {
                    row.as_str()
                        .map(str::to_string)
                        .or_else(|| row.get("name")?.as_str().map(str::to_string))
                })
                .collect::<Vec<_>>()
                .join(", "),
            Some(Value::Object(map)) => map
                .iter()
                .map(|(key, value)| format!("{key} {}", plain(value)))
                .collect::<Vec<_>>()
                .join(" · "),
            _ => String::new(),
        }
    }

    fn fit_lines(&self, size: f32) -> usize {
        ((self.h / (size * 1.28)).floor() as usize).max(1)
    }

    fn heading(&self, label: &str) -> El {
        text(label.to_uppercase())
            .font(TextStyle {
                tracking: 0.8 * self.scale(),
                ..ui(self.k, (7.5 * self.scale()).max(6.5), 700.0)
            })
            .color(gilt())
            .truncate()
            .w_full()
    }

    fn art(&self) -> El {
        let s = self.scale();
        let mut plate = col()
            .w_full()
            .h_full()
            .items_center()
            .justify_center()
            .radius(6.0 * s)
            .fill(shell::ink_deep())
            .clip_soft(0.0);
        if let Some(pixels) = self.look.art {
            plate = plate.child(
                el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                    .pixels_fit(pixels, SurfaceFit::Fill),
            );
        } else {
            let name = self.string("name");
            let mark = if name.is_empty() {
                "Art".to_string()
            } else {
                monogram(&name)
            };
            plate = plate.child(
                text(mark)
                    .font(TextStyle {
                        family: Family::Named("IM FELL English"),
                        size: (self.h * 0.38).clamp(12.0, 64.0),
                        weight: 400.0,
                        ..self.k.ty.body
                    })
                    .color(shell::brass().alpha(0.55)),
            );
        }
        if let Some((hp, max)) = self.look.health.filter(|(_, max)| *max > 0) {
            let share = (hp.max(0) as f32 / max as f32).clamp(0.0, 1.0);
            let bar_h = (14.0 * s).max(10.0);
            plate = plate.child(
                row()
                    .pin(Some(0.0), None, Some(0.0), Some(0.0))
                    .h(bar_h)
                    .items_center()
                    .justify_center()
                    .fill(shell::ink_deep().alpha(0.78))
                    .child(
                        el().pin(Some(0.0), Some(0.0), None, Some(0.0))
                            .w(self.w * share)
                            .fill(
                                shell::color(if share > 0.5 {
                                    "#6f9a5b"
                                } else if share > 0.25 {
                                    "#c69a3a"
                                } else {
                                    "#b8483a"
                                })
                                .alpha(0.85),
                            ),
                    )
                    .child(
                        text(format!("{hp} / {max}"))
                            .font(ui(self.k, (8.5 * s).max(8.0), 700.0))
                            .color(shell::bone_2()),
                    )
                    .label(format!("Health {hp} of {max}")),
            );
        }
        plate
    }

    fn title(&self) -> El {
        let name = if self.sample() {
            "Card name".to_string()
        } else {
            self.string("name")
        };
        let chars = name.chars().count().max(1) as f32;
        let one_line = (self.h * 0.72).min(self.w / (chars * 0.5));
        let (size, lines) = if one_line >= 10.0 * self.scale().min(1.0) {
            (one_line.min(24.0 * self.scale()), 1)
        } else {
            ((self.h * 0.44).clamp(8.0, 14.0), 2)
        };
        text(name)
            .font(TextStyle {
                line_height: size * 1.1,
                ..shell::serif(self.k, size)
            })
            .color(shell::ink())
            .max_lines(lines)
            .w_full()
            .min_w(0.0)
    }

    fn kicker(&self, bind: &str) -> El {
        let value = if self.sample() {
            placeholder(bind).to_string()
        } else {
            self.string(bind)
        };
        let size = (self.h * 0.62).clamp(7.0, 11.0 * self.scale().max(0.8));
        text(value.to_uppercase())
            .font(TextStyle {
                tracking: 1.0 * self.scale(),
                ..ui(self.k, size, 700.0)
            })
            .color(gilt())
            .truncate()
            .w_full()
    }

    fn footer(&self) -> El {
        if !self.look.design && !self.sample() {
            return el();
        }
        let value = if self.sample() {
            "template-id".to_string()
        } else {
            self.string("id").max_or(self.string("template"))
        };
        let size = (self.h * 0.6).clamp(6.5, 9.0 * self.scale().max(0.8));
        text(value)
            .font(ui(self.k, size, 500.0))
            .color(shell::ink().alpha(0.45))
            .truncate()
            .w_full()
    }

    fn pill(&self, label: &str, value: &str, size: f32) -> El {
        let s = self.scale();
        row()
            .shrink()
            .gap(3.0 * s)
            .px(5.0 * s)
            .py(1.5 * s)
            .radius(4.0 * s)
            .fill(shell::ink().alpha(0.07))
            .border(1.0, gilt().alpha(0.35))
            .items_center()
            .child(
                text(label.to_uppercase())
                    .font(TextStyle {
                        tracking: 0.5,
                        ..ui(self.k, size * 0.78, 700.0)
                    })
                    .color(gilt()),
            )
            .child(
                text(value.to_string())
                    .font(ui(self.k, size, 700.0))
                    .color(shell::ink()),
            )
    }

    fn stats(&self) -> El {
        let size = (self.h * 0.36).clamp(7.0, 12.0 * self.scale().max(0.8));
        let picks: Vec<(&str, String)> = if self.sample() {
            vec![
                ("HP", "12".into()),
                ("AC", "14".into()),
                ("Hit", "+3".into()),
                ("Dmg", "1d6".into()),
            ]
        } else {
            let mut out = Vec::new();
            let hp = self.string("hp");
            let max = self.string("max_hp");
            if !hp.is_empty() {
                out.push((
                    "HP",
                    if !max.is_empty() && max != hp && self.look.health.is_none() {
                        format!("{hp}/{max}")
                    } else {
                        max.max_or(hp)
                    },
                ));
            }
            for (label, key) in [("AC", "ac"), ("Hit", "to_hit"), ("Dmg", "damage")] {
                let value = self.string(key);
                if value.is_empty() {
                    continue;
                }
                let shown = if key == "to_hit" && !value.starts_with(['+', '-']) {
                    format!("+{value}")
                } else {
                    value
                };
                out.push((label, shown));
            }
            out
        };
        if picks.is_empty() {
            return text("Not yet learned")
                .font(ui(self.k, size, 500.0))
                .color(shell::ink().alpha(0.45))
                .truncate()
                .w_full();
        }
        let mut line = row()
            .w_full()
            .gap(4.0 * self.scale())
            .flex_wrap()
            .items_center();
        for (label, value) in picks {
            line = line.child(self.pill(label, &value, size));
        }
        line
    }

    fn stat_one(&self, bind: &str, label: &str) -> El {
        let size = (self.h * 0.5).clamp(7.0, 12.0 * self.scale().max(0.8));
        let value = if self.sample() {
            placeholder(bind).to_string()
        } else {
            self.string(bind)
        };
        if value.is_empty() {
            return el();
        }
        row().w_full().child(self.pill(label, &value, size))
    }

    fn tags(&self, bind: &str, label: &str) -> El {
        let size = (8.5 * self.scale()).max(7.0);
        let value = if self.sample() {
            placeholder(bind).to_string()
        } else {
            self.value(bind)
                .and_then(Value::as_object)
                .map(|map| {
                    map.iter()
                        .map(|(tag, n)| format!("{tag} {}", plain(n)))
                        .collect::<Vec<_>>()
                        .join(" · ")
                })
                .unwrap_or_default()
        };
        col().w_full().gap(1.0).child(self.heading(label)).child(
            text(if value.is_empty() {
                "—".into()
            } else {
                value
            })
            .font(ui(self.k, size, 500.0))
            .color(shell::ink())
            .max_lines(self.fit_lines(size).saturating_sub(1).max(1))
            .w_full()
            .min_w(0.0),
        )
    }

    fn list(&self, label: &str, lines: Vec<(String, String, String)>, empty: &str) -> El {
        let s = self.scale();
        let heading = (7.5 * s).max(6.5) * 1.3;
        let count = lines.len().max(1) as f32;
        let size = ((self.h - heading) / (count * 1.32)).clamp(6.5, 10.0 * s.max(0.8));
        let room = (((self.h - heading) / (size * 1.32)).floor() as usize).max(1);
        let mut column = col().w_full().gap(0.0).child(self.heading(label));
        if lines.is_empty() {
            return column.child(
                text(empty.to_string())
                    .font(ui(self.k, size, 500.0))
                    .color(shell::ink().alpha(0.45))
                    .truncate()
                    .w_full(),
            );
        }
        let hidden = lines.len().saturating_sub(room);
        let shown = if hidden > 0 {
            room.saturating_sub(1).max(1)
        } else {
            lines.len()
        };
        for (lead, name, tail) in lines.iter().take(shown) {
            let mut line = row().w_full().gap(4.0 * s).items_center();
            if !lead.is_empty() {
                line = line.child(
                    text(lead.clone())
                        .font(ui(self.k, size, 500.0))
                        .color(gilt())
                        .nowrap(),
                );
            }
            line = line.child(
                text(name.clone())
                    .font(ui(self.k, size, 600.0))
                    .color(shell::ink())
                    .truncate()
                    .grow(1.0)
                    .min_w(0.0),
            );
            if !tail.is_empty() {
                line = line.child(
                    text(tail.clone())
                        .font(ui(self.k, size, 700.0))
                        .color(shell::ink())
                        .nowrap(),
                );
            }
            column = column.child(line);
        }
        if hidden > 0 {
            column = column.child(
                text(format!("+{} more", lines.len() - shown))
                    .font(ui(self.k, size, 500.0))
                    .color(shell::ink().alpha(0.5)),
            );
        }
        column
    }

    fn attacks(&self, label: &str) -> El {
        let lines = if self.sample() {
            vec![
                ("2–12".into(), "Strike".into(), "1d6".into()),
                ("13–22".into(), "Lash".into(), "1d8".into()),
            ]
        } else {
            self.value("attack_table")
                .and_then(Value::as_array)
                .map(|rows| {
                    rows.iter()
                        .map(|band| {
                            (
                                band.get("band")
                                    .map(plain)
                                    .unwrap_or_default()
                                    .replace('-', "–"),
                                band.get("name")
                                    .map(plain)
                                    .filter(|n| !n.is_empty())
                                    .unwrap_or_else(|| "Strike".into()),
                                band.get("damage").map(plain).unwrap_or_default(),
                            )
                        })
                        .collect()
                })
                .unwrap_or_default()
        };
        let fallback = self.string("damage");
        let lines = if lines.is_empty() && !fallback.is_empty() {
            vec![(String::new(), "Attack".into(), fallback)]
        } else {
            lines
        };
        self.list(label, lines, "No attacks learned")
    }

    fn marks(&self, label: &str) -> El {
        let lines = if self.sample() {
            vec![(String::new(), "Cracked seal".into(), "AC −13".into())]
        } else {
            self.value("weak_points")
                .and_then(Value::as_array)
                .map(|rows| {
                    rows.iter()
                        .filter_map(|mark| {
                            let name = mark.get("name")?.as_str()?.to_string();
                            let ac = mark
                                .get("ac_mod")
                                .and_then(Value::as_i64)
                                .map(|n| format!("AC {n:+}"))
                                .unwrap_or_default();
                            Some((String::new(), name, ac))
                        })
                        .collect()
                })
                .unwrap_or_default()
        };
        self.list(label, lines, "None found")
    }

    fn abilities(&self, bind: &str, label: &str) -> El {
        let lines = if self.sample() {
            vec![("".into(), "Ability".into(), "Brawn 1".into())]
        } else {
            self.value(bind)
                .and_then(Value::as_array)
                .map(|rows| {
                    rows.iter()
                        .filter_map(|ability| {
                            if let Some(name) = ability.as_str() {
                                return Some((String::new(), name.to_string(), String::new()));
                            }
                            let name = ability
                                .get("label")
                                .and_then(Value::as_str)
                                .filter(|text| !text.trim().is_empty())
                                .or_else(|| ability.get("name").and_then(Value::as_str))?
                                .replace('_', " ");
                            let cost = ability.get("cost").map(plain).unwrap_or_default();
                            let dc = ability
                                .pointer("/check/dc")
                                .map(plain)
                                .map(|dc| format!("DC {dc}"))
                                .unwrap_or_default();
                            let tail = [cost, dc]
                                .into_iter()
                                .filter(|p| !p.is_empty())
                                .collect::<Vec<_>>()
                                .join(" · ");
                            Some((String::new(), title_case(&name), tail))
                        })
                        .collect()
                })
                .unwrap_or_default()
        };
        if lines.is_empty() && !self.look.design {
            return el();
        }
        self.list(label, lines, "—")
    }

    fn cost(&self, bind: &str) -> El {
        let size = (self.h * 0.5).clamp(7.0, 11.0 * self.scale().max(0.8));
        let value = if self.sample() {
            "Brawn 1".to_string()
        } else {
            self.string(bind)
        };
        if value.is_empty() {
            return el();
        }
        text(value)
            .font(ui(self.k, size, 650.0))
            .color(gilt())
            .truncate()
            .w_full()
    }

    fn body(&self, bind: &str) -> El {
        let size = (9.5 * self.scale()).clamp(7.5, 13.0);
        let value = if self.sample() {
            placeholder(bind).to_string()
        } else {
            ["notes", "text", "journal"]
                .into_iter()
                .fold(self.string(bind), |value, alt| {
                    value.max_or(self.string(alt))
                })
        };
        text(value)
            .font(TextStyle {
                family: Family::Named("IM FELL English"),
                weight: 400.0,
                ..ui(self.k, size, 420.0)
            })
            .color(shell::ink())
            .align(Align::Start)
            .max_lines(self.fit_lines(size))
            .w_full()
            .min_w(0.0)
    }
}

trait OrElse {
    fn max_or(self, other: String) -> String;
}

impl OrElse for String {
    fn max_or(self, other: String) -> String {
        if self.is_empty() { other } else { self }
    }
}

fn plain(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Number(n) => n.to_string(),
        Value::Bool(flag) => if *flag { "yes" } else { "no" }.into(),
        Value::Object(map) => map
            .iter()
            .map(|(k, v)| format!("{k} {}", plain(v)))
            .collect::<Vec<_>>()
            .join(" · "),
        Value::Array(rows) => rows.iter().map(plain).collect::<Vec<_>>().join(", "),
        Value::Null => String::new(),
    }
}

fn title_case(raw: &str) -> String {
    let mut chars = raw.chars();
    match chars.next() {
        Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
        None => String::new(),
    }
}

pub fn monogram(name: &str) -> String {
    let letters: String = name
        .split_whitespace()
        .filter(|word| !matches!(word.to_lowercase().as_str(), "the" | "of" | "a"))
        .filter_map(|word| word.chars().find(|c| c.is_alphanumeric()))
        .take(2)
        .collect();
    if letters.is_empty() {
        "·".into()
    } else {
        letters.to_uppercase()
    }
}

fn placeholder(bind: &str) -> &'static str {
    match bind {
        "kind" | "type" | "tags" => "Kind",
        "tier" => "Tier",
        "text" | "notes" | "personality" | "hint" | "effect" | "summary" | "journal" => {
            "Body copy for this card: what it is, how it plays, what the table should know."
        }
        "resist" => "cut 1",
        "vuln" => "fire 1",
        "hp" => "12",
        "ac" => "14",
        "damage" => "1d6",
        "to_hit" => "+3",
        "force_ability" => "Brawn",
        _ => "—",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn face_from_prefers_the_ruleset_layout() {
        let system = serde_json::json!({"kit": {"faces": {"enemies": {
            "id": "enemies", "kind": "enemies", "label": "Foe", "w": 200, "h": 300,
            "slots": [{"id": "title", "label": "Title", "bind": "name", "x": 0.1, "y": 0.1, "w": 0.8, "h": 0.1}]
        }}}});
        let face = face_from(&system, "enemies");
        assert_eq!(face.label, "Foe");
        assert_eq!(face.slots.len(), 1);
        let fallback = face_from(&serde_json::json!({}), "enemies");
        assert!(
            fallback
                .slots
                .iter()
                .any(|slot| slot.bind == "attack_table")
        );
    }

    #[test]
    fn monogram_skips_articles() {
        assert_eq!(monogram("The Sealed Abomata"), "SA");
        assert_eq!(monogram("Rat Pack"), "RP");
    }
}
