//! Native table host. Two clients talk to one saved campaign.
//!
//! The host restores session presence from the campaign file, applies attached
//! procedure commands, and projects each seat. A built-in game's table is a
//! [`LiveTable`].

use std::io::Write;
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread;
use std::time::{Duration, Instant};

use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};

use crate::campaign_backup;
use crate::campaign_path;
use crate::catalogue_play::live::{Answer, LiveTable, Opening};
use crate::connections::{body_time, read_before, Place, HEAD_TIME, WRITE_TIMEOUT};
use crate::content;
use crate::moments;
use crate::past_commands::{self, Past};
use crate::remembered;
use crate::scenario_edit;
use crate::scenario_file::{self, Expect};
use crate::scenario_seed::{campaign_from_parts, campaign_from_scenario, scenario_is_catalog};
use crate::scene_graph::{SceneGraph, World};
use crate::session_host::session_host_value;
use crate::store::Store;
use crate::table_ai::TableAi;

/// A change that comes while the GM writes.
pub const STILL_ANSWERING: &str = "The GM is still answering. Wait for the reply, then try again.";
/// A built-in game's turn is saved whole, so a stopped one leaves nothing.
const STOPPED: &str = "The GM was stopped, so nothing happened. Send it again to ask again.";
const MOVED_ON: &str =
    "The table changed before the GM answered, so nothing came of it. Try again.";

/// Take a lock, also after a fault while it was held. Everything kept here is
/// replaced whole once it is ready, so what is left is the last good value, and
/// one bad request does not end the table for everyone.
fn locked<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(|err| err.into_inner())
}

/// What a desk is drawn from. See [`NativeHost::moment`].
pub(crate) struct Moment {
    pub answers: Vec<Value>,
    pub table: Value,
    pub graph: Arc<SceneGraph>,
}

pub struct NativeHost {
    pub path: String,
    pub campaign_id: String,
    /// The table without its settled commands. It is locked before `past`.
    state: Mutex<Value>,
    past: Mutex<Past>,
    /// Who and what is in the campaign, in step with `state`. It is locked after it.
    graph: Mutex<Arc<SceneGraph>>,
    catalog: Mutex<Option<Box<LiveTable>>>,
    ai: Option<TableAi>,
    public_url: String,
    lan: bool,
    turn: AtomicBool,
    asked: Mutex<Option<Asked>>,
    running: Mutex<Running>,
}

/// What is on the table, and what it takes to put it there again.
#[derive(Default, Clone)]
struct Running {
    scenario: Option<PathBuf>,
    /// The campaign the table was started with, when no file describes it.
    seed: Option<Value>,
    dice: Option<String>,
}

/// Which campaign a launch puts on the table.
#[derive(Clone, Copy, PartialEq)]
pub enum Launch {
    /// The one this table last played from that scenario, if there is one.
    Resume,
    Fresh,
    /// Another start of the scenario already on the table.
    NewGame,
}

/// One turn with the model. The table takes the next when this is dropped.
pub struct PendingTurn<'a>(&'a NativeHost);

/// The turn whose reply has not come yet: who said the line, and how to stop
/// waiting for it.
struct Asked {
    seat: String,
    stop: Sender<Option<Value>>,
}

impl Drop for PendingTurn<'_> {
    fn drop(&mut self) {
        self.0.forget_reply();
        self.0.turn.store(false, Ordering::Release);
    }
}

impl NativeHost {
    pub fn open(path: &str, campaign_id: &str, campaign: Value) -> Result<Self, String> {
        let restored = call(json!({
            "op": "restore",
            "path": path,
            "campaign_id": campaign_id,
        }))?;
        let mut state = restored.get("state").cloned().unwrap_or(json!({}));
        if state.get("shutdown") == Some(&json!(true)) {
            if let Some(object) = state.as_object_mut() {
                object.insert("shutdown".into(), json!(false));
            }
        }
        let already = state
            .get("campaigns")
            .and_then(|campaigns| campaigns.get(campaign_id))
            .is_some();
        let seed = campaign_carries_session(&campaign).then(|| campaign.clone());
        if !already {
            // A Studio seed carries the authored campaign, including secrets the
            // catalog snapshot does not store. An empty host stub still loads
            // the saved snapshot when one exists.
            let stored = saved_campaign(path, campaign_id);
            let campaign = if campaign_carries_session(&campaign) {
                campaign
            } else {
                stored.unwrap_or(campaign)
            };
            let campaign = lift_campaign(campaign);
            let saved = call(json!({
                "op": "save",
                "state": state,
                "campaign_id": campaign_id,
                "campaign": campaign,
            }))?;
            state = saved.get("state").cloned().unwrap_or(state);
        } else if let Some(campaign) = state
            .get("campaigns")
            .and_then(|campaigns| campaigns.get(campaign_id))
            .cloned()
        {
            let lifted = lift_campaign(campaign.clone());
            if lifted != campaign {
                let saved = call(json!({
                    "op": "save",
                    "state": state,
                    "campaign_id": campaign_id,
                    "campaign": lifted,
                }))?;
                state = saved.get("state").cloned().unwrap_or(state);
            }
        }
        persist(path, campaign_id, &state)?;
        let past = Past::split(&mut state);
        let graph =
            SceneGraph::recalling(&state["campaigns"][campaign_id], past.memories(campaign_id));
        Ok(Self {
            path: path.to_string(),
            campaign_id: campaign_id.to_string(),
            state: Mutex::new(state),
            past: Mutex::new(past),
            graph: Mutex::new(Arc::new(graph)),
            catalog: Mutex::new(None),
            ai: None,
            public_url: String::new(),
            lan: false,
            turn: AtomicBool::new(false),
            asked: Mutex::new(None),
            running: Mutex::new(Running {
                seed,
                ..Running::default()
            }),
        })
    }

    /// Let a model run this table. Without one, a person does.
    pub fn with_ai(mut self, ai: Option<TableAi>) -> Self {
        self.ai = ai;
        self
    }

    /// The scenario file this table plays. Its sounds and portraits are beside it.
    /// `seeded` says the campaign came from Studio and not from the file.
    pub fn with_scenario(self, scenario: &str, seeded: bool) -> Self {
        if !scenario.is_empty() {
            {
                let mut running = locked(&self.running);
                running.scenario = Some(PathBuf::from(scenario));
                if !seeded {
                    running.seed = None;
                }
            }
        }
        self
    }

    /// Where a guest can reach this table: a public address, or the local network.
    pub fn with_invites(mut self, public_url: &str, lan: bool) -> Self {
        self.public_url = public_url.to_string();
        self.lan = lan;
        self
    }

    /// The link to send a guest. `host_header` is how the host reached the desk.
    pub fn invite(&self, host_header: &str, port: u16) -> String {
        let lan = self.lan_ips();
        crate::table_host::join_url(
            &self.public_url,
            host_header,
            port,
            "",
            &self.guest_token(),
            &lan,
        )
    }

    /// Addresses on the local network, when the table is open to it.
    pub fn lan_ips(&self) -> Vec<String> {
        if self.lan {
            crate::table_host::lan_ips()
        } else {
            Vec::new()
        }
    }

    pub fn public_url(&self) -> &str {
        &self.public_url
    }

    pub fn table_ai(&self) -> Option<&TableAi> {
        self.ai.as_ref()
    }

    /// Start a turn, unless one is already waiting for the model.
    pub fn begin_turn(&self) -> Option<PendingTurn<'_>> {
        self.turn
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
            .then(|| PendingTurn(self))
    }

    pub fn turn_pending(&self) -> bool {
        self.turn.load(Ordering::Acquire)
    }

    /// Wait for `ask`, which `seat` started. `None` when someone stopped it: the
    /// reply may still come, and nobody reads it.
    pub fn wait_for_reply(
        &self,
        seat: &str,
        ask: impl FnOnce() -> Value + Send + 'static,
    ) -> Option<Value> {
        let (stop, heard) = channel();
        let answer = stop.clone();
        *locked(&self.asked) = Some(Asked {
            seat: seat.to_string(),
            stop,
        });
        std::thread::spawn(move || {
            // A fault in the request reads as a model that did not answer.
            let reply = std::panic::catch_unwind(std::panic::AssertUnwindSafe(ask));
            let _ = answer.send(Some(reply.unwrap_or(Value::Null)));
        });
        let reply = heard.recv().ok().flatten();
        // From here the reply is being applied, so it is too late to stop it.
        if self.forget_reply() {
            reply
        } else {
            None
        }
    }

    fn forget_reply(&self) -> bool {
        let mut asked = locked(&self.asked);
        asked.take().is_some()
    }

    /// Stop waiting for the model. The seat that spoke may, and so may the GM.
    /// False when no reply is awaited, or it is not theirs to stop.
    pub fn stop_reply(&self, seat: &str, gm: bool) -> bool {
        let mut asked = locked(&self.asked);
        if !asked.as_ref().is_some_and(|turn| gm || turn.seat == seat) {
            return false;
        }
        asked
            .take()
            .is_some_and(|turn| turn.stop.send(None).is_ok())
    }

    /// Whether this seat may stop the reply the table waits for, or could stop
    /// one to its own line.
    pub fn may_stop_reply(&self, seat: &str, gm: bool) -> bool {
        let asked = locked(&self.asked);
        match asked.as_ref() {
            Some(turn) => gm || turn.seat == seat,
            None => self.ai.is_some() && !gm && !self.turn_pending(),
        }
    }

    pub fn start_catalog(
        &self,
        scenario: &str,
        reset: bool,
        seed: Option<&str>,
    ) -> Result<(), String> {
        let path = Path::new(scenario);
        *locked(&self.catalog) = Some(self.open_game(path, reset, seed)?);
        {
            let mut running = locked(&self.running);
            running
                .scenario
                .get_or_insert_with(|| PathBuf::from(scenario));
            running.dice = seed.map(str::to_string);
        }
        Ok(())
    }

    /// Open a built-in game.
    fn open_game(
        &self,
        scenario: &Path,
        fresh: bool,
        seed: Option<&str>,
    ) -> Result<Box<LiveTable>, String> {
        let ai = self.table_ai().filter(|model| model.answers());
        let table = LiveTable::open(&Opening {
            scenario,
            database: &self.path,
            table: &self.campaign_id,
            fresh,
            seed,
            ai: ai.map(TableAi::described),
        })?;
        Ok(Box::new(table))
    }

    /// The scenario file on the table, when the table has one.
    pub fn scenario(&self) -> Option<PathBuf> {
        locked(&self.running).scenario.clone()
    }

    /// Where this table's session log goes: beside its save file.
    pub fn session_log_path(&self) -> PathBuf {
        let scope = format!("{:x}", Sha256::digest(self.campaign_id.as_bytes()));
        PathBuf::from(format!("{}.campaigns", self.path))
            .join(scope)
            .join("session-log.md")
    }

    /// A table started with another scenario than the one it saved goes to the
    /// new one. The saved campaign waits for its own scenario to come back.
    pub fn follow_scenario(&self) -> Result<(), String> {
        let Some(path) = self.scenario() else {
            return Ok(());
        };
        // The campaign may have gone on from the scenario the table is named after.
        if let Some(file) = campaign_path::went_to(&self.world().campaign, &path) {
            let mut running = locked(&self.running);
            running.scenario = Some(file);
            running.seed = None;
            return Ok(());
        }
        let wanted = self
            .running_seed()
            .map_or_else(|| campaign_from_scenario(&path, &self.campaign_id), Ok)?;
        let mut state = locked(&self.state);
        let current = state["campaigns"][&self.campaign_id].clone();
        match (scenario_id(&current), scenario_id(&wanted)) {
            (Some(saved), Some(wanted_id)) if saved != wanted_id => {
                let next = self.next_state(&self.whole(&state), wanted, Launch::Resume)?;
                persist(&self.path, &self.campaign_id, &next)?;
                self.hold(&mut state, next);
                Ok(())
            }
            _ => Ok(()),
        }
    }

    fn running_seed(&self) -> Option<Value> {
        locked(&self.running).seed.clone()
    }

    /// Put a scenario on the table, or start its game again. The campaign that
    /// leaves is backed up before a new game, and the players keep their
    /// connections. Refused launches leave the table as it was.
    pub fn launch(&self, scenario: Option<&Path>, launch: Launch) -> Result<(), String> {
        let running = locked(&self.running).clone();
        let path = scenario.map(Path::to_path_buf).or(running.scenario.clone());
        if let (Some(path), true) = (&path, launch == Launch::NewGame) {
            let now = self.world().campaign;
            if let Some(campaign) = campaign_path::again(&now, path, &self.campaign_id) {
                return self.put(Some(path.clone()), launch, &running, |_| campaign);
            }
        }
        let campaign = match (&path, &running.seed) {
            (_, Some(seed)) if launch == Launch::NewGame => seed.clone(),
            (Some(path), _) => campaign_from_scenario(path, &self.campaign_id)?,
            _ => return Err("This table has no scenario to start again.".into()),
        };
        self.put(path, launch, &running, |_| Ok(campaign))
    }

    /// Go on from a scenario that is over, by one of the paths open from it. What
    /// the rulebook says lasts goes along. A refusal changes nothing.
    pub fn go_on(&self, path: &str) -> Result<(), String> {
        let running = locked(&self.running).clone();
        let here = running.scenario.clone().ok_or(NO_SCENARIO)?;
        let mut file = None;
        let seed = crate::host_http::random_secret();
        let seed = u64::from_str_radix(&seed[..16], 16).unwrap_or_default();
        let set_out = |now: &Value| {
            let (to, next) = campaign_path::go_on(now, path, &here, &self.campaign_id, seed)?;
            file = Some(to);
            Ok(next)
        };
        self.put(None, Launch::Fresh, &running, set_out)?;
        locked(&self.running).scenario = file;
        Ok(())
    }

    /// Put the campaign that `make` gives on the table, in place of the one there.
    fn put(
        &self,
        path: Option<PathBuf>,
        launch: Launch,
        running: &Running,
        make: impl FnOnce(&Value) -> Result<Value, String>,
    ) -> Result<(), String> {
        let mut state = locked(&self.state);
        let before = self.whole(&state);
        let campaign = lift_campaign(make(&before["campaigns"][&self.campaign_id])?);
        // Going on names no path. The campaign that just set out says which file
        // is now on the table, so the catalogue follows that file and not the one
        // it is leaving.
        let path = path.or_else(|| {
            running
                .scenario
                .as_deref()
                .and_then(|here| crate::campaign_path::went_to(&campaign, here))
        });
        if launch != Launch::Resume {
            let leaving = &before["campaigns"][&self.campaign_id]["title"];
            let title = leaving.as_str().unwrap_or(&self.campaign_id);
            let folder = campaign_backup::folder_beside(&self.path);
            campaign_backup::keep_before_new(&self.path, &self.campaign_id, title, &folder)?;
        }
        let next = self.next_state(&before, campaign, launch)?;
        persist(&self.path, &self.campaign_id, &next)?;
        if let Err(err) = self.launch_catalog(path.as_deref(), launch, running) {
            persist(&self.path, &self.campaign_id, &before)?;
            return Err(err);
        }
        self.hold(&mut state, next);
        {
            let mut running = locked(&self.running);
            if launch != Launch::NewGame {
                running.seed = None;
            }
            if path.is_some() {
                running.scenario = path;
            }
        }
        Ok(())
    }

    /// The scenario file on the table, for the GM's design sheet.
    pub fn read_scenario(&self) -> Result<Value, String> {
        let path = self.scenario().ok_or(NO_SCENARIO)?;
        let held = running_source(&path)?;
        let (document, _) = scenario_parts(&held)?;
        let mut reply = self.checked(&document);
        reply["revision"] = json!(held.revision());
        Ok(reply)
    }

    /// Save a GM's edit to the scenario file and go on playing with it. The
    /// reply says what must be repaired when the edit is not a scenario. Any
    /// refusal leaves the file and the game as they were.
    pub fn save_scenario(&self, body: &Value) -> Result<Value, String> {
        let path = self.scenario().ok_or(NO_SCENARIO)?;
        let held = running_source(&path)?;
        let revision = held.revision();
        if body["revision"].as_str() != Some(revision.as_str()) {
            return Err(scenario_file::CHANGED.into());
        }
        let posted = &body["document"];
        if !posted.is_object() {
            return Err("The editor sent no scenario.".into());
        }
        let (current, beside) = scenario_parts(&held)?;
        let merged = scenario_edit::merge(&current, posted);
        let mut reply = self.checked(&merged);
        if body["dry"] == json!(true) || reply["ok"] != json!(true) {
            return Ok(reply);
        }
        // A game with its own rules set has always been open to its GM, shipped or not.
        let own_rules = locked(&self.catalog).is_some();
        if current["built_in"] == json!(true) && !own_rules {
            return Err(scenario_edit::READ_ONLY.into());
        }
        let source = scenario_edit::written(&held, &current, &merged, &beside)?;

        let mut state = locked(&self.state);
        let live = &state["campaigns"][&self.campaign_id];
        if crate::packages::campaign_pin(live).is_some() {
            return Err("This scenario came from the Shop. Make a copy to edit it.".into());
        }
        if let Some(table) = locked(&self.catalog).as_mut() {
            if current["ruleset"] != merged["ruleset"] {
                return Err(scenario_edit::RULES_STAY.into());
            }
            let revision = scenario_file::write(&path, &source, Expect::Revision(&revision))?;
            if let Err(err) = table.follow_file() {
                scenario_file::write(&path, &held, Expect::Revision(&revision))?;
                return Err(err);
            }
            reply["revision"] = json!(revision);
            return Ok(reply);
        }
        let started = Some(&live["scenario"])
            .filter(|scenario| scenario.is_object())
            .unwrap_or(&current);
        let seed = |scenario: &Value| {
            campaign_from_parts(&path, Some(scenario.clone()), &beside, &self.campaign_id)
        };
        let next = scenario_edit::follow(live, &seed(started)?, &seed(&merged)?)?;
        let saved = call(json!({
            "op": "save",
            "state": self.whole(&state),
            "campaign_id": self.campaign_id,
            "campaign": next,
        }))?;
        if saved["ok"] != json!(true) {
            return Err(saved["message"]
                .as_str()
                .unwrap_or("The scenario was not saved.")
                .to_string());
        }
        let mut next = saved["state"].clone();
        // An undo must not bring back the scenario from before the edit.
        next["previous"] = Value::Null;

        let revision = scenario_file::write(&path, &source, Expect::Revision(&revision))?;
        if let Err(err) = persist(&self.path, &self.campaign_id, &next) {
            scenario_file::write(&path, &held, Expect::Revision(&revision))?;
            return Err(err);
        }
        self.hold(&mut state, next);
        {
            let mut running = locked(&self.running);
            // A new game starts from the edited file.
            running.seed = None;
        }
        reply["revision"] = json!(revision);
        Ok(reply)
    }

    /// What must be repaired in a scenario, with what a built-in game asks of it.
    fn checked(&self, document: &Value) -> Value {
        let mut reply = scenario_edit::check(document);
        if !locked(&self.catalog).is_some() {
            return reply;
        }
        for issue in crate::catalogue_play::live::advice(document) {
            let list = if issue.starts_with("warning:") {
                "warnings"
            } else {
                reply["ok"] = json!(false);
                "issues"
            };
            if let Some(list) = reply[list].as_array_mut() {
                list.push(json!(issue));
            }
        }
        reply
    }

    fn next_state(&self, state: &Value, campaign: Value, launch: Launch) -> Result<Value, String> {
        let current = &state["campaigns"][&self.campaign_id];
        let shelf = |id: &str| format!("{}--{id}", self.campaign_id);
        if let Some(leaving) = scenario_id(current) {
            persist(&self.path, &shelf(leaving), state)?;
        }
        if launch != Launch::Resume {
            // The game that ends keeps a name of its own.
            let ended = crate::native_desk::fresh_id("ended");
            persist(&self.path, &shelf(&ended), state)?;
        }
        let saved = match scenario_id(&campaign) {
            Some(id) if launch == Launch::Resume => call(json!({
                "op": "restore", "path": self.path, "campaign_id": shelf(id),
            }))?["state"]
                .clone(),
            _ => Value::Null,
        };
        let reply = call(json!({
            "op": "launch",
            "state": state,
            "campaign_id": self.campaign_id,
            "campaign": campaign,
            "saved": saved,
        }))?;
        if reply.get("ok") == Some(&json!(true)) {
            Ok(reply["state"].clone())
        } else {
            Err(reply["message"]
                .as_str()
                .unwrap_or("that scenario did not start")
                .to_string())
        }
    }

    /// Put a built-in game on the table, or take one off it.
    fn launch_catalog(
        &self,
        path: Option<&Path>,
        launch: Launch,
        running: &Running,
    ) -> Result<(), String> {
        let mut slot = locked(&self.catalog);
        let catalog = match path {
            Some(path) => scenario_is_catalog(path)?,
            None => slot.is_some(),
        };
        if !catalog {
            *slot = None;
            return Ok(());
        }
        let Some(scenario) = path.or(running.scenario.as_deref()) else {
            return Err(NO_SCENARIO.into());
        };
        let fresh = launch != Launch::Resume;
        let dice = running.dice.as_deref();
        let mut table = self.open_game(scenario, fresh, dice)?;
        table.announce(launch == Launch::NewGame)?;
        *slot = Some(table);
        Ok(())
    }

    pub fn has_catalog(&self) -> bool {
        locked(&self.catalog).is_some()
    }

    /// Whether a model runs a built-in game here, so its reply can be stopped.
    pub fn narrates_here(&self) -> bool {
        locked(&self.catalog)
            .as_ref()
            .is_some_and(|table| table.narrated())
    }

    /// Play one request on a built-in game. While its GM writes, the table stays
    /// readable and takes no other change.
    pub fn catalog_request(&self, body: Value) -> Result<(u16, Value), String> {
        let refused = |why: &str| Ok((409, json!({"error": why})));
        let mut replies: Vec<Value> = Vec::new();
        let mut asked_on = None;
        let mut turn = None;
        // It ends after the table is free again and before the next turn.
        let mut _rest = None;
        let mut slot = locked(&self.catalog);
        while let Some(table) = slot.as_mut() {
            let reads = body["method"] == json!("GET");
            if turn.is_none() && !reads && self.turn_pending() {
                return refused(STILL_ANSWERING);
            }
            if asked_on.is_some_and(|state| table.moved_from(state)) {
                return refused(MOVED_ON);
            }
            let answer = {
                let _timed = crate::measure::span(crate::measure::Work::Play);
                table.request(&body, &replies)?
            };
            let question = match answer {
                Answer::Done(status, view) => return Ok((status, view)),
                Answer::Ask { question, on } => {
                    asked_on = Some(on);
                    question
                }
            };
            if turn.is_none() {
                turn = self.begin_turn();
                _rest = self.table_ai().map(crate::table_ai::Resting);
            }
            let (Some(model), true) = (self.table_ai(), turn.is_some()) else {
                return refused(STILL_ANSWERING);
            };
            let telling = model.telling(&question);
            drop(slot);
            let Some(reply) =
                self.wait_for_reply(body["seat"].as_str().unwrap_or_default(), telling)
            else {
                return refused(STOPPED);
            };
            replies.push(reply);
            slot = locked(&self.catalog);
        }
        Err("this table is not a catalogue campaign".into())
    }

    pub fn has_table_tokens(&self) -> bool {
        let state = locked(&self.state);
        state
            .get("tokens")
            .and_then(|tokens| tokens.get("host"))
            .and_then(Value::as_str)
            .is_some_and(|token| !token.is_empty())
    }

    pub fn guest_token_matches(&self, token: &str) -> bool {
        if token.is_empty() {
            return false;
        }
        self.guest_token() == token
    }

    pub fn host_token_matches(&self, token: &str) -> bool {
        if token.is_empty() {
            return false;
        }
        self.host_token() == token
    }

    pub fn guest_token(&self) -> String {
        self.token_named("guest")
    }

    pub fn host_token(&self) -> String {
        self.token_named("host")
    }

    fn token_named(&self, name: &str) -> String {
        let state = locked(&self.state);
        state
            .get("tokens")
            .and_then(|tokens| tokens.get(name))
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string()
    }

    pub fn snapshot(&self) -> Value {
        self.whole(&locked(&self.state))
    }

    /// The table as a desk shows it: the snapshot without its settled commands,
    /// which only answer a repeated one.
    pub fn table(&self) -> Value {
        locked(&self.state).clone()
    }

    /// Set out the dice that the next rolls throw, for a test. They are kept in
    /// memory only, and saved with the first action that throws one.
    #[doc(hidden)]
    pub fn set_out_dice(&self, faces: &Value) {
        let mut state = locked(&self.state);
        let campaign = &mut state["campaigns"][&self.campaign_id];
        if crate::session_host::begun(campaign).is_none() {
            // A table that nobody has played yet starts from the campaign itself.
            let mut session = campaign.clone();
            if let Some(rows) = session.as_object_mut() {
                rows.remove("scenario");
                rows.remove("progress");
                rows.remove("session");
            }
            if let Some(log) = campaign.pointer_mut("/session/command_log") {
                session["command_log"] = log.take();
            }
            campaign["session"] = session;
        }
        campaign["session"]["force"] = json!({"*": faces});
    }

    fn whole(&self, state: &Value) -> Value {
        let mut whole = state.clone();
        locked(&self.past).join(&mut whole);
        whole
    }

    /// Save what a request made of the table, and go on from it. A request that was
    /// shown only the `given` commands adds to the others.
    fn settle(
        &self,
        state: &mut Value,
        mut next: Value,
        given: Option<&Past>,
    ) -> Result<(), String> {
        let Some(given) = given else {
            persist(&self.path, &self.campaign_id, &next)?;
            self.hold(state, next);
            return Ok(());
        };
        let mut past = locked(&self.past);
        remembered::keep(state, &mut next, &self.campaign_id);
        let mut shown = Past::split(&mut next);
        let (from, to) = (given.ends(&self.campaign_id), shown.ends(&self.campaign_id));
        let kind = past_commands::moments_of(&self.campaign_id);
        let told = shown.last_log_events(&self.campaign_id);
        for row in moments::keep(
            state,
            &mut next,
            &self.campaign_id,
            (from, to),
            &kind,
            &told,
        ) {
            shown.insert(row);
        }
        if let Some(news) = past.news(given, &shown) {
            Store::open(&self.path)?.save_session_step(&self.campaign_id, &next, &news)?;
            news.into_iter().for_each(|row| past.insert(row));
        } else {
            let replaced = past.with_receipts(shown);
            let mut whole = next.clone();
            replaced.join(&mut whole);
            persist(&self.path, &self.campaign_id, &whole)?;
            *past = replaced;
        }
        self.stand(state, next, &past);
        Ok(())
    }

    /// Go on from `next`, which holds all of its settled commands.
    fn hold(&self, state: &mut Value, mut next: Value) {
        let mut past = locked(&self.past);
        *past = Past::split(&mut next);
        self.stand(state, next, &past);
    }

    /// Put `next` on the table, and bring the graph in step with its campaign.
    fn stand(&self, state: &mut Value, next: Value, past: &Past) {
        let campaign = &next["campaigns"][&self.campaign_id];
        let memories = past.memories(&self.campaign_id);
        let mut graph = locked(&self.graph);
        if state["campaigns"][&self.campaign_id] != *campaign || graph.memories() != memories.len()
        {
            *graph = Arc::new(SceneGraph::recalling(campaign, memories));
        }
        *state = next;
    }

    /// The campaign as it stands, with its live graph. The two are of one moment.
    pub fn world(&self) -> World {
        let state = locked(&self.state);
        World {
            campaign: state["campaigns"][&self.campaign_id].clone(),
            graph: locked(&self.graph).clone(),
        }
    }

    /// The answers to what a desk asks, with the table and its live graph, all of
    /// one moment: nothing is played in between.
    pub(crate) fn moment(&self, asked: Vec<Value>) -> Result<Moment, String> {
        let mut state = locked(&self.state);
        let answers = asked
            .into_iter()
            .map(|body| self.apply_to(&mut state, body, true))
            .collect::<Result<_, _>>()?;
        Ok(Moment {
            answers,
            table: state.clone(),
            graph: locked(&self.graph).clone(),
        })
    }

    pub fn request(&self, body: Value) -> Result<Value, String> {
        self.apply(body, false)
    }

    pub fn client_request(&self, body: Value) -> Result<Value, String> {
        self.apply(body, true)
    }

    fn apply(&self, body: Value, client: bool) -> Result<Value, String> {
        self.apply_to(&mut locked(&self.state), body, client)
    }

    fn apply_to(&self, state: &mut Value, body: Value, client: bool) -> Result<Value, String> {
        let _timed = crate::measure::span(crate::measure::Work::Play);
        let mut request = body;
        if client {
            if let Some(denied) = authorize(state, &request) {
                return Ok(client_payload(denied, state, &request));
            }
            strip_client_fields(&mut request);
        }
        if request.get("campaign_id").is_none() {
            request["campaign_id"] = json!(self.campaign_id);
        }
        if request.get("path").is_none() {
            request["path"] = json!(self.path);
        }
        // These replace the receipts or show them, so they need them all.
        let whole = matches!(
            request["op"].as_str(),
            Some("save" | "launch" | "persist" | "restore" | "reconnect")
        ) || ["op", "type"]
            .iter()
            .any(|key| request["command"][key] == "rewind");
        let id = request.pointer("/command/id").and_then(Value::as_str);
        let given = locked(&self.past).about(id);
        let held = if whole {
            self.whole(state)
        } else {
            let mut held = state.clone();
            given.join(&mut held);
            held
        };
        let mut asked = request.clone();
        asked["state"] = held.clone();
        let mut response = call(asked)?;
        if let Some(mut next) = response.get_mut("state").map(Value::take) {
            // A request that changed nothing writes nothing.
            if next != held {
                next["previous"] = Value::Null;
                self.settle(state, next, (!whole).then_some(&given))?;
            }
            if !client {
                response["state"] = state.clone();
            }
        }
        if client {
            Ok(client_payload(response, state, &request))
        } else {
            Ok(response)
        }
    }
}

/// Whether this file holds a table under this name.
pub fn is_saved(path: &str, campaign_id: &str) -> bool {
    if !std::path::Path::new(path).is_file() {
        return false;
    }
    let hosted = call(json!({"op": "restore", "path": path, "campaign_id": campaign_id}))
        .is_ok_and(|reply| {
            reply
                .pointer("/state/campaigns")
                .and_then(|campaigns| campaigns.get(campaign_id))
                .is_some()
        });
    hosted || saved_campaign(path, campaign_id).is_some() || has_head(path, campaign_id)
}

/// The Python server saved each fresh start under its own name and kept the
/// table's name as a pointer to the latest.
fn has_head(path: &str, slot: &str) -> bool {
    Store::open(path).is_ok_and(|store| {
        store
            .connection()
            .query_row(
                "SELECT 1 FROM campaign_heads WHERE slot = ?1",
                [slot],
                |_| Ok(()),
            )
            .is_ok()
    })
}

/// Which scenario a campaign plays. A campaign without one is never put aside
/// for another.
fn scenario_id(campaign: &Value) -> Option<&str> {
    campaign
        .pointer("/scenario/id")
        .and_then(Value::as_str)
        .filter(|id| !id.is_empty() && !id.contains(char::is_whitespace))
}

const NO_SCENARIO: &str = "This table was not started from a scenario file.";

/// A table file's scenario, and what it carries beside it.
/// The running scenario's file. The game goes on from its save without it.
fn running_source(path: &Path) -> Result<scenario_file::Source, String> {
    if !path.is_file() {
        return Err(
            "This table's scenario file is no longer in the library, so it cannot be edited. The game goes on from its save."
                .into(),
        );
    }
    scenario_file::read(path)
}

fn scenario_parts(held: &scenario_file::Source) -> Result<(Value, Map<String, Value>), String> {
    let journal = held.journal.as_ref().map(|(_, text)| text.as_str());
    let (scenario, beside) = content::table_text(&held.text, journal)?;
    Ok((scenario.ok_or(NO_SCENARIO)?, beside))
}

fn saved_campaign(path: &str, campaign_id: &str) -> Option<Value> {
    let store = Store::open(path).ok()?;
    store.load_snapshot(campaign_id).ok()
}

fn campaign_carries_session(campaign: &Value) -> bool {
    campaign.get("title").is_some()
        || campaign.get("secret").is_some()
        || campaign
            .get("seats")
            .and_then(Value::as_array)
            .is_some_and(|rows| !rows.is_empty())
        || campaign
            .get("facts")
            .and_then(Value::as_array)
            .is_some_and(|rows| !rows.is_empty())
        || campaign
            .pointer("/document/procedures")
            .and_then(Value::as_array)
            .is_some_and(|rows| !rows.is_empty())
}

fn lift_campaign(mut campaign: Value) -> Value {
    if campaign.get("document").is_none() {
        if let Some(document) = campaign
            .pointer("/runtime/document")
            .cloned()
            .filter(|document| document.is_object())
        {
            if let Some(object) = campaign.as_object_mut() {
                object.insert("document".into(), document);
            }
        }
    }
    campaign
}

fn persist(path: &str, campaign_id: &str, state: &Value) -> Result<(), String> {
    Store::open(path)?.save_session_host(campaign_id, &state.to_string())
}

fn call(request: Value) -> Result<Value, String> {
    session_host_value(request)
}

fn strip_client_fields(request: &mut Value) {
    if let Some(object) = request.as_object_mut() {
        object.remove("state");
        object.remove("path");
        object.remove("role");
        object.remove("session");
    }
}

fn authorize(state: &Value, request: &Value) -> Option<Value> {
    let op = request.get("op").and_then(Value::as_str).unwrap_or("");
    match op {
        "authenticate" | "join" => None,
        "reconnect" => authorize_reconnect(state, request),
        "tokens" | "rotate" | "launch" | "save" | "fail_save" | "shutdown" | "persist"
        | "restore" => require_role(state, request, "gm"),
        _ => require_any_role(state, request),
    }
}

fn authorize_reconnect(state: &Value, request: &Value) -> Option<Value> {
    // A seat claim outlives the invite it came with, so once the invite was
    // replaced the player must show the new one.
    if state.pointer("/tokens/rotated") == Some(&json!(true))
        && state.pointer("/tokens/guest") != request.get("token")
        && !gm_host_reconnect(state, request)
    {
        if let Some(denied) = require_role(state, request, "gm") {
            return Some(denied);
        }
    }
    let seat = request.get("seat").and_then(Value::as_str).unwrap_or("");
    let claim_id = request
        .get("claim_id")
        .and_then(Value::as_str)
        .unwrap_or("");
    let held = state.get("seats").and_then(|seats| seats.get(seat));
    let held_claim = held
        .and_then(|held| held.get("claim_id"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let held_connection = held
        .and_then(|held| held.get("connection_id"))
        .and_then(Value::as_str)
        .unwrap_or("");
    if !seat.is_empty()
        && !claim_id.is_empty()
        && held_claim == claim_id
        && claim_id != held_connection
    {
        return None;
    }
    let connection_id = request
        .get("connection_id")
        .and_then(Value::as_str)
        .unwrap_or("");
    let stored_claim = state
        .get("connection_claims")
        .and_then(|claims| claims.get(connection_id))
        .and_then(Value::as_str)
        .unwrap_or("");
    if !claim_id.is_empty() && stored_claim == claim_id && claim_id != connection_id {
        return None;
    }
    let holds_private_seat_claim =
        state
            .get("seats")
            .and_then(Value::as_object)
            .is_some_and(|seats| {
                seats.values().any(|held| {
                    held.get("connection_id").and_then(Value::as_str) == Some(connection_id)
                        && held.get("claim_id").and_then(Value::as_str) == Some(claim_id)
                        && !claim_id.is_empty()
                        && claim_id != connection_id
                })
            });
    if holds_private_seat_claim {
        return None;
    }
    if require_any_role(state, request).is_none() || gm_host_reconnect(state, request) {
        None
    } else {
        require_any_role(state, request)
    }
}

fn gm_host_reconnect(state: &Value, request: &Value) -> bool {
    let connection_id = request
        .get("connection_id")
        .and_then(Value::as_str)
        .unwrap_or("");
    let role = state
        .get("roles")
        .and_then(|roles| roles.get(connection_id))
        .and_then(Value::as_str);
    let host = state
        .get("tokens")
        .and_then(|tokens| tokens.get("host"))
        .and_then(Value::as_str)
        .unwrap_or("");
    let given = request.get("token").and_then(Value::as_str).unwrap_or("");
    role == Some("gm") && !host.is_empty() && given == host
}

fn require_any_role(state: &Value, request: &Value) -> Option<Value> {
    let connection_id = request
        .get("connection_id")
        .and_then(Value::as_str)
        .unwrap_or("");
    let role = state
        .get("roles")
        .and_then(|roles| roles.get(connection_id))
        .and_then(Value::as_str);
    if role != Some("gm") && role != Some("player") {
        return Some(denied("this connection is not authenticated"));
    }
    require_connection_token(state, request, connection_id)
}

fn require_role(state: &Value, request: &Value, needed: &str) -> Option<Value> {
    let connection_id = request
        .get("connection_id")
        .and_then(Value::as_str)
        .unwrap_or("");
    let role = state
        .get("roles")
        .and_then(|roles| roles.get(connection_id))
        .and_then(Value::as_str);
    if role != Some(needed) {
        return Some(denied("this connection cannot run that host operation"));
    }
    require_connection_token(state, request, connection_id)
}

fn require_connection_token(state: &Value, request: &Value, connection_id: &str) -> Option<Value> {
    let expected = state
        .get("connection_tokens")
        .and_then(|tokens| tokens.get(connection_id))
        .and_then(Value::as_str)
        .unwrap_or("");
    let given = request
        .get("connection_token")
        .and_then(Value::as_str)
        .unwrap_or("");
    if !expected.is_empty() && given == expected {
        None
    } else {
        Some(denied(
            "this request is not bound to the authenticated connection",
        ))
    }
}

fn denied(message: &str) -> Value {
    json!({
        "ok": false,
        "applied": false,
        "code": "DENIED",
        "message": message,
    })
}

fn client_payload(mut response: Value, state: &Value, request: &Value) -> Value {
    let connection_id = request
        .get("connection_id")
        .and_then(Value::as_str)
        .or_else(|| response.get("connection_id").and_then(Value::as_str))
        .unwrap_or("");
    let role = state
        .get("roles")
        .and_then(|roles| roles.get(connection_id))
        .and_then(Value::as_str)
        .unwrap_or("player");
    if role != "gm" {
        if response.get("view").is_some() && !connection_id.is_empty() {
            let projected = call(json!({
                "op": "project",
                "state": state.clone(),
                "connection_id": connection_id,
            }))
            .ok();
            if projected
                .as_ref()
                .is_some_and(|body| body.get("ok") == Some(&json!(true)))
            {
                if let Some(view) = projected.as_ref().and_then(|body| body.get("view")) {
                    response["view"] = view.clone();
                }
            } else if let Some(object) = response.as_object_mut() {
                // A refused projection must not leave the saved campaign on the wire.
                object.remove("view");
            }
        }
        hide_gm_pause(&mut response);
    }
    redact_client(&mut response, role == "gm");
    response
}

fn hide_gm_pause(value: &mut Value) {
    match value {
        Value::Object(map) => {
            for key in ["pause", "waiting"] {
                let gm_pause = map
                    .get(key)
                    .and_then(|pause| pause.get("participant"))
                    .and_then(Value::as_str)
                    == Some("gm");
                if gm_pause {
                    map.remove(key);
                }
            }
            let keys: Vec<String> = map.keys().cloned().collect();
            for key in keys {
                if let Some(child) = map.get_mut(&key) {
                    hide_gm_pause(child);
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                hide_gm_pause(item);
            }
        }
        _ => {}
    }
}

fn redact_client(value: &mut Value, gm: bool) {
    match value {
        Value::Object(map) => {
            map.remove("state");
            map.remove("tokens");
            map.remove("connection_tokens");
            map.remove("connection_claims");
            if !gm {
                map.remove("receipts");
            }
            map.remove("previous");
            map.remove("host_token");
            map.remove("guest_token");
            let keys: Vec<String> = map.keys().cloned().collect();
            for key in keys {
                if let Some(child) = map.get_mut(&key) {
                    redact_client(child, gm);
                }
            }
        }
        Value::Array(items) => {
            for item in items {
                redact_client(item, gm);
            }
        }
        _ => {}
    }
}

pub fn serve(_host: Arc<NativeHost>, addr: &str) -> Result<TcpListener, String> {
    let listener = TcpListener::bind(addr).map_err(|err| err.to_string())?;
    listener
        .set_nonblocking(false)
        .map_err(|err| err.to_string())?;
    Ok(listener)
}

/// How many requests a table answers at once.
const MAX_CONNECTIONS: usize = 256;

pub fn serve_forever(host: Arc<NativeHost>, listener: TcpListener) {
    let open = Arc::new(AtomicUsize::new(0));
    for stream in listener.incoming() {
        let Ok(mut stream) = stream else {
            // Out of file handles: wait for one instead of spinning.
            thread::sleep(Duration::from_millis(50));
            continue;
        };
        let _ = stream.set_write_timeout(Some(WRITE_TIMEOUT));
        let Some(place) = Place::claim(&open, MAX_CONNECTIONS) else {
            let _ = write_http(
                &mut stream,
                503,
                "application/json",
                br#"{"error": "The table is busy. Try again in a moment."}"#,
            );
            continue;
        };
        let host = Arc::clone(&host);
        thread::spawn(move || {
            let _place = place;
            let _ = handle(host, stream);
        });
    }
}

fn handle(host: Arc<NativeHost>, mut stream: TcpStream) -> Result<(), String> {
    let http = read_http(&mut stream, |head| {
        crate::native_desk::upload_limit(&host, head)
    })?;
    if let Some(reply) = crate::native_desk::handle(&host, &http) {
        return write_desk(&mut stream, reply);
    }
    if let Some(page) = join_page(&host, &http) {
        return write_http(&mut stream, page.status, page.content_type, &page.body);
    }
    let request = json_request(&http)?;
    let response = host.client_request(request)?;
    let payload = response.to_string();
    write_http(&mut stream, 200, "application/json", payload.as_bytes())
}

pub struct HttpMessage {
    pub method: String,
    pub path: String,
    pub query: String,
    pub headers: String,
    /// The body as text. A recording is only whole in `raw`.
    pub body: String,
    pub raw: Vec<u8>,
}

struct HttpPage {
    status: u16,
    content_type: &'static str,
    body: Vec<u8>,
}

fn write_http(
    stream: &mut TcpStream,
    status: u16,
    content_type: &str,
    body: &[u8],
) -> Result<(), String> {
    write_desk(
        stream,
        crate::native_desk::DeskReply {
            status,
            content_type: content_type.to_string(),
            body: body.to_vec(),
            cookies: Vec::new(),
            extra: Vec::new(),
        },
    )
}

fn write_desk(stream: &mut TcpStream, reply: crate::native_desk::DeskReply) -> Result<(), String> {
    let reason = match reply.status {
        200 => "OK",
        206 => "Partial Content",
        400 => "Bad Request",
        304 => "Not Modified",
        403 => "Forbidden",
        404 => "Not Found",
        409 => "Conflict",
        413 => "Content Too Large",
        416 => "Range Not Satisfiable",
        502 => "Bad Gateway",
        503 => "Service Unavailable",
        _ => "Error",
    };
    let mut headers = format!(
        "HTTP/1.1 {} {reason}\r\nContent-Type: {}\r\nContent-Length: {}\r\nConnection: close\r\n",
        reply.status,
        reply.content_type,
        reply.body.len()
    );
    for cookie in &reply.cookies {
        headers.push_str("Set-Cookie: ");
        headers.push_str(cookie);
        headers.push_str("\r\n");
    }
    for (name, value) in &reply.extra {
        headers.push_str(name);
        headers.push_str(": ");
        headers.push_str(value);
        headers.push_str("\r\n");
    }
    headers.push_str("\r\n");
    stream
        .write_all(headers.as_bytes())
        .map_err(|err| err.to_string())?;
    stream
        .write_all(&reply.body)
        .map_err(|err| err.to_string())?;
    Ok(())
}

fn join_page(host: &NativeHost, http: &HttpMessage) -> Option<HttpPage> {
    if !http.method.eq_ignore_ascii_case("GET") {
        return None;
    }
    if http.path != "/join" && http.path != "/" && http.path != "/play" {
        return None;
    }
    if http.path != "/join" && query_value(&http.query, "k").is_none() {
        return None;
    }
    let token = query_value(&http.query, "k").unwrap_or("");
    if !host.guest_token_matches(token) {
        return Some(HttpPage {
            status: 403,
            content_type: "text/html; charset=utf-8",
            body: DENIED_PAGE.as_bytes().to_vec(),
        });
    }
    Some(HttpPage {
        status: 200,
        content_type: "text/html; charset=utf-8",
        body: PLAYER_PAGE.as_bytes().to_vec(),
    })
}

fn query_value<'a>(query: &'a str, name: &str) -> Option<&'a str> {
    query.split('&').find_map(|pair| {
        let (key, value) = pair.split_once('=')?;
        (key == name && !value.is_empty()).then_some(value)
    })
}

const PLAYER_PAGE: &str = r##"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Join table</title>
<style>
  html, body { margin: 0; min-height: 100%; background: #F5E8D0; color: #181511; }
  body { font: 17px/1.45 Alegreya, Georgia, serif; max-width: 28rem; margin: 0 auto; padding: 2rem 1.25rem 3rem; }
  h1, h2 { font-family: "IM Fell English", Georgia, serif; font-weight: 400; }
  h1 { font-size: 2rem; margin: 0 0 0.4rem; }
  p.sub { color: #5C5348; margin: 0 0 1.25rem; }
  .err { color: #851F1B; margin: 0 0 1rem; }
  .seats { display: flex; flex-direction: column; gap: 0.6rem; }
  button.seat { text-align: left; width: 100%; min-height: 44px; border: 1px solid #181511; background: #FBF3E4; color: #181511; padding: 0.75rem 1rem; cursor: pointer; }
  button.seat:disabled { color: #5C5348; border-color: #5C5348; cursor: default; }
  button.seat.yours, button.seat.yours:disabled { color: #181511; border-color: #851F1B; }
  button.seat:focus { outline: 2px solid #851F1B; outline-offset: 2px; }
  #view { margin-top: 1.5rem; }
  #view li { margin: 0.35rem 0; }
</style>
</head>
<body>
  <h1>Join the table</h1>
  <p class="sub">Pick an open seat. You see only what that seat may know.</p>
  <p class="err" id="err" hidden></p>
  <div class="seats" id="seats"></div>
  <div id="view" hidden>
    <h2 id="seat-name"></h2>
    <ul id="facts"></ul>
  </div>
<script>
const token = new URLSearchParams(location.search).get("k") || "";
const storeKey = "enedi-guest";
const saved = (() => { try { return JSON.parse(sessionStorage.getItem(storeKey) || "null"); } catch (err) { return null; } })();
const connectionId = (saved && saved.connectionId) || ("guest-" + (crypto.randomUUID ? crypto.randomUUID() : String(Date.now())));
let connectionToken = (saved && saved.connectionToken) || "";
let claimed = (saved && saved.claimed) || "";
let claimId = (saved && saved.claimId) || ("claim-" + connectionId);
function remember() {
  sessionStorage.setItem(storeKey, JSON.stringify({connectionId, connectionToken, claimed, claimId}));
}
function showError(message) {
  const err = document.getElementById("err");
  err.hidden = !message;
  err.textContent = message || "";
}
async function post(body) {
  const response = await fetch("/", {
    method: "POST",
    headers: {"Content-Type": "application/json"},
    body: JSON.stringify(body)
  });
  return response.json();
}
function visibleFacts(view) {
  const facts = Array.isArray(view && view.facts) ? view.facts : [];
  return facts.filter(fact => fact && fact.kind !== "gm_secret" && fact.text);
}
async function refresh() {
  const lobby = await post({op: "lobby", connection_id: connectionId, connection_token: connectionToken});
  if (!lobby.ok) { showError(lobby.message || "The lobby is closed."); return; }
  const seats = lobby.seats || {};
  const order = Array.isArray(lobby.turn_order) ? lobby.turn_order : Object.keys(seats);
  const root = document.getElementById("seats");
  root.replaceChildren();
  order.forEach(id => {
    const held = seats[id] && seats[id].claimed;
    const button = document.createElement("button");
    button.className = "seat";
    button.type = "button";
    button.textContent = claimed === id ? id + " — yours" : (held ? id + " — taken" : id);
    button.disabled = Boolean(held);
    if (claimed === id) button.classList.add("yours");
    button.addEventListener("click", () => claim(id));
    root.appendChild(button);
  });
  if (claimed) {
    const projected = await post({op: "project", connection_id: connectionId, connection_token: connectionToken});
    if (!projected.ok) { showError(projected.message || "This seat cannot see the table."); return; }
    const view = projected.view || {};
    document.getElementById("view").hidden = false;
    document.getElementById("seat-name").textContent = claimed;
    const facts = document.getElementById("facts");
    facts.replaceChildren();
    visibleFacts(view).forEach(fact => {
      const item = document.createElement("li");
      item.textContent = fact.text;
      facts.appendChild(item);
    });
  }
}
async function claim(seat) {
  const reply = await post({
    op: "claim",
    connection_id: connectionId,
    connection_token: connectionToken,
    seat,
    claim_id: claimId
  });
  if (!reply.ok) { showError(reply.message || "That seat is not open."); return; }
  claimed = seat;
  remember();
  showError("");
  await refresh();
}
async function start() {
  if (!token) { showError("Open the tokenised URL printed by the server."); return; }
  const joined = await post({
    op: "join",
    connection_id: connectionId,
    token,
    connection_token: connectionToken || undefined,
    seat: claimed || undefined,
    claim_id: claimed ? claimId : undefined
  });
  if (!joined.ok) {
    const recovered = claimed ? await post({
      op: "reconnect",
      connection_id: connectionId,
      connection_token: connectionToken,
      seat: claimed,
      claim_id: claimId,
      token
    }) : joined;
    if (!recovered.ok) { showError(joined.message || recovered.message || "That invite does not open this table."); return; }
    connectionToken = recovered.connection_token || connectionToken;
    remember();
    await refresh();
    return;
  }
  connectionToken = joined.connection_token || connectionToken;
  remember();
  await refresh();
}
start();
</script>
</body>
</html>
"##;

const DENIED_PAGE: &str = r##"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>Join table</title>
<style>
  html, body { margin: 0; min-height: 100%; background: #F5E8D0; color: #181511; }
  body { font: 17px/1.45 Alegreya, Georgia, serif; max-width: 28rem; margin: 0 auto; padding: 2rem 1.25rem 3rem; }
  h1 { font-family: "IM Fell English", Georgia, serif; font-weight: 400; font-size: 2rem; margin: 0 0 0.4rem; }
  p { color: #851F1B; }
</style>
</head>
<body>
  <h1>Join the table</h1>
  <p>That invite does not open this table. Open the tokenised URL printed by the server.</p>
</body>
</html>
"##;

fn json_request(http: &HttpMessage) -> Result<Value, String> {
    if http.body.trim().is_empty() {
        Ok(json!({"op": "lobby", "connection_id": "table"}))
    } else {
        serde_json::from_str(http.body.trim()).map_err(|err| err.to_string())
    }
}

const MAX_BODY: usize = 1_000_000;

/// Read one request. `limit` sees the request before its body is read, so a
/// large body is taken only from someone the table knows.
fn read_http(
    stream: &mut TcpStream,
    limit: impl FnOnce(&HttpMessage) -> usize,
) -> Result<HttpMessage, String> {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 16 * 1024];
    let started = Instant::now();
    let deadline = started + HEAD_TIME;
    let header_end = loop {
        let n = read_before(stream, &mut chunk, deadline).map_err(|err| err.to_string())?;
        if n == 0 {
            break buf
                .windows(4)
                .position(|window| window == b"\r\n\r\n")
                .map(|index| index + 4);
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(index) = buf.windows(4).position(|window| window == b"\r\n\r\n") {
            break Some(index + 4);
        }
        if buf.len() > MAX_BODY {
            return Err("the request is too large".into());
        }
    };
    let Some(header_end) = header_end else {
        return Ok(HttpMessage {
            method: "GET".into(),
            path: "/".into(),
            query: String::new(),
            headers: String::new(),
            body: String::new(),
            raw: Vec::new(),
        });
    };
    let headers = String::from_utf8_lossy(&buf[..header_end]).into_owned();
    let line = headers.lines().next().unwrap_or("");
    let mut parts = line.split_whitespace();
    let method = parts.next().unwrap_or("GET").to_string();
    let target = parts.next().unwrap_or("/");
    let (path, query) = target
        .split_once('?')
        .map(|(path, query)| (path.to_string(), query.to_string()))
        .unwrap_or_else(|| (target.to_string(), String::new()));
    let length = content_length(&headers).unwrap_or(0);
    let mut http = HttpMessage {
        method,
        path,
        query,
        headers,
        body: String::new(),
        raw: Vec::new(),
    };
    if length > MAX_BODY && length > limit(&http) {
        return Err("the request is too large".into());
    }
    let deadline = started + body_time(length as u64);
    while buf.len() < header_end + length {
        let n = read_before(stream, &mut chunk, deadline).map_err(|err| err.to_string())?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    let end = if length == 0 {
        buf.len()
    } else {
        (header_end + length).min(buf.len())
    };
    http.raw = buf[header_end..end].to_vec();
    if length <= MAX_BODY {
        let text = String::from_utf8_lossy(&http.raw);
        http.body = if length == 0 { text.trim() } else { &text }.to_string();
    }
    Ok(http)
}

fn content_length(headers: &str) -> Option<usize> {
    for line in headers.lines() {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        if name.eq_ignore_ascii_case("content-length") {
            return value.trim().parse().ok();
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_fault_during_one_request_leaves_the_table_open_for_the_rest() {
        let name = format!("enedi-held-{}.sqlite", std::process::id());
        let path = std::env::temp_dir().join(name);
        let path = path.to_str().unwrap();
        let host = NativeHost::open(path, "t", json!({"seats": ["ada"]})).unwrap();
        host.request(json!({"op": "tokens", "host_token": "h", "guest_token": "g"}))
            .unwrap();
        let fault = thread::scope(|scope| {
            scope
                .spawn(|| {
                    let _state = host.state.lock();
                    panic!("a fault while the table is held");
                })
                .join()
        });
        assert!(fault.is_err());
        assert!(host.guest_token_matches("g"));
        let joined = host.client_request(json!({
            "op": "join", "connection_id": "ada", "token": "g", "seat": "ada",
        }));
        assert_eq!(joined.unwrap()["ok"], true);
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn going_on_opens_the_catalogue_of_the_next_scenario() {
        let root = std::env::temp_dir().join(format!("enedi-go-on-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let scenarios = root.join("scenarios");
        let rulesets = root.join("rulesets");
        std::fs::create_dir_all(&scenarios).unwrap();
        std::fs::create_dir_all(&rulesets).unwrap();
        // A book with no procedures is a catalogue game, whatever a later shelf holds.
        std::fs::write(
            rulesets.join("ember-lite.json"),
            r#"{"id":"ember-lite","name":"Ember-Lite","procedures":[]}"#,
        )
        .unwrap();
        let source = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../engine/tests/python_games/scenarios/ember_hollow.yaml");
        let hollow = std::fs::read_to_string(&source).unwrap();
        let first = scenarios.join("hollow.yaml");
        let second = scenarios.join("ridge.yaml");
        std::fs::write(
            &first,
            format!(
                "{hollow}\nplay:\n  next:\n    - id: ridge\n      to: ridge\n      label: On to the ridge\n"
            ),
        )
        .unwrap();
        let ridge = hollow
            .replace("id: ember-hollow", "id: ember-ridge")
            .replace("title: Ember Hollow", "title: Ember Ridge");
        std::fs::write(&second, ridge).unwrap();
        // A path onward makes the first scenario playable. The next one has no
        // procedures and no play of its own, so it is a catalogue game.
        assert!(!crate::scenario_seed::scenario_is_catalog(&first).unwrap());
        assert!(crate::scenario_seed::scenario_is_catalog(&second).unwrap());

        let database = root.join("table.sqlite");
        let database = database.to_str().unwrap();
        let campaign = campaign_from_scenario(&first, "t").unwrap();
        let host = NativeHost::open(database, "t", campaign)
            .unwrap()
            .with_scenario(first.to_str().unwrap(), false);
        assert!(!host.has_catalog());

        let mut ended = host.snapshot()["campaigns"]["t"].clone();
        ended["status"] = json!("ended");
        host.request(json!({"op": "save", "campaign": ended}))
            .unwrap();
        host.go_on("ridge").unwrap();
        assert!(host.has_catalog());
        assert_eq!(host.scenario().as_deref(), Some(second.as_path()));
        let title = host
            .catalog_request(json!({
                "method": "GET", "path": "/api/state", "seat": "", "gm": true, "body": {},
            }))
            .unwrap()
            .1["scenario"]
            .clone();
        assert_eq!(title, json!("Ember Ridge"));
        let _ = std::fs::remove_dir_all(&root);
    }
}
