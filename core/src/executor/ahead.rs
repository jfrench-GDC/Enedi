//! Looking ahead through one player's own choices, so that an action is only begun,
//! and an answer only offered, when the rest of it can be done.
//!
//! An action asks for this with `whole`. Nothing here looks at dice, hidden cards
//! or another player's choice: the search stops there, and what leads that far
//! stays open.
use super::*;
use crate::whole::{self, End, LOOKS};

/// What a trial run has found out. A live run has none.
#[derive(Default)]
pub(super) struct Ahead {
    /// It came to something nobody can know yet.
    pub(super) stopped: bool,
    /// What the finished action was worth, by the author's own measures.
    pub(super) reached: Vec<i64>,
}

impl Runner {
    /// The rule that the action being played has to be finished.
    fn to_finish(&self) -> Value {
        let first = self.stack.first().map(|frame| &frame.map["procedure"]);
        first.map_or(Value::Null, |row| row["whole"].clone())
    }

    /// A trial stops before a step that it may not look into.
    pub(super) fn stops_before(&mut self, op: &str) -> bool {
        let Some(ahead) = self.ahead.as_mut().filter(|_| !whole::CLEAR.contains(&op)) else {
            return false;
        };
        ahead.stopped = true;
        true
    }

    /// A trial that got to the end is measured while its own values are still there.
    pub(super) fn measure(&mut self) -> Result<(), String> {
        if self.ahead.is_none() || self.stack.len() != 1 {
            return Ok(());
        }
        let mut reached = Vec::new();
        for node in whole::measures(&self.to_finish()) {
            reached.push(int_or_zero(&self.eval(node)?));
        }
        if let Some(ahead) = self.ahead.as_mut() {
            ahead.reached = reached;
        }
        Ok(())
    }

    /// Whether the open question is for whoever acts, with one answer out of a list.
    fn own_question(&self) -> bool {
        let pause = &self.pause;
        let own = self.stack.first().map(|frame| &frame.map["actor"]);
        let asked = pause["asked"].is_null() || Some(&pause["asked"]) == own;
        let one = pause["pick"].is_null() || whole::picks_one(&pause["pick"]);
        let listed = (pause["options"].as_array()).is_some_and(|rows| !rows.is_empty());
        pause["kind"] == "waiting_choice"
            && pause["participant"].is_null()
            && pause["external"].is_null()
            && pause["write"].is_null()
            && pause["sealed"].is_null()
            && !crate::questions::together(pause)
            && asked
            && one
            && listed
    }

    /// Try one answer on a copy of the table.
    fn attempt(session: &Value, option: &Value, looks: &mut usize) -> End {
        if *looks == 0 {
            return End::Open;
        }
        *looks -= 1;
        let Ok(mut trial) = Runner::from_session(session.clone()) else {
            return End::Fails;
        };
        let choice = match trial.pause["pick"].is_null() {
            true => json!({"option": option["id"]}),
            false => json!({"picked": [option["id"]]}),
        };
        trial.ahead = Some(Ahead::default());
        // As the copy holds them: a stored state of zero is read as one.
        let dice = trial.rng.to_value();
        trial.give(&choice);
        let done = trial.drive();
        trial.end_of(&dice, done, looks)
    }

    fn end_of(&self, dice: &Value, done: Result<Value, String>, looks: &mut usize) -> End {
        let stopped = self.ahead.as_ref().is_some_and(|ahead| ahead.stopped);
        if stopped || self.rng.to_value() != *dice {
            return End::Open;
        }
        let Ok(done) = done else {
            return End::Fails;
        };
        if self.pause.is_null() {
            return match done["status"] == "completed" {
                true => End::Done(self.ahead.as_ref().map_or(vec![], |it| it.reached.clone())),
                false => End::Fails,
            };
        }
        if !self.own_question() {
            return End::Open;
        }
        let any = whole::measures(&self.to_finish()).is_empty();
        let session = self.to_session();
        let mut best = End::Fails;
        for option in arr(&self.pause, "options") {
            best = best.max(Self::attempt(&session, option, looks));
            if best == End::Open || (any && best != End::Fails) {
                break;
            }
        }
        best
    }

    /// Leave only the answers that the whole action can still be finished with.
    pub(super) fn narrow(&mut self) -> Result<(), String> {
        let rule = self.to_finish();
        if self.ahead.is_some() || !whole::wanted(&rule) || !self.own_question() {
            return Ok(());
        }
        let session = self.to_session();
        let options: Vec<Value> = arr(&self.pause, "options").into_iter().cloned().collect();
        let mut looks = LOOKS;
        let ends: Vec<End> = (options.iter())
            .map(|option| Self::attempt(&session, option, &mut looks))
            .collect();
        let kept = whole::keep(&ends);
        if !kept.contains(&true) {
            // Something else at the table changed since this action began. What is
            // open stays open, so that its player is not stuck.
            return match self.has_answered() {
                true => Ok(()),
                false => Err(whole::NO_WAY.into()),
            };
        }
        let rows = options.into_iter().zip(kept);
        let rows: Vec<Value> = rows.filter(|(_, keep)| *keep).map(|(row, _)| row).collect();
        self.pause["handles"] = rows.iter().map(|row| row["id"].clone()).collect();
        self.pause["options"] = json!(rows);
        self.pause["whole"] = json!(true);
        Ok(())
    }
}

/// Whether this player could begin this action now and finish it.
pub(crate) fn can_finish(session: &Value, procedure: &Value, actor: &str) -> bool {
    let own = |slot: &&Value| slot["name"] != "actor";
    if arr(procedure, "inputs").into_iter().any(|slot| own(&slot)) {
        // What it is given is only known once it starts.
        return true;
    }
    let Ok(mut trial) = Runner::from_session(between_actions(session.clone())) else {
        return true;
    };
    trial.ahead = Some(Ahead::default());
    let dice = trial.rng.to_value();
    let done = trial.begin(&json_str(&procedure["id"]), &json!({}), actor);
    trial.end_of(&dice, done, &mut LOOKS.clone()) != End::Fails
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The numbers of the dice may stand at zero, and that is no throw.
    #[test]
    fn dice_that_stand_at_zero_hide_no_dead_end() {
        let way = |id: &str, value: i64| json!({"id": id, "label": id, "value": value});
        let wants = json!({"calc": "sub", "of": [{"lit": 0}, {"ref": "way"}]});
        let steps = json!([
            {"op": "choice", "as": "way", "type": "number", "prompt": "How much?",
                "options": [way("one", 1), way("nine", 9)]},
            {"op": "branch", "when": {"calc": "gt", "of": [{"ref": "way"}, {"lit": 5}]},
                "then": [{"op": "cancel"}], "else": []},
            {"op": "set", "name": "left", "type": "number", "value": wants},
        ]);
        let act = json!({"id": "act", "label": "Act", "actor": "self", "player_action": true,
            "whole": true, "inputs": [], "outputs": [], "steps": steps});
        let session = json!({"document": {"procedures": [act]}, "seed_state": {"state": 1}});
        let mut runner = Runner::from_session(session).unwrap();
        runner.rng.state = 0;
        runner.begin("act", &json!({}), "ada").unwrap();
        let open = arr(&runner.pause, "options");
        assert_eq!(open.len(), 1, "{}", runner.pause);
        assert_eq!(open[0]["id"], "one");
    }
}
