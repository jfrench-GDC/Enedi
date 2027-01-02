//! Playing a conflict that runs over several turns.
use super::*;
use crate::body::{self, Life};
use crate::conflicts::{self, Over, Running};
use crate::journeys::state;
use crate::journeys::{Effect, Journeys};

impl Runner {
    fn held_conflict(&self, id: &str, actor: &str, now: Option<Running>) -> Option<Running> {
        let marked = self.heard("which");
        let n = if marked.is_empty() {
            now.map(|row| row.n)
        } else {
            marked.parse().ok()
        }?;
        conflicts::running(&self.journey)
            .into_iter()
            .find(|row| row.n == n && row.conflict == id && row.who.iter().any(|one| one == actor))
    }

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

    pub(super) fn goes_back(
        &mut self,
        book: &Rc<Journeys>,
        row: &Running,
        one: &str,
    ) -> Result<(), String> {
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

    /// Take this character out, send them back if the conflict returns, and end
    /// it when nobody is left.
    pub(super) fn conflict_leaves(
        &mut self,
        book: &Rc<Journeys>,
        actor: &str,
    ) -> Result<(), String> {
        let Some(row) = conflicts::of(&self.journey, actor) else {
            return Ok(());
        };
        let Some(conflict) = conflicts::conflict(book, &row.conflict) else {
            conflicts::forget(&mut self.journey, actor);
            return Ok(());
        };
        conflicts::forget(&mut self.journey, actor);
        if conflict.returns {
            self.goes_back(book, &row, actor)?;
        }
        self.conflict_settles(book, row.n)
    }

    /// A turn ended: what presses comes nearer, and nobody has moved yet.
    pub(super) fn conflicts_turn(&mut self, book: &Rc<Journeys>) -> Result<(), String> {
        for was in conflicts::running(&self.journey) {
            let Some(conflict) = conflicts::conflict(book, &was.conflict) else {
                continue;
            };
            let fallen: Vec<String> = was
                .who
                .iter()
                .filter(|one| body::life(&self.journey, one) != Life::Well)
                .cloned()
                .collect();
            for one in &fallen {
                self.conflict_leaves(book, one)?;
            }
            let Some(now) = conflicts::running(&self.journey)
                .into_iter()
                .find(|row| row.n == was.n)
            else {
                continue;
            };
            conflicts::change(&mut self.journey, was.n, |row| {
                row.moved.clear();
                row.turns += 1;
            });
            self.happens_to(book, &conflict.each_turn, &now.who)?;
            if conflicts::running(&self.journey)
                .iter()
                .any(|row| row.n == was.n)
            {
                self.conflict_steps(book, was.n, 0, conflict.presses)?;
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
        let now = conflicts::of(&self.journey, &actor).filter(|row| row.conflict == id);
        match step["part"].as_str().unwrap_or("") {
            "begin" => {
                conflicts::begin(book, &mut self.journey, conflict, &actor);
                self.tell(&format!("{who} begins: {}", conflict.label));
            }
            "hold" => {
                if let Some(row) = &now {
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
                let free = conflicts::of(&self.journey, &actor).is_none();
                let beside = conflicts::beside(book, &self.journey, &actor, id);
                let same = beside.iter().any(|row| row.n == n);
                if free && same {
                    let mut rows = conflicts::running(&self.journey);
                    if let Some(row) = rows.iter_mut().find(|row| row.n == n) {
                        conflicts::enter(book, &self.journey, row, &actor);
                        conflicts::keep(&mut self.journey, &rows);
                        self.tell(&format!("{who} joins: {}", conflict.label));
                    }
                }
            }
            "move" => {
                let made = step["move"].as_str().unwrap_or("");
                let made = conflict.moves.iter().find(|row| row.deed.id == made);
                // What the move did may have ended it already.
                let (Some(made), Some(row)) = (made, self.held_conflict(id, &actor, now.clone()))
                else {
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
                if let Some(row) = self.held_conflict(id, &actor, now.clone()) {
                    conflicts::leave(&mut self.journey, row.n, &actor);
                    self.tell(&format!("{who} gets out: {}", conflict.label));
                    if row.who.len() == 1 {
                        self.conflict_ends(book, row.n, Over::Left, std::slice::from_ref(&actor))?;
                    }
                    if conflict.returns {
                        self.goes_back(book, &row, &actor)?;
                    }
                }
            }
            "yield" => {
                if let Some(row) = self.held_conflict(id, &actor, now.clone()) {
                    self.conflict_ends(book, row.n, Over::Left, &row.who)?;
                }
            }
            other => return Err(format!("unknown conflict step {other}")),
        }
        Ok("next")
    }
}
