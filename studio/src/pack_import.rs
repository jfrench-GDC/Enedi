//! Pack Import: local folder / PDF → review queue → scenario + kit + assets.

use rune::{El, col, row, text};
use rune_kit::{Button, ButtonVariant, Field, Kit, SegmentedControl, TextInput};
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

const REMAP_ACTIONS: &[&str] = &[
    "asset", "location", "kit", "puzzle", "fact", "pdf", "doc",
];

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

pub fn page(s: &Studio, k: &Kit) -> (El, El, El) {
    let books: Vec<(String, String)> = s
        .books
        .iter()
        .filter(|book| book.runs && !s.book_archived(&book.id))
        .map(|book| (book.id.clone(), book.name.clone()))
        .collect();
    let ruleset_ids: Vec<String> = books.iter().map(|(id, _)| id.clone()).collect();
    let labels: Vec<String> = books
        .iter()
        .map(|(id, name)| {
            if name.trim().is_empty() {
                id.clone()
            } else {
                name.clone()
            }
        })
        .collect();
    let selected = ruleset_ids
        .iter()
        .position(|id| id == &s.pack_ruleset)
        .or(Some(0));
    let label_refs: Vec<&str> = labels.iter().map(|s| s.as_str()).collect();
    let pick_ids = ruleset_ids.clone();

    let mut body = col()
        .w_full()
        .min_w(0.0)
        .padding(24.0)
        .pl(shell::PAGE_INSET)
        .gap(14.0)
        .child(shell::kicker(k, "Pack Import"))
        .child(shell::prose(
            k,
            "Point at a local pack folder or a single PDF. Scan builds a review queue from folder heuristics; Commit writes the scenario, assets, and kit.",
        ));

    body = body.child(
        Field::new()
            .label("Pack folder or PDF")
            .control(
                TextInput::new(&s.pack_source)
                    .label("Pack folder or PDF")
                    .placeholder("/path/to/pack   or   /path/to/adventure.pdf")
                    .spellcheck(false)
                    .width(None)
                    .on_edit(|s: &mut Studio| &mut s.pack_source)
                    .build(k),
            )
            .build(k)
            .key("pack-source"),
    );

    if !label_refs.is_empty() {
        body = body.child(
            SegmentedControl::new(&label_refs, selected)
                .label("Ruleset")
                .width(None)
                .on_pick(move |s: &mut Studio, i, _| {
                    if let Some(id) = pick_ids.get(i) {
                        s.pack_ruleset = id.clone();
                    }
                })
                .build(k)
                .key("pack-ruleset"),
        );
    }

    body = body.child(
        row()
            .gap(8.0)
            .child(
                Button::new("Scan")
                    .variant(ButtonVariant::Submit)
                    .on_press(|s: &mut Studio| s.scan_pack())
                    .build(k)
                    .key("pack-scan"),
            )
            .child(
                Button::new("Commit")
                    .variant(ButtonVariant::Submit)
                    .on_press(|s: &mut Studio| s.commit_pack())
                    .build(k)
                    .key("pack-commit"),
            ),
    );

    if let Some(session) = s.pack_session.as_ref() {
        body = body.child(shell::kicker(
            k,
            &format!(
                "Queue · {} · {} rows · {} ops{}",
                session.session,
                session.rows.len(),
                session.ops_count,
                if session.validation_ok {
                    ""
                } else {
                    " · needs fix"
                }
            ),
        ));
        if !session.title.is_empty() {
            body = body.child(shell::prose(k, &format!("Proposed title: {}", session.title)));
        }
        for issue in session
            .validation_issues
            .iter()
            .chain(session.ai_issues.iter())
            .take(6)
        {
            body = body.child(shell::prose(k, issue));
        }

        let mut table = col().w_full().gap(8.0).min_w(0.0);
        for (index, row_data) in session.rows.iter().enumerate() {
            let row_id = row_data.id.clone();
            let accept_id = row_id.clone();
            let skip_id = row_id.clone();
            let remap_id = row_id.clone();
            let selected = row_data.selected;
            let remapping = s.pack_remap_row.as_deref() == Some(row_data.id.as_str());
            let mut actions = row()
                .gap(8.0)
                .child(
                    Button::new(if selected { "Accept" } else { "Accept?" })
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
                    Button::new(if remapping { "Done" } else { "Remap" })
                        .variant(ButtonVariant::Outline)
                        .on_press(move |s: &mut Studio| s.toggle_pack_row_remap(&remap_id))
                        .build(k)
                        .key(format!("pack-remap-{index}")),
                );

            if remapping {
                let action_idx = REMAP_ACTIONS
                    .iter()
                    .position(|a| *a == row_data.action)
                    .unwrap_or(0);
                let kind_idx = REMAP_KINDS
                    .iter()
                    .position(|a| *a == row_data.kind)
                    .unwrap_or(0);
                let action_row = row_id.clone();
                let kind_row = row_id.clone();
                actions = col()
                    .gap(8.0)
                    .child(actions)
                    .child(
                        SegmentedControl::new(REMAP_ACTIONS, Some(action_idx))
                            .label("Action")
                            .width(None)
                            .on_pick(move |s: &mut Studio, i, _| {
                                if let Some(action) = REMAP_ACTIONS.get(i) {
                                    s.remap_pack_row(&action_row, action, None);
                                }
                            })
                            .build(k)
                            .key(format!("pack-remap-action-{index}")),
                    )
                    .child(
                        SegmentedControl::new(REMAP_KINDS, Some(kind_idx))
                            .label("Kind")
                            .width(None)
                            .on_pick(move |s: &mut Studio, i, _| {
                                if let Some(kind) = REMAP_KINDS.get(i) {
                                    s.remap_pack_row(&kind_row, "", Some(kind));
                                }
                            })
                            .build(k)
                            .key(format!("pack-remap-kind-{index}")),
                    );
            }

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
                            .child(shell::kicker(
                                k,
                                &format!(
                                    "{} · {} · {:.0}% · {}",
                                    row_data.action,
                                    row_data.kind,
                                    row_data.confidence * 100.0,
                                    row_data.source
                                ),
                            ))
                            .child(if row_data.issues.is_empty() {
                                shell::prose(k, &row_data.status)
                            } else {
                                shell::prose(k, &row_data.issues.join("; "))
                            }),
                    )
                    .child(actions),
            );
        }
        body = body.child(table);
    }

    let status = shell::visible_status(s.surface, &s.status);
    if !status.is_empty() {
        body = body.child(
            text(status.to_string())
                .font(k.ty.small)
                .color(shell::status_color(status))
                .wrap()
                .w_full()
                .min_w(0.0)
                .key("pack-status"),
        );
    }

    (
        col().w(0.0),
        shell::scrolling(body),
        col().w(0.0),
    )
}

impl Studio {
    pub fn show_pack_import(&mut self) {
        self.stuff_open = true;
        self.enter_surface(Surface::PackImport);
    }

    pub fn scan_pack(&mut self) {
        let source = self.pack_source.text.trim().to_string();
        if source.is_empty() {
            self.status = "Paste a local pack folder or PDF path.".into();
            return;
        }
        let ruleset = if self.pack_ruleset.trim().is_empty() {
            self.books
                .iter()
                .find(|book| book.runs)
                .map(|book| book.id.clone())
                .unwrap_or_else(|| "ember-lite".into())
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
                    self.status = format!("Scanned {count} files into the review queue.");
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
        if let Some(rows) = session.raw_queue.get_mut("rows").and_then(|v| v.as_array_mut()) {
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
            let kind = kind
                .map(str::to_string)
                .unwrap_or_else(|| row.kind.clone());
            (action, kind)
        };
        if let Some(row) = session.rows.iter_mut().find(|row| row.id == row_id) {
            row.action = next_action.clone();
            row.kind = next_kind.clone();
            row.selected = true;
            row.status = "remapped".into();
        }
        if let Some(rows) = session.raw_queue.get_mut("rows").and_then(|v| v.as_array_mut()) {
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
            self.status = "Scan a pack before committing.".into();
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
                        .unwrap_or_else(|| "Commit failed.".into());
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
                    self.status = "Pack committed.".into();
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
                .unwrap_or("Scan failed.")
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

/// Parse a Drive folder id from a pasted URL or bare id (Rust mirror of Python).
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
}
