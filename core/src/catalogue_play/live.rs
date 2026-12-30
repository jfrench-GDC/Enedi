//! A live table of a built-in game: the campaign, its transcript and its log,
//! kept in the same database the Python table uses. Every play is saved whole or
//! not at all. A request this host cannot answer is refused and leaves the save
//! as it was. So is a save that the Python rules began.

use std::collections::BTreeSet;
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};

use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};

use super::log;
use super::own_book;
use super::table::{now, Refusal, Table};
use super::value::*;
use crate::game_files;
use crate::host_store::{HostAction, SeatedIdentity};
use crate::scenario_seed::{campaign_from_scenario, scenario_is_catalog};
use crate::store::{newer_than_this, Store};
use crate::{content, gm_desk, media, scenario_check};

/// Every shipped ruleset these tables play, made by `studio/build_catalog.py`.
const RULES: &[u8] = include_bytes!("../../data/table_rules.zip");

/// The parts of a screen that the transcript row keeps across a restart.
const KEPT: &[&str] = &[
    "last_shown",
    "last_gate",
    "last_theater",
    "last_omen",
    "last_incoming",
    "last_check",
    "last_attack",
    "last_held_turn",
    "last_roll_prior_token",
];

/// How many lines of the talk go to a screen. Each action sends them again.
const SHOWN: usize = 200;

/// How a table opens.
pub struct Opening<'a> {
    pub scenario: &'a Path,
    pub database: &'a str,
    /// The table's own name. Each game it plays has an id of its own.
    pub table: &'a str,
    /// Start a new game, whatever is saved.
    pub fresh: bool,
    pub seed: Option<&'a str>,
    /// What `enedi_host` was started with: `--force`, `--non-deterministic` and
    /// `--play-source`.
    pub options: &'a [String],
    /// The model that runs the table: its `name`, its `model` and whether it is
    /// `routed`. Nothing when a person does.
    pub ai: Option<Value>,
}

/// What a request comes to.
pub enum Answer {
    Done(u16, Value),
    /// The GM's reply is needed first, and nothing was changed. The same request
    /// goes on when it brings the reply, unless the table has moved from `on`.
    Ask {
        question: Value,
        on: u64,
    },
}

/// Every state that a table has been in, across the games of this program.
static STATES: AtomicU64 = AtomicU64::new(0);

fn next_state() -> u64 {
    STATES.fetch_add(1, Ordering::Relaxed)
}

pub struct LiveTable {
    store: Store,
    campaign: Value,
    profile: Value,
    memory: Value,
    /// Lines from before the ones in `memory`, since this table opened.
    told: Vec<Value>,
    around: Value,
    /// The scenario file, whose folder holds the table's sounds.
    path: String,
    /// The GM's notes and player screen, saved beside the database.
    notes: Value,
    desk_file: PathBuf,
    /// Whether this opened a new game.
    began: bool,
    /// Whether the save holds `campaign` as it is, but for the history left there.
    saved: bool,
    state: u64,
}

/// What a player reads about a save that only the Python rules could go on with.
pub const OLD_SAVE: &str = "This game was made with an older version of Enedi and can no longer be played. Its save was left as it is. You can start a new game.";

/// What someone reads when a save names rules that this version does not know.
pub const UNKNOWN_SAVE: &str = "This game was made with a version of Enedi that this one does not \
     know. Its save was left as it was. You can start a new game.";

/// An error, or a save that only the Python rules could go on with.
pub enum Stop {
    Old,
    Failed(String),
}

impl From<Stop> for String {
    fn from(stop: Stop) -> Self {
        match stop {
            Stop::Old => OLD_SAVE.into(),
            Stop::Failed(why) => why,
        }
    }
}

impl From<String> for Stop {
    fn from(why: String) -> Self {
        Self::Failed(why)
    }
}

impl From<Refusal> for Stop {
    fn from(refusal: Refusal) -> Self {
        if refusal.missing {
            Self::Failed(cannot(&refusal.reason))
        } else {
            Self::Failed(refusal.reason)
        }
    }
}

/// A gap in these rules, said to whoever met it.
fn cannot(reason: &str) -> String {
    let what = reason
        .strip_suffix(" is not on this host yet")
        .unwrap_or(reason);
    format!("This version of Enedi cannot play {what}.")
}

/// One set of rules this host holds, by its name on the shelf.
fn held(name: &str) -> Result<Option<Value>, Stop> {
    let mut shelf =
        zip::ZipArchive::new(Cursor::new(RULES)).map_err(|err| Stop::Failed(err.to_string()))?;
    let Ok(mut found) = shelf.by_name(&format!("{name}.json")) else {
        return Ok(None);
    };
    let mut text = String::new();
    found
        .read_to_string(&mut text)
        .map_err(|err| Stop::Failed(err.to_string()))?;
    serde_json::from_str(&text)
        .map(Some)
        .map_err(|err| Stop::Failed(err.to_string()))
}

/// The rules of a game: a shipped one, or the rulebook someone changed or wrote
/// from one.
pub fn rules(ruleset: &str) -> Result<Value, Stop> {
    let shipped = held(ruleset)?;
    let path = game_files::content_dir()
        .join("rulesets")
        .join(format!("{ruleset}.json"));
    let bytes = std::fs::read(path).ok();
    // Git and some editors on Windows end each line with `\r\n`. The book is the same one.
    let mark = bytes.as_ref().map(|bytes| {
        let same: Vec<u8> = bytes.iter().copied().filter(|b| *b != b'\r').collect();
        format!("{:x}", Sha256::digest(same))
    });
    let mark = mark.unwrap_or_default();
    let builtin = shipped
        .as_ref()
        .is_some_and(|rules| truthy(&rules["shipped"]));
    if let Some(rules) = &shipped {
        if rules["edited"] == mark.as_str() || (bytes.is_none() && builtin) {
            let bare = &rules["bare"];
            if bytes.is_none() && bare.is_object() {
                return own_book::rules(ruleset, &json!({}), rules, &usual()?["usual"]);
            }
            return Ok(shipped.unwrap_or_default());
        }
    }
    let refused = |why: &str| {
        Stop::Failed(format!(
            "The rulebook \u{201c}{ruleset}\u{201d} cannot be played. {why}"
        ))
    };
    let book: Value = bytes
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .ok_or_else(|| refused("It is not on this computer, or it could not be read."))?;
    let protocol = truthy(&book["kernels"]) && !builtin;
    if !protocol && !builtin && truthy(&book["procedures"]["procedures"]) {
        return Err(refused(
            "Its own procedures have to be attached to the scenario.",
        ));
    }
    // Only books saved before they held their own steps play by the older games. A book
    // that builds characters by its own form had steps, and has lost them.
    if book["creation"]["sections"].is_array() && !truthy(&book["procedures"]["procedures"]) {
        return Err(refused(
            "It has no actions left. Write one in Engine, or start again from a copy of the game.",
        ));
    }
    let families = usual()?;
    let own = shipped.as_ref().filter(|_| !builtin).cloned();
    let mut base = match shipped.filter(|_| builtin) {
        Some(rules) => rules,
        None if protocol => own_book::protocol(&book, held("quorum")?, &families["families"])
            .map_err(|why| {
                Stop::Failed(format!(
                    "The rulebook \u{201c}{ruleset}\u{201d} could not be used. {why}"
                ))
            })?,
        None => families["families"][text(&book["family"])].clone(),
    };
    if !base.is_object() || base["profile"]["runtime_status"] == "book_only" {
        return Err(refused("Enedi has no engine for its family."));
    }
    // A shipped rulebook keeps its own cast and shelf when someone changes it.
    if let Some(own) = own {
        for key in ["premades", "kit", "genre"] {
            base[key] = own[key].clone();
        }
        let start = if base["bare"].is_object() {
            "bare"
        } else {
            "profile"
        };
        base[start]["kit"] = own["kit"].clone();
    }
    let named = json!({"id": ruleset, "name": book["name"], "family": base["profile"]["family"],
        "forked_from": book["forked_from"]});
    let form = super::creation::starts_from(&named);
    base["form"] = match held(form)? {
        Some(rules) => rules["sheet_schema"].clone(),
        None => base["sheet_schema"].clone(),
    };
    own_book::rules(ruleset, &book, &base, &families["usual"])
}

/// What any rulebook starts with, and each family's rules before anyone writes on them.
fn usual() -> Result<Value, Stop> {
    held("_families")?.ok_or_else(|| Stop::Failed("This build has no families.".into()))
}

/// What a built-in game asks of this scenario.
pub fn check(document: &Value) -> Vec<String> {
    match rules(&ruleset_of(document)) {
        Ok(rules) => super::check::issues(document, &rules["profile"]),
        Err(stop) => vec![stop.into()],
    }
}

/// [`check`], with what a scene of these games would want for its things.
pub fn advice(document: &Value) -> Vec<String> {
    let mut out = check(document);
    out.extend(super::check::advice(document));
    out
}

pub fn ruleset_of(document: &Value) -> String {
    text(&document["ruleset"]).to_lowercase()
}

impl LiveTable {
    pub fn open(opening: &Opening<'_>) -> Result<Self, Stop> {
        let path = &opening.scenario.to_string_lossy();
        let (document, _) = content::import_table_file(path, content::TABLE_KEYS)
            .map_err(|err| format!("The scenario could not be read: {err}"))?;
        let document = document.ok_or_else(|| {
            Stop::Failed("This file has rules and no places, so there is nowhere to play.".into())
        })?;
        let rules = rules(&ruleset_of(&document))?;
        let scenario = raw_text(&document["id"]);

        if !opening.fresh {
            old_game(opening.database, opening.table, &scenario, &rules)?;
        }
        let database = game_files::catalog_database(opening.database);
        if let Some(folder) = Path::new(&database).parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        game_files::adopt_saved_tables(opening.database, &database)?;
        let mut store = Store::open(&database)?;
        let mut id = opening.table.to_string();
        let mut saved = None;
        if opening.fresh {
            id = new_game_id(opening.table);
        } else {
            id = store.campaign_head(&id, &scenario)?.unwrap_or(id);
            if known(&store, &id)? {
                let campaign = store.load_snapshot(&id)?;
                if campaign["scenario_id"] == scenario.as_str() && begun(&campaign) {
                    saved = Some(campaign);
                } else {
                    // The table's own name already belongs to another scenario's game.
                    id = new_game_id(opening.table);
                }
            }
        }
        if let Some(campaign) = &saved {
            playable(campaign, &rules)?;
        }
        let mut issues = scenario_check::issues(&document);
        issues.extend(super::check::issues(&document, &rules["profile"]));
        if !issues.is_empty() {
            let count = issues.len();
            if !opening.options.iter().any(|option| option == "--force") {
                return Err(Stop::Failed(format!(
                    "Scenario {} has unresolved issues:\n  - {}",
                    quoted(&scenario),
                    issues.join("\n  - ")
                )));
            }
            eprintln!("[warning] running with {count} unresolved issue(s)");
        }

        let began = saved.is_none();
        let revision = Store::content_revision(&document)?;
        let campaign = match saved {
            Some(campaign) => campaign,
            None => begin(opening, &document, &rules, &id, &revision)?,
        };
        let mut table = Table::new(campaign, rules["profile"].clone());
        // The Python table let a round wait in a game with no dice for it. Nobody could
        // ever throw it, and it held up everything else.
        let waits = &table.campaign["procedure_state"]["pending"]["spec"];
        let idle = waits["type"] == "roll_round";
        if idle && !table.pooled() {
            drop_key(&mut table.campaign["procedure_state"], "pending");
        }
        super::start::open(&mut table);
        if table.campaign["roller_state"].is_null() {
            table.campaign["roller_state"] = table.dice.saved();
        }
        let campaign = table.campaign;
        store.begin_immediate()?;
        let kept = (|| {
            if began {
                store.upsert_scenario_version(&scenario, &document, "play", Some(&revision))?;
                store.save_snapshot(&campaign)?;
            }
            store.set_campaign_head(opening.table, &scenario, &id)
        })();
        match kept {
            Ok(()) => store.commit_hold()?,
            Err(why) => {
                let _ = store.rollback_hold();
                return Err(why.into());
            }
        }
        let scope = format!("{:x}", Sha256::digest(id.as_bytes()));
        let desk_file = PathBuf::from(format!("{database}.campaigns"))
            .join(scope)
            .join("gm-desk.json");
        let mut around = around(path, &document, &rules, &campaign, &revision);
        if let Some(ai) = &opening.ai {
            around["ai"] = ai.clone();
            around["script"] = super::ai::script(&document);
        }
        around["log_file"] = json!(desk_file.with_file_name("session-log.md"));
        let notes = std::fs::read_to_string(&desk_file).unwrap_or_default();
        let notes = serde_json::from_str(&notes).unwrap_or(json!({}));
        let mut live = Self {
            notes: gm_desk::open(&notes, &raw_text(&rules["genre"])),
            path: (*path).to_string(),
            around,
            told: Vec::new(),
            memory: remembered(&store, &campaign, opening.ai.as_ref())?,
            profile: rules["profile"].clone(),
            store,
            campaign,
            desk_file,
            began,
            saved: began,
            state: next_state(),
        };
        log::recent(&mut live.campaign);
        live.look_around();
        Ok(live)
    }

    /// Say which game was put on the table. A game that goes on keeps its words.
    pub fn announce(&mut self, new_game: bool) -> Result<(), String> {
        if !self.began {
            return Ok(());
        }
        let line = if new_game {
            format!("A new game begins at {}.", place_name(&self.campaign))
        } else {
            let title = raw_text(&self.around["title"]);
            format!("Launched {title}. Campaign {}.", self.campaign_id())
        };
        self.memory["transcript"] = json!([{"role": "system", "text": line}]);
        let transcript = self.transcript(&self.memory);
        self.store.save_transcript(&self.campaign_id(), &transcript)
    }

    /// Go on with the scenario file as it has just been saved.
    pub fn follow_file(&mut self) -> Result<(), String> {
        let (document, _) = content::import_table_file(&self.path, content::TABLE_KEYS)
            .map_err(|err| format!("The scenario could not be read: {err}"))?;
        let document = document.ok_or("The file has no places, so it is not a scenario.")?;
        let revision = Store::content_revision(&document)?;
        let (log_file, ai) = (self.around["log_file"].take(), self.around["ai"].take());
        let kept = ["sheet_schema", "premades", "unfit", "genre"]
            .map(|key| (key, self.around[key].clone()));
        let rules: Map<String, Value> = kept
            .into_iter()
            .map(|(key, value)| (key.to_string(), value))
            .collect();
        let (path, rules) = (&self.path, json!(rules));
        self.around = around(path, &document, &rules, &self.campaign, &revision);
        self.around["log_file"] = log_file;
        if ai.is_object() {
            self.around["ai"] = ai;
            self.around["script"] = super::ai::script(&document);
        }
        let scenario = raw_text(&document["id"]);
        self.store
            .upsert_scenario_version(&scenario, &document, "save", Some(&revision))?;
        Ok(())
    }

    fn campaign_id(&self) -> String {
        raw_text(&self.campaign["id"])
    }

    /// Whether a model runs this table.
    pub fn narrated(&self) -> bool {
        self.around["ai"].is_object()
    }

    /// Whether anything was played since the table was in this state.
    pub fn moved_from(&self, state: u64) -> bool {
        self.state != state
    }

    /// Answer one desk request, with what the GM has replied to it so far.
    /// A failure changes nothing.
    pub fn request(&mut self, asked: &Value, replies: &[Value]) -> Result<Answer, Stop> {
        self.look_around();
        if asked["path"] == "/api/gm/world" {
            let found = media::list_loops(&self.path);
            let named: BTreeSet<String> = found.iter().map(|row| raw_text(&row["name"])).collect();
            self.around["audio"] = json!(named);
        }
        if asked["body"]["op"] == "export_log" {
            self.around["told"] = json!(self.told);
        }
        let command = &asked["body"]["command_id"];
        let prior = match command.as_str().filter(|id| !id.is_empty()) {
            Some(command) => self.store.seated_command(&self.campaign_id(), command)?,
            None => None,
        };
        let act = |campaign: &Value| {
            let parts = [
                ("profile", self.profile.clone()),
                ("around", self.around.clone()),
                ("notes", self.notes.clone()),
                ("request", asked.clone()),
                ("prior", json!(prior)),
                ("replies", json!(replies)),
            ];
            super::desk::answer_on(campaign, &self.memory, parts.into_iter().collect())
        };
        let mut full = None;
        let mut answer = if replies.is_empty() {
            act(&self.campaign)
        } else {
            act(full.insert(self.whole_story()?))
        };
        if full.is_none() && answer["ask"].is_object() {
            // The GM's model is told what happened here before, however long ago.
            answer = act(full.insert(self.whole_story()?));
        }
        if answer["ask"].is_object() {
            return Ok(Answer::Ask {
                question: answer["ask"].take(),
                on: self.state,
            });
        }
        if truthy(&answer["missing"]) {
            if self.holds_own_roll() {
                let waiting = "Waiting for the roll";
                return Ok(Answer::Done(409, json!({"error": waiting})));
            }
            let error = cannot(&raw_text(&answer["reason"]));
            return Ok(Answer::Done(400, json!({"error": error})));
        }
        drop_key(&mut self.around, "told");
        let notes = answer["notes"].take();
        if asked["method"] != "GET" && notes != self.notes {
            // It is written beside the old file, and takes its place once the play is saved.
            self.write(&self.desk_draft(), &pretty(&notes))?;
        }
        if let Some(log) = answer["session_log"].as_str() {
            self.write(&self.desk_file.with_file_name("session-log.md"), log)?;
        }
        let (campaign, memory) = (answer["campaign"].take(), answer["memory"].take());
        let played = campaign != *full.as_ref().unwrap_or(&self.campaign);
        self.keep(campaign, played, memory, &answer)?;
        if asked["method"] != "GET" && notes != self.notes {
            std::fs::rename(self.desk_draft(), &self.desk_file)
                .map_err(|err| format!("The GM's notes were not saved: {err}"))?;
        }
        self.notes = notes;
        let status = answer["status"].as_u64().unwrap_or(500) as u16;
        Ok(Answer::Done(status, answer["body"].take()))
    }

    fn desk_draft(&self) -> PathBuf {
        self.desk_file.with_extension("tmp")
    }

    fn write(&self, file: &Path, text: &str) -> Result<(), String> {
        file.parent()
            .map_or(Ok(()), std::fs::create_dir_all)
            .and_then(|()| std::fs::write(file, text))
            .map_err(|err| format!("The GM's notes were not saved: {err}"))
    }

    /// A game's own action stopped here holds dice that only this host can throw.
    fn holds_own_roll(&self) -> bool {
        self.campaign["procedure_state"]["pending"]["route"] == "procedure"
    }

    /// The game with every event since its first, as the save has them.
    fn whole_story(&self) -> Result<Value, String> {
        let mut campaign = self.campaign.clone();
        campaign["event_log"] = self.store.event_log(&self.campaign_id())?;
        Ok(campaign)
    }

    fn keep(
        &mut self,
        mut campaign: Value,
        played: bool,
        memory: Value,
        answer: &Value,
    ) -> Result<(), String> {
        let id = self.campaign_id();
        let transcript = self.transcript(&memory);
        // Walking to where you stand is an answer, and nothing to write down.
        let written = !rows(&answer["steps"]).is_empty();
        if !played && !written && transcript == self.transcript(&self.memory) {
            self.memory = memory;
            return Ok(());
        }
        self.store.begin_immediate()?;
        let store = &mut self.store;
        let kept = (|| {
            if played && self.saved {
                store.save_changes(&self.campaign, &campaign)?;
            } else if played {
                store.save_snapshot(&campaign)?;
            }
            store.save_transcript(&id, &transcript)?;
            write_steps(store, &id, rows(&answer["steps"]))
        })();
        let kept = kept.and_then(|()| self.store.commit_hold());
        if let Err(why) = kept {
            let _ = self.store.rollback_hold();
            return Err(why);
        }
        if played {
            log::recent(&mut campaign);
            self.campaign = campaign;
            self.saved = true;
        }
        self.memory = memory;
        self.shorten();
        self.state = next_state();
        Ok(())
    }

    /// Keep the lines a screen shows, and put the ones before them aside.
    fn shorten(&mut self) {
        let Some(lines) = self.memory["transcript"].as_array_mut() else {
            return;
        };
        let past = lines.len().saturating_sub(SHOWN);
        self.told.extend(lines.drain(..past));
        if !self.told.is_empty() {
            self.memory["transcript_before"] = json!(self.told.len());
        }
    }

    /// The transcript row, as both hosts read it back.
    fn transcript(&self, memory: &Value) -> String {
        let said = rows(&memory["transcript"]);
        let mut out = json!({
            "campaign_id": self.campaign["id"], "transcript": said[said.len().saturating_sub(80)..],
        });
        for key in KEPT {
            out[*key] = memory[*key].clone();
        }
        out.to_string()
    }

    /// What the GM shows the players, and the sounds on file that a play or the GM may ask for.
    fn look_around(&mut self) {
        self.around["sound"] = self.notes["sound"].clone();
        for file in media::list_loops(&self.path) {
            let name = raw_text(&file["name"]);
            self.around["sounds"][&name] = json!(format!("/audio/{name}"));
        }
        let table = Table::new(self.campaign.take(), Value::Null);
        let (genre, start) = (&self.around["genre"], &self.around["starts_at"]);
        let (genre, start) = (raw_text(genre), raw_text(start));
        let scene = super::gm::scene(&table, &genre, &start, &self.notes["show"], false);
        self.campaign = table.campaign;
        self.around["shown"] = gm_desk::shown(&mut self.notes, &scene);
        self.around["people"] = json!(self
            .campaign
            .get("entities")
            .and_then(Value::as_object)
            .into_iter()
            .flatten()
            .filter(|(_, row)| row["kind"] == "npc")
            .map(|(_, row)| row["name"].clone())
            .collect::<Vec<_>>());
    }
}

fn pretty(value: &Value) -> String {
    serde_json::to_string_pretty(value).unwrap_or_default()
}

fn known(store: &Store, id: &str) -> Result<bool, String> {
    store
        .connection()
        .query_row(
            "SELECT EXISTS(SELECT 1 FROM campaigns WHERE id=?1)",
            [id],
            |row| row.get(0),
        )
        .map_err(|err| err.to_string())
}

/// Write down what was played, in order, inside the caller's transaction.
pub(super) fn write_steps(store: &mut Store, id: &str, steps: &[Value]) -> Result<(), String> {
    for step in steps {
        let spec = &step["spec"];
        let (command, kind) = (raw_text(&spec["command_id"]), raw_text(&spec["type"]));
        let digest = raw_text(&step["digest"]);
        let identity = (!digest.is_empty()).then_some(SeatedIdentity {
            campaign_id: id,
            command_id: &command,
            kind: &kind,
            digest: &digest,
            result: &step["result"],
        });
        // A thrown roll takes the place of the row that waited for it, so
        // that a replay plays it once. A press may have been logged after that
        // row. Then the throw is a row of its own.
        let mut receipt = step["receipt"].clone();
        if truthy(&step["thrown"]) {
            if let Some((seq, last)) = waiting_row(store, id)? {
                if last {
                    let (state, receipt) = (Some(&step["state"]), Some(&receipt));
                    store.finish_waiting_step(id, seq, spec, state, receipt, identity)?;
                    continue;
                }
                if !command.is_empty() {
                    receipt["id"] = json!(format!("{command}:resolved"));
                }
            }
        }
        let refused = step["refused"].as_str();
        let action = HostAction {
            campaign_id: id,
            spec,
            ok: refused.is_none(),
            error: refused,
            chooser: step["chooser"].as_str(),
            state: Some(&step["state"]),
            receipt: Some(&receipt),
        };
        store.commit_receipt_and_identity(action, identity, None)?;
    }
    Ok(())
}

/// The latest roll in the log that waits to be thrown, and whether it is the last row.
fn waiting_row(store: &Store, id: &str) -> Result<Option<(i64, bool)>, String> {
    let found = store.connection().query_row(
        "SELECT seq, seq=(SELECT MAX(seq) FROM action_log WHERE campaign_id=?1)
         FROM action_log WHERE campaign_id=?1 AND json_valid(receipt)
         AND json_extract(receipt, '$.status')='waiting_roll' ORDER BY seq DESC LIMIT 1",
        [id],
        |row| Ok((row.get(0)?, row.get(1)?)),
    );
    match found {
        Ok(found) => Ok(Some(found)),
        Err(rusqlite::Error::QueryReturnedNoRows) => Ok(None),
        Err(err) => Err(err.to_string()),
    }
}

/// Whether a save holds a built-in game, and not only the place a table keeps
/// for one before it is played.
fn begun(campaign: &Value) -> bool {
    campaign["runtime"].is_object() || truthy(&campaign["entities"])
}

/// Refuse a save that only the Python rules could go on with, before the table
/// writes anything. Whatever else is wrong with the table is said as it opens.
pub fn refuse_old(scenario: &Path, database: &str, table: &str) -> Result<(), String> {
    let beside = game_files::catalog_database(database);
    if [database, beside.as_str()].into_iter().any(newer_than_this) {
        return Err(UNKNOWN_SAVE.into());
    }
    if !scenario_is_catalog(scenario).unwrap_or(true) {
        // Another game's save waits in the file while this one is on the table. A save
        // whose scenario is only the table's name does not say which game it is.
        let written = campaign_from_scenario(scenario, table).unwrap_or_default();
        let id = raw_text(&written["scenario"]["id"]);
        if !id.is_empty()
            && saved_scenario(database, table).is_some_and(|saved| saved != id && saved != table)
        {
            return Ok(());
        }
        // A shipped game may have been begun before it had a rulebook.
        if built_in_game_waits(database, table, &id)? && !by_the_book(database, table) {
            return Err(OLD_SAVE.into());
        }
        return match saved_as(database, table)? {
            Some(None) => Err(OLD_SAVE.into()),
            Some(Some(saved)) => {
                pinned_here(&saved["procedure_state"])?;
                if played_unpinned(&saved["procedure_state"]) {
                    return Err(OLD_SAVE.into());
                }
                Ok(())
            }
            _ => Ok(()),
        };
    }
    let path = scenario.to_string_lossy();
    let Ok((Some(document), _)) = content::import_table_file(&path, content::TABLE_KEYS) else {
        return Ok(());
    };
    match rules(&ruleset_of(&document)) {
        Ok(rules) => old_game(database, table, &raw_text(&document["id"]), &rules)?,
        Err(_) => return Ok(()),
    }
    Ok(())
}

/// Whether the file holds a game that its rulebook plays.
fn by_the_book(database: &str, table: &str) -> bool {
    if !Path::new(database).is_file() {
        return false;
    }
    let Ok(store) = Store::look(database) else {
        return false;
    };
    let hosted = store.load_session_host(table).ok().flatten();
    let state: Value = hosted
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default();
    truthy(&state["campaigns"][table]["document"]["procedures"])
}

/// Whether the last game of this scenario is in the file that built-in games kept.
fn built_in_game_waits(database: &str, table: &str, scenario: &str) -> Result<bool, String> {
    let beside = game_files::catalog_database(database);
    if !Path::new(&beside).is_file() {
        return Ok(false);
    }
    let id = Store::look(&beside)?.campaign_head(table, scenario);
    let id = id.ok().flatten().unwrap_or_else(|| table.to_string());
    Ok(match saved_as(&beside, &id)? {
        Some(None) => true,
        Some(Some(saved)) => saved["scenario_id"] == scenario && begun(&saved),
        None => false,
    })
}

/// The same for one built-in game, with its rules.
fn old_game(database: &str, table: &str, scenario: &str, rules: &Value) -> Result<(), Stop> {
    let beside = game_files::catalog_database(database);
    let file = if Path::new(&beside).is_file() {
        &beside
    } else {
        database
    };
    if !Path::new(file).is_file() {
        return Ok(());
    }
    let id = Store::look(file)?.campaign_head(table, scenario);
    let id = id.ok().flatten().unwrap_or_else(|| table.to_string());
    match saved_as(file, &id)? {
        Some(None) => Err(Stop::Old),
        Some(Some(saved)) if saved["scenario_id"] == scenario && begun(&saved) => {
            playable(&saved, rules)
        }
        _ => Ok(()),
    }
}

/// Which scenario the campaign under this name plays.
fn saved_scenario(file: &str, id: &str) -> Option<String> {
    if !Path::new(file).is_file() {
        return None;
    }
    let store = Store::look(file).ok()?;
    let named = "SELECT scenario_id FROM campaigns WHERE id = ?1";
    let saved = store.connection().query_row(named, [id], |row| row.get(0));
    saved.ok()
}

/// The campaign a file holds under this name. The inner nothing is one whose
/// row is from before campaigns said which rules they pinned.
fn saved_as(file: &str, id: &str) -> Result<Option<Option<Value>>, String> {
    if !Path::new(file).is_file() {
        return Ok(None);
    }
    let store = Store::look(file)?;
    let held = store
        .connection()
        .query_row("SELECT 1 FROM campaigns WHERE id = ?1", [id], |_| Ok(()));
    Ok(held.is_ok().then(|| store.load_snapshot(id).ok()))
}

/// A written game that was played before saves named their rules, so the Python
/// procedures played it.
fn played_unpinned(state: &Value) -> bool {
    !truthy(&state["executor"])
        && PLAYED.iter().any(|key| {
            truthy(&state[*key]) && !(*key == "pending" && state[*key]["kind"] == "waiting_roll")
        })
}

/// What a game leaves behind once something was played.
const PLAYED: [&str; 11] = [
    "values",
    "done_procs",
    "pending",
    "zones",
    "cards",
    "dice",
    "pool",
    "blows",
    "wounds",
    "conditions",
    "effects",
];

/// A save this host can go on with.
pub(super) fn playable(campaign: &Value, rules: &Value) -> Result<(), Stop> {
    pinned_here(&campaign["procedure_state"])?;
    let pin = &campaign["runtime"];
    let checks = super::start::pinned_checks(pin);
    let ours =
        checks["kind"] == "checks" && checks["executor"] == "rust" && checks["spec"].is_object();
    if !ours || pin.get("procedures").is_some() != rules["runtime"].get("procedures").is_some() {
        return Err(Stop::Old);
    }
    let pending = &campaign["procedure_state"]["pending"];
    if truthy(pending) && !throwable(pending) {
        return Err(Stop::Old);
    }
    Ok(())
}

/// A roll that waits before any die is thrown is only the player's command, whichever
/// table kept it. One that stopped half-way through written steps is not.
fn throwable(pending: &Value) -> bool {
    let halfway = [&pending["draws"], &pending["resume"]["faces"]];
    pending["kind"] == "waiting_roll"
        && truthy(&pending["spec"]["type"])
        && !halfway.into_iter().any(truthy)
        && !truthy(&pending["resume"]["result"])
}

/// Whether the rules that a save names, if it names any, are the ones here.
fn pinned_here(state: &Value) -> Result<(), Stop> {
    match state["executor"].as_str().unwrap_or_default() {
        "" | "rust" => Ok(()),
        "python" => Err(Stop::Old),
        _ => Err(Stop::Failed(UNKNOWN_SAVE.into())),
    }
}

fn new_game_id(table: &str) -> String {
    let stamp: String = now().chars().filter(char::is_ascii_digit).collect();
    let (day, time) = (stamp.get(..8), stamp.get(8..14));
    let mark = super::table::new_id("");
    format!(
        "{table}-{}-{}-{}",
        day.unwrap_or("new"),
        time.unwrap_or("game"),
        &mark[1..5]
    )
}

fn begin(
    opening: &Opening<'_>,
    document: &Value,
    rules: &Value,
    id: &str,
    revision: &str,
) -> Result<Value, Stop> {
    let has = |name: &str| opening.options.iter().any(|option| option == name);
    let repeatable = !has("--non-deterministic");
    let seed = match opening.seed.filter(|seed| !seed.trim().is_empty()) {
        _ if !repeatable => None,
        Some(seed) => Some(
            seed.trim()
                .parse::<i64>()
                .map_err(|_| format!("the seed {} is not a whole number", quoted(seed)))?,
        ),
        None => Some(any_seed()?),
    };
    let mut campaign = super::start::campaign(document, rules, id, seed)?;
    let mut named = opening.options.iter();
    let source = named
        .find(|option| *option == "--play-source")
        .and_then(|_| named.next());
    for (key, value) in [
        ("scenario_revision", json!(revision)),
        ("play_source", json!(source.map_or("human", String::as_str))),
        ("seed", json!(seed)),
        ("deterministic", json!(repeatable)),
    ] {
        campaign[key] = value;
    }
    Ok(campaign)
}

fn any_seed() -> Result<i64, String> {
    let mut bytes = [0u8; 4];
    getrandom::getrandom(&mut bytes).map_err(|err| err.to_string())?;
    Ok(i64::from(u32::from_le_bytes(bytes) % (i32::MAX as u32)) + 1)
}

fn place_name(campaign: &Value) -> String {
    let here = raw_text(&campaign["current_location"]);
    let place = &campaign["entities"][here.as_str()];
    if place.is_object() {
        raw_text(&place["name"])
    } else {
        either(here, "?")
    }
}

/// What the table last showed, or the line a table opens with.
fn remembered(store: &Store, campaign: &Value, ai: Option<&Value>) -> Result<Value, String> {
    let id = raw_text(&campaign["id"]);
    let saved = store.read_transcript(&id)?.unwrap_or_default();
    let mut memory: Value = serde_json::from_str(&saved).unwrap_or_default();
    if memory["campaign_id"] != id.as_str() || rows(&memory["transcript"]).is_empty() {
        let gm = ai.map_or("human".into(), |ai| raw_text(&ai["name"]));
        let line = format!("Campaign {id} at {}. GM: {gm}.", place_name(campaign));
        memory = json!({"transcript": [{"role": "system", "text": line}]});
    }
    let mut out = json!({
        "transcript": memory["transcript"], "drafts": {}, "unshown": [],
        "last_turn_ms": null, "last_callout": null,
    });
    for key in KEPT {
        out[*key] = memory[*key].clone();
    }
    if !out["last_theater"].is_object() {
        out["last_theater"] = out["last_gate"].clone();
    }
    Ok(out)
}

/// The scenario's own words and sounds, and what the host adds to a screen.
fn around(path: &str, document: &Value, rules: &Value, campaign: &Value, revision: &str) -> Value {
    let mut places = Map::new();
    let mut sounds = Map::new();
    for row in rows(&document["locations"]) {
        let id = either(raw_text(&row["id"]), raw_text(&row["name"]));
        // A game under way keeps the sounds its places were written with today.
        let held = super::start::location(row);
        let step: String = raw_text(&held["surface"])
            .chars()
            .filter(char::is_ascii_alphanumeric)
            .collect();
        let mut files = vec![raw_text(&held["ambience"]), raw_text(&held["music"])];
        files.extend(rows(&held["ambience_layers"]).iter().map(|layer| {
            if layer.is_object() {
                let file = either(raw_text(&layer["file"]), raw_text(&layer["name"]));
                file.trim().to_string()
            } else {
                text(layer)
            }
        }));
        if !step.is_empty() {
            files.push(format!("footsteps-{step}.mp3"));
        }
        for file in files.into_iter().filter(|file| !file.is_empty()) {
            let found = media::resolve_loop(path, &file);
            let name = found.as_ref().and_then(|found| found.file_name());
            if let Some(name) = name.and_then(|name| name.to_str()) {
                sounds.insert(file, json!(format!("/audio/{name}")));
            }
        }
        let kept = [
            "ambience",
            "ambience_gain",
            "ambience_layers",
            "music",
            "music_gain",
            "surface",
        ];
        let kept: Map<String, Value> = kept
            .iter()
            .map(|key| ((*key).to_string(), held[*key].clone()))
            .collect();
        places.insert(id, json!(kept));
    }
    json!({
        "title": document["title"], "scenario_id": document["id"],
        "description": raw_text(&document["description"]), "scenario_revision": revision,
        "ruleset": campaign["ruleset"], "intro": raw_text(&document["setup"]),
        "sheet_schema": rules["sheet_schema"], "premades": rules["premades"],
        "unfit": rules["unfit"],
        "places": places, "sounds": sounds, "genre": rules["genre"],
        "starts_at": raw_text(&document["starting_location"]),
        "encounters": rows(&document["encounters"]).iter().map(|row| json!({
            "id": either(raw_text(&row["id"]), raw_text(&row["name"])),
            "name": raw_text(&row["name"]), "location": raw_text(&row["location"]),
            "trigger": raw_text(&row["trigger"]), "note": raw_text(&row["note"]),
            "tier": raw_text(&row["tier"]),
        })).collect::<Vec<_>>(),
    })
}
