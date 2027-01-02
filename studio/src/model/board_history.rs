//! Undo and redo for the scenario board.

use super::*;
use web_time::{Duration, Instant};

/// Edits to the same thing this close together are one step, so a typed word is undone whole.
const ONE_STEP: Duration = Duration::from_millis(1200);
const DEPTH: usize = 40;

pub(crate) struct BoardSnap {
    scene: Scenario,
    spots: Vec<(String, (f32, f32))>,
    selection: Selection,
    section: Section,
}

#[derive(Default)]
pub(crate) struct BoardHistory {
    undo: Vec<BoardSnap>,
    redo: Vec<BoardSnap>,
    /// What Redo held when a card began to move, for a drag that is cancelled.
    held: Option<Vec<BoardSnap>>,
    /// The steps of another scenario that such a move would replace.
    held_undo: Option<Vec<BoardSnap>>,
    last: Option<(Selection, Instant)>,
}

/// What an author can change. The file's own text moves on with every save.
fn words(scene: &Scenario) -> String {
    serde_json::to_string(scene).unwrap_or_default()
}

/// The author's work differs: the words, or where a card they can see was put. A card only one
/// side has placed has not been moved.
fn differs(a: &BoardSnap, b: &BoardSnap) -> bool {
    words(&a.scene) != words(&b.scene)
        || a.spots.iter().any(|(key, at)| {
            b.spots
                .iter()
                .any(|(other, there)| other == key && there != at)
        })
}

impl Studio {
    fn board_snap(&self) -> Option<BoardSnap> {
        let scene = self.open_scenario()?.clone();
        let mine = format!("{}|", scene.id);
        Some(BoardSnap {
            spots: self
                .node_pos
                .iter()
                .filter(|(key, _)| key.starts_with(&mine))
                .map(|(key, at)| (key.clone(), *at))
                .collect(),
            scene,
            selection: self.selection.clone(),
            section: self.section,
        })
    }

    /// Keep the scenario as it is, before an edit to it.
    pub(crate) fn remember_board(&mut self) {
        if self.surface != Surface::Board {
            return;
        }
        let now = Instant::now();
        let same = self
            .board_history
            .last
            .as_ref()
            .is_some_and(|(what, at)| *what == self.selection && now - *at < ONE_STEP);
        self.board_history.last = Some((self.selection.clone(), now));
        if same && !self.board_history.undo.is_empty() {
            return;
        }
        let Some(snap) = self.board_snap() else {
            return;
        };
        let history = &mut self.board_history;
        if history
            .undo
            .last()
            .is_some_and(|last| last.scene.id != snap.scene.id)
        {
            history.undo.clear();
        }
        history.redo.clear();
        if history.undo.len() == DEPTH {
            history.undo.remove(0);
        }
        history.undo.push(snap);
    }

    /// A card starts to move: one step, whatever came just before. Nothing older is dropped
    /// until the move is kept, so a cancelled one can be taken back whole.
    pub(crate) fn begin_card_move(&mut self) {
        self.end_board_step();
        let other = self
            .board_history
            .undo
            .last()
            .is_some_and(|last| Some(&last.scene.id) != self.scenario.as_ref());
        if self.surface != Surface::Board {
            return;
        }
        let Some(snap) = self.board_snap() else {
            return;
        };
        let history = &mut self.board_history;
        history.held = Some(std::mem::take(&mut history.redo));
        // Steps of another scenario give way to this one only if the move is kept.
        history.held_undo = other.then(|| std::mem::take(&mut history.undo));
        history.undo.push(snap);
    }

    /// The move ended. A cancelled one leaves Undo and Redo as they were before it.
    pub(crate) fn end_card_move(&mut self, cancelled: bool) {
        let history = &mut self.board_history;
        let before = history.held_undo.take();
        if let Some(redo) = history.held.take()
            && cancelled
        {
            history.undo.pop();
            history.redo = redo;
            if let Some(undo) = before {
                history.undo = undo;
            }
        }
        if history.undo.len() > DEPTH {
            history.undo.remove(0);
        }
        self.end_board_step();
    }

    /// The next edit is its own step, however soon it follows.
    pub(crate) fn end_board_step(&mut self) {
        self.board_history.last = None;
    }

    pub fn can_undo_board(&self) -> bool {
        self.board_draft.is_some() || self.board_step_back().is_some()
    }

    /// The newest kept state that differs from what is on screen.
    fn board_step_back(&self) -> Option<usize> {
        let now = self.board_snap()?;
        self.board_history
            .undo
            .iter()
            .rposition(|snap| snap.scene.id == now.scene.id && differs(snap, &now))
    }

    pub fn can_redo_board(&self) -> bool {
        self.board_history
            .redo
            .last()
            .is_some_and(|snap| self.scenario.as_ref() == Some(&snap.scene.id))
    }

    pub fn undo_board(&mut self) {
        // A place still being named is the newest thing on the board.
        if self.board_draft.take().is_some() {
            return;
        }
        let Some(at) = self.board_step_back() else {
            self.status = "Nothing to undo.".into();
            return;
        };
        let Some(now) = self.board_snap() else { return };
        self.board_history.undo.truncate(at + 1);
        if let Some(snap) = self.board_history.undo.pop() {
            self.board_history.redo.push(now);
            self.restore_board(snap);
        }
    }

    pub fn redo_board(&mut self) {
        if !self.can_redo_board() {
            self.status = "Nothing to redo.".into();
            return;
        }
        let Some(now) = self.board_snap() else { return };
        if let Some(snap) = self.board_history.redo.pop() {
            self.board_history.undo.push(now);
            self.restore_board(snap);
        }
    }

    fn restore_board(&mut self, snap: BoardSnap) {
        let id = snap.scene.id.clone();
        if let Some(open) = self.scenarios.iter_mut().find(|scene| scene.id == id) {
            let mut scene = snap.scene;
            self.dirty |= words(&scene) != words(open);
            // A save in between rewrote the file, and the next one must start from that.
            scene.source_yaml = open.source_yaml.clone();
            scene.source_journal = open.source_journal.clone();
            scene.file = open.file.clone();
            *open = scene;
        }
        let mine = format!("{id}|");
        self.node_pos.retain(|key, _| !key.starts_with(&mine));
        self.node_pos.extend(snap.spots);
        self.selection = snap.selection;
        self.section = snap.section;
        self.graph_edge = None;
        self.board_connect = None;
        self.board_draft = None;
        self.board_history.last = None;
        self.load_fields();
    }
}
