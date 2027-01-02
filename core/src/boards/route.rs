//! Which places a piece can reach, by which way, and what each way costs.

use super::map::{Crossing, Made, Map};
use super::model::*;
use super::Refusal;
use serde::{Deserialize, Serialize};
use std::cmp::Reverse;
use std::collections::{BTreeMap, BinaryHeap, HashMap};

/// Steps of work one question may take before it is refused.
pub(super) const MAX_WORK: usize = 500_000;
/// The most crossings a move can be held to.
pub const MAX_STEPS: u32 = 1_000;

/// Who is moving, and what this move may use.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields, default)]
pub struct Mover {
    /// The piece itself, so that it is not in its own way.
    pub piece: Option<String>,
    /// What it may spend. A kind that is not named may not be spent at all. With
    /// no allowance, every price can be paid. On a measured layout a whole unit
    /// at price 1 uses as many as the unit has parts.
    pub allowance: Option<Price>,
    /// The most crossings of one move.
    pub steps: Option<u32>,
    /// It must make exactly that many, as after a roll.
    pub exact: bool,
    /// It may cross straight back to the place it just left.
    pub may_turn_back: bool,
    /// Places with one of these tags cannot be entered.
    pub barred: Vec<String>,
    /// Paid on entering a place with the tag, on top of its price.
    pub extra: BTreeMap<String, Price>,
    /// Pieces with one of these tags do not stop it from going through.
    pub passes: Vec<String>,
    /// Its round base on a measured layout, in parts.
    pub radius: i64,
}

impl Default for Mover {
    fn default() -> Self {
        Self {
            piece: None,
            allowance: None,
            steps: None,
            exact: false,
            may_turn_back: true,
            barred: Vec::new(),
            extra: BTreeMap::new(),
            passes: Vec::new(),
            radius: 0,
        }
    }
}

/// One crossing of a path. `by` may be left out where only one leads there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, schemars::JsonSchema)]
#[serde(deny_unknown_fields)]
pub struct Step {
    pub to: String,
    #[serde(default)]
    pub by: Option<String>,
}

/// A place where the move may end, and one way to get there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Arrival {
    pub place: String,
    pub cost: Price,
    /// How often the way met each mark.
    pub marks: BTreeMap<String, u32>,
    pub path: Vec<Step>,
}

/// A mover read against one map.
pub(super) struct Going<'a> {
    map: &'a Map,
    mover: &'a Mover,
    /// The board's kinds of price, then any that only this mover pays.
    pub kinds: Vec<String>,
    pub allowance: Option<Vec<i64>>,
    extra: Vec<(&'a str, Vec<i64>)>,
}

/// One way to one place, kept until a better one is found.
struct Label {
    place: usize,
    cost: Vec<i64>,
    marks: Vec<u32>,
    steps: u32,
    before: Option<(usize, usize)>,
}

fn no(code: &'static str, text: impl Into<String>) -> Refusal {
    Refusal::new(code, text)
}

fn too_much_work() -> Refusal {
    let text = "This board has too many ways to work out every one. Give the move an allowance or a number of steps, or put a price on the free crossings.";
    no("TOO_MANY_WAYS", text)
}

impl<'a> Going<'a> {
    pub fn new(map: &'a Map, mover: &'a Mover) -> Result<Self, Refusal> {
        let allowed = |price: &Price| price.values().all(|n| (0..=MAX_PRICE).contains(n));
        // A measured allowance counts parts, so it may be larger than a price.
        let allowance = mover.allowance.iter().flat_map(|row| row.values());
        let mut allowance = allowance.map(|n| (0..=MAX_PRICE * MAX_COORDINATE).contains(n));
        if !allowance.all(|fits| fits) || !mover.extra.values().all(allowed) {
            let text = "That price or allowance is below 0 or too large.";
            return Err(no("BAD_PRICE", text));
        }
        if mover.steps.is_some_and(|steps| steps > MAX_STEPS) {
            let text = format!("A move may have at most {MAX_STEPS} steps.");
            return Err(no("BAD_STEPS", text));
        }
        if mover.exact && mover.steps.is_none() {
            return Err(no("BAD_STEPS", "An exact move needs its number of steps."));
        }
        if !(0..=MAX_COORDINATE).contains(&mover.radius) {
            return Err(no("BAD_SIZE", "That base is too large."));
        }
        let mut kinds = map.kinds.clone();
        for kind in mover.extra.values().flat_map(|price| price.keys()) {
            if !kinds.contains(kind) {
                kinds.push(kind.clone());
            }
        }
        if kinds.len() > MAX_KINDS {
            let text = format!("A move may use at most {MAX_KINDS} kinds of price.");
            return Err(no("BAD_PRICE", text));
        }
        let read = |price: &Price| -> Vec<i64> {
            let kinds = kinds.iter();
            kinds
                .map(|kind| price.get(kind).copied().unwrap_or(0))
                .collect()
        };
        let extra = mover.extra.iter();
        let extra = extra.map(|(tag, price)| (tag.as_str(), read(price)));
        Ok(Self {
            map,
            mover,
            extra: extra.collect(),
            allowance: mover.allowance.as_ref().map(read),
            kinds,
        })
    }

    pub fn others(&self, place: usize) -> impl Iterator<Item = &'a Piece> + '_ {
        let pieces = self.map.on[place]
            .iter()
            .map(|&n| &self.map.pieces[n].piece);
        pieces.filter(|piece| !self.is_mover(piece))
    }

    pub fn radius(&self) -> i64 {
        self.mover.radius
    }

    pub fn is_mover(&self, piece: &Piece) -> bool {
        self.mover.piece.as_deref() == Some(piece.id.as_str())
    }

    pub fn goes_through(&self, piece: &Piece) -> bool {
        piece.tags.iter().any(|tag| self.mover.passes.contains(tag))
    }

    fn enters(&self, place: usize) -> Result<(), Refusal> {
        let row = &self.map.places[place];
        let barred = |tag: &String| self.mover.barred.contains(tag);
        if !row.spot.enter || row.spot.tags.iter().any(barred) {
            return Err(no("NO_ENTRY", format!("{} cannot be entered.", row.id)));
        }
        let full = |piece: &Piece| piece.blocks == Blocks::Everything && !self.goes_through(piece);
        if self.others(place).any(full) {
            return Err(no("OCCUPIED", format!("Something stands on {}.", row.id)));
        }
        Ok(())
    }

    fn passes(&self, place: usize) -> Result<(), Refusal> {
        let row = &self.map.places[place];
        if !row.spot.pass {
            let text = format!("A move that enters {} ends there.", row.id);
            return Err(no("MUST_STOP", text));
        }
        let holds = |piece: &Piece| {
            let blocks = matches!(piece.blocks, Blocks::Passing | Blocks::Everything);
            blocks && !self.goes_through(piece)
        };
        if self.others(place).any(holds) {
            let text = format!("A piece on {} stops the move there.", row.id);
            return Err(no("MUST_STOP", text));
        }
        Ok(())
    }

    fn stops(&self, place: usize) -> Result<(), Refusal> {
        let row = &self.map.places[place];
        if !row.spot.stop {
            return Err(no("NO_STOP", format!("A move cannot end on {}.", row.id)));
        }
        let holds = |piece: &Piece| matches!(piece.blocks, Blocks::Stopping | Blocks::Everything);
        if self.others(place).any(holds) {
            return Err(no("OCCUPIED", format!("Something stands on {}.", row.id)));
        }
        let room = row.spot.room.map_or(usize::MAX, |room| room as usize);
        if self.others(place).count() >= room {
            return Err(no("FULL", format!("{} has no room left.", row.id)));
        }
        match row.spot.at {
            Some(point) => self.map.stands(self, row.surface, point),
            None => Ok(()),
        }
    }

    /// Whether a diagonal step may pass its corner.
    fn corner(&self, from: usize, to: usize) -> bool {
        let (start, end) = (&self.map.places[from], &self.map.places[to]);
        let Shape::Squares { diagonals, .. } = &self.map.surfaces[start.surface].shape else {
            return true;
        };
        let needed = match diagonals {
            Diagonals::No | Diagonals::Free => return true,
            Diagonals::OneClear => 1,
            Diagonals::BothClear => 2,
        };
        let (Some((a, b)), Some((c, d))) = (start.cell, end.cell) else {
            return true;
        };
        let side = |from: usize, to: usize| {
            let mut rows = self.map.out[from].iter();
            rows.any(|row| row.to == to && row.made == Made::Side && row.open)
        };
        let clear = |cell: (i64, i64)| {
            let middle = self.map.cells.get(&(start.surface, cell.0, cell.1));
            middle.is_some_and(|&middle| {
                let free = self.enters(middle).is_ok() && self.passes(middle).is_ok();
                free && side(from, middle) && side(middle, to)
            })
        };
        let count = [(c, b), (a, d)].into_iter().filter(|cell| clear(*cell));
        count.count() >= needed
    }

    /// The cost after one crossing, or why it cannot be made.
    fn cross(&self, from: usize, crossing: &Crossing, spent: &[i64]) -> Result<Vec<i64>, Refusal> {
        if !crossing.open {
            let (from, to) = (&self.map.places[from].id, &self.map.places[crossing.to].id);
            let text = format!("The way from {from} to {to} is closed.");
            return Err(no("CLOSED", text));
        }
        self.enters(crossing.to)?;
        if crossing.made == Made::Corner && !self.corner(from, crossing.to) {
            return Err(no("CORNER", "The corner between those squares is blocked."));
        }
        let place = &self.map.places[crossing.to];
        let mut cost = spent.to_vec();
        let mut pay = |price: &[i64]| {
            for (total, amount) in cost.iter_mut().zip(price) {
                *total += amount;
            }
        };
        pay(&crossing.price);
        pay(&place.price);
        for (tag, price) in &self.extra {
            if place.spot.tags.iter().any(|own| own == tag) {
                pay(price);
            }
        }
        self.affords(&cost)?;
        Ok(cost)
    }

    pub fn affords(&self, cost: &[i64]) -> Result<(), Refusal> {
        let allowance = self.allowance.iter().flatten();
        let short = cost
            .iter()
            .zip(allowance)
            .position(|(cost, has)| cost > has);
        short.map_or(Ok(()), |kind| {
            let text = format!("There is not enough {} for that.", self.kinds[kind]);
            Err(no("TOO_FAR", text))
        })
    }

    fn meet(&self, marks: &mut [u32], crossing: &Crossing) {
        let entered = &self.map.places[crossing.to].marks;
        for mark in crossing.marks.iter().chain(entered) {
            marks[*mark] = marks[*mark].saturating_add(1);
        }
    }

    fn marks(&self, marks: &[u32]) -> BTreeMap<String, u32> {
        let named = self.map.marks.iter().cloned().zip(marks.iter().copied());
        named.filter(|(_, count)| *count > 0).collect()
    }

    fn step(&self, from: usize, crossing: &Crossing) -> Step {
        Step {
            to: self.map.places[crossing.to].id.clone(),
            by: Some(self.map.crossing_id(from, crossing)),
        }
    }
}

impl Map {
    /// Every place where this move could end. A place comes more than once when
    /// its ways differ in a way that matters: one costs less of one kind and more
    /// of another, or meets other marks. Ways that cost the same and meet the
    /// same marks are shown once, and [`Map::walk`] still accepts the others. Going
    /// round to the start is shown only when it met a mark or the move is exact.
    ///
    /// The order and the chosen ways are the same on every machine.
    pub fn reach(&self, mover: &Mover, from: &Position) -> Result<Vec<Arrival>, Refusal> {
        let going = Going::new(self, mover)?;
        let start = self.start(from)?;
        let mut labels = vec![Label {
            place: start,
            cost: vec![0; going.kinds.len()],
            marks: vec![0; self.marks.len()],
            steps: 0,
            before: None,
        }];
        let mut waiting = BinaryHeap::from([Reverse((labels[0].cost.clone(), 0, 0))]);
        // The ways already settled, by everything that limits how one goes on.
        type Key = (usize, Vec<u32>, Option<u32>, Option<usize>);
        let mut settled: HashMap<Key, Vec<usize>> = HashMap::new();
        let mut found = Vec::new();
        let mut work = 0usize;
        while let Some(Reverse((_, steps, n))) = waiting.pop() {
            let label = &labels[n];
            let place = label.place;
            let previous = label.before.map(|(before, _)| labels[before].place);
            let key = (
                place,
                label.marks.clone(),
                mover.exact.then_some(steps),
                previous.filter(|_| !mover.may_turn_back),
            );
            let others = settled.entry(key).or_default();
            work += 1 + others.len();
            // Cheapest first, so an earlier way can beat this one and not the
            // other way about.
            let beaten = others.iter().any(|&other| {
                let other = &labels[other];
                let cheaper = other.cost.iter().zip(&label.cost).all(|(a, b)| a <= b);
                // A dearer way with fewer steps left behind it may still go further.
                cheaper && (mover.steps.is_none() || other.steps <= steps)
            });
            if work > MAX_WORK {
                return Err(too_much_work());
            }
            if beaten {
                continue;
            }
            others.push(n);
            let whole = !mover.exact || mover.steps == Some(steps);
            if steps > 0 && whole && going.stops(place).is_ok() {
                found.push(n);
            }
            let may_go_on = mover.steps.is_none_or(|most| steps < most);
            if !may_go_on || (steps > 0 && going.passes(place).is_err()) {
                continue;
            }
            for (row, crossing) in self.out[place].iter().enumerate() {
                work += 1;
                if !mover.may_turn_back && previous == Some(crossing.to) {
                    continue;
                }
                let Ok(cost) = going.cross(place, crossing, &labels[n].cost) else {
                    continue;
                };
                let mut marks = labels[n].marks.clone();
                going.meet(&mut marks, crossing);
                waiting.push(Reverse((cost.clone(), steps + 1, labels.len())));
                labels.push(Label {
                    place: crossing.to,
                    cost,
                    marks,
                    steps: steps + 1,
                    before: Some((n, row)),
                });
            }
        }
        self.arrivals(&going, &labels, found, work)
    }

    fn arrivals(
        &self,
        going: &Going,
        labels: &[Label],
        mut found: Vec<usize>,
        mut work: usize,
    ) -> Result<Vec<Arrival>, Refusal> {
        // A search can settle one place twice at one price, once by more steps.
        // The sort keeps the order they were settled in, which is cheapest first.
        found.sort_by_key(|&n| labels[n].place);
        let mut shown: Vec<usize> = Vec::new();
        for n in found {
            let label = &labels[n];
            let round = label.place == labels[0].place && !going.mover.exact;
            if round && label.marks.iter().all(|count| *count == 0) {
                continue;
            }
            let same = shown.iter().rev();
            let mut same = same.take_while(|&&other| labels[other].place == label.place);
            let repeats = same.any(|&other| {
                work += 1;
                let other = &labels[other];
                let cheaper = other.cost.iter().zip(&label.cost).all(|(a, b)| a <= b);
                cheaper && other.marks == label.marks
            });
            if !repeats {
                shown.push(n);
            }
            if work > MAX_WORK {
                return Err(too_much_work());
            }
        }
        let mut arrivals = Vec::new();
        for n in shown {
            // A stop whose way is too long to submit is not left out unsaid.
            let length = labels[n].steps as usize;
            work += length;
            if work > MAX_WORK || length > MAX_PATH {
                return Err(too_much_work());
            }
            let mut path = Vec::new();
            let mut at = &labels[n];
            while let Some((before, row)) = at.before {
                at = &labels[before];
                path.push(going.step(at.place, &self.out[at.place][row]));
            }
            path.reverse();
            arrivals.push(Arrival {
                place: self.places[labels[n].place].id.clone(),
                cost: self.to_price(&going.kinds, &labels[n].cost),
                marks: going.marks(&labels[n].marks),
                path,
            });
        }
        Ok(arrivals)
    }

    /// Checks one path in order, exactly as it was given. It is never swapped for
    /// a cheaper one. A refusal names the step that failed.
    pub fn walk(&self, mover: &Mover, from: &Position, path: &[Step]) -> Result<Arrival, Refusal> {
        self.follow(mover, from, path, (true, true))
    }

    /// Whether a piece may be put on a place, whatever the way there.
    pub fn may_stand(&self, piece: &str, place: &str) -> bool {
        let mover = Mover {
            piece: Some(piece.to_string()),
            ..Mover::default()
        };
        let stands = || {
            let going = Going::new(self, &mover)?;
            going.stops(self.place(place)?)
        };
        stands().is_ok()
    }

    /// One crossing of a longer way. `ends` says whether it is the first one, and
    /// the last one. The piece must be able to go on from where every other one
    /// starts, and to stop where the last one leads.
    pub fn cross(
        &self,
        mover: &Mover,
        from: &Position,
        step: &Step,
        ends: (bool, bool),
    ) -> Result<Arrival, Refusal> {
        self.follow(mover, from, std::slice::from_ref(step), ends)
    }

    fn follow(
        &self,
        mover: &Mover,
        from: &Position,
        path: &[Step],
        (first, last): (bool, bool),
    ) -> Result<Arrival, Refusal> {
        let going = Going::new(self, mover)?;
        let mut at = self.start(from)?;
        if path.is_empty() {
            return Err(no("NO_PATH", "A move needs at least one step."));
        }
        if path.len() > MAX_PATH {
            let text = format!("A path may have at most {MAX_PATH} steps.");
            return Err(no("TOO_LARGE", text));
        }
        let count = path.len() as u64;
        let most = mover.steps.map_or(u64::MAX, u64::from);
        if count > most || (mover.exact && count != most) {
            let word = if mover.exact { "exactly" } else { "at most" };
            return Err(no(
                "BAD_STEPS",
                format!("This move has {word} {most} steps."),
            ));
        }
        let mut cost = vec![0; going.kinds.len()];
        let mut marks = vec![0; self.marks.len()];
        let mut taken = Vec::new();
        let mut previous = None;
        for (n, step) in path.iter().enumerate() {
            let fail = |refusal: Refusal| refusal.at(n);
            if n > 0 || !first {
                going.passes(at).map_err(fail)?;
            }
            let to = self.place(&step.to).map_err(fail)?;
            if !mover.may_turn_back && previous == Some(to) {
                return Err(no("TURNED_BACK", "This move may not turn back.").at(n));
            }
            let wanted = |row: &&Crossing| {
                let by = step.by.as_ref();
                row.to == to && by.is_none_or(|by| *by == self.crossing_id(at, row))
            };
            let mut ways = self.out[at].iter().filter(wanted);
            let Some(crossing) = ways.next() else {
                let text = format!(
                    "No such way leads from {} to {}.",
                    self.places[at].id, step.to
                );
                return Err(no("NO_WAY", text).at(n));
            };
            if ways.next().is_some() {
                let text = format!("More than one way leads to {}. Name one.", step.to);
                return Err(no("WHICH_WAY", text).at(n));
            }
            cost = going.cross(at, crossing, &cost).map_err(fail)?;
            going.meet(&mut marks, crossing);
            taken.push(going.step(at, crossing));
            previous = Some(at);
            at = to;
        }
        if last {
            going
                .stops(at)
                .map_err(|refusal| refusal.at(path.len() - 1))?;
        }
        Ok(Arrival {
            place: self.places[at].id.clone(),
            cost: self.to_price(&going.kinds, &cost),
            marks: going.marks(&marks),
            path: taken,
        })
    }

    fn start(&self, from: &Position) -> Result<usize, Refusal> {
        let (place, _) = self.find(from)?;
        place.ok_or_else(|| {
            let text = "No crossing leaves from that point. Move to a named place first.";
            no("NO_WAY", text)
        })
    }
}
