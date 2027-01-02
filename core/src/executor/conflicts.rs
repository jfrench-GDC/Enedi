//! Playing a conflict that runs over several turns.
use super::*;
use crate::body::{self, Life};
use crate::conflicts::{self, Over, Running};
use crate::journeys::state;
use crate::journeys::{Effect, Journeys};

impl Runner {
    /// Steps towards either end, and the end itself once it is reached.
    pub(super) fn conflict_steps(
        &mut self,
        book: &Rc<Journeys>,
        n: i64,
        wins: i64,
        loses: i64,
    ) -> Result<(), String> {
        conflicts::change(&mut self.journey, n, |row| {
            let Some(conflict) = conflicts::conflict(book, &row.conflict) else {
                return;
            };
            row.win = conflict.win.step(row.win, wins);
            if let Some(gauge) = &conflict.lose {
                row.lose = gauge.step(row.lose, loses);
            }
        });
        self.conflict_settles(book, n)
    }

    /// End one that is over, once.
    fn conflict_settles(&mut self, book: &Rc<Journeys>, n: i64) -> Result<(), String> {
        let rows = conflicts::running(&self.journey);
        let Some(row) = rows.iter().find(|row| row.n == n) else {
            return Ok(());
        };
        let over =
            conflicts::conflict(book, &row.conflict).and_then(|one| conflicts::over(one, row));
        match over {
            Some(over) => self.conflict_ends(book, n, over, &row.who.clone()),
            None => Ok(()),
        }
    }

    /// What follows is for those who were in it, and not for the whole party.
    fn conflict_ends(
        &mut self,
        book: &Rc<Journeys>,
        n: i64,
        over: Over,
        who: &[String],
    ) -> Result<(), String> {
        let mut rows = conflicts::running(&self.journey);
        let Some(at) = rows.iter().position(|row| row.n == n) else {
            return Ok(());
        };
        let row: Running = rows.remove(at);
        conflicts::keep(&mut self.journey, &rows);
        let Some(conflict) = conflicts::conflict(book, &row.conflict) else {
            return Ok(());
        };
        let (how, follows) = match over {
            Over::Won => ("Won", &conflict.won),
            Over::Lost => ("Lost", &conflict.lost),
            Over::Left => ("Given up", &conflict.left),
        };
        self.tell(&format!("{how}: {}", conflict.label));
        self.happens_to(book, follows, who)?;
        if conflict.returns {
            for one in &row.who {
                self.goes_back(book, &row, one)?;
            }
        }
        Ok(())
    }

    fn goes_back(&mut self, book: &Rc<Journeys>, row: &Running, one: &str) -> Result<(), String> {
        let Some(place) = row.from.get(one).filter(|at| book.place(at).is_some()) else {
            return Ok(());
        };
        if state::place_of(book, &self.journey, one) == *place {
            return Ok(());
        }
        let go = [Effect::Go {
            place: place.clone(),
        }];
        self.as_actor(one, |runner| runner.apply_effects(book, &go, one, None, 1))
    }

    /// A turn ended: what presses comes nearer, and nobody has moved yet.
    pub(super) fn conflicts_turn(&mut self, book: &Rc<Journeys>) -> Result<(), String> {
        for was in conflicts::running(&self.journey) {
            let Some(conflict) = conflicts::conflict(book, &was.conflict) else {
                continue;
            };
            let well = |one: &String| body::life(&self.journey, one) == Life::Well;
            let who: Vec<String> = was.who.iter().filter(|one| well(one)).cloned().collect();
            conflicts::change(&mut self.journey, was.n, |row| {
                row.who.clone_from(&who);
                row.moved.clear();
                row.turns += 1;
            });
            if conflict.returns {
                for one in was.who.iter().filter(|one| !who.contains(one)) {
                    self.goes_back(book, &was, one)?;
                }
            }
            self.happens_to(book, &conflict.each_turn, &who)?;
            self.conflict_steps(book, was.n, 0, conflict.presses)?;
        }
        Ok(())
    }

    /// Somebody is out of it, and it is given up if they were the last. What
    /// follows that lands on `bears`.
    pub(super) fn conflict_without(
        &mut self,
        book: &Rc<Journeys>,
        actor: &str,
        bears: &[String],
    ) -> Result<(), String> {
        let Some(row) = conflicts::of(&self.journey, actor) else {
            return Ok(());
        };
        conflicts::forget(&mut self.journey, actor);
        if row.who.len() == 1 {
            self.conflict_ends(book, row.n, Over::Left, bears)?;
        }
        if conflicts::conflict(book, &row.conflict).is_some_and(|one| one.returns) {
            self.goes_back(book, &row, actor)?;
        }
        Ok(())
    }

    /// Nobody in particular caused it, so each one that is going on is moved
    /// once, however many of them are in it.
    pub(super) fn conflict_for_all(
        &mut self,
        book: &Rc<Journeys>,
        effect: &Effect,
        party: &[String],
    ) -> Result<(), String> {
        let Effect::Conflict {
            conflict: id,
            begin,
            wins,
            loses,
        } = effect
        else {
            return Ok(());
        };
        let Some(conflict) = conflicts::conflict(book, id) else {
            return Ok(());
        };
        // A number is never used again, so a later person cannot step a
        // replacement that this same effect's ending just began.
        let mut known: Vec<i64> = conflicts::running(&self.journey)
            .into_iter()
            .filter(|row| row.conflict == *id)
            .map(|row| row.n)
            .collect();
        let mut reached: Vec<String> = Vec::new();
        for actor in party {
            if reached.contains(actor) {
                continue;
            }
            if *begin && conflicts::begin(book, &mut self.journey, conflict, actor) {
                if let Some(row) = conflicts::of(&self.journey, actor) {
                    if row.conflict == *id && !known.contains(&row.n) {
                        known.push(row.n);
                    }
                }
            }
            let row = conflicts::of(&self.journey, actor)
                .filter(|row| row.conflict == *id && known.contains(&row.n));
            if let Some(row) = row {
                reached.extend(row.who);
                self.conflict_steps(book, row.n, *wins, *loses)?;
            }
        }
        Ok(())
    }

    pub(super) fn conflict_by_rule(
        &mut self,
        book: &Rc<Journeys>,
        actor: &str,
        id: &str,
        begin: bool,
        (wins, loses): (i64, i64),
    ) -> Result<(), String> {
        let Some(conflict) = conflicts::conflict(book, id) else {
            return Ok(());
        };
        if begin {
            conflicts::begin(book, &mut self.journey, conflict, actor);
        }
        match conflicts::of(&self.journey, actor).filter(|row| row.conflict == id) {
            Some(row) => self.conflict_steps(book, row.n, wins, loses),
            None => Ok(()),
        }
    }

    pub(super) fn op_conflict(
        &mut self,
        book: &Rc<Journeys>,
        step: &Value,
    ) -> Result<&'static str, String> {
        let id = step["id"].as_str().unwrap_or("");
        let conflict = conflicts::conflict(book, id).ok_or("That is gone")?;
        let actor = json_str(&self.top().map["actor"]);
        let who = body::called(&self.journey, &actor);
        let row = conflicts::of(&self.journey, &actor).filter(|row| row.conflict == id);
        let meant = self.heard("which");
        let now = (row.as_ref()).filter(|row| row.n.to_string() == meant);
        match step["part"].as_str().unwrap_or("") {
            "begin" => {
                if conflicts::begin(book, &mut self.journey, conflict, &actor) {
                    self.tell(&format!("{who} begins: {}", conflict.label));
                }
            }
            "now" => {
                if let Some(row) = &row {
                    self.note("which", json!(row.n.to_string()), "text");
                }
            }
            "which" => {
                let rows = conflicts::beside(book, &self.journey, &actor, id).into_iter();
                let named = |row: Running| {
                    let all = row.who.iter().map(|one| body::called(&self.journey, one));
                    let all: Vec<String> = all.collect();
                    (row.n.to_string(), all.join(", "))
                };
                let options: Vec<(String, String)> = rows.map(named).collect();
                if !self.choose_one("which", "Beside whom?", &options)? {
                    return Ok("wait");
                }
            }
            "enter" => {
                let n = self.heard("which").parse().unwrap_or(0);
                // What it took to join may have ended it, or led elsewhere.
                let free = conflicts::of(&self.journey, &actor).is_none();
                let mut near = conflicts::beside(book, &self.journey, &actor, id).into_iter();
                if let Some(mut row) = near.find(|row| free && row.n == n) {
                    conflicts::enter(book, &self.journey, &mut row, &actor);
                    conflicts::change(&mut self.journey, n, |now| *now = row);
                    self.tell(&format!("{who} joins: {}", conflict.label));
                } else {
                    self.tell(&format!("{who} is too late to join: {}", conflict.label));
                }
            }
            "move" => {
                let made = step["move"].as_str().unwrap_or("");
                let made = conflict.moves.iter().find(|row| row.deed.id == made);
                // What the move did may have ended it already.
                let (Some(made), Some(row)) = (made, now) else {
                    return Ok("next");
                };
                let checked = made.deed.check.is_some();
                let well = !checked || self.top().map["locals"]["success"] == true;
                let worth = conflicts::worth(made, self, &actor);
                conflicts::change(&mut self.journey, row.n, |row| {
                    row.moved.push(actor.clone());
                    if made.takes_lead && well {
                        row.who.retain(|one| *one != actor);
                        row.who.insert(0, actor.clone());
                    }
                });
                let wins = if well { worth } else { 0 };
                let loses = if well && checked { 0 } else { made.loses };
                self.conflict_steps(book, row.n, wins, loses)?;
            }
            "quit" => {
                if now.is_some() {
                    self.tell(&format!("{who} gets out: {}", conflict.label));
                    self.conflict_without(book, &actor, std::slice::from_ref(&actor))?;
                }
            }
            "yield" => {
                if let Some(row) = now {
                    self.conflict_ends(book, row.n, Over::Left, &row.who)?;
                }
            }
            other => return Err(format!("unknown conflict step {other}")),
        }
        Ok("next")
    }
}
