//! Reading the numbers that score for every seat, and ending the game on them.
use super::*;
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
            let settled = scoring::settle(&doc, sheet, &ending, &met);
            if self.ended.is_null() {
                self.ended = json!(scoring::outcome(&settled));
                self.events
                    .push(json!({"id": self.ended, "for": "scenario", "payload": {}}));
            }
            kept["settled"] = settled;
        }
        self.scorebook = kept;
    }
}

/// The score as it stands for every seat. Nobody is shown it as it is: see
/// `scoring::shown`.
pub fn score_now(session: Value) -> Result<Value, String> {
    let mut runner = Runner::from_session(session)?;
    let seats = runner.scored_seats();
    Ok(runner.score_sheet(&seats))
}
