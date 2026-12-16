//! "Ready to play?": what a ruleset still lacks, read from the ruleset itself. Each line says
//! what is wrong and, where a Design tool fixes it, opens that tool.

use rune::{El, col, text};
use rune_kit::shell::SidebarRow;
use rune_kit::{Button, ButtonVariant, Kit};
use serde_json::Value;

use crate::model::{Book, DesignTool, Studio};
use crate::shell;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Level {
    Ok,
    Warn,
    Fail,
}

#[derive(Clone, Debug)]
pub struct Check {
    pub level: Level,
    pub text: String,
    pub fix: Option<DesignTool>,
}

fn check(level: Level, text: impl Into<String>, fix: Option<DesignTool>) -> Check {
    Check {
        level,
        text: text.into(),
        fix,
    }
}

fn int(row: &Value, key: &str) -> i64 {
    row.get(key).and_then(Value::as_i64).unwrap_or(0)
}

fn text_of<'a>(row: &'a Value, key: &str) -> &'a str {
    row.get(key).and_then(Value::as_str).unwrap_or("")
}

fn plural(n: usize, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

impl Studio {
    /// The ability names this ruleset's dice are spent on (its attributes).
    pub fn design_attrs(&self) -> Vec<String> {
        let from_book: Vec<String> = self
            .open_book_doc()
            .and_then(|book| book.mechanics.get("attributes"))
            .and_then(Value::as_array)
            .map(|rows| {
                rows.iter()
                    .filter_map(|row| row.as_str().map(str::to_owned))
                    .filter(|name| !name.is_empty())
                    .collect()
            })
            .unwrap_or_default();
        if from_book.is_empty() {
            self.forge_attrs()
        } else {
            from_book
        }
    }

    /// Ability names the engine page authored.
    pub fn design_abilities(&self) -> Vec<String> {
        self.open_book_doc()
            .and_then(|book| book.mechanics.get("abilities"))
            .and_then(Value::as_array)
            .map(|rows| {
                rows.iter()
                    .filter_map(|row| row.as_str().map(str::to_owned))
                    .filter(|name| !name.is_empty())
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn ruleset_checks(&self) -> Vec<Check> {
        let Some(book) = self.open_book_doc() else {
            return Vec::new();
        };
        let mut out = Vec::new();
        out.extend(engine_check(book));
        if book.name.trim().is_empty() {
            out.push(check(Level::Fail, "The ruleset has no name.", None));
        }
        if book.credit.designer.trim().is_empty() && book.credit.author.trim().is_empty() {
            out.push(check(
                Level::Warn,
                "No designer or author is credited.",
                None,
            ));
        }
        out.extend(self.kit_checks(book));
        let has_cast = !book.characters.is_empty()
            || book
                .character_library
                .get("shipped")
                .and_then(Value::as_array)
                .is_some_and(|rows| !rows.is_empty());
        if !has_cast {
            out.push(check(
                Level::Warn,
                "No premade characters to start from.",
                None,
            ));
        }
        if out.iter().all(|c| c.level == Level::Ok) {
            out.push(check(Level::Ok, "Nothing is missing.", None));
        }
        out
    }

    fn kit_checks(&self, book: &Book) -> Vec<Check> {
        let mut out = Vec::new();
        let attrs = self.design_attrs();
        let statuses: Vec<String> = self
            .status_choices()
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        let tags: Vec<String> = self
            .damage_tag_choices()
            .into_iter()
            .map(|(id, _)| id)
            .collect();
        let items = book.kit.table("items");

        let foes_bad = book
            .kit
            .table("enemies")
            .values()
            .filter(|row| {
                int(row, "hp") <= 0
                    || text_of(row, "damage").trim().is_empty() && row.get("attack_table").is_none()
            })
            .count();
        if foes_bad > 0 {
            out.push(check(
                Level::Fail,
                format!(
                    "{} no hit points or no damage.",
                    plural(foes_bad, "enemy has", "enemies have")
                ),
                Some(DesignTool::Kit),
            ));
        }

        let mut unknown_attr = 0;
        let mut unknown_status = 0;
        let mut unknown_tag = 0;
        let mut missing_grant = 0;
        let mut effect_status = |effect: &Value, status: &mut usize, grant: &mut usize| {
            let named = text_of(effect, "status");
            if !named.is_empty() && !statuses.iter().any(|have| have == named) {
                *status += 1;
            }
            if let Some(ids) = effect.get("grant").and_then(Value::as_array) {
                *grant += ids
                    .iter()
                    .filter_map(Value::as_str)
                    .filter(|id| !items.contains_key(*id))
                    .count();
            }
        };
        for row in items.values() {
            if let Some(effect) = row.get("effect").filter(|v| v.is_object()) {
                effect_status(effect, &mut unknown_status, &mut missing_grant);
            }
            for ability in row
                .get("abilities")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                let check_row = ability.get("check");
                let who = check_row.map(|c| text_of(c, "ability")).unwrap_or("");
                if !who.is_empty() && !attrs.iter().any(|a| a == who) {
                    unknown_attr += 1;
                }
                let tag = check_row.map(|c| text_of(c, "tag")).unwrap_or("");
                if !tag.is_empty() && !tags.iter().any(|t| t == tag) {
                    unknown_tag += 1;
                }
                for key in ["effect", "partial_effect", "fail_effect"] {
                    if let Some(effect) = ability.get(key).filter(|v| v.is_object()) {
                        effect_status(effect, &mut unknown_status, &mut missing_grant);
                    }
                }
            }
        }
        if unknown_attr > 0 {
            out.push(check(
                Level::Warn,
                format!(
                    "{} on an ability this ruleset does not have.",
                    plural(unknown_attr, "check rolls", "checks roll")
                ),
                Some(DesignTool::Kit),
            ));
        }
        if unknown_status > 0 {
            out.push(check(
                Level::Warn,
                format!(
                    "{} a condition missing from the World list.",
                    plural(unknown_status, "effect names", "effects name")
                ),
                Some(DesignTool::World),
            ));
        }
        if unknown_tag > 0 {
            out.push(check(
                Level::Warn,
                format!(
                    "{} a tag missing from the World list.",
                    plural(unknown_tag, "check uses", "checks use")
                ),
                Some(DesignTool::World),
            ));
        }
        if missing_grant > 0 {
            out.push(check(
                Level::Fail,
                format!(
                    "{} an item the Kit does not have.",
                    plural(missing_grant, "effect grants", "effects grant")
                ),
                Some(DesignTool::Kit),
            ));
        }
        let lockless = book
            .kit
            .table("puzzles")
            .values()
            .filter(|row| {
                let key = text_of(row, "opens_with");
                !key.is_empty() && !items.contains_key(key)
            })
            .count();
        if lockless > 0 {
            out.push(check(
                Level::Fail,
                format!(
                    "{} opened by an item the Kit does not have.",
                    plural(lockless, "puzzle is", "puzzles are")
                ),
                Some(DesignTool::Kit),
            ));
        }
        out
    }
}

fn has_procedures(book: &Book) -> bool {
    book.mechanics
        .get("procedures")
        .and_then(|doc| doc.get("procedures"))
        .and_then(Value::as_array)
        .is_some_and(|rows| !rows.is_empty())
}

fn engine_check(book: &Book) -> Option<Check> {
    Some(match book.runtime_status.as_str() {
        "builtin" | "declarative" | "authored" => check(Level::Ok, "Runs on its own engine.", None),
        "invalid" => check(
            Level::Fail,
            "The engine has errors and cannot start a game.",
            Some(DesignTool::Engine),
        ),
        "" => {
            if has_procedures(book) {
                check(Level::Ok, "Runs from the procedures on this ruleset.", None)
            } else {
                check(
                    Level::Warn,
                    "Add a procedure before this ruleset can start a game.",
                    Some(DesignTool::Engine),
                )
            }
        }
        "book_only" => check(
            Level::Warn,
            "Book only: no engine is set, so it cannot start a game.",
            Some(DesignTool::Engine),
        ),
        _ => check(
            Level::Warn,
            "Reference only: no engine is set, so it cannot start a game.",
            Some(DesignTool::Engine),
        ),
    })
}

/// Where a build step takes you.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Where {
    Tool(DesignTool),
    /// A Table settings tab.
    Tab(&'static str),
    Book,
}

#[derive(Clone, Debug)]
pub struct Step {
    pub go: Where,
    pub title: &'static str,
    pub hint: &'static str,
    pub done: bool,
}

impl Studio {
    /// The order a ruleset is built in, and how far along each part is.
    pub fn build_steps(&self) -> Vec<Step> {
        let Some(book) = self.open_book_doc() else {
            return Vec::new();
        };
        let has_cast = !book.characters.is_empty()
            || book
                .character_library
                .get("shipped")
                .and_then(Value::as_array)
                .is_some_and(|rows| !rows.is_empty());
        let kit_filled = ["items", "cards", "enemies", "npcs", "puzzles", "tokens"]
            .iter()
            .any(|kind| !book.kit.table(kind).is_empty());
        let written =
            book.chapters.iter().flat_map(|c| &c.entries).any(|entry| {
                !entry.locked && entry.kind != "bound" && !entry.text.trim().is_empty()
            });
        vec![
            Step {
                go: Where::Tool(DesignTool::Engine),
                title: "How it rolls",
                hint: "Pick the dice and the numbers. The right side shows the odds they give.",
                done: matches!(
                    book.runtime_status.as_str(),
                    "builtin" | "declarative" | "authored"
                ) || has_procedures(book),
            },
            Step {
                go: Where::Tool(DesignTool::Table),
                title: "The table",
                hint: "Lay out the player and GM screens, and paint the dice.",
                done: !book.screens.rail.is_empty(),
            },
            Step {
                go: Where::Tab("Characters"),
                title: "Characters",
                hint: "Premade characters players can start from.",
                done: has_cast,
            },
            Step {
                go: Where::Tool(DesignTool::World),
                title: "The world",
                hint: "Light, weather, conditions and clocks the scenarios draw on.",
                done: book.world.as_object().is_some_and(|map| !map.is_empty()),
            },
            Step {
                go: Where::Tool(DesignTool::Kit),
                title: "The kit",
                hint: "Items, people, enemies and puzzles to build scenarios from.",
                done: kit_filled,
            },
            Step {
                go: Where::Book,
                title: "The book",
                hint: "Write the rules a player reads at the table.",
                done: written,
            },
        ]
    }

    fn at_step(&self, go: Where) -> bool {
        match go {
            Where::Tool(tool) => {
                self.design_tool() == Some(tool)
                    && !(tool == DesignTool::Table && self.settings_tab_is("Characters"))
            }
            Where::Tab(tab) => {
                self.settings_tab_is(tab)
                    && (self.design_tool() == Some(DesignTool::Table)
                        || (tab == "Characters"
                            && self.design_tool() == Some(DesignTool::Characters)))
            }
            Where::Book => self.design_tool() == Some(DesignTool::Book),
        }
    }

    fn settings_tab_is(&self, tab: &str) -> bool {
        self.drafts
            .get("@screens.settings_tab")
            .is_some_and(|edit| edit.text == tab)
    }

    fn go_step(&mut self, go: Where) {
        match go {
            Where::Tool(tool) => self.show_design(tool),
            Where::Tab(tab) => self.open_bound_editor(tab),
            Where::Book => self.show_rules_book_or_shelf(),
        }
    }
}

/// "Build it": the parts of a ruleset in the order to make them, each a way in.
pub fn guide(s: &Studio, k: &Kit) -> El {
    let steps = s.build_steps();
    if steps.is_empty() {
        return col();
    }
    let next = steps.iter().position(|step| !step.done);
    let mut column = col()
        .key("build-guide")
        .w_full()
        .gap(2.0)
        .pt(12.0)
        .child(shell::kicker(k, "Build it"));
    for (index, step) in steps.iter().enumerate() {
        let go = step.go;
        let mark = if step.done { "✓" } else { " " };
        let on = s.at_step(go);
        column = column.child(
            SidebarRow::new(format!("{mark} {}. {}", index + 1, step.title))
                .selected(on)
                .on_select(move |s: &mut Studio, _| s.go_step(go))
                .build(k)
                .key(format!("build-step-{index}")),
        );
        if on || (Some(index) == next && !steps.iter().any(|row| s.at_step(row.go))) {
            column = column.child(
                text(step.hint)
                    .font(k.ty.small)
                    .color(shell::cream().alpha(0.6))
                    .wrap()
                    .w_full()
                    .min_w(0.0)
                    .px(8.0)
                    .pb(4.0),
            );
        }
    }
    column
}

/// A short list under a Design tool's rail: what is missing, one line each.
pub fn rail(s: &Studio, k: &Kit) -> El {
    let checks = s.ruleset_checks();
    if checks.is_empty() {
        return col();
    }
    let problems = checks.iter().filter(|c| c.level != Level::Ok).count();
    let mut column = col()
        .key("ruleset-checks")
        .w_full()
        .gap(2.0)
        .pt(12.0)
        .child(shell::kicker(
            k,
            if problems == 0 {
                "Ready to play"
            } else {
                "Before it can be played"
            },
        ));
    for (index, item) in checks.iter().enumerate() {
        let mark = match item.level {
            Level::Ok => "✓",
            Level::Warn => "!",
            Level::Fail => "✕",
        };
        let line = format!("{mark}  {}", item.text);
        let mut entry = col()
            .w_full()
            .gap(4.0)
            .padding(8.0)
            .key(format!("check-{index}"))
            .child(
                text(line)
                    .font(k.ty.small)
                    .color(shell::cream().alpha(0.85))
                    .wrap()
                    .w_full()
                    .min_w(0.0),
            );
        if let Some(tool) = item.fix {
            entry = entry.child(
                Button::new(format!("Open {}", tool.label()))
                    .variant(ButtonVariant::Outline)
                    .on_press(move |s: &mut Studio| s.show_design(tool))
                    .build(k)
                    .key(format!("check-fix-{index}")),
            );
        }
        column = column.child(entry);
    }
    column
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Selection;

    fn fork() -> Studio {
        let mut s = Studio::sample();
        s.duplicate_ruleset("dicebound");
        s
    }

    #[test]
    fn a_working_copy_has_no_failures() {
        let s = fork();
        assert!(
            s.ruleset_checks().iter().all(|c| c.level != Level::Fail),
            "{:?}",
            s.ruleset_checks()
        );
    }

    #[test]
    fn broken_references_are_named_and_point_at_the_tool() {
        let mut s = fork();
        s.show_kit();
        s.selection = Selection::KitEntry {
            kind: "items".into(),
            id: "crowbar".into(),
        };
        s.load_fields();
        s.set_kit_effect_field("grant", "no-such-thing");
        s.set_kit_effect_field("status", "Petrified");
        let checks = s.ruleset_checks();
        assert!(checks.iter().any(|c| c.level == Level::Fail
            && c.text.contains("item the Kit does not have")
            && c.fix == Some(DesignTool::Kit)));
        assert!(checks.iter().any(|c| c.level == Level::Warn
            && c.text.contains("World list")
            && c.fix == Some(DesignTool::World)));
        s.world_list_add("statuses", "Petrified");
        assert!(
            !s.ruleset_checks()
                .iter()
                .any(|c| c.text.contains("condition missing"))
        );
    }

    #[test]
    fn a_book_with_no_engine_says_it_cannot_start_a_game() {
        let mut s = fork();
        let id = s.book.clone().unwrap();
        for book in s.books.iter_mut().filter(|b| b.id == id) {
            book.runtime_status = "book_only".into();
        }
        assert!(
            s.ruleset_checks()
                .iter()
                .any(|c| c.fix == Some(DesignTool::Engine))
        );
    }
}
