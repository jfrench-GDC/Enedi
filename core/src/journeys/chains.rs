//! Finds effects that would set each other off forever. Ending a turn would
//! then be refused for good, so the book is refused before anyone plays it.
use super::{Effect, Journeys};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

/// How many rounds of arrivals and filled clocks may follow one action.
/// Drawing through a large deck one card at a time is long, and does end.
pub(crate) const LONGEST_SETTLE: usize = 512;
/// A personal clock runs once for each character, so the party size matters.
const LARGEST_PARTY: usize = 6;

struct Clock {
    least: i64,
    most: Option<i64>,
    personal: bool,
}

struct Clocks<'a> {
    book: &'a Journeys,
    meta: BTreeMap<&'a str, Clock>,
    party: usize,
    now: BTreeMap<(&'a str, usize), i64>,
}

impl<'a> Clocks<'a> {
    /// The seat whose copy of this clock moves. A table clock has one copy.
    fn seat(&self, track: &str, actor: usize) -> usize {
        match self.meta.get(track) {
            Some(clock) if clock.personal => actor,
            _ => 0,
        }
    }

    fn turn(&mut self, track: &'a str, by: i64, actor: usize) {
        let seat = self.seat(track, actor);
        let Some(clock) = self.meta.get(track) else {
            return;
        };
        let most = clock.most.unwrap_or(i64::MAX).max(clock.least);
        let now = self.now.entry((track, seat)).or_insert(clock.least);
        *now = now.saturating_add(by).clamp(clock.least, most);
    }

    fn apply(&mut self, effect: &'a Effect, actor: usize) {
        match effect {
            Effect::Clock { track, by } => self.turn(track, *by, actor),
            Effect::Go { place } => {
                let book = self.book;
                for effect in book.place(place).into_iter().flat_map(|row| &row.enter) {
                    if let Effect::Clock { track, by } = effect {
                        self.turn(track, *by, actor);
                    }
                }
            }
            _ => {}
        }
    }

    /// Plays the alarms out as the table does. Returns the first alarm that is
    /// still ringing once no finite chain could be.
    fn endless(&mut self) -> Option<usize> {
        let book = self.book;
        let mut rung = BTreeSet::new();
        for left in (0..LONGEST_SETTLE).rev() {
            let mut first = None;
            for (index, alarm) in book.alarms.iter().enumerate() {
                let own = self.meta.get(alarm.track.as_str())?.personal;
                for actor in 0..if own { self.party } else { 1 } {
                    let at = self.now.get(&(alarm.track.as_str(), actor)).copied();
                    if at.is_none_or(|at| at < alarm.at) || rung.contains(&(index, actor)) {
                        continue;
                    }
                    first = first.or(Some(index));
                    if alarm.resets {
                        self.turn(&alarm.track, i64::MIN, actor);
                    } else {
                        rung.insert((index, actor));
                    }
                    for effect in &alarm.gives {
                        let once = match effect {
                            Effect::Clock { track, .. } => !self
                                .meta
                                .get(track.as_str())
                                .is_some_and(|row| row.personal),
                            _ => false,
                        };
                        if own || once {
                            self.apply(effect, actor);
                        } else {
                            for each in 0..self.party {
                                self.apply(effect, each);
                            }
                        }
                    }
                }
            }
            first?;
            if left == 0 {
                return first;
            }
        }
        None
    }
}

/// The alarm in a set of clocks that keep filling one another, if there is one.
pub(super) fn endless_alarm(book: &Journeys, doc: &Value) -> Option<usize> {
    let tracks = || doc["tracks"].as_array().into_iter().flatten();
    let meta = || {
        tracks()
            .filter_map(|row| {
                let clock = Clock {
                    least: row["min"].as_i64().unwrap_or(0),
                    most: row["max"].as_i64(),
                    personal: row["owner"] == "personal",
                };
                Some((row["id"].as_str()?, clock))
            })
            .collect::<BTreeMap<_, _>>()
    };
    // An alarm its clock cannot reach, or is always past, has its own message.
    let sound = book.alarms.iter().all(|alarm| {
        meta()
            .get(alarm.track.as_str())
            .is_some_and(|clock| alarm.at > clock.least)
    });
    if !sound || !book.alarms.iter().any(|alarm| alarm.resets) {
        return None;
    }
    let mut full: BTreeMap<&str, i64> = BTreeMap::new();
    for alarm in &book.alarms {
        let most = full.entry(&alarm.track).or_insert(alarm.at);
        *most = alarm.at.max(*most);
    }
    // Every clock full at once, then each filling alone, beside clocks that are
    // empty and beside clocks one segment short.
    let mut starts = vec![full.clone()];
    for track in full.keys() {
        for short in [false, true] {
            let start = full.iter().map(|(id, at)| match (id == track, short) {
                (true, _) => (*id, *at),
                (_, true) => (*id, at - 1),
                _ => (*id, i64::MIN),
            });
            starts.push(start.collect());
        }
    }
    (1..=LARGEST_PARTY).find_map(|party| {
        starts.iter().find_map(|start| {
            let mut clocks = Clocks {
                book,
                meta: meta(),
                party,
                now: BTreeMap::new(),
            };
            for (track, at) in start {
                for actor in 0..party {
                    let Some(clock) = clocks.meta.get(track) else {
                        continue;
                    };
                    let at = (*at).max(clock.least);
                    let seat = clocks.seat(track, actor);
                    clocks.now.insert((track, seat), at);
                }
            }
            clocks.endless()
        })
    })
}

/// Follows links from `start` and says whether they lead back to it.
fn returns<'a>(links: &BTreeSet<(&'a str, &'a str)>, start: &'a str) -> bool {
    let mut seen = BTreeSet::new();
    let mut next = vec![start];
    while let Some(at) = next.pop() {
        for (_, to) in links.iter().filter(|(from, _)| *from == at) {
            if *to == start {
                return true;
            }
            if seen.insert(*to) {
                next.push(to);
            }
        }
    }
    false
}

/// The arrival that keeps the same cards going round, if there is one. Drawing
/// again on every draw is allowed, because the pile runs out.
pub(super) fn endless_arrival(book: &Journeys) -> Option<usize> {
    let cards = book.cards.as_ref()?;
    let draws = |index: usize| {
        cards.triggers[index]
            .gives
            .iter()
            .filter_map(|effect| match effect {
                Effect::Draw { from, to, .. } => Some((from.as_str(), to.as_str())),
                _ => None,
            })
    };
    let sets_off = |index: usize| {
        let to: BTreeSet<&str> = draws(index).map(|(_, to)| to).collect();
        (0..cards.triggers.len())
            .filter(|next| to.contains(cards.triggers[*next].enters.as_str()))
            .collect::<Vec<_>>()
    };
    let reach: Vec<BTreeSet<usize>> = (0..cards.triggers.len())
        .map(|index| {
            let mut seen = BTreeSet::new();
            let mut next = sets_off(index);
            while let Some(at) = next.pop() {
                if seen.insert(at) {
                    next.extend(sets_off(at));
                }
            }
            seen
        })
        .collect();
    (0..reach.len()).find(|index| {
        if !reach[*index].contains(index) {
            return false;
        }
        // The arrivals that keep one another going, and the piles they empty.
        let ring = reach[*index]
            .iter()
            .filter(|other| reach[**other].contains(index));
        let mut moves: BTreeSet<(&str, &str)> = ring.flat_map(|other| draws(*other)).collect();
        let emptied: Vec<&str> = moves.iter().map(|(from, _)| *from).collect();
        for from in &emptied {
            if let Some(back) = cards.reshuffle.get(*from) {
                moves.insert((back, from));
            }
        }
        emptied.iter().any(|from| returns(&moves, from))
    })
}
