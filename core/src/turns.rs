//! Rounds, phases and whose turn it is.
//!
//! A book that wants more than one shared End turn button lists its phases in
//! `turns.phases`. A round runs them in order. In a phase for each player the
//! seats act one after another, and in a phase for everyone they all act until
//! each has finished. Seats act in the order they sit, in reverse, with the first
//! player moving on each round, or by a number each of them has. A phase can go
//! round until everyone has passed, and it can name the only actions it allows. When
//! the last phase is over a new round begins, and what lasts for rounds counts down.
//! A `turn` step gives a seat another turn, takes its next one away, or ends the
//! phase or the round once the turn being played is over.
//! A phase can be one that is only played in a round where somebody chose it. It
//! is then played once, however many chose it, and a rule can ask whether this
//! player did and how many others. Whoever has passed can still take the actions
//! a phase keeps open after a pass.
//! A phase can also go round until a rule ends it. A rule can name who goes first
//! the next time the seats are put in order, and end a turn with the action taken.
//! `turns.kinds` sorts actions into kinds, such as a main and a bonus one. A kind
//! can have a limit for each turn, phase or round, and one that must be taken
//! before the turn is over. An action of no kind is free.
//! A book with no `turns` plays as it always has.

use std::collections::{BTreeMap, BTreeSet};

use serde_json::{json, Value};

use crate::{opponents, seats, teams};

/// The fields of `turns`, and of one phase.
pub const TURN_KEYS: [&str; 2] = ["phases", "kinds"];
pub const PHASE_KEYS: [&str; 9] = [
    "id",
    "label",
    "who",
    "opponents",
    "actions",
    "order",
    "until",
    "when",
    "after_pass",
];
pub const KIND_KEYS: [&str; 6] = ["id", "label", "actions", "limit", "per", "must"];
/// When what a player has used of a kind starts again.
pub const SPANS: [&str; 3] = ["turn", "phase", "round"];
/// A phase that goes round ends when everyone is out, or when all pass in a row.
/// One that is `ended` goes round until a `turn` step ends it.
pub const UNTILS: [&str; 3] = ["passed", "in_a_row", "ended"];
/// Who acts in a phase: one seat after another, all of them, or the opponents that
/// play by rules. A phase for each seat can take the `opponents` into its order too.
pub const ACTS: [&str; 3] = ["each", "everyone", OPPONENTS];
pub const OPPONENTS: &str = "opponents";
/// Orders that only need to know how the seats sit. Another is `{"by": number}`.
/// `choosers` has whoever chose the phase act first.
pub const ORDERS: [&str; 3] = ["reverse", "rotate", "choosers"];
/// A phase that waits until somebody chooses it.
pub const CHOSEN: &str = "chosen";
/// A phase of the first round alone, for what players settle as a game begins.
pub const FIRST: &str = "first";

/// What a `turn` step can do. The first five are about one seat.
pub const DOES: [&str; 8] = [
    "again",
    "skip",
    "more",
    "choose_phase",
    "first",
    "done",
    "end_phase",
    "end_round",
];

/// Where a table stands in its round.
#[derive(Clone, Debug, PartialEq)]
pub struct Now<'a> {
    pub round: u64,
    at: usize,
    phase: &'a Value,
    rows: &'a [Value],
    /// Seats that have had their turn, this time round.
    done: Vec<String>,
    /// Seats that are out until the phase is over.
    passed: Vec<String>,
    /// How the seats sit, and the order they act in here.
    seats: Vec<String>,
    /// The opponents in play, and what each is called.
    foes: Vec<String>,
    called: Value,
    order: Vec<String>,
    /// What a rule worked the order out as when this phase began.
    ranked: Value,
    /// The seat playing a turn a rule gave it, and the seats still owed one.
    up: Option<String>,
    extra: Vec<String>,
    /// Seats that miss their next turn, once for each time they are here.
    skip: Vec<String>,
    /// What is over once a seat ends its turn: the `phase` or the whole `round`.
    stop: BTreeMap<String, String>,
    kinds: &'a [Value],
    /// How often each seat used a kind, and how much more of it a rule gave.
    used: Counts,
    more: Counts,
    /// Characters that are out of the game.
    out: Vec<String>,
    /// Rounds that were over because seats left, and are not counted yet.
    owed: u64,
    /// The seats that chose each phase of this round.
    chose: BTreeMap<String, Vec<String>>,
    /// Who goes first, and since which round. The next one takes over when the
    /// seats are put in order again.
    lead: Option<(String, u64)>,
    first: Option<String>,
    /// The seat whose turn ends with the action it is taking.
    over: Option<String>,
}

/// A number for each kind and seat.
type Counts = BTreeMap<String, BTreeMap<String, i64>>;

fn counts(kept: &Value) -> Counts {
    serde_json::from_value(kept.clone()).unwrap_or_default()
}

fn count(rows: &Counts, kind: &str, seat: &str) -> i64 {
    rows.get(kind)
        .and_then(|row| row.get(seat))
        .copied()
        .unwrap_or(0)
}

fn label(row: &Value) -> &str {
    let id = row["id"].as_str().unwrap_or("");
    let label = row["label"].as_str();
    label.filter(|text| !text.trim().is_empty()).unwrap_or(id)
}

fn names(rows: &Value) -> Vec<String> {
    let rows = rows.as_array().into_iter().flatten();
    rows.filter_map(Value::as_str).map(str::to_string).collect()
}

fn phases(document: &Value) -> &[Value] {
    let rows = document["turns"]["phases"].as_array();
    rows.map_or(&[], Vec::as_slice)
}

fn kinds(document: &Value) -> &[Value] {
    let rows = document["turns"]["kinds"].as_array();
    rows.map_or(&[], Vec::as_slice)
}

/// Whether this book says whose turn it is.
pub fn used(document: &Value) -> bool {
    !phases(document).is_empty()
}

/// Where the table stands. `None` for a book that sets no turns, and for a
/// table with nobody at it. `book` is a document or a seat's view of one.
pub fn now<'a>(book: &'a Value, seating: &Value, seats: &[String]) -> Option<Now<'a>> {
    let rows = phases(book);
    let seats = seats::order(seating, seats);
    if rows.is_empty() || seats.is_empty() {
        return None;
    }
    let kept = &seating["turn"];
    let at = kept["phase"].as_str();
    let at = at.and_then(|id| rows.iter().position(|row| row["id"] == id));
    // A phase that is gone from the book starts the round's first one.
    let kept = at.map_or(&Value::Null, |_| kept);
    let at = at.unwrap_or(0);
    let phase = &rows[at];
    let round = seating["turn"]["round"].as_u64().unwrap_or(1).max(1);
    let mut now = Now {
        round,
        at,
        phase,
        rows,
        done: names(&kept["done"]),
        passed: names(&kept["passed"]),
        order: Vec::new(),
        seats,
        foes: opponents::here(seating),
        called: json!(opponents::roster(seating)),
        ranked: kept["order"].clone(),
        up: kept["up"].as_str().map(str::to_string),
        extra: names(&kept["extra"]),
        skip: names(&kept["skip"]),
        stop: serde_json::from_value(kept["stop"].clone()).unwrap_or_default(),
        kinds: kinds(book),
        used: counts(&kept["used"]),
        more: counts(&kept["more"]),
        out: teams::out(seating),
        owed: seating["turn"]["owed"].as_u64().unwrap_or(0),
        chose: serde_json::from_value(kept["chose"].clone()).unwrap_or_default(),
        lead: serde_json::from_value(seating["turn"]["lead"].clone()).unwrap_or_default(),
        first: kept["first"].as_str().map(str::to_string),
        over: kept["over"].as_str().map(str::to_string),
    };
    now.sit();
    now.up = now.up.filter(|seat| now.order.contains(seat));
    if now.acting().is_empty() {
        // Whoever still had to act has left the table, so the phase goes on without them.
        now.settle();
        now.owed += now.round - round;
    }
    Some(now)
}

/// Begin the rounds again at the first one, as a new hand or match does. Whoever
/// is named goes first, and with nobody named it is whoever sits first.
pub fn restart(seating: &mut Value, first: Option<&str>) {
    seating["turn"] = json!({"round": 1});
    if let Some(seat) = first {
        seating["turn"]["lead"] = json!([seat, 1]);
    }
}

impl Now<'_> {
    /// Put the seats in the order they act in during this phase. Whoever leads
    /// is the first of them, and the others follow as they sit.
    fn sit(&mut self) {
        let mut order = match self.phase["who"] == OPPONENTS {
            true => Vec::new(),
            false => self.seats.clone(),
        };
        if self.phase["who"] == OPPONENTS || self.phase["opponents"] == true {
            order.extend(self.foes.iter().cloned());
        }
        if self.phase["order"] == "reverse" {
            order.reverse();
        }
        let (lead, since) = (self.lead.as_ref()).map_or(("", 1), |(seat, round)| (seat, *round));
        if let Some(at) = order.iter().position(|seat| seat == lead) {
            order.rotate_left(at);
        }
        match self.phase["order"].as_str() {
            Some("reverse") => {}
            Some("rotate") => {
                let by = self.round.saturating_sub(since) % order.len().max(1) as u64;
                order.rotate_left(by as usize);
            }
            Some("choosers") => {
                let chose = self.chose.get(self.phase["id"].as_str().unwrap_or(""));
                order.sort_by_key(|seat| !chose.is_some_and(|first| first.contains(seat)));
            }
            _ => {
                // A seat that joined since the order was worked out acts last.
                let ranked = names(&self.ranked);
                let place = |seat: &String| ranked.iter().position(|name| name == seat);
                order.sort_by_key(|seat| place(seat).unwrap_or(ranked.len()));
            }
        }
        self.order = order;
    }

    /// Whoever a rule named goes first from here on.
    fn lead(&mut self) {
        if let Some(seat) = self.first.take() {
            self.lead = Some((seat, self.round));
        }
    }

    /// The seat whose turn a rule ends once the action is over.
    pub fn over(&self) -> Option<&str> {
        self.over.as_deref()
    }

    /// The number that puts this phase's seats in order, while it is not worked out.
    pub fn unranked(&self) -> Option<&Value> {
        let by = &self.phase["order"]["by"];
        (!by.is_null() && self.ranked.is_null()).then_some(by)
    }

    /// Put the seats in order by the number each has. Equal ones act as they sit.
    pub fn rank(mut self, mut numbers: Vec<i64>) -> Value {
        if self.phase["order"]["low"] != true {
            numbers.iter_mut().for_each(|n| *n = n.saturating_neg());
        }
        let mut rows: Vec<(i64, String)> = numbers.into_iter().zip(self.order.clone()).collect();
        rows.sort_by_key(|(number, _)| *number);
        let order: Vec<String> = rows.into_iter().map(|(_, seat)| seat).collect();
        self.ranked = json!(order);
        self.order = order;
        // Somebody always begins a phase that goes by a number.
        while self.left().count() > 1 && self.misses() {}
        self.kept()
    }

    /// Do what a `turn` step says, and give back what the table keeps.
    pub fn give(mut self, step: &Value, seat: &str, amount: i64) -> Result<Value, String> {
        let does = step["do"].as_str().unwrap_or("");
        let about = matches!(does, "again" | "skip" | "more" | "choose_phase" | "first");
        if about && !self.order.iter().any(|name| name == seat) {
            return Err("Only a player can do this to a turn".into());
        }
        match does {
            "again" => self.extra.push(seat.to_string()),
            "skip" => self.skip.push(seat.to_string()),
            "first" => self.first = Some(seat.to_string()),
            // A turn that is not being played has no end to bring forward.
            "done" if self.acting().contains(&seat) => self.over = Some(seat.to_string()),
            "done" => {}
            "end_phase" => {
                let stop = self.stop.entry(seat.to_string());
                stop.or_insert_with(|| "phase".into());
            }
            "end_round" => drop(self.stop.insert(seat.to_string(), "round".into())),
            "more" => {
                let kind = step["kind"].as_str().unwrap_or("").to_string();
                let held = self.more.entry(kind).or_default();
                *held.entry(seat.to_string()).or_default() += amount;
            }
            "choose_phase" => {
                let at = (self.rows.iter()).position(|row| row["id"] == step["phase"]);
                let at = at.filter(|at| self.rows[*at]["when"] == CHOSEN);
                let at = at.ok_or("Choose a phase that is played when somebody chooses it")?;
                if at <= self.at {
                    let name = label(&self.rows[at]);
                    return Err(format!("It is too late to choose {name} this round"));
                }
                let id = self.rows[at]["id"].as_str().unwrap_or("").to_string();
                let held = self.chose.entry(id).or_default();
                if !held.iter().any(|name| name == seat) {
                    held.push(seat.to_string());
                }
            }
            _ => return Err("Choose what happens to the turn".into()),
        }
        Ok(self.kept())
    }

    /// Whether the seat whose turn comes next misses it.
    fn misses(&mut self) -> bool {
        let Some(seat) = self.acting().first().map(|seat| seat.to_string()) else {
            return false;
        };
        let Some(at) = self.skip.iter().position(|name| *name == seat) else {
            return false;
        };
        self.skip.remove(at);
        match self.up.is_some() {
            true => self.up = None,
            false => self.done.push(seat),
        }
        true
    }

    /// The characters in this phase, in the order they act.
    pub fn order(&self) -> &[String] {
        &self.order
    }

    /// Whether this phase goes round until every player has passed.
    pub fn passes(&self) -> bool {
        let passes = self.phase["until"]
            .as_str()
            .is_some_and(|until| until != "ended");
        passes && self.phase["who"] != "everyone"
    }

    /// Who chose this phase, of those still at the table.
    fn choosers(&self) -> Vec<&str> {
        let held = self.chose.get(self.phase["id"].as_str().unwrap_or(""));
        let held = held.into_iter().flatten();
        let here = |seat: &&String| self.order.contains(seat);
        held.filter(here).map(String::as_str).collect()
    }

    /// Read one of [`refs`] for a seat. `None` for any other name.
    pub fn read(&self, name: &str, seat: &str) -> Option<i64> {
        match name {
            "turn.round" => i64::try_from(self.round).ok(),
            "turn.chose" => Some(self.choosers().contains(&seat).into()),
            "turn.choosers" => i64::try_from(self.choosers().len()).ok(),
            _ => None,
        }
    }

    /// Whether a seat that has passed can still take this action.
    fn after_pass(&self, seat: &str, action: &str) -> bool {
        self.passed.iter().any(|name| name == seat)
            && names(&self.phase["after_pass"])
                .iter()
                .any(|id| id == action)
    }

    fn kind_of(&self, action: &str) -> Option<&Value> {
        let has = |row: &&Value| names(&row["actions"]).iter().any(|id| id == action);
        self.kinds.iter().find(has)
    }

    /// How much of a kind a seat has left, where there is a limit.
    fn left_of(&self, kind: &Value, seat: &str) -> Option<i64> {
        let id = kind["id"].as_str().unwrap_or("");
        let limit = kind["limit"].as_i64()?;
        Some(limit + count(&self.more, id, seat) - count(&self.used, id, seat))
    }

    /// This seat takes an action, or takes it back.
    pub fn take(mut self, seat: &str, action: &str, by: i64) -> Option<Value> {
        let id = self.kind_of(action)?["id"].as_str()?.to_string();
        let held = self.used.entry(id).or_default();
        let held = held.entry(seat.to_string()).or_default();
        *held = (*held + by).max(0);
        Some(self.kept())
    }

    /// What this seat has to do before its turn is over, if it can do it. A pass
    /// stands in for what every turn asks, and not for what the phase or round does.
    pub fn owes(&self, seat: &str, pass: bool, can: impl Fn(&str) -> bool) -> Option<String> {
        if !self.acting().contains(&seat) {
            return None;
        }
        let here = names(&self.phase["actions"]);
        let owed = self.kinds.iter().find(|kind| {
            kind["must"] == true
                && !(pass && kind["per"].as_str().unwrap_or("turn") == "turn")
                && count(&self.used, kind["id"].as_str().unwrap_or(""), seat) == 0
                && (names(&kind["actions"]).iter())
                    .any(|id| (here.is_empty() || here.contains(id)) && can(id))
        })?;
        Some(format!("Take a {} first", label(owed)))
    }

    /// Start a kind's count again where its turn, phase or round is over.
    fn start_again(&mut self, spans: &[&str], seat: Option<&str>) {
        for kind in self.kinds {
            let per = kind["per"].as_str().unwrap_or("turn");
            let Some(id) = kind["id"].as_str().filter(|_| spans.contains(&per)) else {
                continue;
            };
            for rows in [&mut self.used, &mut self.more] {
                if let Some(row) = rows.get_mut(id) {
                    row.retain(|name, _| seat.is_some_and(|seat| seat != name));
                }
            }
        }
    }

    fn left(&self) -> impl Iterator<Item = &String> {
        let out = |seat: &&String| !self.done.contains(seat) && !self.passed.contains(seat);
        self.order.iter().filter(out)
    }

    /// The seats that may act, in the order they act.
    pub fn acting(&self) -> Vec<&str> {
        if let Some(seat) = &self.up {
            return vec![seat];
        }
        let left = self.left();
        let most = match self.phase["who"] == "everyone" {
            true => self.order.len(),
            false => 1,
        };
        left.take(most).map(String::as_str).collect()
    }

    /// The phase by its id.
    pub fn id(&self) -> &str {
        self.phase["id"].as_str().unwrap_or("")
    }

    pub fn phase(&self) -> &str {
        label(self.phase)
    }

    /// A character by its name here, or an opponent by its own.
    fn named<'b>(&'b self, seat: &'b str, names: &'b Value) -> &'b str {
        match name_of(seat, names) {
            id if id == seat => name_of(seat, &self.called),
            name => name,
        }
    }

    /// The opponent that acts now, if it is not a player's turn.
    pub fn opponent(&self) -> Option<&str> {
        let first = self.acting().first().copied()?;
        self.foes
            .iter()
            .map(String::as_str)
            .find(|name| *name == first)
    }

    fn is_out(&self, seat: &str) -> bool {
        self.out.iter().any(|name| name == seat)
    }

    /// Why this seat may not end its turn or act at all, if it may not.
    pub fn waits(&self, seat: &str, names: &Value) -> Option<String> {
        if self.is_out(seat) {
            return Some(teams::OUT.into());
        }
        let acting = self.acting();
        if acting.contains(&seat) || !self.order.iter().any(|name| name == seat) {
            return None;
        }
        if self.passed.iter().any(|name| name == seat) {
            return Some("You have passed".into());
        }
        if self.phase["who"] == "everyone" {
            return Some("Waiting for the other players to finish".into());
        }
        let first = acting.first().copied().unwrap_or("");
        Some(format!("It is {}'s turn", self.named(first, names)))
    }

    /// Why this seat may not take this action now, if it may not.
    pub fn refuses(&self, seat: &str, action: &str, names: &Value) -> Option<String> {
        let open = self.after_pass(seat, action);
        if let Some(reason) = self
            .waits(seat, names)
            .filter(|_| !open || self.is_out(seat))
        {
            return Some(reason);
        }
        let allowed = self.phase["actions"].as_array().filter(|_| !open);
        if allowed.is_some_and(|rows| !rows.iter().any(|id| id == action)) {
            return Some(format!("Not in the {} phase", self.phase()));
        }
        let kind = self.kind_of(action)?;
        let per = kind["per"].as_str().unwrap_or("turn");
        (self.order.iter().any(|name| name == seat) && self.left_of(kind, seat)? <= 0)
            .then(|| format!("No {} left this {per}", label(kind)))
    }

    /// This seat has finished, or passes. What the table keeps, and how many
    /// rounds are over: more than one only where nobody had a turn in between.
    pub fn end(mut self, seat: &str, pass: bool) -> (Value, u64) {
        // Whoever runs the table can end the turn of a seat that does not.
        let seat = match self.order.iter().any(|name| name == seat) {
            true => seat.to_string(),
            false => self.acting().first().copied().unwrap_or("").to_string(),
        };
        self.over = None;
        let stop = self.stops(&seat);
        let given = self.up.take().is_some();
        self.start_again(&["turn"], Some(&seat));
        let in_a_row = self.phase["until"] == "in_a_row";
        let passes = pass && self.passes();
        if in_a_row && !passes {
            self.passed.clear();
        }
        // A turn on top of their own leaves their own as it was.
        if !given && (in_a_row || !passes) {
            self.done.push(seat.clone());
        }
        if passes {
            self.passed.push(seat);
        }
        let began = self.round;
        match stop.as_deref() {
            Some("round") => self.next_phase(true),
            Some(_) => self.next_phase(false),
            None => self.follow(),
        }
        self.settle();
        let over = self.round - began + std::mem::take(&mut self.owed);
        (self.kept(), over)
    }

    /// Go on until a seat has a turn: past those who miss theirs, and past a
    /// phase with nobody left in it.
    fn settle(&mut self) {
        loop {
            if self.acting().is_empty() {
                self.again_or_next();
            } else if self.unranked().is_some() || !self.misses_any() {
                return;
            }
        }
    }

    /// What ends with this seat's turn. What another seat asked for waits for
    /// that seat, unless it has no turn to end.
    fn stops(&mut self, seat: &str) -> Option<String> {
        let waiting: Vec<String> = self.acting().into_iter().map(str::to_string).collect();
        let due = |by: &String| by == seat || !waiting.contains(by);
        let ends = self.stop.iter().filter(|(by, _)| due(by));
        let ends = ends.map(|(_, what)| what.clone()).max()?;
        self.stop.retain(|by, _| !due(by));
        Some(ends)
    }

    /// The next turn a rule gave somebody, before the order goes on.
    fn follow(&mut self) {
        if self.phase["who"] == "everyone" {
            // Whoever has not finished yet keeps what is owed until then.
            let done = &mut self.done;
            self.extra.retain(|seat| {
                let at = done.iter().position(|name| name == seat);
                at.map(|at| done.remove(at)).is_none()
            });
            return;
        }
        while !self.extra.is_empty() {
            let seat = self.extra.remove(0);
            if !self.passed.contains(&seat) && self.order.contains(&seat) {
                self.up = Some(seat);
                return;
            }
        }
    }

    /// Everyone acts at once, so each one who misses this phase is out of it.
    fn misses_any(&mut self) -> bool {
        if self.phase["who"] != "everyone" {
            return self.misses();
        }
        let waiting: Vec<String> = self.left().cloned().collect();
        let Some((at, seat)) = (self.skip.iter().enumerate())
            .find(|(_, seat)| waiting.contains(seat))
            .map(|(at, seat)| (at, seat.clone()))
        else {
            return false;
        };
        self.skip.remove(at);
        self.done.push(seat);
        true
    }

    /// Nobody is left to act: whoever has not passed goes round again, or the
    /// phase is over.
    fn again_or_next(&mut self) {
        let out = |seat: &String| self.passed.contains(seat);
        let ended = self.phase["until"] == "ended";
        if !self.order.is_empty() && (ended || (self.passes() && !self.order.iter().all(out))) {
            self.done.clear();
            self.lead();
            self.sit();
            return;
        }
        self.next_phase(false);
    }

    fn next_phase(&mut self, round: bool) {
        self.done.clear();
        self.passed.clear();
        self.extra.clear();
        self.stop.clear();
        self.up = None;
        self.ranked = Value::Null;
        // A phase nobody chose is not played, nor the opening in a later round.
        let asked = |row: &Value| {
            let id = row["id"].as_str().unwrap_or("");
            match row["when"].as_str() {
                Some(CHOSEN) => self.chose.get(id).is_some_and(|seats| !seats.is_empty()),
                Some(FIRST) => self.round == 1,
                _ => true,
            }
        };
        let next = (self.at + 1..self.rows.len()).find(|at| asked(&self.rows[*at]));
        match next.filter(|_| !round) {
            Some(at) => self.at = at,
            None => {
                let opens = |row: &Value| row["when"].is_null();
                self.at = self.rows.iter().position(opens).unwrap_or(0);
                self.round += 1;
                self.chose.clear();
                self.start_again(&["round"], None);
            }
        }
        self.start_again(&["turn", "phase"], None);
        self.phase = &self.rows[self.at];
        self.lead();
        self.sit();
    }

    fn kept(&self) -> Value {
        let mut kept = json!({"round": self.round, "phase": self.phase["id"], "done": self.done});
        for (key, rows) in [
            ("passed", &self.passed),
            ("extra", &self.extra),
            ("skip", &self.skip),
        ] {
            if !rows.is_empty() {
                kept[key] = json!(rows);
            }
        }
        if let Some(up) = &self.up {
            kept["up"] = json!(up);
        }
        if !self.stop.is_empty() {
            kept["stop"] = json!(self.stop);
        }
        if let Some(lead) = &self.lead {
            kept["lead"] = json!(lead);
        }
        for (key, seat) in [("first", &self.first), ("over", &self.over)] {
            if let Some(seat) = seat {
                kept[key] = json!(seat);
            }
        }
        if !self.chose.is_empty() {
            kept["chose"] = json!(self.chose);
        }
        if self.owed > 0 {
            kept["owed"] = json!(self.owed);
        }
        for (key, rows) in [("used", &self.used), ("more", &self.more)] {
            let rows = rows.iter().filter(|(_, row)| !row.is_empty());
            let rows: Value = rows.map(|(id, row)| (id.clone(), json!(row))).collect();
            if rows.as_object().is_some_and(|rows| !rows.is_empty()) {
                kept[key] = rows;
            }
        }
        if !self.ranked.is_null() {
            kept["order"] = self.ranked.clone();
        }
        kept
    }

    /// What every seat sees of it.
    pub fn shown(&self, names: &Value) -> Value {
        let acting = self.acting();
        let who: Vec<Value> = acting
            .iter()
            .map(|seat| json!({"id": seat, "name": self.named(seat, names)}))
            .collect();
        let whose = match (self.phase["who"] == "everyone", acting.as_slice()) {
            (false, [seat]) => format!("{}'s turn", self.named(seat, names)),
            _ => {
                let names: Vec<&str> = acting.iter().map(|seat| self.named(seat, names)).collect();
                format!("{} to finish", names.join(", "))
            }
        };
        let mut says = format!("Round {} · {} · {whose}", self.round, self.phase());
        if let (false, [seat]) = (self.phase["who"] == "everyone", acting.as_slice()) {
            for kind in self.kinds {
                if let Some(left) = self.left_of(kind, seat) {
                    says += &format!(" · {}: {} left", label(kind), left.max(0));
                }
            }
        }
        let chose: Vec<&str> = (self.choosers().into_iter())
            .map(|seat| self.named(seat, names))
            .collect();
        if !chose.is_empty() {
            says += &format!(" · chosen by {}", chose.join(", "));
        }
        json!({"round": self.round, "phase": self.phase(), "acting": who, "says": says})
    }
}

pub(crate) fn name_of<'a>(seat: &'a str, names: &'a Value) -> &'a str {
    let mut rows = names.as_array().into_iter().flatten();
    rows.find(|row| row["id"] == seat)
        .and_then(|row| row["name"].as_str())
        .unwrap_or(seat)
}

/// The numbers a rule can read about the round, and what each is called.
pub fn refs(document: &Value) -> Vec<(String, String)> {
    if !used(document) {
        return Vec::new();
    }
    let mut out = vec![("turn.round", "Which round it is")];
    if phases(document).iter().any(|phase| phase["when"] == CHOSEN) {
        out.push(("turn.chose", "Chose this phase (1 or 0)"));
        out.push(("turn.choosers", "How many players chose this phase"));
    }
    let owned = |(id, label): (&str, &str)| (id.to_string(), label.to_string());
    out.into_iter().map(owned).collect()
}

/// What is wrong with the steps that change a turn, and where.
pub fn step_faults(document: &Value) -> Vec<(String, &'static str)> {
    fn walk(document: &Value, steps: &Value, path: &str, out: &mut Vec<(String, &'static str)>) {
        for (index, step) in steps.as_array().into_iter().flatten().enumerate() {
            let at = format!("{path}.{index}");
            if step["op"] == "turn" {
                if !step["do"].as_str().is_some_and(|does| DOES.contains(&does)) {
                    out.push((format!("{at}.do"), "choose what happens to the turn"));
                }
                let listed = kinds(document)
                    .iter()
                    .any(|kind| kind["id"] == step["kind"]);
                if step["do"] == "more" && !listed {
                    out.push((format!("{at}.kind"), "choose a kind of action"));
                }
                let waits = |row: &Value| row["when"] == CHOSEN && row["id"] == step["phase"];
                if step["do"] == "choose_phase" && !phases(document).iter().any(waits) {
                    let text = "choose a phase that is played when somebody chooses it";
                    out.push((format!("{at}.phase"), text));
                }
                if !used(document) {
                    out.push((at.clone(), "add a phase on the Setup and turns page first"));
                }
            }
            for key in ["steps", "then", "else"] {
                walk(document, &step[key], &format!("{at}.{key}"), out);
            }
        }
    }
    fn any(steps: &Value, is: &dyn Fn(&Value) -> bool) -> bool {
        steps.as_array().into_iter().flatten().any(|step| {
            (step["op"] == "turn" && is(step))
                || (["steps", "then", "else"].iter()).any(|key| any(&step[key], is))
        })
    }
    let mut out = Vec::new();
    let rules = document["procedures"].as_array().into_iter().flatten();
    for row in rules.clone() {
        let id = row["id"].as_str().unwrap_or("?");
        let path = format!("procedures.{id}.steps");
        walk(document, &row["steps"], &path, &mut out);
    }
    // A phase that waits for a choice nobody can make is never played, and one
    // that only a rule ends needs such a rule.
    let does = |is: &dyn Fn(&Value) -> bool| rules.clone().any(|row| any(&row["steps"], is));
    let ends = does(&|step| matches!(step["do"].as_str(), Some("end_phase" | "end_round")));
    for (index, phase) in phases(document).iter().enumerate() {
        let chooses = |step: &Value| step["do"] == "choose_phase" && step["phase"] == phase["id"];
        let at = format!("turns.phases.{index}");
        if phase["when"] == CHOSEN && !does(&chooses) {
            let text = "no action chooses this phase yet, so it is never played";
            out.push((format!("{at}.when"), text));
        }
        if phase["until"] == "ended" && !ends {
            let text = "no action ends the phase or the round yet, so this phase never ends";
            out.push((format!("{at}.until"), text));
        }
    }
    out
}

/// What is wrong with the turns an author wrote, and where.
pub fn faults(document: &Value, actions: &BTreeSet<String>) -> Vec<(String, &'static str)> {
    let mut out = Vec::new();
    let Some(turns) = document["turns"].as_object() else {
        if document.get("turns").is_some_and(|turns| !turns.is_null()) {
            out.push(("turns".into(), "list the phases of a round"));
        }
        return out;
    };
    let mut fault = |at: String, text: &'static str| out.push((at, text));
    for key in turns
        .keys()
        .filter(|key| !TURN_KEYS.contains(&key.as_str()))
    {
        fault(format!("turns.{key}"), "turns have no such field");
    }
    if phases(document).is_empty() {
        fault("turns.phases".into(), "a round needs at least one phase");
    }
    let mut seen = BTreeSet::new();
    let always = phases(document)
        .iter()
        .position(|row| row["when"].is_null());
    for (index, phase) in phases(document).iter().enumerate() {
        let at = format!("turns.phases.{index}");
        for key in phase.as_object().into_iter().flatten().map(|(key, _)| key) {
            if !PHASE_KEYS.contains(&key.as_str()) {
                fault(format!("{at}.{key}"), "a phase has no such field");
            }
        }
        let id = phase["id"].as_str().unwrap_or("").trim();
        if id.is_empty() || !seen.insert(id) {
            fault(format!("{at}.id"), "each phase needs an id of its own");
        }
        if !phase["who"].as_str().is_some_and(|who| ACTS.contains(&who)) {
            fault(format!("{at}.who"), "choose who acts in this phase");
        }
        let mixed = &phase["opponents"];
        if !mixed.is_null() && (!mixed.is_boolean() || phase["who"] != "each") {
            let text = "only a phase with one player after another can have opponents among them";
            fault(format!("{at}.opponents"), text);
        }
        if (mixed == true || phase["who"] == OPPONENTS) && !opponents::used(document) {
            fault(format!("{at}.who"), "add an opponent to this book first");
        }
        let order = &phase["order"];
        let listed = order.as_str().is_some_and(|name| ORDERS.contains(&name));
        if !order.is_null() && !listed && !order["by"].is_object() {
            fault(format!("{at}.order"), "choose the order players act in");
        }
        let until = &phase["until"];
        let listed = until.as_str().is_some_and(|until| UNTILS.contains(&until));
        if !until.is_null() && (!listed || phase["who"] == "everyone") {
            fault(
                format!("{at}.until"),
                "only a phase with one player after another can go round until all have passed",
            );
        }
        let when = &phase["when"];
        if !when.is_null() && when != CHOSEN && when != FIRST {
            fault(format!("{at}.when"), "choose when this phase is played");
        } else if when == CHOSEN && always.is_none_or(|always| index < always) {
            let text = "a round begins with a phase that is always played";
            fault(format!("{at}.when"), text);
        } else if when == FIRST && always.is_none_or(|always| always < index) {
            let text = "a phase of the first round alone comes before the others";
            fault(format!("{at}.when"), text);
        }
        let passes = until.as_str().is_some_and(|until| until != "ended");
        if !phase["after_pass"].is_null() && !passes {
            let text = "only a phase that goes round until all have passed has passes";
            fault(format!("{at}.after_pass"), text);
        }
        for key in ["actions", "after_pass"] {
            if phase[key].is_null() {
                continue;
            }
            let rows = phase[key].as_array();
            if rows.is_none_or(Vec::is_empty) {
                let text = "choose an action, or allow every one";
                fault(format!("{at}.{key}"), text);
            }
            for (n, id) in rows.into_iter().flatten().enumerate() {
                if !id.as_str().is_some_and(|id| actions.contains(id)) {
                    let text = "choose an action players can take";
                    fault(format!("{at}.{key}.{n}"), text);
                }
            }
        }
    }
    if !phases(document).is_empty() {
        let for_players = |row: &Value| row["who"] != OPPONENTS && row["when"].is_null();
        if !phases(document).iter().any(for_players) {
            let text = "a round needs a phase that players always act in";
            fault("turns.phases".into(), text);
        }
        let acts = |row: &Value| row["who"] == OPPONENTS || row["opponents"] == true;
        if opponents::used(document) && !phases(document).iter().any(acts) {
            fault("opponents".into(), "no phase gives the opponents a turn");
        }
    }
    let (mut seen, mut sorted) = (BTreeSet::new(), BTreeSet::new());
    for (index, kind) in kinds(document).iter().enumerate() {
        let at = format!("turns.kinds.{index}");
        for key in kind.as_object().into_iter().flatten().map(|(key, _)| key) {
            if !KIND_KEYS.contains(&key.as_str()) {
                fault(format!("{at}.{key}"), "a kind of action has no such field");
            }
        }
        let id = kind["id"].as_str().unwrap_or("").trim();
        if id.is_empty() || !seen.insert(id) {
            fault(format!("{at}.id"), "each kind needs an id of its own");
        }
        let limit = &kind["limit"];
        if !limit.is_null() && !limit.as_i64().is_some_and(|n| (0..=99).contains(&n)) {
            fault(format!("{at}.limit"), "a limit is a whole number, 0 to 99");
        }
        let per = &kind["per"];
        if !per.is_null() && !per.as_str().is_some_and(|per| SPANS.contains(&per)) {
            fault(format!("{at}.per"), "start again each turn, phase or round");
        }
        if !kind["must"].is_null() && !kind["must"].is_boolean() {
            fault(format!("{at}.must"), "choose yes or no");
        }
        if kind["must"] == true && limit == 0 {
            fault(
                format!("{at}.must"),
                "a kind nobody can take cannot be a must",
            );
        }
        let rows = kind["actions"].as_array();
        if rows.is_none_or(Vec::is_empty) {
            fault(format!("{at}.actions"), "choose an action of this kind");
        }
        // Nobody has to take what no phase allows, so the must would never hold.
        let allows = |phase: &Value| {
            let here = names(&phase["actions"]);
            here.is_empty() || names(&kind["actions"]).iter().any(|id| here.contains(id))
        };
        if kind["must"] == true && !phases(document).iter().any(allows) {
            let text = "no phase allows an action of this kind, so nobody can take it";
            fault(format!("{at}.must"), text);
        }
        for (n, id) in rows.into_iter().flatten().enumerate() {
            if !id.as_str().is_some_and(|id| actions.contains(id)) {
                let at = format!("{at}.actions.{n}");
                fault(at, "choose an action players can take");
            } else if !sorted.insert(id.to_string()) {
                fault(format!("{at}.actions.{n}"), "an action has one kind");
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seats() -> Vec<String> {
        ["ada", "bo", "cy"].map(str::to_string).to_vec()
    }

    fn book() -> Value {
        json!({"turns": {"phases": [
            {"id": "trade", "label": "Trade", "who": "each", "actions": ["sell"]},
            {"id": "rest", "who": "everyone"}]}})
    }

    #[test]
    fn seats_take_turns_then_everyone_acts_and_a_round_ends() {
        let (book, seats, names) = (book(), seats(), json!([{"id": "bo", "name": "Bo"}]));
        let mut kept = json!({});
        let mut ended = Vec::new();
        for seat in ["ada", "bo", "cy", "cy", "ada", "bo"] {
            let now = now(&book, &kept, &seats).unwrap();
            assert_eq!(now.waits(seat, &names), None, "{seat}");
            let (turn, over) = now.end(seat, false);
            kept["turn"] = turn;
            ended.push(over);
        }
        assert_eq!(ended, [0, 0, 0, 0, 0, 1]);
        assert_eq!(
            kept["turn"],
            json!({"round": 2, "phase": "trade", "done": []})
        );
        kept["turn"]["done"] = json!(["ada"]);
        let now = now(&book, &kept, &seats).unwrap();
        assert_eq!(now.waits("ada", &names).unwrap(), "It is Bo's turn");
        assert_eq!(now.refuses("bo", "sell", &names), None);
        let other = now.refuses("bo", "sing", &names);
        assert_eq!(other.unwrap(), "Not in the Trade phase");
    }

    #[test]
    fn a_book_without_turns_has_none() {
        assert!(now(&json!({}), &json!({}), &seats()).is_none());
        assert!(now(&book(), &json!({}), &[]).is_none());
    }

    #[test]
    fn whoever_runs_the_table_ends_the_turn_of_the_seat_that_has_it() {
        let (book, seats) = (book(), seats());
        let (turn, _) = now(&book, &json!({}), &seats).unwrap().end("", false);
        assert_eq!(turn["done"], json!(["ada"]));
    }

    #[test]
    fn seats_act_in_the_order_the_phase_gives() {
        let who = |order: Value, kept: Value| -> Vec<String> {
            let book = json!({"turns": {"phases": [{"id": "go", "who": "each", "order": order}]}});
            now(&book, &kept, &seats()).unwrap().order().to_vec()
        };
        assert_eq!(who(json!("reverse"), json!({})), ["cy", "bo", "ada"]);
        let third = json!({"turn": {"round": 3, "phase": "go"}});
        assert_eq!(who(json!("rotate"), third), ["cy", "ada", "bo"]);

        let by = json!({"by": {"ref": "resource.speed"}});
        let book = json!({"turns": {"phases": [{"id": "go", "who": "each", "order": by.clone()}]}});
        let open = now(&book, &json!({}), &seats()).unwrap();
        assert!(open.unranked().is_some());
        let turn = open.rank(vec![1, 4, 4]);
        assert_eq!(turn["order"], json!(["bo", "cy", "ada"]));
        assert_eq!(who(by, json!({"turn": turn})), ["bo", "cy", "ada"]);
    }

    #[test]
    fn a_phase_goes_round_until_all_have_passed() {
        let phase = json!({"id": "bid", "who": "each", "until": "passed"});
        let book = json!({"turns": {"phases": [phase]}});
        let mut kept = json!({});
        let mut ended = Vec::new();
        for (seat, pass) in [
            ("ada", false),
            ("bo", true),
            ("cy", false),
            ("ada", true),
            ("cy", false),
            ("cy", true),
        ] {
            let now = now(&book, &kept, &seats()).unwrap();
            assert_eq!(now.acting(), [seat]);
            let (turn, over) = now.end(seat, pass);
            kept["turn"] = turn;
            ended.push(over);
        }
        assert_eq!(ended, [0, 0, 0, 0, 0, 1]);
        assert_eq!(
            kept["turn"],
            json!({"round": 2, "phase": "bid", "done": []})
        );
    }

    #[test]
    fn a_phase_goes_on_when_whoever_it_waited_for_leaves() {
        let (book, seats) = (book(), seats());
        let (ada, left) = (&seats[..1], &seats[..2]);
        let kept = json!({"turn": {"round": 1, "phase": "trade", "done": ["ada", "bo"]}});
        let open = now(&book, &kept, left).unwrap();
        assert_eq!((open.phase(), open.acting()), ("rest", vec!["ada", "bo"]));
        // The round that ended with them still counts, once the next turn is over.
        let kept = json!({"turn": {"round": 1, "phase": "rest", "done": ["ada"]}});
        let open = now(&book, &kept, ada).unwrap();
        assert_eq!((open.round, open.acting()), (2, vec!["ada"]));
        assert_eq!(open.end("ada", false).1, 1);
        let given = json!({"turn": {"round": 1, "phase": "trade", "done": ["ada"], "up": "cy"}});
        assert_eq!(now(&book, &given, left).unwrap().acting(), ["bo"]);
    }

    #[test]
    fn a_rule_gives_a_turn_takes_one_and_ends_a_phase_or_a_round() {
        let book = json!({"turns": {"phases": [
            {"id": "go", "who": "each"}, {"id": "rest", "who": "everyone"}]}});
        let seats = seats();
        let give = |kept: &Value, does: &str, seat: &str| {
            let now = now(&book, kept, &seats).unwrap();
            json!({"turn": now.give(&json!({"do": does}), seat, 1).unwrap()})
        };
        let end = |kept: &Value, seat: &str| {
            let now = now(&book, kept, &seats).unwrap();
            assert_eq!(now.waits(seat, &Value::Null), None, "{seat}");
            let (turn, over) = now.end(seat, false);
            (json!({"turn": turn}), over)
        };
        let acting = |kept: &Value| -> Vec<String> {
            let now = now(&book, kept, &seats).unwrap();
            now.acting().into_iter().map(str::to_string).collect()
        };
        // Cy goes next on a turn of their own, and Bo misses the one after.
        let kept = give(&give(&json!({}), "again", "cy"), "skip", "bo");
        let (kept, _) = end(&kept, "ada");
        assert_eq!(acting(&kept), ["cy"]);
        let (kept, _) = end(&kept, "cy");
        assert_eq!(acting(&kept), ["cy"], "the turn Cy had anyway");
        let (kept, _) = end(&kept, "cy");
        assert_eq!(kept["turn"]["phase"], "rest");

        // Everyone acts here. Two more turns are two more, and what Ada ends
        // waits for Ada.
        let kept = give(&give(&kept, "again", "bo"), "again", "bo");
        let (kept, _) = end(&give(&kept, "end_phase", "ada"), "cy");
        let (kept, _) = end(&kept, "bo");
        let (kept, _) = end(&kept, "bo");
        assert_eq!(acting(&kept), ["ada", "bo"]);
        let (kept, over) = end(&kept, "ada");
        assert_eq!((over, &kept["turn"]["round"]), (1, &json!(2)));
        let (kept, over) = end(&give(&kept, "end_round", "ada"), "ada");
        assert_eq!((over, acting(&kept)), (1, vec!["ada".to_string()]));
        assert_eq!(kept["turn"], json!({"round": 3, "phase": "go", "done": []}));

        // A lone player who misses a whole round has it counted.
        let alone = ["ada".to_string()];
        let mut kept = json!({});
        for _ in 0..2 {
            let now = now(&book, &kept, &alone).unwrap();
            kept = json!({"turn": now.give(&json!({"do": "skip"}), "ada", 1).unwrap()});
        }
        let now = now(&book, &kept, &alone).unwrap();
        let (turn, over) = now.end("ada", false);
        assert_eq!((over, &turn["phase"]), (1, &json!("rest")));
        assert!(now_refuses(&book, &seats));
    }

    fn now_refuses(book: &Value, seats: &[String]) -> bool {
        let open = || now(book, &Value::Null, seats).unwrap();
        let give = |does: &str, seat| open().give(&json!({"do": does}), seat, 1);
        give("skip", "goblin").is_err() && give("dance", "ada").is_err()
    }

    #[test]
    fn a_kind_of_action_runs_out_and_starts_again_when_its_time_is_over() {
        let mut book = json!({"turns": {
            "phases": [{"id": "one", "who": "each"}, {"id": "two", "who": "each"}],
            "kinds": [
                {"id": "main", "label": "Main action", "actions": ["hit"], "limit": 1, "must": true},
                {"id": "big", "actions": ["roar"], "limit": 1, "per": "round"}]}});
        let seats = vec!["ada".to_string()];
        let can = BTreeSet::from(["hit".to_string(), "roar".to_string()]);
        assert!(faults(&book, &can).is_empty());
        let mut kept = json!({});
        let none = &Value::Null;
        for (does, refused) in [
            ("hit", "No Main action left this turn"),
            ("roar", "No big left this round"),
        ] {
            let open = now(&book, &kept, &seats).unwrap();
            assert_eq!(open.owes("ada", false, |_| true).is_some(), does == "hit");
            assert_eq!(
                open.owes("ada", false, |id| id != "hit"),
                None,
                "it cannot be taken"
            );
            // A pass is for what each turn asks, and not for what the phase does.
            assert_eq!(open.owes("ada", true, |_| true), None);
            let mut once = book.clone();
            once["turns"]["kinds"][0]["per"] = json!("phase");
            let strict = now(&once, &kept, &seats).unwrap();
            assert_eq!(strict.owes("ada", true, |_| true).is_some(), does == "hit");
            kept = json!({"turn": open.take("ada", does, 1).unwrap()});
            let open = now(&book, &kept, &seats).unwrap();
            assert_eq!(open.refuses("ada", does, none).unwrap(), refused);
        }
        let open = now(&book, &kept, &seats).unwrap();
        let more = open
            .give(&json!({"do": "more", "kind": "main"}), "ada", 1)
            .unwrap();
        let open = now(&book, &json!({"turn": more}), &seats)
            .unwrap()
            .shown(none);
        assert!(open["says"]
            .as_str()
            .unwrap()
            .ends_with("Main action: 1 left · big: 0 left"));
        for (phase, big) in [("two", false), ("one", true)] {
            kept = json!({"turn": now(&book, &kept, &seats).unwrap().end("ada", false).0});
            let open = now(&book, &kept, &seats).unwrap();
            assert_eq!(kept["turn"]["phase"], phase);
            assert_eq!(open.refuses("ada", "hit", none), None);
            assert_eq!(open.refuses("ada", "roar", none).is_none(), big);
        }
        book["turns"]["kinds"][1]["actions"] = json!(["hit"]);
        assert_eq!(
            faults(&book, &can),
            [("turns.kinds.1.actions.0".into(), "an action has one kind")]
        );
    }

    #[test]
    fn only_passes_in_a_row_end_a_phase_where_playing_starts_them_again() {
        let phase = json!({"id": "bid", "who": "each", "until": "in_a_row"});
        let book = json!({"turns": {"phases": [phase]}});
        let mut kept = json!({});
        let mut ended = Vec::new();
        for (seat, pass) in [
            ("ada", true),
            ("bo", false),
            ("cy", true),
            ("ada", true),
            ("bo", true),
        ] {
            let now = now(&book, &kept, &seats()).unwrap();
            assert_eq!(now.acting(), [seat]);
            let (turn, over) = now.end(seat, pass);
            kept["turn"] = turn;
            ended.push(over);
        }
        assert_eq!(ended, [0, 0, 0, 0, 1]);
    }

    #[test]
    fn a_phase_is_played_once_when_any_seat_chose_it() {
        let book = json!({"turns": {"phases": [
            {"id": "plan", "who": "everyone"},
            {"id": "dig", "who": "each", "when": "chosen", "order": "choosers"},
            {"id": "sell", "who": "each", "when": "chosen", "until": "passed",
                "actions": ["trade"], "after_pass": ["wave"]}]}});
        let (seats, nobody) = (seats(), json!([]));
        let pick = |kept: &mut Value, seat: &str, phase: &str| {
            let step = json!({"op": "turn", "do": "choose_phase", "phase": phase});
            let turn = now(&book, kept, &seats).unwrap().give(&step, seat, 1);
            kept["turn"] = turn.clone()?;
            turn
        };
        let end = |kept: &mut Value, seat: &str, pass: bool| {
            let (turn, over) = now(&book, kept, &seats).unwrap().end(seat, pass);
            kept["turn"] = turn;
            over
        };
        let mut kept = json!({});
        assert!(pick(&mut kept, "ada", "plan").is_err());
        for seat in ["cy", "bo"] {
            pick(&mut kept, seat, "sell").unwrap();
        }
        for seat in &seats {
            end(&mut kept, seat, false);
        }
        // Nobody chose to dig, so selling comes next, and it comes once.
        let open = now(&book, &kept, &seats).unwrap();
        assert_eq!(open.phase(), "sell");
        let read = |name: &str, seat: &str| open.read(name, seat).unwrap();
        assert_eq!(
            (read("turn.chose", "ada"), read("turn.chose", "bo")),
            (0, 1)
        );
        assert_eq!(
            (read("turn.choosers", "ada"), read("turn.round", "ada")),
            (2, 1)
        );
        assert!(open.shown(&nobody).to_string().contains("chosen by cy, bo"));
        assert!(pick(&mut kept, "ada", "dig")
            .unwrap_err()
            .contains("too late"));
        // Ada has passed, and only the action kept open for that is still hers.
        end(&mut kept, "ada", true);
        let open = now(&book, &kept, &seats).unwrap();
        assert_eq!(open.refuses("ada", "wave", &nobody), None);
        assert_eq!(
            open.refuses("ada", "trade", &nobody).unwrap(),
            "You have passed"
        );
        assert_eq!(
            open.refuses("cy", "wave", &nobody).unwrap(),
            "It is bo's turn"
        );
        end(&mut kept, "bo", true);
        assert_eq!(end(&mut kept, "cy", true), 1);
        assert!(kept["turn"]["chose"].is_null(), "{kept}");

        pick(&mut kept, "cy", "dig").unwrap();
        for seat in &seats {
            end(&mut kept, seat, false);
        }
        assert_eq!(
            now(&book, &kept, &seats).unwrap().order(),
            ["cy", "ada", "bo"]
        );
    }

    #[test]
    fn whoever_a_rule_names_goes_first_from_the_next_time_round() {
        let book = json!({"turns": {"phases": [
            {"id": "tricks", "who": "each", "until": "ended"},
            {"id": "count", "who": "each", "order": "reverse"}]}});
        let seats = seats();
        let mut kept = json!({});
        let step = |kept: &mut Value, does: &str, seat: &str| {
            let step = json!({"op": "turn", "do": does});
            kept["turn"] = now(&book, kept, &seats)
                .unwrap()
                .give(&step, seat, 1)
                .unwrap();
        };
        let end = |kept: &mut Value, seat: &str| {
            kept["turn"] = now(&book, kept, &seats).unwrap().end(seat, true).0;
        };
        let order = |kept: &Value| now(&book, kept, &seats).unwrap().order().to_vec();
        end(&mut kept, "ada");
        step(&mut kept, "first", "cy");
        end(&mut kept, "bo");
        assert_eq!(
            order(&kept),
            ["ada", "bo", "cy"],
            "the trick is finished first"
        );
        end(&mut kept, "cy");
        assert_eq!(order(&kept), ["cy", "ada", "bo"]);
        assert!(!now(&book, &kept, &seats).unwrap().passes());

        // A turn that is being played can be over with its action. Others cannot.
        step(&mut kept, "done", "ada");
        assert_eq!(now(&book, &kept, &seats).unwrap().over(), None);
        step(&mut kept, "done", "cy");
        assert_eq!(now(&book, &kept, &seats).unwrap().over(), Some("cy"));
        step(&mut kept, "end_phase", "cy");
        end(&mut kept, "cy");
        assert_eq!(
            order(&kept),
            ["cy", "bo", "ada"],
            "the other way round from cy"
        );
        assert_eq!(now(&book, &kept, &seats).unwrap().over(), None);

        restart(&mut kept, Some("bo"));
        assert_eq!(order(&kept), ["bo", "cy", "ada"]);
        assert_eq!(now(&book, &kept, &seats).unwrap().round, 1);
    }

    #[test]
    fn a_phase_that_cannot_be_played_says_why() {
        let can = BTreeSet::from(["sell".to_string()]);
        assert!(faults(&book(), &can).is_empty());
        assert!(faults(&json!({}), &can).is_empty());
        let mut bad = book();
        bad["turns"]["phases"][0]["actions"] = json!(["fly"]);
        bad["turns"]["phases"][1]["id"] = json!("trade");
        bad["turns"]["phases"][1]["who"] = json!("nobody");
        let at: Vec<String> = faults(&bad, &can).into_iter().map(|(at, _)| at).collect();
        assert_eq!(
            at,
            [
                "turns.phases.0.actions.0",
                "turns.phases.1.id",
                "turns.phases.1.who"
            ]
        );
    }
}
