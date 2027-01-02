//! Reading the numbers that score for every seat, and ending the game on them.
use super::*;
use crate::matches;
use crate::scoring::{self, Seat, Since};

impl Runner {
    fn scored_seats(&self) -> Vec<String> {
        crate::seats::order(&self.seating, &self.seats)
    }

    /// One number, as it stands for the seat on top. A sheet that lacks it counts
    /// as nothing, so a game can always be brought to an end.
    fn scored(&mut self, count: &Value) -> i64 {
        self.eval(count).map_or(0, |found| int_or_zero(&found))
    }

    fn fits(&mut self, row: &Value) -> bool {
        let needs = arr(row, "needs");
        (needs.iter()).all(|need| scoring::meets(need, self.scored(&need["count"])))
    }

    /// Run this as each seat in turn. An enemy that was aimed at is no part of it.
    fn as_each<T>(&mut self, seats: &[String], mut read: impl FnMut(&mut Self) -> T) -> Vec<T> {
        let mut out = Vec::new();
        for seat in seats {
            self.ensure_actor(seat);
            let mut map = Obj::new();
            map.insert("actor".into(), json!(seat));
            map.insert("locals".into(), json!({}));
            self.stack.push(Frame { map, parent: None });
            out.push(read(self));
            self.stack.pop();
        }
        out
    }

    fn score_sheet(&mut self, seats: &[String]) -> Value {
        let doc = self.doc.clone();
        let (lines, ties) = (scoring::lines(&doc), scoring::ties(&doc));
        let read = self.as_each(seats, |runner| {
            let mut count = |line: &Value| {
                let met = runner.fits(line);
                met.then(|| match line["count"].is_null() {
                    true => 1,
                    false => runner.scored(&line["count"]),
                })
            };
            let counts: Vec<Option<i64>> = lines.iter().map(&mut count).collect();
            let ties: Vec<i64> = ties
                .iter()
                .map(|tie| runner.scored(&tie["count"]))
                .collect();
            (counts, ties)
        });
        let rows = seats.iter().cloned().zip(read);
        let rows: Vec<Seat> = rows
            .map(|(id, (counts, ties))| Seat { id, counts, ties })
            .collect();
        scoring::sheet(&doc, &rows)
    }

    /// See whether the game is over, once an action or a turn is done with.
    /// `turn` holds who ended a turn and how many rounds ended with it.
    pub(super) fn judge(&mut self, seat: &str, turn: Option<u64>) {
        if !scoring::used(&self.doc) || !self.scorebook["settled"].is_null() {
            return;
        }
        let seats = self.scored_seats();
        let doc = self.doc.clone();
        let met = self.as_each(&seats, |runner| {
            let endings = scoring::endings(&doc).iter();
            endings.map(|row| runner.fits(row)).collect::<Vec<_>>()
        });
        let met = (0..scoring::endings(&doc).len())
            .map(|at| {
                let fits = seats.iter().zip(&met).filter(|(_, fits)| fits[at]);
                fits.map(|(seat, _)| seat.clone()).collect()
            })
            .collect();
        let now = crate::turns::now(&self.doc, &self.seating, &self.seats);
        let next = now.map_or_else(Vec::new, |now| {
            now.acting().into_iter().map(str::to_string).collect()
        });
        let ended = (!self.ended.is_null()).then(|| json_str(&self.ended));
        let since = Since {
            seat: seat.to_string(),
            turn,
            next,
            skips: arr(&self.seating["turn"], "skip")
                .iter()
                .map(|seat| json_str(seat))
                .collect(),
            ended,
        };
        let (mut kept, over) = scoring::look(&doc, &self.scorebook, &seats, &met, &since);
        if let Some((ending, met)) = over {
            let sheet = self.score_sheet(&seats);
            let mut settled = scoring::settle(&doc, sheet, &ending, &met);
            if !matches::levels(&doc).is_empty() {
                match self.hand_over(&doc, &settled) {
                    Some(over) => settled = over,
                    None => return,
                }
            }
            if self.ended.is_null() {
                self.ended = json!(scoring::outcome(&settled));
                self.events
                    .push(json!({"id": self.ended, "for": "scenario", "payload": {}}));
            }
            let series = self.scorebook[matches::KEPT].take();
            if !series.is_null() {
                kept[matches::KEPT] = series;
            }
            kept["settled"] = settled;
        }
        self.scorebook = kept;
    }

    /// Everybody who sits here, as they sit, with those who are out.
    fn all_seats(&self) -> Vec<String> {
        let sits = crate::seats::order(&self.seating, &self.seats);
        let out = crate::teams::out(&self.seating);
        let known = |seat: &&String| sits.contains(seat) || out.contains(seat);
        let mut all: Vec<String> = self.seats.iter().filter(known).cloned().collect();
        let more: Vec<String> = sits.iter().chain(&out).cloned().collect();
        for seat in more {
            if !all.contains(&seat) {
                all.push(seat);
            }
        }
        // Chance can have chosen who sits first. The seats stay in the same round.
        if let Some(at) = sits
            .first()
            .and_then(|first| all.iter().position(|seat| seat == first))
        {
            all.rotate_left(at);
        }
        all
    }

    /// A hand is over. Lay out the next one, or give back how the game ended.
    fn hand_over(&mut self, doc: &Value, settled: &Value) -> Option<Value> {
        let seats = self.all_seats();
        let first = &matches::levels(doc)[0];
        let mut gone: Vec<String> = Vec::new();
        if !arr(first, "leaves").is_empty() {
            let leaves = json!({"needs": first["leaves"]});
            let fits = self.as_each(&seats, |runner| runner.fits(&leaves));
            let fits = seats.iter().zip(fits).filter(|(_, fits)| *fits);
            gone.extend(fits.map(|(seat, _)| seat.clone()));
        }
        let before = self.scorebook[matches::KEPT].clone();
        let was: Vec<String> = arr(&before, "gone")
            .iter()
            .map(|seat| json_str(seat))
            .collect();
        gone.extend(was.into_iter().filter(|seat| seats.contains(seat)));
        if first["out"] == "stay" || doc["lasting"]["retired"] == true {
            gone.extend(crate::teams::out(&self.seating));
        }
        gone.sort();
        gone.dedup();
        let plays = |seat: &&String| !gone.contains(*seat);
        let playing: Vec<String> = seats.iter().filter(plays).cloned().collect();
        let starts = seats.first().cloned().unwrap_or_default();
        let (mut series, next) = matches::add(doc, &before, settled, &seats, &playing, &starts);
        // A rule that ends the game itself ends it for good, whatever is left to play.
        let stopped = !self.ended.is_null();
        match next {
            matches::Next::Hand(at, first) if !stopped => {
                if at > 0 {
                    gone.clear();
                }
                series["gone"] = json!(gone);
                self.deal_again(&matches::levels(doc)[at], &seats, &gone, &first);
                self.scorebook = json!({"rounds": 0, matches::KEPT: series});
                None
            }
            matches::Next::Over(mut over) => {
                if matches!(json_str(&settled["gives"]).as_str(), "won" | "lost") && stopped {
                    over["gives"] = settled["gives"].clone();
                }
                self.scorebook[matches::KEPT] = series;
                Some(over)
            }
            matches::Next::Hand(..) => {
                let mut over = matches::standing(doc, &series, &seats);
                if matches!(json_str(&settled["gives"]).as_str(), "won" | "lost") {
                    over["gives"] = settled["gives"].clone();
                    over["winners"] = settled["winners"].clone();
                }
                self.scorebook[matches::KEPT] = series;
                Some(over)
            }
        }
    }

    /// Put the table back to how this game begins, apart from what the level keeps.
    fn deal_again(&mut self, level: &Value, seats: &[String], gone: &[String], first: &str) {
        let mut doc = self.doc.clone();
        doc["lasting"] = matches::keeps(&self.doc, level);
        lay_modules(&mut doc, &self.journey);
        let shared = |runner: &Self| -> Obj {
            let mut held = Obj::new();
            for key in ["cast", "variant", "modules", "seed", "found"] {
                if let Some(value) = runner.journey.get(key) {
                    held.insert(key.into(), value.clone());
                }
            }
            held
        };
        let plays: Vec<&String> = seats.iter().filter(|seat| !gone.contains(seat)).collect();
        let table = json!({"document": doc, "seats": plays, "facts": [], "scenario": {},
            "session": {"values": self.values, "zones": self.zones, "cards": self.cards,
                "unlocked": self.unlocked, "conditions": self.conditions,
                "journey": self.journey}});
        let dice = self.rng.to_value()["state"].clone();
        let seed = format!(
            "{}\u{1f}{dice}",
            json_str(&self.journey.get("seed").cloned().unwrap_or_default())
        );
        let bag = crate::campaign_path::pack(&table, crate::campaign_path::number_of(&seed));
        let fresh = json!({"document": doc, "seats": plays, "facts": []});
        // It is the same book, so what it keeps always fits.
        let fresh = crate::campaign_path::unpack(&bag, fresh).unwrap_or_default();
        let session = &fresh["session"];
        let held = |key: &str| session[key].as_object().cloned();
        self.values = held("values").unwrap_or_default();
        self.zones = held("zones").unwrap_or_else(|| crate::staged::shared_piles(&self.doc));
        self.cards = match session["cards"].as_array() {
            Some(cards) => cards.clone(),
            None => crate::piles::seed_cards(&self.doc)
                .as_array()
                .cloned()
                .unwrap_or_default(),
        };
        self.unlocked = held("unlocked").unwrap_or_default();
        self.conditions = arr(session, "conditions").into_iter().cloned().collect();
        self.effects.clear();
        self.fired.clear();
        self.done_procs.clear();
        self.snapshots.clear();
        self.projection.clear();
        self.sealed.clear();
        if crate::boards::play::used(&self.doc) {
            let plays: Vec<String> = plays.into_iter().cloned().collect();
            self.boards = crate::boards::play::deal(&self.doc, &Value::Null, &plays);
        }
        for part in [
            &mut self.dice,
            &mut self.pool,
            &mut self.blows,
            &mut self.wounds,
        ] {
            part.clear();
        }
        self.revealed = false;
        self.seat_again(seats, gone, &seed, first);
        if self.book.is_none() {
            return;
        }
        // Whoever is out is dealt nothing, and the deal goes by who is left.
        let whole = shared(self);
        let mut journey = held("journey").unwrap_or_default();
        journey.extend(whole.clone());
        journey.insert("seed".into(), json!(seed));
        journey.insert("rng".into(), dice);
        let away = |cast: &mut Value| {
            if let Some(cast) = cast.as_object_mut() {
                cast.retain(|name, _| !gone.contains(name));
            }
        };
        journey.get_mut("cast").map(away);
        self.restore_journey(&json!({ "journey": journey }));
        self.journey.remove("seed");
        self.journey.extend(whole);
        let opened = self.journey.entry("opened").or_insert_with(|| json!([]));
        if let Some(opened) = opened.as_array_mut() {
            opened.extend(gone.iter().map(|seat| json!(seat)));
        }
    }

    /// Who sits where in a new hand. Teams stay, and roles are given out again.
    fn seat_again(&mut self, seats: &[String], gone: &[String], seed: &str, first: &str) {
        let plays = |seat: &&String| !gone.contains(*seat);
        let plays: Vec<String> = seats.iter().filter(plays).cloned().collect();
        let mut seating = crate::seats::seating(&self.seating, &plays);
        let had: Vec<&str> = ["role", "shown", "control", "out"]
            .into_iter()
            .filter(|part| !seating[part].is_null())
            .collect();
        for part in &had {
            seating[part] = Value::Null;
        }
        crate::teams::start(&self.doc, &mut seating, seed, &plays);
        for part in had {
            if seating[part].is_null() {
                seating[part] = match part {
                    "role" | "control" => json!({}),
                    _ => json!([]),
                };
            }
        }
        if !gone.is_empty() {
            seating["out"] = json!(gone);
        }
        if crate::turns::used(&self.doc) {
            crate::turns::restart(&mut seating, Some(first));
        }
        crate::teams::mark_piles(&mut self.doc, &seating);
        self.seating = seating;
    }

    /// Read a number about the hands of this game, for a seat.
    pub(super) fn hand_number(&self, name: &str, seat: &str) -> Option<i64> {
        let seats = self.all_seats();
        let first = seats.first().map_or("", String::as_str);
        let now = matches::now(
            &self.doc,
            &self.scorebook[matches::KEPT],
            &seats,
            first,
            !self.scorebook["settled"].is_null(),
        );
        matches::read(&now, name, seat)
    }
}

/// The piles as they stand after the modules in play have brought their cards.
fn lay_modules(doc: &mut Value, journey: &Map<String, Value>) {
    let modules: Vec<String> = journey
        .get("modules")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(|id| id.as_str().map(str::to_string))
        .collect();
    let moves: Vec<(String, String)> = crate::modules::brings(doc, &modules)
        .map(|(from, into)| (from.to_string(), into.to_string()))
        .collect();
    let Some(zones) = doc.get_mut("zones").and_then(Value::as_array_mut) else {
        return;
    };
    for (from, into) in moves {
        let mut cards = Value::Null;
        for zone in zones.iter_mut() {
            if zone["id"] == from {
                cards = zone.get("initial").cloned().unwrap_or_else(|| json!([]));
                zone["initial"] = json!([]);
            }
        }
        for zone in zones.iter_mut() {
            if zone["id"] != into {
                continue;
            }
            match (
                zone.get_mut("initial").and_then(Value::as_array_mut),
                cards.as_array(),
            ) {
                (Some(pile), Some(extra)) => pile.extend(extra.iter().cloned()),
                (_, Some(_)) => zone["initial"] = cards.clone(),
                _ => {}
            }
        }
    }
}

/// The score as it stands for every seat. Nobody is shown it as it is: see
/// `scoring::shown`.
pub fn score_now(session: Value) -> Result<Value, String> {
    let mut runner = Runner::from_session(session)?;
    let seats = runner.scored_seats();
    Ok(runner.score_sheet(&seats))
}

/// The seats that meet what each row needs, as the table stands.
pub(crate) fn needs_now(
    session: Value,
    seats: &[String],
    rows: &[Value],
) -> Result<Vec<Vec<String>>, String> {
    let mut runner = Runner::from_session(session)?;
    let met = runner.as_each(seats, |runner| {
        rows.iter().map(|row| runner.fits(row)).collect::<Vec<_>>()
    });
    let who = |at: usize| {
        let fits = seats.iter().zip(&met).filter(|(_, fits)| fits[at]);
        fits.map(|(seat, _)| seat.clone()).collect()
    };
    Ok((0..rows.len()).map(who).collect())
}
