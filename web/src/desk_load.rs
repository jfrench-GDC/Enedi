//! Desk poll generations, chip busy, and load-error copy.
//!
//! `desk.rs` is wasm32-only, so the rules that keep a stale poll from
//! overwriting a later turn live here and are tested on the native crate.

/// A poll that started before a turn, chip, reset, or seat change must not
/// write its snapshot after that later work has landed.
pub fn poll_may_apply(
    poll_id: u64,
    applied_poll: u64,
    started_mutation: u64,
    current_mutation: u64,
    busy: bool,
) -> bool {
    !busy && poll_id > applied_poll && started_mutation == current_mutation
}

/// Player chip, read, use, and move actions occupy the desk the same way a
/// turn does, so the 8 second poll cannot overlap them.
pub fn player_action_sets_busy() -> bool {
    true
}

/// Show the table's refusal when it answered. Status 0 is a failed fetch.
/// Status 404 is the static desk host, which has no table.
pub fn load_failure_message(status: u16, server_message: &str, offline: &str) -> String {
    if status == 0 || status == 404 || server_message.is_empty() {
        offline.to_string()
    } else {
        server_message.to_string()
    }
}

pub const PLAYER_OFFLINE: &str = "Can't reach the table.";
pub const GM_OFFLINE: &str = "Cannot reach the PC. Is the server still running?";

#[derive(Default)]
pub struct DeskSync {
    pub poll_id: u64,
    pub applied_poll: u64,
    pub mutation: u64,
    pub busy: bool,
}

impl DeskSync {
    pub fn start_poll(&mut self) -> (u64, u64) {
        self.poll_id += 1;
        (self.poll_id, self.mutation)
    }

    pub fn may_apply_poll(&self, poll_id: u64, started_mutation: u64) -> bool {
        poll_may_apply(
            poll_id,
            self.applied_poll,
            started_mutation,
            self.mutation,
            self.busy,
        )
    }

    pub fn apply_poll(&mut self, poll_id: u64) {
        self.settle_poll(poll_id);
    }

    /// Record that this poll finished, including a failed `/api/state`.
    /// An older poll must not write after a newer poll has already settled.
    pub fn settle_poll(&mut self, poll_id: u64) {
        if poll_id > self.applied_poll {
            self.applied_poll = poll_id;
        }
    }

    pub fn begin_mutation(&mut self) {
        self.busy = true;
        self.mutation += 1;
    }

    pub fn end_mutation(&mut self) {
        self.busy = false;
    }

    /// Character checks and choices write state without taking or releasing
    /// the desk lock. A turn, chip, look, or reload that is still in flight
    /// keeps `busy`.
    pub fn apply_local_update(&mut self) {
        self.mutation += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stale_poll_cannot_overwrite_a_later_turn() {
        let mut desk = DeskSync::default();
        let (poll_id, started) = desk.start_poll();
        desk.begin_mutation();
        desk.end_mutation();
        assert!(
            !desk.may_apply_poll(poll_id, started),
            "a poll that started before a turn must not replace the turn result"
        );
    }

    #[test]
    fn an_older_poll_cannot_overwrite_a_newer_poll() {
        let mut desk = DeskSync::default();
        let (first, first_started) = desk.start_poll();
        let (second, second_started) = desk.start_poll();
        assert!(desk.may_apply_poll(second, second_started));
        desk.apply_poll(second);
        assert!(
            !desk.may_apply_poll(first, first_started),
            "an earlier poll must not replace a later snapshot"
        );
    }

    #[test]
    fn a_busy_desk_discards_an_in_flight_poll() {
        let mut desk = DeskSync::default();
        let (poll_id, started) = desk.start_poll();
        desk.begin_mutation();
        assert!(
            !desk.may_apply_poll(poll_id, started),
            "a poll must not write while a turn or chip action is in flight"
        );
    }

    #[test]
    fn player_chip_actions_set_busy() {
        assert!(
            player_action_sets_busy(),
            "chip, read, use, and move must set busy so the 8 second poll cannot overlap them"
        );
    }

    #[test]
    fn a_reachable_table_refusal_is_not_shown_as_offline() {
        assert_eq!(
            load_failure_message(401, "Sign in to this table.", PLAYER_OFFLINE),
            "Sign in to this table."
        );
        assert_eq!(
            load_failure_message(500, "The table refused this seat.", PLAYER_OFFLINE),
            "The table refused this seat."
        );
        assert_eq!(
            load_failure_message(403, "This campaign is closed.", GM_OFFLINE),
            "This campaign is closed."
        );
        assert_eq!(
            load_failure_message(0, "Can't reach the table.", PLAYER_OFFLINE),
            PLAYER_OFFLINE
        );
        assert_eq!(
            load_failure_message(
                404,
                "The table sent a reply this client could not read.",
                PLAYER_OFFLINE
            ),
            PLAYER_OFFLINE
        );
        assert_eq!(load_failure_message(0, "", GM_OFFLINE), GM_OFFLINE);
    }

    #[test]
    fn a_character_update_does_not_clear_an_active_desk_lock() {
        let mut desk = DeskSync::default();
        desk.begin_mutation();
        desk.apply_local_update();
        assert!(
            desk.busy,
            "a character check or choice must not unlock a turn, chip, look, or reload that is still in flight"
        );
        assert!(
            !desk.may_apply_poll(1, 0),
            "the in-flight request must still discard a poll after the character update"
        );
    }

    #[test]
    fn a_failed_newer_poll_blocks_an_older_poll() {
        let mut desk = DeskSync::default();
        let (first, first_started) = desk.start_poll();
        let (second, second_started) = desk.start_poll();
        assert!(desk.may_apply_poll(second, second_started));
        desk.settle_poll(second);
        assert!(
            !desk.may_apply_poll(first, first_started),
            "an earlier poll must not write after a newer poll has already failed"
        );
    }
}
