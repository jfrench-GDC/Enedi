//! Pack Import: local folder / PDF → review queue → scenario + kit + assets.

use rune::{El, col, row, text};
use rune_kit::{Button, ButtonVariant, Field, Kit, Select, SelectAppearance, TextInput};
use serde_json::Value;

use crate::model::{Studio, Surface};
use crate::shell;

#[derive(Clone, Debug, Default)]
pub struct PackSession {
    pub session: String,
    pub stage: String,
    pub ruleset: String,
    pub title: String,
    pub scenario_id: String,
    pub rows: Vec<PackRow>,
    pub ops_count: usize,
    pub validation_ok: bool,
    pub validation_issues: Vec<String>,
    pub ai_issues: Vec<String>,
    pub raw_queue: Value,
}

#[derive(Clone, Debug, Default)]
pub struct PackRow {
    pub id: String,
    pub source: String,
    pub action: String,
    pub kind: String,
    pub label: String,
    pub confidence: f64,
    pub selected: bool,
    pub status: String,
    pub issues: Vec<String>,
}

const REMAP_ACTIONS: &[&str] = &["asset", "location", "kit", "puzzle", "fact", "pdf", "doc"];

const REMAP_KINDS: &[&str] = &[
    "art",
    "portraits",
    "locations",
    "items",
    "enemies",
    "npcs",
    "spells",
    "species",
    "puzzles",
    "facts",
    "scenario",
    "docs",
    "audio",
];

pub fn page(s: &Studio, k: &Kit, layer: &mut Vec<El>) -> (El, El, El) {
    let books: Vec<(String, String)> = s
        .books
        .iter()
        .filter(|book| book.runs && !s.book_archived(&book.id))
        .map(|book| {
            let label = if book.name.trim().is_empty() {
                book.id.clone()
            } else {
                book.name.clone()
            };
            (book.id.clone(), label)
        })
        .collect();

    let mut body = col()
        .w_full()
        .min_w(0.0)
        .padding(24.0)
        .pl(shell::PAGE_INSET)
        .gap(14.0)
        .child(shell::prose(
            k,
            "Three steps: choose a PDF or a folder, check what was found in it, then create the scenario.",
        ))
        .child(shell::kicker(k, "1 · Choose a file"));

    body = body.child(
        Field::new()
            .label("Folder or PDF")
            .control(
                TextInput::new(&s.pack_source)
                    .placeholder("/Users/you/adventures/outlaws.pdf")
                    .spellcheck(false)
                    .width(None)
                    .on_edit(|s: &mut Studio| &mut s.pack_source)
                    .build(k),
            )
            .build(k)
            .key("pack-source"),
    );
    body = body.child(
        row()
            .gap(8.0)
            .child(
                Button::new("Choose PDF…")
                    .variant(ButtonVariant::Outline)
                    .on_press_tx(|s: &mut Studio, tx| s.choose_pack_source(false, tx))
                    .build(k)
                    .key("pack-choose-pdf"),
            )
            .child(
                Button::new("Choose folder…")
                    .variant(ButtonVariant::Outline)
                    .on_press_tx(|s: &mut Studio, tx| s.choose_pack_source(true, tx))
                    .build(k)
                    .key("pack-choose-folder"),
            ),
    );

    if !books.is_empty() {
        const MENU: &str = "pick-pack-ruleset";
        // The list answers with the name chosen, so two books of one name each show their id.
        let books: Vec<(String, String)> = books
            .iter()
            .map(|(id, label)| {
                let twice = books.iter().filter(|(_, other)| other == label).count() > 1;
                let label = if twice {
                    format!("{label} ({id})")
                } else {
                    label.clone()
                };
                (id.clone(), label)
            })
            .collect();
        let labels: Vec<String> = books.iter().map(|(_, label)| label.clone()).collect();
        let shown = books
            .iter()
            .find(|(id, _)| *id == s.pack_ruleset)
            .map(|(_, label)| label.as_str());
        let choices = books.clone();
        body = body.child(
            col().w_full().max_w(420.0).key("pack-ruleset-picks").child(
                Field::new()
                    .label("Ruleset")
                    .control(
                        Select::new(MENU, &labels)
                            .appearance(SelectAppearance::Field)
                            .fill()
                            .label("Ruleset")
                            .placeholder("Choose a ruleset")
                            .current(shown)
                            .open(s.audio_menu == MENU)
                            .on_toggle(|s: &mut Studio| {
                                if s.audio_menu == MENU {
                                    s.audio_menu.clear();
                                } else {
                                    s.audio_menu = MENU.to_string();
                                }
                            })
                            .on_close(|s: &mut Studio| {
                                if s.audio_menu == MENU {
                                    s.audio_menu.clear();
                                }
                            })
                            .on_choose(move |s: &mut Studio, value: &str, _| {
                                if let Some((id, _)) =
                                    choices.iter().find(|(_, label)| label == value)
                                {
                                    s.pack_ruleset = id.clone();
                                }
                                s.audio_menu.clear();
                            })
                            .build(k, layer),
                    )
                    .build(k),
            ),
        );
    }

    let ready_to_commit = s.pack_session.as_ref().is_some_and(|session| {
        session.validation_ok && session.rows.iter().any(|row| row.selected)
    });
    body = body.child(
        row()
            .gap(8.0)
            .child(
                Button::new("Check the file")
                    .variant(if s.pack_session.is_none() {
                        ButtonVariant::Submit
                    } else {
                        ButtonVariant::Outline
                    })
                    .on_press(|s: &mut Studio| s.scan_pack())
                    .build(k)
                    .key("pack-scan"),
            )
            .child(
                Button::new("Create scenario")
                    .variant(if ready_to_commit {
                        ButtonVariant::Submit
                    } else {
                        ButtonVariant::Outline
                    })
                    .disabled(!ready_to_commit)
                    .help(if s.pack_session.is_none() {
                        "Check the file first"
                    } else {
                        "Keep at least one item and fix any problems"
                    })
                    .on_press(|s: &mut Studio| s.commit_pack())
                    .build(k)
                    .key("pack-commit"),
            ),
    );

    if let Some(session) = s.pack_session.as_ref() {
        let accepted = session.rows.iter().filter(|row| row.selected).count();
        body = body.child(shell::kicker(
            k,
            &format!(
                "2 · Check what was found · {} of {} kept{}",
                accepted,
                session.rows.len(),
                if session.validation_ok {
                    ""
                } else {
                    " · fix the problems first"
                }
            ),
        ));
        if !session.title.is_empty() {
            body = body.child(shell::prose(k, &format!("Title: {}", session.title)));
        }
        // Keep technical harvest notes quiet — only show validation problems.
        for issue in session.validation_issues.iter().take(4) {
            body = body.child(shell::prose(k, issue));
        }

        let mut table = col().w_full().gap(10.0).min_w(0.0);
        for (index, row_data) in session.rows.iter().enumerate() {
            let row_id = row_data.id.clone();
            let accept_id = row_id.clone();
            let skip_id = row_id.clone();
            let remap_id = row_id.clone();
            let selected = row_data.selected;
            let remapping = s.pack_remap_row.as_deref() == Some(row_data.id.as_str());
            let kind_label = human_kind(&row_data.action, &row_data.kind);
            let mut actions = row()
                .gap(8.0)
                .child(
                    Button::new("Keep")
                        .variant(if selected {
                            ButtonVariant::Submit
                        } else {
                            ButtonVariant::Outline
                        })
                        .on_press(move |s: &mut Studio| s.set_pack_row_selected(&accept_id, true))
                        .build(k)
                        .key(format!("pack-accept-{index}")),
                )
                .child(
                    Button::new("Skip")
                        .variant(if selected {
                            ButtonVariant::Outline
                        } else {
                            ButtonVariant::Submit
                        })
                        .on_press(move |s: &mut Studio| s.set_pack_row_selected(&skip_id, false))
                        .build(k)
                        .key(format!("pack-skip-{index}")),
                )
                .child(
                    Button::new(if remapping { "Done" } else { "Change" })
                        .variant(ButtonVariant::Outline)
                        .on_press(move |s: &mut Studio| s.toggle_pack_row_remap(&remap_id))
                        .build(k)
                        .key(format!("pack-remap-{index}")),
                );

            if remapping {
                let action_row = row_id.clone();
                let kind_row = row_id.clone();
                let mut action_picks = row().gap(6.0).w_full().min_w(0.0);
                for (ai, action) in REMAP_ACTIONS.iter().enumerate() {
                    let on = row_data.action == *action;
                    let pick = (*action).to_string();
                    let target = action_row.clone();
                    action_picks = action_picks.child(
                        Button::new(human_action(action))
                            .variant(if on {
                                ButtonVariant::Submit
                            } else {
                                ButtonVariant::Outline
                            })
                            .on_press(move |s: &mut Studio| {
                                s.remap_pack_row(&target, &pick, None);
                            })
                            .build(k)
                            .key(format!("pack-remap-action-{index}-{ai}")),
                    );
                }
                let mut kind_picks = row().gap(6.0).w_full().min_w(0.0);
                for (ki, kind) in REMAP_KINDS.iter().enumerate() {
                    let on = row_data.kind == *kind;
                    let pick = (*kind).to_string();
                    let target = kind_row.clone();
                    kind_picks = kind_picks.child(
                        Button::new(human_kind_only(kind))
                            .variant(if on {
                                ButtonVariant::Submit
                            } else {
                                ButtonVariant::Outline
                            })
                            .on_press(move |s: &mut Studio| {
                                s.remap_pack_row(&target, "", Some(&pick));
                            })
                            .build(k)
                            .key(format!("pack-remap-kind-{index}-{ki}")),
                    );
                }
                actions = col()
                    .gap(8.0)
                    .child(actions)
                    .child(shell::kicker(k, "Type"))
                    .child(action_picks)
                    .child(shell::kicker(k, "Shelf"))
                    .child(kind_picks);
            }

            let detail = if row_data.issues.is_empty() {
                kind_label
            } else {
                format!("{kind_label} · {}", row_data.issues.join("; "))
            };

            table = table.child(
                row()
                    .w_full()
                    .gap(10.0)
                    .items_center()
                    .min_w(0.0)
                    .key(format!("pack-row-{index}"))
                    .child(
                        col()
                            .grow(1.0)
                            .min_w(0.0)
                            .gap(2.0)
                            .child(shell::stack_title(k, &row_data.label))
                            .child(shell::prose(k, &detail)),
                    )
                    .child(actions),
            );
        }
        body = body.child(table);
    }

    let status = s.page_status();
    if !status.is_empty() {
        body = body.child(
            text(status.to_string())
                .font(k.ty.small)
                .color(shell::status_color(k, status))
                .wrap()
                .w_full()
                .min_w(0.0)
                .key("pack-status"),
        );
    }

    (col().w(0.0), shell::scrolling(body), col().w(0.0))
}

fn human_action(action: &str) -> String {
    match action {
        "asset" => "Art".into(),
        "location" => "Place".into(),
        "kit" => "Kit".into(),
        "puzzle" => "Puzzle".into(),
        "fact" => "Handout".into(),
        "pdf" => "PDF".into(),
        "doc" => "Doc".into(),
        other => other.to_string(),
    }
}

fn human_kind_only(kind: &str) -> String {
    match kind {
        "art" => "Art".into(),
        "portraits" => "Portrait".into(),
        "locations" => "Map".into(),
        "items" => "Item".into(),
        "enemies" => "Enemy".into(),
        "npcs" => "NPC".into(),
        "spells" => "Spell".into(),
        "species" => "Species".into(),
        "puzzles" => "Puzzle".into(),
        "facts" => "Fact".into(),
        "scenario" => "Scenario".into(),
        "docs" => "Doc".into(),
        "audio" => "Audio".into(),
        other => other.to_string(),
    }
}

fn human_kind(action: &str, kind: &str) -> String {
    match (action, kind) {
        ("location", _) => "Place".into(),
        ("pdf", _) => "Adventure PDF".into(),
        ("fact", _) => "Handout".into(),
        ("asset", "portraits") => "Portrait".into(),
        ("asset", _) => "Art".into(),
        ("kit", "enemies") => "Enemy".into(),
        ("kit", "items") => "Item".into(),
        ("kit", "npcs") => "NPC".into(),
        ("puzzle", _) => "Puzzle".into(),
        ("doc", _) => "Document".into(),
        _ => format!("{} · {}", human_action(action), human_kind_only(kind)),
    }
}

impl Studio {
    pub fn show_pack_import(&mut self) {
        self.enter_surface(Surface::PackImport);
    }

    pub fn choose_pack_source(&mut self, folder: bool, tx: &mut rune::Tx) {
        let options = rune::FileDialogOptions {
            title: if folder {
                "Choose an adventure folder"
            } else {
                "Choose an adventure PDF"
            }
            .into(),
            ..Default::default()
        };
        let answer = |s: &mut Studio, result: rune::FileDialogResult, _: &mut rune::Tx| {
            if let Ok(Some(path)) = result {
                s.pack_source = rune::TextEdit::new(path.to_string_lossy().into_owned());
                s.pack_session = None;
            }
        };
        if folder {
            tx.open_folder(options, answer);
        } else {
            tx.open_file(
                options.filter("PDF or scenario", &["pdf", "yaml", "yml", "json"]),
                answer,
            );
        }
    }

    pub fn scan_pack(&mut self) {
        let source = self.pack_source.text.trim().to_string();
        if source.is_empty() {
            self.status = "Paste a folder or PDF path first.".into();
            return;
        }
        if crate::scenario_exchange::is_scenario_file(&source) {
            self.import_scenario_file(&source);
            return;
        }
        let ruleset = if self.pack_ruleset.trim().is_empty() {
            crate::model::default_pack_ruleset(&self.books)
        } else {
            self.pack_ruleset.clone()
        };
        let token = self.account.google_drive_token.trim().to_string();
        let provider = match self.account.home {
            crate::account::ModelHome::Offline => "scripted",
            crate::account::ModelHome::Api => "openai",
            crate::account::ModelHome::Local => {
                if self.account.decider.trim().is_empty() {
                    "ollama"
                } else {
                    "routed"
                }
            }
        };
        let model = match self.account.home {
            crate::account::ModelHome::Api => self.account.api_model.trim().to_string(),
            _ => self.account.narrator.trim().to_string(),
        };
        let decider = self.account.decider.trim().to_string();
        let ollama_url = self.account.ollama_url.trim().to_string();
        let lower = source.to_ascii_lowercase();
        let looks_local = source.starts_with('/')
            || source.starts_with('.')
            || source.starts_with('~')
            || lower.ends_with(".pdf")
            || lower.ends_with(".zip")
            || std::path::Path::new(&source).exists();
        let mut payload = serde_json::json!({
            "ruleset": ruleset,
            "provider": provider,
            "token": token,
            "model": model,
            "decider": decider,
            "ollama_url": ollama_url,
            "download": true,
        });
        if looks_local {
            payload["local_path"] = serde_json::Value::String(source);
        } else {
            payload["folder"] = serde_json::Value::String(source);
        }
        match crate::catalog::pack_scan(&payload) {
            Ok(result) => match PackSession::from_scan(&result) {
                Ok(session) => {
                    let count = session.rows.len();
                    self.status = format!("Found {count} items to review.");
                    self.pack_remap_row = None;
                    self.pack_session = Some(session);
                }
                Err(err) => {
                    self.status = err;
                    self.pack_session = None;
                }
            },
            Err(err) => {
                self.status = err;
                self.pack_session = None;
            }
        }
    }

    pub fn set_pack_row_selected(&mut self, row_id: &str, selected: bool) {
        let Some(session) = self.pack_session.as_mut() else {
            return;
        };
        if let Some(row) = session.rows.iter_mut().find(|row| row.id == row_id) {
            row.selected = selected;
        }
        if let Some(rows) = session
            .raw_queue
            .get_mut("rows")
            .and_then(|v| v.as_array_mut())
        {
            for row in rows {
                if row.get("id").and_then(|v| v.as_str()) == Some(row_id) {
                    if let Some(obj) = row.as_object_mut() {
                        obj.insert("selected".into(), Value::Bool(selected));
                    }
                }
            }
        }
        self.persist_pack_queue(false);
    }

    pub fn toggle_pack_row_remap(&mut self, row_id: &str) {
        if self.pack_remap_row.as_deref() == Some(row_id) {
            self.pack_remap_row = None;
        } else {
            self.pack_remap_row = Some(row_id.to_string());
        }
    }

    pub fn remap_pack_row(&mut self, row_id: &str, action: &str, kind: Option<&str>) {
        let Some(session) = self.pack_session.as_mut() else {
            return;
        };
        let (next_action, next_kind) = {
            let Some(row) = session.rows.iter().find(|row| row.id == row_id) else {
                return;
            };
            let action = if action.is_empty() {
                row.action.clone()
            } else {
                action.to_string()
            };
            let kind = kind.map(str::to_string).unwrap_or_else(|| row.kind.clone());
            (action, kind)
        };
        if let Some(row) = session.rows.iter_mut().find(|row| row.id == row_id) {
            row.action = next_action.clone();
            row.kind = next_kind.clone();
            row.selected = true;
            row.status = "remapped".into();
        }
        if let Some(rows) = session
            .raw_queue
            .get_mut("rows")
            .and_then(|v| v.as_array_mut())
        {
            for row in rows {
                if row.get("id").and_then(|v| v.as_str()) == Some(row_id) {
                    if let Some(obj) = row.as_object_mut() {
                        obj.insert("action".into(), Value::String(next_action.clone()));
                        obj.insert("kind".into(), Value::String(next_kind.clone()));
                        obj.insert("selected".into(), Value::Bool(true));
                        obj.insert("status".into(), Value::String("remapped".into()));
                    }
                }
            }
        }
        self.persist_pack_queue(true);
    }

    fn persist_pack_queue(&mut self, rebuild_ops: bool) {
        let Some(session) = self.pack_session.as_ref() else {
            return;
        };
        if cfg!(test) {
            return;
        }
        let payload = serde_json::json!({
            "session": session.session,
            "queue": session.raw_queue,
            "rebuild_ops": rebuild_ops,
        });
        match crate::catalog::pack_save_queue(&payload) {
            Ok(result) => {
                if rebuild_ops {
                    if let Ok(updated) = PackSession::from_scan(&serde_json::json!({
                        "ok": true,
                        "session": session.session,
                        "stage": session.stage,
                        "queue": result.get("queue").cloned().unwrap_or(session.raw_queue.clone()),
                    })) {
                        self.pack_session = Some(updated);
                    }
                }
            }
            Err(err) => self.status = err,
        }
    }

    pub fn commit_pack(&mut self) {
        let Some(session) = self.pack_session.clone() else {
            self.status = "Check the file first, then create the scenario.".into();
            return;
        };
        let payload = serde_json::json!({
            "session": session.session,
            "queue": session.raw_queue,
        });
        match crate::catalog::pack_commit(&payload) {
            Ok(result) => {
                if result.get("ok").and_then(|v| v.as_bool()) != Some(true) {
                    let issues = result
                        .get("issues")
                        .and_then(|v| v.as_array())
                        .map(|rows| {
                            rows.iter()
                                .filter_map(|v| v.as_str())
                                .collect::<Vec<_>>()
                                .join("; ")
                        })
                        .unwrap_or_else(|| "The scenario could not be created.".into());
                    self.status = issues;
                    return;
                }
                self.scenarios = crate::catalog::scenarios();
                let (families, books, kernel_catalog) = crate::catalog::rules();
                self.families = families;
                self.books = books;
                self.kernel_catalog = kernel_catalog;
                let id = result
                    .get("scenario_id")
                    .and_then(|v| v.as_str())
                    .unwrap_or("")
                    .to_string();
                let assets = result
                    .get("assets")
                    .and_then(|v| v.as_array())
                    .map(|a| a.len())
                    .unwrap_or(0);
                let kit_ok = result
                    .get("kit")
                    .and_then(|v| v.get("ok"))
                    .and_then(|v| v.as_bool())
                    .unwrap_or(true);
                let accepted = session.rows.iter().filter(|r| r.selected).count();
                self.show_flash(format!(
                    "Imported {id}: {accepted} accepted, {assets} assets{}.",
                    if kit_ok { "" } else { ", kit needs review" }
                ));
                self.pack_session = None;
                self.pack_remap_row = None;
                if !id.is_empty() {
                    self.open_scenario_board(&id);
                } else {
                    self.status = "Scenario created.".into();
                }
                let warnings: Vec<&str> = result["warnings"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .filter_map(|row| row.as_str())
                    .collect();
                if !warnings.is_empty() {
                    self.status = warnings.join(" ");
                }
            }
            Err(err) => self.status = err,
        }
    }
}

impl PackSession {
    pub fn from_scan(result: &Value) -> Result<Self, String> {
        if result.get("ok").and_then(|v| v.as_bool()) == Some(false) {
            return Err(result
                .get("error")
                .and_then(|v| v.as_str())
                .unwrap_or("The file could not be read.")
                .to_string());
        }
        let queue = result.get("queue").cloned().unwrap_or(Value::Null);
        let rows = queue
            .get("rows")
            .and_then(|v| v.as_array())
            .map(|rows| {
                rows.iter()
                    .map(|row| PackRow {
                        id: str_field(row, "id"),
                        source: str_field(row, "source"),
                        action: str_field(row, "action"),
                        kind: str_field(row, "kind"),
                        label: str_field(row, "label"),
                        confidence: row
                            .get("confidence")
                            .and_then(|v| v.as_f64())
                            .unwrap_or(0.0),
                        selected: row
                            .get("selected")
                            .and_then(|v| v.as_bool())
                            .unwrap_or(false),
                        status: str_field(row, "status"),
                        issues: row
                            .get("issues")
                            .and_then(|v| v.as_array())
                            .map(|items| {
                                items
                                    .iter()
                                    .filter_map(|v| v.as_str().map(str::to_string))
                                    .collect()
                            })
                            .unwrap_or_default(),
                    })
                    .collect()
            })
            .unwrap_or_default();
        Ok(Self {
            session: result
                .get("session")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string(),
            stage: result
                .get("stage")
                .and_then(|v| v.as_str())
                .unwrap_or_default()
                .to_string(),
            ruleset: str_field(&queue, "ruleset"),
            title: str_field(&queue, "title"),
            scenario_id: str_field(&queue, "scenario_id"),
            ops_count: queue
                .get("ops")
                .and_then(|v| v.as_array())
                .map(|a| a.len())
                .unwrap_or(0),
            validation_ok: queue
                .get("validation_ok")
                .and_then(|v| v.as_bool())
                .unwrap_or(true),
            validation_issues: queue
                .get("validation_issues")
                .and_then(|v| v.as_array())
                .map(|items| {
                    items
                        .iter()
                        .filter_map(|v| v.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default(),
            ai_issues: queue
                .get("ai_issues")
                .and_then(|v| v.as_array())
                .map(|items| {
                    items
                        .iter()
                        .filter_map(|v| v.as_str().map(str::to_string))
                        .collect()
                })
                .unwrap_or_default(),
            rows,
            raw_queue: queue,
        })
    }
}

fn str_field(value: &Value, key: &str) -> String {
    value
        .get(key)
        .and_then(|v| v.as_str())
        .unwrap_or_default()
        .to_string()
}

/// Parse a Drive folder id from a pasted URL or bare id.
pub fn parse_folder_id(raw: &str) -> Result<String, String> {
    let text = raw.trim();
    if text.is_empty() {
        return Err("Paste a Google Drive folder link or id.".into());
    }
    if let Some(idx) = text.find("/folders/") {
        let rest = &text[idx + "/folders/".len()..];
        let id: String = rest
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '_' || *c == '-')
            .collect();
        if id.len() >= 10 {
            return Ok(id);
        }
    }
    if let Some(q) = text.split('?').nth(1) {
        for pair in q.split('&') {
            if let Some((k, v)) = pair.split_once('=') {
                if k == "id" && v.len() >= 10 {
                    return Ok(v.to_string());
                }
            }
        }
    }
    if text.len() >= 10
        && !text.contains("://")
        && !text.contains('/')
        && text
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
    {
        return Ok(text.to_string());
    }
    Err("Could not read a Drive folder id from that link.".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_drive_folder_urls() {
        assert_eq!(
            parse_folder_id(
                "https://drive.google.com/drive/folders/1MyAVOpmtQsTEZbhckQKcOIjuOMUg2SzV"
            )
            .unwrap(),
            "1MyAVOpmtQsTEZbhckQKcOIjuOMUg2SzV"
        );
        assert_eq!(
            parse_folder_id("1MyAVOpmtQsTEZbhckQKcOIjuOMUg2SzV").unwrap(),
            "1MyAVOpmtQsTEZbhckQKcOIjuOMUg2SzV"
        );
        assert!(parse_folder_id("").is_err());
        assert!(parse_folder_id("https://example.com/x").is_err());
    }

    #[test]
    fn queue_accept_skip_toggles_selection() {
        let mut s = Studio::sample();
        s.pack_session = Some(PackSession {
            session: "test".into(),
            rows: vec![PackRow {
                id: "row-1".into(),
                selected: true,
                ..PackRow::default()
            }],
            raw_queue: serde_json::json!({
                "session": "test",
                "rows": [{"id": "row-1", "selected": true}],
            }),
            ..PackSession::default()
        });
        s.set_pack_row_selected("row-1", false);
        assert!(!s.pack_session.as_ref().unwrap().rows[0].selected);
        assert_eq!(
            s.pack_session.as_ref().unwrap().raw_queue["rows"][0]["selected"],
            false
        );
    }

    #[test]
    fn remap_updates_action_and_kind() {
        let mut s = Studio::sample();
        s.pack_session = Some(PackSession {
            session: "test".into(),
            rows: vec![PackRow {
                id: "row-1".into(),
                action: "asset".into(),
                kind: "art".into(),
                selected: true,
                ..PackRow::default()
            }],
            raw_queue: serde_json::json!({
                "session": "test",
                "rows": [{"id": "row-1", "action": "asset", "kind": "art", "selected": true}],
            }),
            ..PackSession::default()
        });
        s.remap_pack_row("row-1", "location", Some("locations"));
        let row = &s.pack_session.as_ref().unwrap().rows[0];
        assert_eq!(row.action, "location");
        assert_eq!(row.kind, "locations");
        assert_eq!(row.status, "remapped");
    }

    #[test]
    fn create_scenario_reloads_on_shelf() {
        let id = format!("pack-create-{}", std::process::id());
        let scene = crate::catalog::create_scenario(&id, "Pack Create Smoke", "ember-lite")
            .expect("create_scenario");
        assert_eq!(scene.id, id);
        assert!(!scene.file.is_empty());
        assert!(!scene.starting.is_empty());
        let path = crate::hold::scenarios_dir().join(&scene.file);
        let _ = std::fs::remove_file(&path);
        let art = path.with_extension("").with_file_name(format!("{id}.art"));
        let _ = std::fs::remove_dir_all(art);
    }

    #[test]
    fn local_pack_scan_and_commit_reload_on_the_shelf() {
        let root = std::env::temp_dir().join(format!("enedi-studio-pack-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("Maps")).unwrap();
        std::fs::write(root.join("Maps").join("keep.png"), b"\x89PNG\r\n\x1a\n").unwrap();
        std::fs::write(root.join("brief.txt"), "Lantern Ferry").unwrap();
        let scanned = crate::catalog::pack_scan(&serde_json::json!({
            "local_path": root,
            "ruleset": "ember-lite",
            "provider": "scripted",
        }))
        .expect("pack_scan");
        assert_eq!(scanned["ok"], true, "{scanned}");
        let ruleset = crate::hold::rulesets_dir().join("ember-lite.json");
        let before = std::fs::read(&ruleset).ok();
        let committed = crate::catalog::pack_commit(&serde_json::json!({
            "session": scanned["session"],
            "queue": scanned["queue"],
        }))
        .expect("pack_commit");
        if let Some(bytes) = before {
            let _ = std::fs::write(&ruleset, bytes);
        }
        assert_eq!(committed["ok"], true, "{committed}");
        let file = committed["file"].as_str().unwrap_or("");
        let path = crate::hold::scenarios_dir().join(file);
        let scene = crate::catalog::read_scenario(&path).expect("reload committed scenario");
        assert!(!scene.starting.is_empty());
        let stem = path.file_stem().unwrap().to_string_lossy();
        let _ = std::fs::remove_file(&path);
        let _ = std::fs::remove_dir_all(crate::hold::scenarios_dir().join(format!("{stem}.art")));
        let _ =
            std::fs::remove_dir_all(crate::hold::scenarios_dir().join(format!("{stem}.locations")));
        let _ = std::fs::remove_dir_all(&root);
    }
}
