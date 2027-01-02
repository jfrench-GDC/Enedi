//! "Ready to play?": what a ruleset still lacks, read from the ruleset itself. Each line says
//! what is wrong and, where a Design tool fixes it, opens that tool.

use rune::{El, col, row, text};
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
            out.push(check(
                Level::Fail,
                "The ruleset has no name.",
                Some(DesignTool::Overview),
            ));
        }
        if book.credit.designer.trim().is_empty() && book.credit.author.trim().is_empty() {
            out.push(check(
                Level::Warn,
                "No designer or author is credited.",
                Some(DesignTool::Table),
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
                "No ready-made characters to start from.",
                Some(DesignTool::Characters),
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
                    "{} an item that does not exist.",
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
                    "{} opened by an item that does not exist.",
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
                check(Level::Ok, "Runs from the actions on this ruleset.", None)
            } else {
                check(
                    Level::Warn,
                    "Add an action before this ruleset can start a game.",
                    Some(DesignTool::Engine),
                )
            }
        }
        _ if has_procedures(book) => {
            check(Level::Ok, "Runs from the actions on this ruleset.", None)
        }
        "book_only" => check(
            Level::Warn,
            "It has no actions yet, so it cannot start a game.",
            Some(DesignTool::Engine),
        ),
        _ => check(
            Level::Warn,
            "It has no actions yet, so it cannot start a game.",
            Some(DesignTool::Engine),
        ),
    })
}

/// How far along one part of a ruleset is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Progress {
    Done,
    /// It works as it stands. The author may still change it.
    Ready,
    Optional,
    Todo,
}

#[derive(Clone, Debug)]
pub struct Step {
    pub tool: DesignTool,
    pub hint: &'static str,
    pub progress: Progress,
    /// What is already there, such as "3 actions".
    pub have: String,
}

impl Studio {
    /// The order a ruleset is built in, and how far along each part is.
    pub fn build_steps(&self) -> Vec<Step> {
        let Some(book) = self.open_book_doc() else {
            return Vec::new();
        };
        let count = |tool| self.design_count(tool).unwrap_or(0);
        let have = |n: usize, one: &str, many: &str| {
            if n == 0 {
                String::new()
            } else {
                plural(n, one, many)
            }
        };
        let actions = count(DesignTool::Engine);
        let runs = actions > 0
            || matches!(
                book.runtime_status.as_str(),
                "builtin" | "declarative" | "authored"
            );
        let cast = count(DesignTool::Characters);
        let objects = count(DesignTool::Kit);
        let world = book.world.as_object().is_some_and(|map| !map.is_empty());
        let done = |is: bool, otherwise: Progress| if is { Progress::Done } else { otherwise };
        let blocked = self
            .ruleset_checks()
            .iter()
            .any(|check| check.level == Level::Fail);
        vec![
            Step {
                tool: DesignTool::Engine,
                hint: "What a player can do, and the dice or cards that decide it.",
                progress: done(runs, Progress::Todo),
                have: have(actions, "action", "actions"),
            },
            Step {
                tool: DesignTool::Characters,
                hint: "What is on a sheet, and ready-made characters to pick from.",
                progress: done(cast > 0, Progress::Todo),
                have: have(cast, "character", "characters"),
            },
            Step {
                tool: DesignTool::Kit,
                hint: "Things a scenario can hand out, draw or fight.",
                progress: done(objects > 0, Progress::Optional),
                have: have(objects, "entry", "entries"),
            },
            Step {
                tool: DesignTool::World,
                hint: "Light, weather, conditions and clocks. Shared defaults work without it.",
                progress: done(world, Progress::Optional),
                have: String::new(),
            },
            Step {
                tool: DesignTool::Table,
                hint: "What players and the GM see while they play. A standard table is set up.",
                progress: done(!book.screens.rail.is_empty(), Progress::Ready),
                have: String::new(),
            },
            Step {
                tool: DesignTool::Book,
                hint: "The rules in words, for a player to read at the table.",
                progress: done(self.rulebook_written(book), Progress::Todo),
                have: String::new(),
            },
            Step {
                tool: DesignTool::Review,
                hint: "What is missing or broken before a game can start.",
                progress: done(runs && !blocked, Progress::Todo),
                have: String::new(),
            },
        ]
    }

    /// The author wrote something in the rulebook. The pages every new one starts with don't count.
    fn rulebook_written(&self, book: &Book) -> bool {
        let given: Vec<&str> = self
            .families
            .iter()
            .filter(|family| family.id == book.family && family.id == "blank")
            .flat_map(|family| &family.chapters)
            .flat_map(|chapter| &chapter.entries)
            .map(|entry| entry.text.trim())
            .collect();
        book.chapters
            .iter()
            .flat_map(|chapter| &chapter.entries)
            .any(|entry| {
                let words = entry.text.trim();
                !entry.locked
                    && entry.kind != "bound"
                    && !words.is_empty()
                    && !given.contains(&words)
            })
    }
}

/// The parts of a ruleset in the order to make them. The first one still to do is marked Next.
pub fn guide(s: &Studio, k: &Kit) -> El {
    let steps = s.build_steps();
    let next = steps
        .iter()
        .position(|step| step.progress == Progress::Todo);
    let mut column = col().key("build-guide").w_full();
    for (index, step) in steps.iter().enumerate() {
        let tool = step.tool;
        let on = Some(index) == next;
        let tag = match step.progress {
            _ if on => "Next",
            _ if !step.have.is_empty() => &step.have,
            Progress::Done => "Done",
            Progress::Ready => "Ready",
            Progress::Optional => "Optional",
            Progress::Todo => "",
        };
        let medal = if step.progress == Progress::Done {
            "✓".to_string()
        } else {
            (index + 1).to_string()
        };
        column = column.child(crate::paper::entry(
            k,
            format!("build-step-{index}"),
            &medal,
            tool.label(),
            step.hint,
            tag,
            on,
            move |studio: &mut Studio| {
                crate::find::remember(studio);
                studio.show_design(tool);
            },
        ));
    }
    column
}

/// What is missing or broken, worst first. A line that a page can settle opens that page.
pub fn list(s: &Studio, k: &Kit) -> El {
    let mut checks = s.ruleset_checks();
    checks.sort_by_key(|check| match check.level {
        Level::Fail => 0,
        Level::Warn => 1,
        Level::Ok => 2,
    });
    let problems = checks.iter().filter(|c| c.level != Level::Ok).count();
    let mut column = col()
        .key("ruleset-checks")
        .w_full()
        .gap(0.0)
        .child(crate::paper::lead(
            k,
            &if problems == 0 {
                "Nothing is missing. This ruleset is ready to play.".to_string()
            } else {
                format!("{} to look at.", plural(problems, "thing", "things"))
            },
        ));
    for (index, item) in checks.iter().enumerate() {
        let (mark, tag) = match item.level {
            Level::Ok => ("✓", ""),
            Level::Warn => ("!", "Worth doing"),
            Level::Fail => ("×", "Must fix"),
        };
        let mut line = row()
            .w_full()
            .gap(14.0)
            .py(12.0)
            .center_y()
            .key(format!("check-{index}"))
            .child(
                text(mark)
                    .font(shell::serif(k, 20.0))
                    .color(if item.level == Level::Fail {
                        shell::brass()
                    } else {
                        crate::paper::ink()
                    })
                    .w(22.0),
            )
            .child(
                text(item.text.clone())
                    .font(shell::sans(k, 16.0))
                    .color(crate::paper::ink())
                    .wrap()
                    .grow(1.0)
                    .min_w(0.0),
            );
        if !tag.is_empty() {
            line = line.child(
                text(tag)
                    .font(shell::sans(k, 14.0))
                    .color(crate::paper::soft())
                    .shrink(),
            );
        }
        if let Some(tool) = item.fix {
            line = line.child(
                Button::new(format!("Open {}", tool.label()))
                    .variant(ButtonVariant::Outline)
                    .on_press(move |s: &mut Studio| {
                        crate::find::remember(s);
                        s.show_design(tool);
                    })
                    .build(k)
                    .key(format!("check-fix-{index}")),
            );
        }
        column = column.child(line).child(crate::paper::hairline());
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

    fn open_mut(s: &mut Studio) -> &mut Book {
        let id = s.book.clone().unwrap();
        s.books.iter_mut().find(|book| book.id == id).unwrap()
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
            && c.text.contains("item that does not exist")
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
            // With actions of its own it would run from those.
            book.mechanics.remove("procedures");
        }
        assert!(
            s.ruleset_checks()
                .iter()
                .any(|c| c.fix == Some(DesignTool::Engine))
        );
    }

    #[test]
    fn a_card_only_kit_fills_items_and_cards() {
        let mut s = fork();
        {
            let book = open_mut(&mut s);
            for kind in ["items", "npcs", "enemies", "puzzles", "tokens"] {
                book.kit.table_mut(kind).clear();
            }
            book.kit.table_mut("cards").clear();
            book.kit.table_mut("cards").insert(
                "omen".into(),
                serde_json::json!({"id": "omen", "name": "Omen"}),
            );
        }
        let step = s
            .build_steps()
            .into_iter()
            .find(|step| step.tool == DesignTool::Kit)
            .unwrap();
        assert_eq!(step.progress, Progress::Done);
        assert_eq!(s.design_count(DesignTool::Kit), Some(1));
        open_mut(&mut s).kit.table_mut("cards").clear();
        let step = s
            .build_steps()
            .into_iter()
            .find(|step| step.tool == DesignTool::Kit)
            .unwrap();
        assert_eq!(step.progress, Progress::Optional);
        assert_eq!(s.design_count(DesignTool::Kit), None);
    }

    #[test]
    fn a_missing_name_and_credit_open_the_pages_that_edit_them() {
        let mut s = fork();
        {
            let book = open_mut(&mut s);
            book.name.clear();
            book.credit.designer.clear();
            book.credit.author.clear();
        }
        let checks = s.ruleset_checks();
        assert!(checks.iter().any(|c| c.level == Level::Fail
            && c.text.contains("no name")
            && c.fix == Some(DesignTool::Overview)));
        assert!(checks.iter().any(|c| c.level == Level::Warn
            && c.text.contains("credited")
            && c.fix == Some(DesignTool::Table)));
    }
}
