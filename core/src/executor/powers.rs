//! Playing powers that are made ready, gathered, held and broken.
use super::*;
use crate::body::{self, Life};
use crate::journeys::state;
use crate::journeys::{Effect, Journeys};
use crate::powers::{self, Held, Onto};

impl Runner {
    /// Apply what a power does, by whoever holds it, to whoever it is on.
    fn power_does(
        &mut self,
        book: &Rc<Journeys>,
        row: &Held,
        list: &[Effect],
    ) -> Result<(), String> {
        if list.is_empty() {
            return Ok(());
        }
        let aim = std::mem::replace(&mut self.aim, row.on.clone());
        let done = self.as_actor(&row.by, |runner| {
            runner.ensure_actor(&row.on);
            runner.apply_effects(book, list, &row.by, None, 1)
        });
        self.aim = aim;
        done
    }

    /// One held power ends, for whatever reason.
    fn end_power(&mut self, book: &Rc<Journeys>, id: i64, cut: bool) -> Result<(), String> {
        let mut rows = powers::held(&self.journey);
        let Some(at) = rows.iter().position(|row| row.id == id) else {
            return Ok(());
        };
        let gone = rows.remove(at);
        powers::keep(&mut self.journey, &rows);
        let Some(row) = powers::power(book, &gone.power) else {
            return Ok(());
        };
        powers::rest(&mut self.journey, &gone.by, &gone.power, row.rests);
        let who = body::called(&self.journey, &gone.by);
        let label = &row.deed.label;
        if gone.waits > 0 {
            self.tell(&format!("{who} breaks off: {label}"));
            let back = row.deed.cost.iter().filter(|cost| cost.refund);
            let back: Vec<Effect> = back
                .map(|cost| Effect::Change {
                    resource: cost.resource.clone(),
                    by: cost.amount,
                    dice: None,
                    who: crate::journeys::Who::Actor,
                })
                .collect();
            self.power_does(book, &gone, &back)?;
            return self.power_does(book, &gone, &row.broken);
        }
        if cut {
            self.tell(&format!("{who} no longer holds: {label}"));
        } else {
            self.tell(&format!("It is over: {label}"));
        }
        let falls = row.holds.as_ref().map_or(&[][..], |hold| &hold.falls[..]);
        self.power_does(book, &gone, falls)
    }

    /// End each held power that fits.
    pub(super) fn break_powers(
        &mut self,
        book: &Rc<Journeys>,
        fits: impl Fn(&Held) -> bool,
    ) -> Result<(), String> {
        let rows = powers::held(&self.journey).into_iter();
        let ids: Vec<i64> = rows.filter(|row| fits(row)).map(|row| row.id).collect();
        for id in ids {
            self.end_power(book, id, true)?;
        }
        Ok(())
    }

    /// Somebody was harmed, and what needed their whole mind breaks.
    pub(super) fn harm_breaks(
        &mut self,
        book: &Rc<Journeys>,
        who: &str,
        harm: i64,
    ) -> Result<(), String> {
        let down = body::life(&self.journey, who) != Life::Well;
        if harm < 1 && !down {
            return Ok(());
        }
        let focus = |row: &Held| powers::power(book, &row.power).is_some_and(|one| one.focus);
        self.break_powers(book, |row| row.by == who && (down || focus(row)))
    }

    /// A turn ended: what gathers comes nearer, and what is held is paid for.
    pub(super) fn powers_turn(&mut self, book: &Rc<Journeys>) -> Result<(), String> {
        powers::rested(&mut self.journey);
        for was in powers::held(&self.journey) {
            let mut rows = powers::held(&self.journey);
            // Something earlier in this turn may have ended it.
            let Some(now) = rows.iter_mut().find(|row| row.id == was.id) else {
                continue;
            };
            let Some(row) = powers::power(book, &was.power) else {
                continue;
            };
            let gone = |state: &state::State| state::is_out(state, &was.on);
            let unable = body::life(&self.journey, &was.by) != Life::Well
                || gone(&self.journey)
                || !powers::knows(book, &self.journey, &was.by, &was.power);
            if unable {
                self.end_power(book, was.id, true)?;
                continue;
            }
            if was.waits > 0 {
                now.waits -= 1;
                let happens = now.waits == 0;
                powers::keep(&mut self.journey, &rows);
                if happens {
                    let who = body::called(&self.journey, &was.by);
                    self.tell(&format!("{who}: {}", row.deed.label));
                    self.power_does(book, &was, &powers::lands(row))?;
                    if row.holds.is_none() {
                        self.spend_power(row, was.id);
                    }
                }
                continue;
            }
            let Some(hold) = &row.holds else {
                continue;
            };
            let holds = |need| state::met(book, self, &was.by, &was.on, need);
            if !hold.needs.iter().all(holds) || !self.can_pay(book, &hold.upkeep, &was.by) {
                self.end_power(book, was.id, true)?;
                continue;
            }
            self.as_actor(&was.by, |runner| {
                runner.pay_costs(book, &hold.upkeep, &was.by)
            })?;
            self.power_does(book, &was, &hold.each_turn)?;
            if gone(&self.journey) {
                self.end_power(book, was.id, true)?;
                continue;
            }
            if was.left > 0 {
                let mut rows = powers::held(&self.journey);
                if let Some(now) = rows.iter_mut().find(|row| row.id == was.id) {
                    now.left -= 1;
                }
                powers::keep(&mut self.journey, &rows);
                if was.left == 1 {
                    self.end_power(book, was.id, false)?;
                }
            }
        }
        Ok(())
    }

    /// A power that happens once is done.
    fn spend_power(&mut self, row: &powers::Power, id: i64) {
        let mut rows = powers::held(&self.journey);
        if let Some(at) = rows.iter().position(|row| row.id == id) {
            let gone = rows.remove(at);
            powers::keep(&mut self.journey, &rows);
            powers::rest(&mut self.journey, &gone.by, &gone.power, row.rests);
        }
    }

    /// Choose somebody here, and do the rest of this to them.
    pub(super) fn aim_at(
        &mut self,
        book: &Journeys,
        actor: &str,
        onto: Onto,
        asks: &str,
    ) -> Result<bool, String> {
        match onto {
            Onto::Foe => return Ok(true),
            Onto::Myself => self.aim = actor.to_string(),
            Onto::Party => {
                let ids = powers::near(book, &self.journey, actor);
                let options = crate::bonds::options(book, &self.journey, &ids);
                if !self.choose_one("whom", asks, &options)? {
                    return Ok(false);
                }
                self.aim = self.heard("whom");
            }
        }
        Ok(true)
    }

    pub(super) fn op_power(
        &mut self,
        book: &Rc<Journeys>,
        step: &Value,
    ) -> Result<&'static str, String> {
        let id = step["id"].as_str().unwrap_or("");
        let row = powers::power(book, id).ok_or("That power is gone")?;
        let actor = json_str(&self.top().map["actor"]);
        let wait = |done: bool| Ok(if done { "next" } else { "wait" });
        match step["part"].as_str().unwrap_or("") {
            "learn" => powers::teach(&mut self.journey, &actor, id, true),
            "ready" => powers::make_ready(&mut self.journey, &actor, id, 1),
            "whom" => {
                let asks = format!("{}: on whom?", row.deed.label);
                return wait(self.aim_at(book, &actor, row.onto, &asks)?);
            }
            "use" => {
                if row.prepares.is_some() {
                    powers::make_ready(&mut self.journey, &actor, id, -1);
                }
                if row.focus {
                    let focus =
                        |row: &Held| powers::power(book, &row.power).is_some_and(|one| one.focus);
                    self.break_powers(book, |row| row.by == actor && focus(row))?;
                }
            }
            "hold" => {
                let on = self.facing();
                // A second one on the same person takes the first one's place.
                self.break_powers(book, |row| {
                    row.by == actor && row.on == on && row.power == id
                })?;
                powers::hold(&mut self.journey, row, &actor, &on);
            }
            "rest" => {
                let rows = powers::held(&self.journey);
                if !rows.iter().any(|row| row.by == actor && row.power == id) {
                    powers::rest(&mut self.journey, &actor, id, row.rests);
                }
            }
            "which" => {
                let rows = powers::held(&self.journey).into_iter();
                let rows = rows.filter(|row| row.by == actor && row.power == id);
                let named = |row: Held| {
                    let on = body::called(&self.journey, &row.on);
                    (row.id.to_string(), on)
                };
                let options: Vec<(String, String)> = rows.map(named).collect();
                return wait(self.choose_one("which", "On whom does it end?", &options)?);
            }
            "drop" => {
                let which = self.heard("which").parse().unwrap_or(0);
                self.end_power(book, which, true)?;
            }
            other => return Err(format!("unknown power step {other}")),
        }
        Ok("next")
    }
}
