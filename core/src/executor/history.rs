//! Keeping the counts that a book's rules read, and reading them.
use super::*;
use crate::history;

impl Runner {
    /// An action has come to its end. One that was refused or called off never does.
    pub(super) fn remember_done(&mut self) {
        let windows = history::windows(&self.doc);
        if windows.is_empty() {
            return;
        }
        let action = json_str(&self.top().map["id"]);
        let who = self.acting_seat();
        let mut kept = self.values.remove(&history::key()).unwrap_or(Value::Null);
        let clock = history::clock(&kept);
        let (doc, seating) = (&self.doc, &self.seating);
        history::add(&mut kept["counts"], &windows, (&who, &action), |window| {
            history::stamp(window, doc, seating, clock)
        });
        self.values.insert(history::key(), kept);
    }

    /// A turn is over, which starts some counts again.
    pub(super) fn turn_over(&mut self) {
        if history::windows(&self.doc).is_empty() {
            return;
        }
        let kept = self.values.entry(history::key()).or_insert(Value::Null);
        kept["clock"] = json!(history::clock(kept) + 1);
    }

    pub(super) fn of_history(&self, node: &Value) -> Value {
        let seats = history::whose(node, &self.acting_seat(), &self.seats);
        let kept = self.values.get(&history::key()).unwrap_or(&Value::Null);
        history::read(kept, node, seats.as_deref(), &self.doc, &self.seating)
    }
}
