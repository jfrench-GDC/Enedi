//! The GM's own controls at a live table.

use super::*;

impl Studio {
    /// One GM power on the live table (`/api/gm/act`). The reply refreshes state and world.
    pub fn gm_act(&mut self, body: serde_json::Value) {
        self.desk_act("/api/gm/act", body);
    }

    pub fn gm_pick(&mut self, kind: &str, id: &str) {
        self.gm.pick = Some((kind.to_string(), id.to_string()));
        self.gm.amount = TextEdit::new("1");
        self.gm.condition = TextEdit::new("");
        self.inspector.set_open(true);
    }

    pub fn gm_stage(&mut self, stage: &str) {
        self.gm.stage = stage.to_string();
        self.gm.measure = None;
        self.gm.measured = None;
    }

    pub fn gm_toggle_section(&mut self, id: &str) {
        if !self.gm.closed.remove(id) {
            self.gm.closed.insert(id.to_string());
        }
    }

    /// The amount typed in the inspector, at least 1.
    pub fn gm_amount(&self) -> i64 {
        self.gm
            .amount
            .text
            .trim()
            .parse::<i64>()
            .unwrap_or(1)
            .max(1)
    }

    pub fn gm_open_note(&mut self, id: Option<&str>) {
        let found = id.and_then(|id| {
            self.gm_world
                .as_ref()
                .and_then(|world| world.pointer("/desk/notes"))
                .and_then(serde_json::Value::as_array)
                .and_then(|notes| {
                    notes
                        .iter()
                        .find(|note| note.get("id").and_then(serde_json::Value::as_str) == Some(id))
                })
                .cloned()
        });
        let text = |key: &str| {
            found
                .as_ref()
                .and_then(|note| note.get(key))
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
                .to_string()
        };
        self.gm.note = Some(id.unwrap_or("").to_string());
        self.gm.note_title = TextEdit::new(&text("title"));
        self.gm.note_body = TextEdit::new(&text("body"));
        self.gm.stage = "notes".into();
    }

    pub fn gm_save_note(&mut self) {
        let id = self.gm.note.clone().unwrap_or_default();
        let body = serde_json::json!({
            "op": "note_save",
            "id": id,
            "title": self.gm.note_title.text.trim(),
            "body": self.gm.note_body.text,
        });
        self.gm_act(body);
        if id.is_empty() {
            self.gm.note = None;
        }
    }

    pub fn gm_edit_table(&mut self, id: Option<&str>) {
        let found = id.and_then(|id| {
            self.gm_world
                .as_ref()
                .and_then(|world| world.get("tables"))
                .and_then(serde_json::Value::as_array)
                .and_then(|tables| {
                    tables.iter().find(|table| {
                        table.get("id").and_then(serde_json::Value::as_str) == Some(id)
                    })
                })
                .cloned()
        });
        let name = found
            .as_ref()
            .and_then(|t| t.get("name"))
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        let rows: Vec<String> = found
            .as_ref()
            .and_then(|t| t.get("rows"))
            .and_then(serde_json::Value::as_array)
            .map(|rows| {
                rows.iter()
                    .filter_map(serde_json::Value::as_str)
                    .map(str::to_owned)
                    .collect()
            })
            .unwrap_or_default();
        self.gm.table_edit = Some(id.unwrap_or("").to_string());
        self.gm.table_name = TextEdit::new(name);
        self.gm.table_rows = TextEdit::new(&rows.join("\n"));
    }

    pub fn gm_save_table(&mut self) {
        let rows: Vec<String> = self
            .gm
            .table_rows
            .text
            .lines()
            .map(str::trim)
            .filter(|row| !row.is_empty())
            .map(str::to_owned)
            .collect();
        let body = serde_json::json!({
            "op": "table_save",
            "id": self.gm.table_edit.clone().unwrap_or_default(),
            "name": self.gm.table_name.text.trim(),
            "rows": rows,
        });
        self.gm_act(body);
        self.gm.table_edit = None;
    }

    pub fn gm_roll(&mut self, formula: &str) {
        let body = serde_json::json!({
            "op": "roll",
            "formula": formula,
            "label": formula,
            "public": self.gm.public_roll,
        });
        self.gm_act(body);
    }
}
