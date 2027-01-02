//! What a table keeps of the commands it has settled: the receipt that answers a
//! repeated command, the campaign's command log, and what its characters remember.
//!
//! All of them grow with every action, and an action needs only its own entries. They are
//! kept beside the table's state, and saved one row each.

use std::collections::BTreeMap;

use serde_json::{Map, Value};

use crate::moments::{self, Ends};
use crate::remembered::MEMORIES;

const RECEIPTS: &str = "receipts";

/// The rows of one kind, by id. `log:<campaign>` is that campaign's log, and
/// `memory:<campaign>` what its characters saw and heard.
#[derive(Default, Clone, PartialEq)]
pub struct Past(BTreeMap<String, Map<String, Value>>);

/// One row to save: its kind, its command id, and what it says.
pub type Row = (String, String, Value);

fn log_of(campaign: &str) -> String {
    format!("log:{campaign}")
}

fn memory_of(campaign: &str) -> String {
    format!("memory:{campaign}")
}

/// The rows of the moments one campaign can go back to.
pub(crate) fn moments_of(campaign: &str) -> String {
    format!("moment:{campaign}")
}

fn rows_at<'a>(state: &'a mut Value, kind: &str) -> Option<&'a mut Map<String, Value>> {
    if let Some(campaign) = kind.strip_prefix("memory:") {
        let rows = state.get_mut("campaigns")?.get_mut(campaign)?;
        return rows.get_mut(MEMORIES)?.as_object_mut();
    }
    if let Some(campaign) = kind.strip_prefix("moment:") {
        let rows = state.get_mut("campaigns")?.get_mut(campaign)?;
        return rows.get_mut(moments::ROWS)?.as_object_mut();
    }
    let slot = match kind.strip_prefix("log:") {
        None => state.get_mut(kind),
        Some(campaign) => state
            .get_mut("campaigns")
            .and_then(|campaigns| campaigns.get_mut(campaign))
            .and_then(|campaign| campaign.get_mut("session"))
            .and_then(|session| session.get_mut("command_log")),
    };
    slot.and_then(Value::as_object_mut)
}

fn kinds(state: &Value) -> Vec<String> {
    let campaigns = state.get("campaigns").and_then(Value::as_object);
    let logs = campaigns
        .into_iter()
        .flatten()
        .flat_map(|(id, _)| [log_of(id), memory_of(id), moments_of(id)]);
    std::iter::once(RECEIPTS.to_string()).chain(logs).collect()
}

fn number(row: &Value) -> i64 {
    row["seq"].as_i64().unwrap_or(0)
}

impl Past {
    /// Take the settled commands out of a table's state.
    pub fn split(state: &mut Value) -> Self {
        let mut past = Self::default();
        for kind in kinds(state) {
            if let Some(rows) = rows_at(state, &kind).filter(|rows| !rows.is_empty()) {
                past.0.insert(kind, std::mem::take(rows));
            }
        }
        past
    }

    /// Put every settled command back.
    pub fn join(&self, state: &mut Value) {
        for (kind, rows) in &self.0 {
            if let Some(slot) = rows_at(state, kind) {
                *slot = rows.clone();
            }
        }
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }

    pub fn rows(&self) -> impl Iterator<Item = (&str, &str, &Value)> {
        self.0.iter().flat_map(|(kind, rows)| {
            rows.iter()
                .map(|(id, row)| (kind.as_str(), id.as_str(), row))
        })
    }

    /// What the characters of one campaign remember, oldest first.
    pub(crate) fn memories(&self, campaign: &str) -> Vec<&Value> {
        let rows = self.0.get(&memory_of(campaign));
        let mut rows: Vec<&Value> = rows.into_iter().flatten().map(|(_, row)| row).collect();
        rows.sort_by_key(|row| number(row));
        rows
    }

    /// The events of the command that last entered this campaign's log.
    pub(crate) fn last_log_events(&self, campaign: &str) -> Vec<Value> {
        let Some(rows) = self.0.get(&log_of(campaign)) else {
            return Vec::new();
        };
        rows.values()
            .max_by_key(|row| number(row))
            .and_then(|row| row.get("events"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default()
    }

    /// The numbers of the last command and memory of one campaign.
    pub(crate) fn ends(&self, campaign: &str) -> Ends {
        let last = |kind: String| {
            let rows = self.0.get(&kind).into_iter().flatten();
            let last = rows.map(|(_, row)| number(row)).max().unwrap_or(0);
            u64::try_from(last).unwrap_or(0)
        };
        Ends {
            log: last(log_of(campaign)),
            memories: last(memory_of(campaign)),
        }
    }

    pub fn insert(&mut self, (kind, id, row): Row) {
        self.0.entry(kind).or_default().insert(id, row);
    }

    /// What a request about the command `id` can ask for: its own entries, and the
    /// last of each log, which the next one is numbered after. Moments are large, and
    /// only going back to one reads them.
    pub fn about(&self, id: Option<&str>) -> Self {
        let mut out = Self::default();
        let small = |kind: &str| !kind.starts_with("moment:");
        for (kind, rows) in self.0.iter().filter(|(kind, _)| small(kind)) {
            let last = rows
                .iter()
                .filter(|_| kind != RECEIPTS)
                .max_by_key(|(_, row)| number(row));
            let own = id.and_then(|id| rows.get_key_value(id));
            let kept: Map<String, Value> = last
                .into_iter()
                .chain(own)
                .map(|(id, row)| (id.clone(), row.clone()))
                .collect();
            if !kept.is_empty() {
                out.0.insert(kind.clone(), kept);
            }
        }
        out
    }

    /// The rows that `next` adds to this or says differently. Nothing, when `next`
    /// lost a row of `given`: then a campaign started over, and its log with it.
    pub fn news(&self, given: &Self, next: &Self) -> Option<Vec<Row>> {
        let missing = given
            .rows()
            .any(|(kind, id, _)| kind != RECEIPTS && next.get(kind, id).is_none());
        if missing {
            return None;
        }
        let news = next
            .rows()
            .filter(|(kind, id, row)| self.get(kind, id) != Some(*row));
        Some(
            news.map(|(kind, id, row)| (kind.to_string(), id.to_string(), row.clone()))
                .collect(),
        )
    }

    /// `next`, with the receipts that its request was not shown.
    pub fn with_receipts(&self, mut next: Self) -> Self {
        let mut all = self.0.get(RECEIPTS).cloned().unwrap_or_default();
        all.extend(next.0.remove(RECEIPTS).unwrap_or_default());
        if !all.is_empty() {
            next.0.insert(RECEIPTS.to_string(), all);
        }
        next
    }

    fn get(&self, kind: &str, id: &str) -> Option<&Value> {
        self.0.get(kind)?.get(id)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn table() -> Value {
        json!({
            "campaigns": {"dock": {"session": {"command_log": {
                "a": {"seq": 1}, "b": {"seq": 2}, "c": {"seq": 3},
            }}}, "bare": {}},
            "receipts": {"a": {"ok": true}, "c": {"ok": true}},
            "seats": {"ada": "desk"},
        })
    }

    #[test]
    fn a_table_is_the_same_once_its_past_is_put_back() {
        let mut state = table();
        let past = Past::split(&mut state);
        assert_eq!(state["receipts"], json!({}));
        assert_eq!(
            state["campaigns"]["dock"]["session"]["command_log"],
            json!({})
        );
        assert_eq!(past.rows().count(), 5);
        past.join(&mut state);
        assert_eq!(state, table());
    }

    #[test]
    fn a_request_sees_its_own_command_and_the_last_one() {
        let past = Past::split(&mut table());
        let about = past.about(Some("a"));
        let seen: Vec<_> = about.rows().map(|(kind, id, _)| (kind, id)).collect();
        assert_eq!(
            seen,
            [("log:dock", "c"), ("log:dock", "a"), ("receipts", "a")]
        );
        assert_eq!(past.about(None).rows().count(), 1);
    }

    #[test]
    fn only_new_rows_are_news_and_a_lost_log_is_noticed() {
        let past = Past::split(&mut table());
        let given = past.about(Some("d"));
        let mut next = given.clone();
        assert_eq!(past.news(&given, &next), Some(Vec::new()));
        next.insert(("log:dock".into(), "d".into(), json!({"seq": 4})));
        let news = past.news(&given, &next).unwrap();
        assert_eq!(
            news,
            [("log:dock".into(), "d".to_string(), json!({"seq": 4}))]
        );
        assert_eq!(past.news(&given, &Past::default()), None);
        let started_over = past.with_receipts(Past::default());
        assert_eq!(started_over.rows().count(), 2);
    }
}
