//! The host's own clock, and who it has seen at the table.
//!
//! The rules never look at a clock. The host stamps what it sends them, and tells
//! them when a player's time ran out, or when a player went or came back. That
//! happens before each request and ten times a second in between.
//!
//! A press counts from the moment it reached the host. A clock therefore never
//! runs out past a press that came in time and still waits for its turn.

use std::cell::Cell;
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use serde_json::{json, Map, Value};

use super::{locked, persist, NativeHost};
use crate::timers;

/// How long a player's screen can say nothing before the table takes the player
/// for gone. An open screen asks for news every two seconds.
const QUIET: i64 = 6_000;
const TICK: Duration = Duration::from_millis(100);
/// The longest that a press waits for one that reached the host before it.
const TURN: Duration = Duration::from_millis(500);

thread_local! {
    /// The press that this thread is answering: its place in the line.
    static PRESS: Cell<Option<u64>> = const { Cell::new(None) };
}

pub(super) struct Clock {
    /// What time it was when the host started, and how long ago that is. Setting
    /// the machine's clock, or putting it to sleep, takes nobody's time away.
    began: (i64, Instant),
    /// The latest time that was told. The clock never goes back.
    latest: AtomicI64,
    /// The time that a test has set.
    set: Mutex<Option<i64>>,
    /// When each connection last asked for something.
    seen: Mutex<HashMap<String, i64>>,
    /// The `seen` map that is already on disk.
    saved_seen: Mutex<Value>,
    /// The presses that have reached the host and are not settled yet.
    line: Mutex<BTreeMap<u64, i64>>,
    next: AtomicU64,
    /// Clocks that the rules would not move. They are left alone until something
    /// else changes them.
    stuck: Mutex<Value>,
}

impl Default for Clock {
    fn default() -> Self {
        let since = SystemTime::now().duration_since(UNIX_EPOCH);
        let now = since.map_or(0, |since| since.as_millis() as i64);
        Clock {
            began: (now, Instant::now()),
            latest: AtomicI64::new(0),
            set: Mutex::new(None),
            seen: Mutex::default(),
            saved_seen: Mutex::new(json!({})),
            line: Mutex::default(),
            next: AtomicU64::new(0),
            stuck: Mutex::new(Value::Null),
        }
    }
}

impl Clock {
    fn now(&self) -> i64 {
        let (at, began) = self.began;
        let told = locked(&self.set).unwrap_or_else(|| at + began.elapsed().as_millis() as i64);
        self.latest.fetch_max(told, Ordering::SeqCst).max(told)
    }

    /// When the press that this thread answers reached the host, or the time now.
    fn arrived(&self) -> i64 {
        let press = PRESS.get();
        let at = press.and_then(|press| locked(&self.line).get(&press).copied());
        at.unwrap_or_else(|| self.now())
    }

    /// The time up to which every press has been settled.
    fn settled_until(&self, now: i64) -> i64 {
        locked(&self.line)
            .values()
            .min()
            .map_or(now, |first| now.min(*first))
    }

    /// Whether a press that reached the host before this thread's still waits.
    fn behind(&self) -> bool {
        PRESS.get().is_some_and(|mine| {
            let line = locked(&self.line);
            line.keys().next().is_some_and(|first| *first < mine)
        })
    }
}

/// A press in the line. It leaves the line when this is dropped.
pub(super) struct Press<'a>(&'a Clock, u64);

impl Drop for Press<'_> {
    fn drop(&mut self) {
        locked(&self.0.line).remove(&self.1);
        PRESS.set(None);
    }
}

fn open_question(campaign: &Value) -> Option<&Value> {
    crate::session_host::pending_pause(campaign).filter(|pause| pause["time"].is_object())
}

impl NativeHost {
    /// Put a press in the line as it reaches the host.
    pub(super) fn press_arrives(&self) -> Press<'_> {
        let clock = &self.clock;
        let mut line = locked(&clock.line);
        let place = clock.next.fetch_add(1, Ordering::SeqCst);
        line.insert(place, clock.now());
        PRESS.set(Some(place));
        Press(clock, place)
    }

    /// Let presses that came first go first, as long as a clock is running.
    pub(super) fn wait_in_line(&self) {
        let until = Instant::now() + TURN;
        while self.clock.behind() && Instant::now() < until {
            thread::sleep(Duration::from_millis(1));
        }
    }

    /// Note that this connection is there.
    pub(super) fn saw(&self, connection: &str) {
        let now = self.clock.arrived();
        let mut seen = locked(&self.clock.seen);
        let last = seen.entry(connection.to_string()).or_insert(now);
        *last = now.max(*last);
    }

    /// Take back who was last at the table, from the save.
    pub(super) fn recall_seen(&self, state: &Value) {
        let mut seen = locked(&self.clock.seen);
        seen.clear();
        for (connection, at) in state["seen"].as_object().into_iter().flatten() {
            if let Some(at) = at.as_i64() {
                seen.insert(connection.clone(), at);
            }
        }
        drop(seen);
        *locked(&self.clock.saved_seen) = self.noted_seen();
    }

    /// Who was last at the table, to keep with the save.
    pub(super) fn noted_seen(&self) -> Value {
        let seen = locked(&self.clock.seen);
        let mut noted = Map::new();
        for (connection, at) in seen.iter() {
            noted.insert(connection.clone(), json!(at));
        }
        Value::Object(noted)
    }

    /// The table as it is saved, including who was last there.
    pub(super) fn with_seen(&self, state: &Value) -> Value {
        let mut saved = state.clone();
        if let Some(object) = saved.as_object_mut() {
            object.insert("seen".into(), self.noted_seen());
        }
        saved
    }

    /// Keep who was last at the table, so a reload does not give spent time back.
    /// A read does not call this. A running question, a save, or a close does.
    pub(super) fn keep_seen(&self, state: &mut Value) -> Result<(), String> {
        let seen = self.noted_seen();
        if *locked(&self.clock.saved_seen) == seen {
            return Ok(());
        }
        state["seen"] = seen.clone();
        persist(&self.path, &self.campaign_id, &self.whole(state))?;
        *locked(&self.clock.saved_seen) = seen;
        Ok(())
    }

    /// Put the time on a command, for a book whose questions have clocks.
    pub(super) fn stamp(&self, state: &Value, command: &mut Value) {
        let campaign = &state["campaigns"][&self.campaign_id];
        let held = &campaign["session"]["document"];
        let document = Some(held).filter(|held| held.is_object());
        if command.is_object() && timers::used(document.unwrap_or(&campaign["document"])) {
            command["now"] = json!(self.clock.arrived());
        }
    }

    /// Tell the rules what the clock says, before anything else happens.
    pub(super) fn keep_time(&self, state: &mut Value) -> Result<(), String> {
        let Some(pause) = open_question(&state["campaigns"][&self.campaign_id]) else {
            return Ok(());
        };
        // Each clock stops or starts at most once, and then the question may end
        // and the next one open.
        let most = 4 + 2 * pause["time"]["clocks"]
            .as_object()
            .map_or(0, |all| all.len());
        self.clock
            .latest
            .fetch_max(timers::began(&pause["time"]), Ordering::SeqCst);
        for _ in 0..most {
            let campaign = &state["campaigns"][&self.campaign_id];
            let Some(pause) = open_question(campaign) else {
                break;
            };
            if *locked(&self.clock.stuck) == pause["time"] {
                break;
            }
            let now = self.clock.settled_until(self.clock.now());
            let Some(mut command) = timers::due(pause, now, QUIET, |seat| {
                self.last_seen(state, campaign, seat)
            }) else {
                break;
            };
            let before = pause["time"].clone();
            command["type"] = json!("clock");
            command["now"] = json!(now);
            command["id"] = json!(self.new_clock_id(now));
            let said = self.apply_to(state, json!({"op": "time", "command": command}), false)?;
            if said["ok"] != true {
                *locked(&self.clock.stuck) = before;
                break;
            }
        }
        Ok(())
    }

    fn new_clock_id(&self, now: i64) -> String {
        let past = locked(&self.past);
        (0..)
            .map(|at| format!("clock-{now}-{at}"))
            .find(|id| !past.knows(id))
            .unwrap_or_default()
    }

    /// When somebody who can answer for this seat was last there. The GM speaks
    /// for a seat that nobody has taken.
    fn last_seen(&self, state: &Value, campaign: &Value, seat: &str) -> Option<i64> {
        let seen = locked(&self.clock.seen);
        let there = |connection: &str| {
            let joined = state["roles"][connection].is_string();
            seen.get(connection).copied().filter(|_| joined)
        };
        let seating = &campaign["pending"]["session"]["seating"];
        let player = crate::teams::player(seating, seat);
        let seats = state["seats"].as_object().into_iter().flatten();
        let held = seats
            .filter(|(name, held)| *name == player || *name == seat || held["plays"] == *seat)
            .filter_map(|(_, held)| held["connection_id"].as_str());
        let held: Vec<&str> = held.collect();
        if !held.is_empty() {
            return held.into_iter().filter_map(there).max();
        }
        let roles = state["roles"].as_object().into_iter().flatten();
        roles
            .filter(|(_, role)| *role == "gm")
            .filter_map(|(connection, _)| there(connection))
            .max()
    }

    /// The clock that a seat's screen shows, if a question is open.
    pub(crate) fn timer(&self, campaign: &Value, seat: &str, gm: bool) -> Option<Value> {
        timers::shown(open_question(campaign)?, seat, gm, self.clock.now())
    }

    /// Set the host's clock, for a test. Without a time it runs by itself again.
    #[doc(hidden)]
    pub fn set_clock(&self, now: Option<i64>) {
        *locked(&self.clock.set) = now;
        if let Some(now) = now {
            self.clock.latest.store(now, Ordering::SeqCst);
        }
    }

    /// Put a press in the line by hand, for a test. It leaves when the answer to
    /// `press` is there.
    #[doc(hidden)]
    pub fn pressed_at<T>(&self, now: i64, press: impl FnOnce() -> T) -> T {
        let place = self.press_arrives();
        locked(&self.clock.line).insert(place.1, now);
        press()
    }
}

/// Keep time between the requests, for as long as the host is there.
pub(super) fn tick(host: &Arc<NativeHost>) {
    let host: Weak<NativeHost> = Arc::downgrade(host);
    thread::spawn(move || loop {
        thread::sleep(TICK);
        let Some(host) = host.upgrade() else {
            return;
        };
        let mut state = locked(&host.state);
        // A failed save is tried again at the next tick.
        let _ = host.keep_time(&mut state);
        // A poll does not write. The tick does, while a clock is running, so a
        // close still knows when each player was last there.
        if open_question(&state["campaigns"][&host.campaign_id]).is_some() {
            let _ = host.keep_seen(&mut state);
        }
    });
}
