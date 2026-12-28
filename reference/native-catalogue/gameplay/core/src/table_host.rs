//! In-process table host for native Studio.
//!
//! Studio desks keep talking HTTP on localhost. This host loads the scenario,
//! applies player actions, and returns the table state. It does not start an
//! interpreter.

use crate::board;
use crate::catalogues;
use crate::creation;
use crate::stats_replay::{Entity, World};
use crate::store::Store;
use serde_json::{json, Map, Value};
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// A Studio host reply. Pictures are bytes; everything else is JSON.
pub enum StudioReply {
    Json(Value),
    Bytes { mime: String, body: Vec<u8> },
}

/// Browser Studio asks the table that served it for the host's files.
pub trait StudioApi: Send + Sync {
    fn get(&self, route: &str, query: &str) -> Result<StudioReply, (u16, String)>;
    fn post(&self, route: &str, body: &Value, gm: bool) -> Result<Value, (u16, String)>;
}

/// How Studio asks the host to open a table.
pub struct TableConfig {
    pub scenario: PathBuf,
    pub database: PathBuf,
    pub token: String,
    pub guest_token: String,
    pub host: String,
    pub port: u16,
    pub seed: Option<i64>,
    pub fresh: bool,
    pub manual: bool,
    pub provider: String,
    pub kit: Value,
    pub profile: Value,
    pub scenarios_dir: PathBuf,
    pub studio: Option<Arc<dyn StudioApi>>,
    pub web_dir: PathBuf,
    pub studio_web_dir: Option<PathBuf>,
}

/// A running table. Dropping it stops the listener.
pub struct TableHandle {
    pub port: u16,
    stop: Arc<AtomicBool>,
    thread: Option<JoinHandle<()>>,
}

impl TableHandle {
    pub fn stopped(&self) -> bool {
        self.thread
            .as_ref()
            .is_some_and(|thread| thread.is_finished())
    }

    pub fn stop(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let _ = TcpStream::connect(("127.0.0.1", self.port));
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl Drop for TableHandle {
    fn drop(&mut self) {
        self.stop();
    }
}

struct SeatClaim {
    seat: String,
    #[allow(dead_code)]
    claim_id: String,
}

struct Table {
    token: String,
    guest_token: String,
    document: Value,
    kit: Value,
    profile: Value,
    world: World,
    campaign_id: String,
    revision: String,
    title: String,
    scenario_id: String,
    ruleset: String,
    file: String,
    path: PathBuf,
    database: PathBuf,
    scenarios_dir: PathBuf,
    seed: i64,
    manual: bool,
    provider: String,
    revision_n: u64,
    claims: Vec<SeatClaim>,
    transcript: Vec<Value>,
    last_attack: Value,
    character_drafts: Map<String, Value>,
    port: u16,
    studio: Option<Arc<dyn StudioApi>>,
    web_dir: PathBuf,
    studio_web_dir: Option<PathBuf>,
}

/// Bind the table and serve until the handle is dropped.
pub fn start(mut config: TableConfig) -> Result<TableHandle, String> {
    let mut table = Table::open(&config)?;
    let listener = TcpListener::bind((config.host.as_str(), config.port))
        .map_err(|err| format!("The table server did not open a port: {err}"))?;
    listener
        .set_nonblocking(true)
        .map_err(|err| err.to_string())?;
    let port = listener.local_addr().map_err(|err| err.to_string())?.port();
    table.port = port;
    config.port = port;
    let stop = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&stop);
    let shared = Arc::new(Mutex::new(table));
    let thread = thread::Builder::new()
        .name("enedi-table".into())
        .spawn(move || serve(listener, shared, flag))
        .map_err(|err| format!("The table server did not start: {err}"))?;
    Ok(TableHandle {
        port,
        stop,
        thread: Some(thread),
    })
}

impl Table {
    fn open(config: &TableConfig) -> Result<Self, String> {
        let mut table = Self {
            token: config.token.clone(),
            guest_token: if config.guest_token.is_empty() {
                config.token.clone()
            } else {
                config.guest_token.clone()
            },
            document: json!({}),
            kit: config.kit.clone(),
            profile: config.profile.clone(),
            world: World::open(&json!({}), 1, &json!({}), &json!({}), &config.profile)?,
            campaign_id: String::new(),
            revision: String::new(),
            title: String::new(),
            scenario_id: String::new(),
            ruleset: String::new(),
            file: String::new(),
            path: config.scenario.clone(),
            database: config.database.clone(),
            scenarios_dir: config.scenarios_dir.clone(),
            seed: config.seed.unwrap_or(1),
            manual: config.manual,
            provider: if config.provider.is_empty() {
                "scripted".into()
            } else {
                config.provider.clone()
            },
            revision_n: 1,
            claims: Vec::new(),
            transcript: Vec::new(),
            last_attack: Value::Null,
            character_drafts: Map::new(),
            port: config.port,
            studio: config.studio.clone(),
            web_dir: config.web_dir.clone(),
            studio_web_dir: config.studio_web_dir.clone(),
        };
        table.load_path(&config.scenario, config.fresh, config.seed)?;
        Ok(table)
    }

    fn load_path(&mut self, scenario: &Path, fresh: bool, seed: Option<i64>) -> Result<(), String> {
        let document = board::load_scenario_document(scenario, &self.kit)?;
        self.document = document;
        self.path = scenario.to_path_buf();
        self.scenario_id = text(self.document.get("id"));
        self.title = {
            let named = text(self.document.get("title"));
            if named.is_empty() {
                self.scenario_id.clone()
            } else {
                named
            }
        };
        self.ruleset = text(self.document.get("ruleset"));
        self.file = scenario
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or("")
            .to_string();
        self.revision = board::document_revision(scenario, &self.document)?;
        if let Some(seed) = seed {
            self.seed = seed;
        }
        let mut store = Store::open(&self.database.to_string_lossy())?;
        store.upsert_scenario_version(&self.scenario_id, &self.document, "play", None)?;
        if !fresh {
            if let Some(head) = store.campaign_head("solo", &self.scenario_id)? {
                if self.resume(&store, &head)? {
                    return Ok(());
                }
            }
        }
        if seed.is_none() && self.seed <= 0 {
            self.seed = 1;
        }
        self.campaign_id = new_campaign_id();
        self.world = self.open_world()?;
        self.enrich_party();
        self.unlock_start_journal();
        self.transcript.clear();
        self.last_attack = Value::Null;
        self.character_drafts.clear();
        self.claims.clear();
        self.revision_n += 1;
        self.persist(&mut store)?;
        store.set_campaign_head("solo", &self.scenario_id, &self.campaign_id)?;
        Ok(())
    }

    fn open_world(&self) -> Result<World, String> {
        let runtime = json!({});
        let meta = json!({ "ruleset": self.ruleset });
        World::open(&self.document, self.seed, &runtime, &meta, &self.profile)
    }

    fn resume(&mut self, store: &Store, campaign_id: &str) -> Result<bool, String> {
        let snapshot = match store.load_snapshot(campaign_id) {
            Ok(value) => value,
            Err(_) => return Ok(false),
        };
        if text(snapshot.get("scenario_id")) != self.scenario_id {
            return Ok(false);
        }
        self.campaign_id = campaign_id.to_string();
        self.seed = snapshot
            .get("seed")
            .and_then(Value::as_i64)
            .unwrap_or(self.seed);
        self.world = self.open_world()?;
        self.enrich_party();
        if let Some(entities) = snapshot.get("entities").and_then(Value::as_object) {
            for (id, row) in entities {
                let data = row
                    .get("data")
                    .and_then(Value::as_object)
                    .cloned()
                    .unwrap_or_default();
                if let Some(entity) = self.world.entities.get_mut(id) {
                    entity.data = data;
                    if let Some(name) = row.get("name").and_then(Value::as_str) {
                        entity.name = name.to_string();
                    }
                } else {
                    self.world.entities.insert(
                        id.clone(),
                        Entity {
                            id: id.clone(),
                            kind: text(row.get("kind")),
                            name: text(row.get("name")),
                            data,
                        },
                    );
                }
            }
        }
        let location = text(snapshot.get("current_location"));
        if !location.is_empty() {
            self.world.location = location;
        }
        let status = text(snapshot.get("status"));
        if !status.is_empty() {
            self.world.status = status;
        }
        self.transcript = store
            .read_transcript(campaign_id)?
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        self.last_attack = snapshot.get("last_attack").cloned().unwrap_or(Value::Null);
        self.revision_n += 1;
        Ok(true)
    }

    fn enrich_party(&mut self) {
        let reactions = self.document.get("reactions").cloned().unwrap_or(json!([]));
        for row in rows(&self.document, "party") {
            let id = {
                let named = text(row.get("id"));
                if named.is_empty() {
                    "pc".into()
                } else {
                    named
                }
            };
            let Some(pc) = self.world.entities.get_mut(&id) else {
                continue;
            };
            if let Some(dice) = row.get("dice").cloned() {
                pc.data.insert("dice".into(), dice);
            }
            pc.data.insert("reactions".into(), reactions.clone());
            pc.data.entry("face_points").or_insert(json!(0));
            pc.data.entry("round_token").or_insert(json!(0));
            pc.data
                .entry("ac")
                .or_insert(row.get("ac").cloned().unwrap_or(json!(10)));
            if let Some(hp) = row.get("hp").cloned() {
                pc.data.insert("hp".into(), hp);
            }
            if let Some(sanity) = row.get("sanity").cloned() {
                pc.data.insert("sanity".into(), sanity);
            }
            let choose = row
                .get("choose_sheet")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            pc.data.insert("sheet_chosen".into(), json!(!choose));
        }
    }

    fn unlock_start_journal(&mut self) {
        let actor = self.actor();
        let ids: Vec<String> = rows(&self.document, "journal")
            .into_iter()
            .filter(|entry| journal_on(entry) == "start")
            .map(|entry| text(entry.get("id")))
            .filter(|id| !id.is_empty())
            .collect();
        self.unlock_journal(&actor, &ids);
    }

    fn persist(&self, store: &mut Store) -> Result<(), String> {
        store.save_snapshot(&json!({
            "id": self.campaign_id,
            "scenario_id": self.scenario_id,
            "ruleset": self.ruleset,
            "status": self.world.status,
            "current_location": self.world.location,
            "objectives": {},
            "entities": self.world.campaign_entities(),
            "runtime": Value::Null,
            "play_source": "human",
            "scenario_revision": self.revision,
            "seed": self.seed,
            "deterministic": true,
            "last_attack": self.last_attack,
        }))?;
        store.save_transcript(
            &self.campaign_id,
            &serde_json::to_string(&self.transcript).unwrap_or_else(|_| "[]".into()),
        )?;
        Ok(())
    }

    fn save(&mut self) {
        if let Ok(mut store) = Store::open(&self.database.to_string_lossy()) {
            let _ = self.persist(&mut store);
            let _ = store.set_campaign_head("solo", &self.scenario_id, &self.campaign_id);
        }
    }

    fn actor(&self) -> String {
        self.world.pc_id().unwrap_or_else(|| "pc".into())
    }

    fn pool_sheet(&self) -> bool {
        let sheet = text(self.profile.get("sheet"));
        catalogues::stats_sheet_is_pool(&sheet)
            || catalogues::procedure_family(&self.profile) == catalogues::ProcedureFamily::Dice
            || self
                .world
                .entities
                .get(&self.actor())
                .and_then(|pc| pc.data.get("dice"))
                .and_then(Value::as_array)
                .is_some_and(|dice| !dice.is_empty())
    }

    fn state(&self, seated: bool, seat: &str) -> Value {
        if !seated {
            return json!({
                "ok": true,
                "seated": false,
                "join": "/join",
                "seats": self.roster(),
                "join_url": self.join_url(),
                "campaign_id": self.campaign_id,
                "scenario": self.title,
                "turn_pending": false,
                "state_revision": self.revision_n,
            });
        }
        let actor = if seat.is_empty() {
            self.actor()
        } else {
            seat.to_string()
        };
        let pc = self.world.entities.get(&actor);
        let location = self.world.entities.get(&self.world.location);
        let revealed = string_list(&self.world.scene_value(&actor, "revealed"));
        let features_seen = string_list(&self.world.scene_value(&actor, "features"));
        let examined = string_list(&self.world.scene_value(&actor, "examined"));
        let held = self.world.held_ids(&actor);
        let mut places = Vec::new();
        for feature in self.world.features_at(&self.world.location) {
            let fid = text(feature.get("id"));
            if fid.is_empty() || !features_seen.iter().any(|id| id == &fid) {
                continue;
            }
            places.push(json!({
                "id": fid,
                "name": feature.get("name").cloned().unwrap_or(json!(fid)),
                "text": feature
                    .get("text")
                    .cloned()
                    .or_else(|| feature.get("description").cloned())
                    .unwrap_or(json!("")),
                "closer": !examined.iter().any(|id| id == &fid),
            }));
        }
        let mut ground = Vec::new();
        let mut inventory = Vec::new();
        if let Some(pc) = pc {
            if let Some(rows) = pc.data.get("inventory").and_then(Value::as_array) {
                inventory = rows.clone();
            }
        }
        for item in self.world.objects_here() {
            if held.iter().any(|id| id == &item.id) {
                continue;
            }
            if !revealed.iter().any(|id| id == &item.id) {
                continue;
            }
            if truthy(item.data.get("improvised")) {
                continue;
            }
            ground.push(json!({
                "id": item.id,
                "name": item.name,
                "kind": item.data.get("kind").cloned().unwrap_or(Value::Null),
                "found": item.data.get("found").cloned().unwrap_or(json!("")),
                "light": item.data.get("light").cloned().unwrap_or(json!(0)),
                "lit": item.data.get("lit") != Some(&json!(false)),
            }));
        }
        let exits: Vec<Value> = self
            .world
            .location_exits()
            .into_iter()
            .map(|dest| {
                let name = self
                    .world
                    .entities
                    .get(&dest)
                    .map(|entity| entity.name.clone())
                    .unwrap_or_else(|| dest.clone());
                json!({
                    "id": dest,
                    "name": name,
                    "known": true,
                    "locked": self.world.exit_blocked(&dest, Some(&actor)),
                })
            })
            .collect();
        let present: Vec<Value> = self
            .world
            .entities
            .values()
            .filter(|entity| {
                entity.kind == "npc" && text(entity.data.get("location")) == self.world.location
            })
            .map(|entity| json!({"id": entity.id, "name": entity.name}))
            .collect();
        let enemies: Vec<Value> = self
            .world
            .entities
            .values()
            .filter(|entity| {
                entity.kind == "enemy"
                    && text(entity.data.get("location")) == self.world.location
                    && entity.data.get("hp").and_then(Value::as_i64).unwrap_or(1) > 0
            })
            .map(|entity| {
                json!({
                    "id": entity.id,
                    "name": entity.name,
                    "hp": entity.data.get("hp").cloned().unwrap_or(json!(1)),
                })
            })
            .collect();
        let hands = self.hand_cards(&actor);
        let token = pc
            .and_then(|entity| entity.data.get("round_token"))
            .and_then(Value::as_i64)
            .unwrap_or(0);
        json!({
            "ok": true,
            "campaign_id": self.campaign_id,
            "status": self.world.status,
            "scenario": self.title,
            "scenario_revision": self.revision,
            "scenario_id": self.scenario_id,
            "ruleset": self.ruleset,
            "seat": actor,
            "seated": true,
            "provider": if self.manual { "human" } else { self.provider.as_str() },
            "gm_mode": if self.manual { "human" } else { "ai" },
            "join_url": self.join_url(),
            "location": {
                "id": self.world.location,
                "name": location.map(|entity| entity.name.clone()).unwrap_or_default(),
                "description": location
                    .and_then(|entity| entity.data.get("description").cloned())
                    .unwrap_or(json!("")),
                "exits": exits,
                "environment": location
                    .map(|entity| text(entity.data.get("environment")))
                    .unwrap_or_default(),
            },
            "present": present,
            "places": places,
            "ground": ground,
            "enemies": enemies,
            "scene": {
                "features": features_seen,
                "revealed": revealed,
                "examined": examined,
                "needs_glance": revealed.is_empty(),
                "threat": truthy(self.world.scene_value(&actor, "threat").as_bool().map(Value::Bool).as_ref())
                    || self.world.scene_value(&actor, "threat") == json!(true),
            },
            "pc": {
                "id": actor,
                "name": pc.map(|entity| entity.name.clone()).unwrap_or_else(|| "PC".into()),
                "hp": pc.and_then(|entity| entity.data.get("hp").cloned()).unwrap_or(json!(10)),
                "sanity": pc.and_then(|entity| entity.data.get("sanity").cloned()).unwrap_or(json!(0)),
                "inventory": inventory,
                "hands": hands,
                "pool": pc.and_then(|entity| entity.data.get("pool").cloned()).unwrap_or(json!({})),
                "dice": pc.and_then(|entity| entity.data.get("dice").cloned()).unwrap_or(json!([])),
                "face_points": pc.and_then(|entity| entity.data.get("face_points").cloned()).unwrap_or(json!(0)),
                "round": token,
                "reactions": pc.and_then(|entity| entity.data.get("reactions").cloned()).unwrap_or(json!([])),
                "pending_attack": pc.and_then(|entity| entity.data.get("pending_attack").cloned()).unwrap_or(Value::Null),
                "sheet": self.profile.get("sheet").cloned().unwrap_or(json!("")),
                "dice_chosen": pc.and_then(|entity| entity.data.get("dice_chosen").cloned()).unwrap_or(json!(false)),
                "vitals_chosen": pc.and_then(|entity| entity.data.get("vitals_chosen").cloned()).unwrap_or(json!(false)),
                "sheet_chosen": pc
                    .and_then(|entity| entity.data.get("sheet_chosen").cloned())
                    .unwrap_or(json!(true)),
            },
            "character_choice": self.character_choice(pc),
            "journal_codex": self.journal_codex(&actor),
            "transcript": self.transcript,
            "last_attack": self.last_attack,
            "system": self.profile,
            "state_revision": self.revision_n,
            "turn_pending": false,
            "seats": self.roster(),
        })
    }

    fn creation_profile(&self) -> Value {
        let mut profile = self.profile.clone();
        if profile
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or("")
            .is_empty()
        {
            profile["id"] = json!(self.ruleset);
        }
        if profile.get("sheet").is_none() {
            if let Some(sheet) = self.profile.get("sheet") {
                profile["sheet"] = sheet.clone();
            }
        }
        profile
    }

    fn catalog_dir(&self) -> Option<PathBuf> {
        self.scenarios_dir
            .parent()
            .map(|root| root.join("dmcore/catalog_characters"))
    }

    fn written_concept(data: &Map<String, Value>) -> String {
        let concept = text(data.get("concept"));
        if !concept.is_empty() {
            return concept;
        }
        let background = text(data.get("background"));
        for key in ["occupation", "class", "playbook"] {
            let value = text(data.get(key));
            if value.is_empty() {
                continue;
            }
            if !background.is_empty() && value == background {
                continue;
            }
            return value;
        }
        String::new()
    }

    fn character_choice(&self, pc: Option<&Entity>) -> Value {
        let Some(pc) = pc else {
            return Value::Null;
        };
        if pc
            .data
            .get("sheet_chosen")
            .and_then(Value::as_bool)
            .unwrap_or(true)
        {
            return Value::Null;
        }
        let profile = self.creation_profile();
        let schema = creation::schema(&profile);
        let premades: Vec<Value> = creation::premades(&profile, self.catalog_dir().as_deref())
            .into_iter()
            .filter(|row| {
                row.get("issues")
                    .and_then(Value::as_array)
                    .map(|issues| issues.is_empty())
                    .unwrap_or(true)
            })
            .map(|row| {
                json!({
                    "id": row.get("id").cloned().unwrap_or(json!("")),
                    "name": row.get("name").cloned().unwrap_or(json!("")),
                    "concept": row.get("concept").cloned().unwrap_or(json!("")),
                    "draft": row.get("draft").cloned().unwrap_or(json!({})),
                    "sheet": row.get("sheet").cloned().unwrap_or(json!({})),
                })
            })
            .collect();
        json!({
            "ruleset": self.ruleset,
            "ruleset_name": profile
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or(&self.ruleset),
            "template": schema.get("template").cloned().unwrap_or(json!("")),
            "schema": schema,
            "premades": premades,
            "written": {
                "name": pc.name,
                "concept": Self::written_concept(&pc.data),
            },
            "draft": self.character_drafts.get(&pc.id).cloned().unwrap_or(Value::Null),
        })
    }

    fn check_character(&mut self, body: &Value) -> Result<(), String> {
        let actor = self.actor();
        let sheet = body.get("sheet").cloned().unwrap_or(json!({}));
        let roll = body.get("roll").and_then(Value::as_str);
        let rev = body.get("rev").and_then(Value::as_i64).unwrap_or(0);
        let profile = self.creation_profile();
        let (draft, result) = creation::check_draft(&profile, &sheet, roll);
        self.character_drafts.insert(
            actor,
            json!({
                "rev": rev,
                "rolled": roll.filter(|name| !name.is_empty()).is_some(),
                "sheet": draft,
                "result": result,
            }),
        );
        Ok(())
    }

    fn choose_character(&mut self, actor: &str, body: &Value) -> Result<(), String> {
        let chosen = self
            .world
            .entities
            .get(actor)
            .and_then(|entity| entity.data.get("sheet_chosen"))
            .and_then(Value::as_bool)
            .unwrap_or(true);
        if chosen {
            return Err("This character is already chosen".into());
        }
        let mode = text(body.get("mode"));
        let profile = self.creation_profile();
        if mode == "written" {
            if let Some(pc) = self.world.entities.get_mut(actor) {
                pc.data.insert("sheet_chosen".into(), json!(true));
                pc.data.insert("sheet_source".into(), json!("written"));
            }
            self.character_drafts.remove(actor);
            self.note(&format!(
                "You play {} as the scenario wrote them.",
                self.world
                    .entities
                    .get(actor)
                    .map(|entity| entity.name.clone())
                    .unwrap_or_else(|| "the character".into())
            ));
            return Ok(());
        }
        if mode == "forge" && catalogues::creation_kind(&profile) == catalogues::CreationKind::Dice
        {
            if let Some(pc) = self.world.entities.get_mut(actor) {
                pc.data.insert("sheet_chosen".into(), json!(true));
                pc.data.insert("sheet_source".into(), json!("built"));
            }
            self.character_drafts.remove(actor);
            self.note("Forge your dice.");
            return Ok(());
        }
        let (sheet, source) = if mode == "premade" {
            let id = text(body.get("id"));
            let row = creation::premades(&profile, self.catalog_dir().as_deref())
                .into_iter()
                .find(|row| text(row.get("id")) == id)
                .ok_or_else(|| format!("No premade character '{id}' for this ruleset"))?;
            let issues = row
                .get("issues")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            if !issues.is_empty() {
                return Err(issues
                    .iter()
                    .take(4)
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join("; "));
            }
            (
                row.get("sheet").cloned().unwrap_or(json!({})),
                format!("premade:{id}"),
            )
        } else if mode == "build" {
            let draft = body.get("sheet").cloned().unwrap_or(json!({}));
            let checked = creation::check_draft(&profile, &draft, None).1;
            if checked.get("ok") != Some(&json!(true)) {
                let issues = checked
                    .get("issues")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default();
                return Err(issues
                    .iter()
                    .take(4)
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join("; "));
            }
            (
                checked.get("sheet").cloned().unwrap_or(json!({})),
                "built".into(),
            )
        } else {
            return Err(format!("Unknown character choice {mode:?}"));
        };
        if let Some(pc) = self.world.entities.get_mut(actor) {
            if let Some(map) = sheet.as_object() {
                for (key, value) in map {
                    pc.data.insert(key.clone(), value.clone());
                }
            }
            if let Some(name) = sheet.get("name").and_then(Value::as_str) {
                if !name.trim().is_empty() {
                    pc.name = name.trim().to_string();
                }
            }
            pc.data.insert("sheet_chosen".into(), json!(true));
            pc.data.insert("sheet_source".into(), json!(source.clone()));
            if catalogues::creation_kind(&profile) == catalogues::CreationKind::Dice {
                pc.data.insert("dice_chosen".into(), json!(true));
                pc.data.insert("vitals_chosen".into(), json!(true));
                pc.data.insert("pool".into(), json!({}));
            }
        }
        self.character_drafts.remove(actor);
        let name = self
            .world
            .entities
            .get(actor)
            .map(|entity| entity.name.clone())
            .unwrap_or_default();
        if source == "built" {
            self.note(&format!("{name} is built and ready."));
        } else {
            self.note(&format!("You take up {name}."));
        }
        Ok(())
    }

    fn join_url(&self) -> String {
        format!("http://127.0.0.1:{}/join?k={}", self.port, self.guest_token)
    }

    fn roster(&self) -> Vec<Value> {
        self.world
            .entities
            .values()
            .filter(|entity| entity.kind == "pc")
            .map(|entity| {
                let claimed = self.claims.iter().any(|claim| claim.seat == entity.id);
                json!({
                    "id": entity.id,
                    "name": entity.name,
                    "open": !claimed,
                    "filled": claimed,
                })
            })
            .collect()
    }

    fn hand_cards(&self, actor: &str) -> Vec<Value> {
        let hands = self
            .world
            .entities
            .get(actor)
            .and_then(|pc| pc.data.get("hands"))
            .cloned()
            .unwrap_or(json!([]));
        string_list(&hands)
            .into_iter()
            .map(|id| {
                let item = self.world.entities.get(&id);
                json!({
                    "id": id,
                    "name": item.map(|entity| entity.name.clone()).unwrap_or_else(|| id.clone()),
                    "ready": true,
                    "ready_in": 0,
                    "light": item.and_then(|entity| entity.data.get("light").cloned()).unwrap_or(json!(0)),
                    "lit": item.map(|entity| entity.data.get("lit") != Some(&json!(false))).unwrap_or(true),
                })
            })
            .collect()
    }

    fn journal_codex(&self, actor: &str) -> Value {
        let unlocked = self
            .world
            .entities
            .get(actor)
            .and_then(|pc| pc.data.get("journal_unlocked"))
            .cloned()
            .unwrap_or(json!([]));
        let state = self
            .world
            .entities
            .get(actor)
            .and_then(|pc| pc.data.get("journal_entry_state"))
            .cloned()
            .unwrap_or(json!({}));
        let mut scenario = Vec::new();
        for id in string_list(&unlocked) {
            let Some(entry) = rows(&self.document, "journal")
                .into_iter()
                .find(|row| text(row.get("id")) == id)
            else {
                continue;
            };
            if !text(entry.get("expands")).is_empty() {
                continue;
            }
            let key = format!("scenario:{id}");
            let status = state
                .get(&key)
                .and_then(|row| row.get("status"))
                .cloned()
                .unwrap_or(json!("new"));
            scenario.push(json!({
                "id": key,
                "title": entry.get("title").cloned().unwrap_or(json!(id)),
                "text": entry.get("text").cloned().unwrap_or(json!("")),
                "status": status,
            }));
        }
        json!({ "scenario": scenario })
    }

    fn unlock_journal(&mut self, actor: &str, ids: &[String]) {
        let Some(pc) = self.world.entities.get_mut(actor) else {
            return;
        };
        let mut have = string_list(pc.data.get("journal_unlocked").unwrap_or(&json!([])));
        let mut state = pc
            .data
            .get("journal_entry_state")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        for id in ids {
            if id.is_empty() || have.iter().any(|seen| seen == id) {
                continue;
            }
            have.push(id.clone());
            let key = format!("scenario:{id}");
            state.entry(key).or_insert(json!({"status": "new"}));
        }
        pc.data.insert(
            "journal_unlocked".into(),
            Value::Array(have.into_iter().map(Value::String).collect()),
        );
        pc.data
            .insert("journal_entry_state".into(), Value::Object(state));
    }

    fn note(&mut self, text: &str) {
        if text.is_empty() {
            return;
        }
        self.transcript
            .push(json!({"role": "system", "text": text}));
    }

    fn library(&self) -> Value {
        let running = self.path.canonicalize().ok();
        let mut scenarios = Vec::new();
        let Ok(entries) = std::fs::read_dir(&self.scenarios_dir) else {
            return json!({
                "ok": true,
                "running_file": self.file,
                "scenarios": [{"id": self.scenario_id, "file": self.file, "title": self.title, "running": true}],
            });
        };
        let mut paths: Vec<PathBuf> = entries
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| {
                path.is_file()
                    && path
                        .extension()
                        .and_then(|ext| ext.to_str())
                        .is_some_and(|ext| ext == "yaml" || ext == "yml")
            })
            .collect();
        paths.sort();
        for path in paths {
            let Some(file) = path.file_name().and_then(|name| name.to_str()) else {
                continue;
            };
            let running_here = running
                .as_ref()
                .zip(path.canonicalize().ok().as_ref())
                .is_some_and(|(left, right)| left == right);
            match board::load_scenario_document(&path, &self.kit) {
                Ok(document) => {
                    let checked = crate::scenario_check::check_document(&document, &self.kit);
                    let hard = checked
                        .get("issues")
                        .and_then(Value::as_array)
                        .is_some_and(|rows| !rows.is_empty());
                    let locations = document
                        .get("locations")
                        .and_then(Value::as_array)
                        .is_some_and(|rows| !rows.is_empty());
                    let start = text(document.get("starting_location"));
                    if hard || !locations || start.is_empty() {
                        continue;
                    }
                    let named = text(document.get("title"));
                    let title = if named.is_empty() {
                        text(document.get("id"))
                    } else {
                        named
                    };
                    scenarios.push(json!({
                        "id": text(document.get("id")),
                        "file": file,
                        "title": title,
                        "ruleset": text(document.get("ruleset")),
                        "description": text(document.get("description")),
                        "running": running_here,
                    }));
                }
                Err(error) => scenarios.push(json!({
                    "file": file,
                    "title": path.file_stem().and_then(|stem| stem.to_str()).unwrap_or(file),
                    "error": error,
                    "running": running_here,
                })),
            }
        }
        json!({
            "ok": true,
            "running_file": self.file,
            "scenarios": scenarios,
        })
    }

    fn assets(&self) -> Value {
        let mut rows = Vec::new();
        let Ok(entries) = std::fs::read_dir(&self.scenarios_dir) else {
            return json!({"ok": true, "assets": rows});
        };
        let mut scenarios: Vec<PathBuf> = entries
            .flatten()
            .map(|entry| entry.path())
            .filter(|path| {
                path.is_file() && path.extension().and_then(|ext| ext.to_str()) == Some("yaml")
            })
            .collect();
        scenarios.sort();
        for scenario in scenarios {
            let Some(stem) = scenario.file_stem().and_then(|stem| stem.to_str()) else {
                continue;
            };
            for kind in ["audio", "portraits", "art", "locations", "icons", "docs"] {
                let folder = self.scenarios_dir.join(format!("{stem}.{kind}"));
                let Ok(files) = std::fs::read_dir(&folder) else {
                    continue;
                };
                let mut names: Vec<String> = files
                    .flatten()
                    .filter_map(|entry| {
                        let path = entry.path();
                        let name = path.file_name()?.to_str()?.to_string();
                        (path.is_file() && !name.starts_with('.')).then_some(name)
                    })
                    .collect();
                names.sort();
                for name in names {
                    rows.push(json!({"scenario": stem, "kind": kind, "name": name}));
                }
            }
        }
        json!({"ok": true, "assets": rows})
    }

    fn rulesets(&self) -> Result<Value, String> {
        if let Some(studio) = self.studio.as_ref() {
            match studio.get("rulesets", "") {
                Ok(StudioReply::Json(value)) => return Ok(value),
                Ok(StudioReply::Bytes { .. }) => {
                    return Err("the rules shelf did not return a catalog".into());
                }
                Err((_, error)) => return Err(error),
            }
        }
        Ok(json!({
            "ok": true,
            "profiles": [],
            "catalog": {},
            "families": [],
            "chapters": [],
            "shapes": [],
            "lands_on": [],
            "kernel_catalog": {},
            "verbs": [],
            "component_catalog": [],
            "layout_zones": [],
        }))
    }

    fn rotate_invite(&mut self) {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|elapsed| elapsed.as_nanos())
            .unwrap_or(0);
        let mut next = format!("guest-{stamp:x}");
        if next == self.token {
            next.push('x');
        }
        self.guest_token = next;
        self.revision_n += 1;
        self.save();
    }

    fn studio_post(&self, route: &str, body: &Value) -> Result<(Value, Vec<String>), String> {
        let Some(studio) = self.studio.as_ref() else {
            return Err("this table has no Studio host".into());
        };
        studio
            .post(route, body, true)
            .map(|value| (value, Vec::new()))
            .map_err(|(_, error)| error)
    }

    fn read_page(&mut self, actor: &str, item: &str) -> Result<(), String> {
        if item.is_empty() {
            return Err("an item is required".into());
        }
        let held = self.world.held_ids(actor);
        let revealed = string_list(&self.world.scene_value(actor, "revealed"));
        let Some(entity) = self.world.entities.get(item) else {
            return Err("you have nothing like that to read".into());
        };
        let page = first_text(&[
            entity.data.get("text"),
            entity.data.get("found"),
            entity.data.get("note"),
            entity.data.get("description"),
        ]);
        if page.is_empty() {
            return Err("you have nothing like that to read".into());
        }
        if !held.iter().any(|id| id == item) && !revealed.iter().any(|id| id == item) {
            return Err("you cannot read that yet".into());
        }
        self.note(&page);
        Ok(())
    }

    fn turn(&mut self, spoken: &str) -> Result<(), String> {
        self.transcript
            .push(json!({"role": "player", "text": spoken}));
        if self.manual {
            self.note(spoken);
            self.save();
            return Ok(());
        }
        let campaign = json!({
            "id": self.campaign_id,
            "scenario_id": self.scenario_id,
            "ruleset": self.ruleset,
            "status": self.world.status,
            "current_location": self.world.location,
            "entities": self.world.campaign_entities(),
        });
        let context = crate::graph_mirror::context_block(&campaign, &self.document, &self.profile);
        let history: Vec<Value> = self
            .transcript
            .iter()
            .filter_map(|row| {
                let role = row.get("role").and_then(Value::as_str).unwrap_or("");
                let text = row.get("text").and_then(Value::as_str).unwrap_or("");
                if text.is_empty() {
                    return None;
                }
                Some(json!({
                    "role": if role == "player" { "user" } else { "assistant" },
                    "content": text,
                }))
            })
            .collect();
        let report: Value = serde_json::from_str(&crate::gm::turn(
            &json!({
                "campaign": campaign,
                "context": context,
                "system": "You narrate. You do not change the table.",
                "player_text": spoken,
                "history": history,
                "log_player": false,
                "provider": {"provider": self.provider},
            })
            .to_string(),
        ))
        .unwrap_or_else(|_| json!({"ok": false, "error": "could not read this GM turn"}));
        if report.get("ok") != Some(&json!(true)) {
            let error = report
                .get("error")
                .and_then(Value::as_str)
                .unwrap_or("the GM could not answer");
            return Err(error.to_string());
        }
        let narration = report
            .get("narration")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        self.note(&narration);
        self.save();
        Ok(())
    }

    fn act(&mut self, path: &str, body: &Value, seat: &str) -> Result<Value, String> {
        let actor = if seat.is_empty() {
            self.actor()
        } else {
            seat.to_string()
        };
        match path {
            "/api/glance" => {
                self.world
                    .apply(&json!({"type": "glance", "actor": actor}))?;
                self.note("You look around.");
            }
            "/api/look" => {
                self.world.apply(&json!({"type": "look", "actor": actor}))?;
                self.reveal_hidden(&actor);
                self.note("You look around.");
            }
            "/api/examine" => {
                self.examine(&actor, &text(body.get("feature")))?;
            }
            "/api/take" => {
                let item = text(body.get("item"));
                self.world
                    .apply(&json!({"type": "take", "actor": actor, "item": item}))?;
                self.auto_equip(&actor, &item);
                self.note("Taken.");
            }
            "/api/move" => {
                self.world.apply(&json!({
                    "type": "move",
                    "actor": actor,
                    "location": body
                        .get("location")
                        .cloned()
                        .or_else(|| body.get("to").cloned())
                        .unwrap_or(json!("")),
                }))?;
            }
            "/api/force-exit" => {
                let location = text(body.get("location"));
                if location.is_empty() {
                    return Err("a location is required".into());
                }
                if self.world.exit_blocked(&location, Some(&actor)) {
                    return Err("that door cannot be forced".into());
                }
                self.world.apply(&json!({
                    "type": "move",
                    "actor": actor,
                    "location": location,
                }))?;
            }
            "/api/use" => {
                if text(body.get("item")).is_empty() || text(body.get("ability")).is_empty() {
                    return Err("item and ability are required".into());
                }
                return Err("that card cannot be played yet".into());
            }
            "/api/cure" => return Err("that ailment cannot be treated yet".into()),
            "/api/improvise" => {
                if text(body.get("item")).is_empty() {
                    return Err("an item is required".into());
                }
                return Err("that improvisation is not on this table".into());
            }
            "/api/study" | "/api/recall" => {
                return Err("that mark cannot be studied on this table".into());
            }
            "/api/depart" => return Err("you cannot depart from this table yet".into()),
            "/api/character/choose" => {
                self.choose_character(&actor, body)?;
            }
            "/api/character" => {
                self.keep_dice(&actor, body)?;
            }
            "/api/unequip" => self.unequip(&actor, &text(body.get("item")))?,
            "/api/equip" => self.equip(&actor, &text(body.get("item")))?,
            "/api/journal/review" => self.review_journal(&actor, &text(body.get("id")))?,
            "/api/read" => self.read_page(&actor, &text(body.get("item")))?,
            "/api/talk" => self.talk(&actor, &text(body.get("topic")))?,
            "/api/round" => self.roll_round(&actor)?,
            "/api/strike" => self.strike(
                &actor,
                &text(body.get("target")),
                &text(body.get("attribute")),
            )?,
            "/api/react" => self.react(&actor, &text(body.get("reaction")))?,
            "/api/resolve" => self.resolve(&actor)?,
            "/api/upgrade" => self.upgrade(
                &actor,
                body.get("die").cloned().unwrap_or(Value::Null),
                body.get("face").and_then(Value::as_i64).unwrap_or(-1),
                &text(body.get("attribute")),
            )?,
            "/api/reset" => {
                self.world = self.open_world()?;
                self.enrich_party();
                self.unlock_start_journal();
                self.transcript.clear();
                self.last_attack = Value::Null;
            }
            other => return Err(format!("Unknown table action {other}")),
        }
        self.revision_n += 1;
        self.save();
        Ok(self.state(true, &actor))
    }

    fn keep_dice(&mut self, actor: &str, body: &Value) -> Result<(), String> {
        if let Some(pc) = self.world.entities.get_mut(actor) {
            if let Some(hp) = body.get("hp").cloned() {
                pc.data.insert("hp".into(), hp);
            }
            if let Some(sanity) = body.get("sanity").cloned() {
                pc.data.insert("sanity".into(), sanity.clone());
                pc.data.insert("max_sanity".into(), sanity);
            }
            pc.data.insert("vitals_chosen".into(), json!(true));
            pc.data.insert("dice_chosen".into(), json!(true));
            pc.data.entry("face_points").or_insert(json!(0));
        }
        self.note("Kept the example dice.");
        Ok(())
    }

    fn auto_equip(&mut self, actor: &str, item: &str) {
        if !self.pool_sheet() {
            return;
        }
        let wieldable = self
            .world
            .entities
            .get(item)
            .map(|entity| {
                let kind = text(entity.data.get("kind")).to_ascii_lowercase();
                kind == "weapon"
                    || kind == "tool"
                    || entity
                        .data
                        .get("abilities")
                        .and_then(Value::as_array)
                        .is_some_and(|rows| rows.iter().any(Value::is_object))
            })
            .unwrap_or(false);
        if !wieldable {
            return;
        }
        if let Some(pc) = self.world.entities.get_mut(actor) {
            let mut hands = string_list(pc.data.get("hands").unwrap_or(&json!([])));
            if hands.len() < 2 && !hands.iter().any(|id| id == item) {
                hands.push(item.to_string());
                pc.data.insert(
                    "hands".into(),
                    Value::Array(hands.into_iter().map(Value::String).collect()),
                );
            }
        }
    }

    fn equip(&mut self, actor: &str, item: &str) -> Result<(), String> {
        if item.is_empty() {
            return Err("an item is required".into());
        }
        if !self.world.held_ids(actor).iter().any(|id| id == item) {
            return Err(format!("{item} is not in the pack"));
        }
        self.auto_equip(actor, item);
        Ok(())
    }

    fn unequip(&mut self, actor: &str, item: &str) -> Result<(), String> {
        if item.is_empty() {
            return Err("an item is required".into());
        }
        if let Some(pc) = self.world.entities.get_mut(actor) {
            let mut hands = string_list(pc.data.get("hands").unwrap_or(&json!([])));
            hands.retain(|id| id != item);
            pc.data.insert(
                "hands".into(),
                Value::Array(hands.into_iter().map(Value::String).collect()),
            );
        }
        Ok(())
    }

    fn review_journal(&mut self, actor: &str, entry_id: &str) -> Result<(), String> {
        if entry_id.is_empty() {
            return Err("an entry is required".into());
        }
        if let Some(pc) = self.world.entities.get_mut(actor) {
            let mut state = pc
                .data
                .get("journal_entry_state")
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            state.insert(entry_id.to_string(), json!({"status": "reviewed"}));
            pc.data
                .insert("journal_entry_state".into(), Value::Object(state));
        }
        Ok(())
    }

    fn reveal_hidden(&mut self, actor: &str) {
        for feature in self.world.features_at(&self.world.location) {
            let id = text(feature.get("id"));
            if !id.is_empty() {
                self.push_scene(actor, "features", &id);
            }
        }
    }

    fn push_scene(&mut self, actor: &str, key: &str, value: &str) {
        let location = self.world.location.clone();
        let Some(pc) = self.world.entities.get_mut(actor) else {
            return;
        };
        let mut scenes = pc
            .data
            .get("scenes")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        let mut scene = scenes
            .get(&location)
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        let mut list = string_list(scene.get(key).unwrap_or(&json!([])));
        if !list.iter().any(|id| id == value) {
            list.push(value.to_string());
        }
        scene.insert(
            key.into(),
            Value::Array(list.into_iter().map(Value::String).collect()),
        );
        scenes.insert(location, Value::Object(scene));
        pc.data.insert("scenes".into(), Value::Object(scenes));
    }

    fn examine(&mut self, actor: &str, feature: &str) -> Result<(), String> {
        if self.pending(actor) {
            return Err("You have an incoming attack to resolve first".into());
        }
        let key = feature.trim().to_lowercase();
        let places = self.world.features_at(&self.world.location);
        let matched = places.into_iter().find(|row| {
            let fid = text(row.get("id")).to_lowercase();
            let name = text(row.get("name")).to_lowercase();
            !key.is_empty() && (key == fid || key == name)
        });
        let Some(matched) = matched else {
            return Err("there is no such place".into());
        };
        let feature_id = text(matched.get("id"));
        let seen = string_list(&self.world.scene_value(actor, "features"));
        if !seen.iter().any(|id| id == &feature_id) {
            return Err("you have not made that out".into());
        }
        let examined = string_list(&self.world.scene_value(actor, "examined"));
        let opened = examined.iter().any(|id| id == &feature_id);
        let blocked_by = text(matched.get("blocked_by"));
        if !opened && !blocked_by.is_empty() {
            let still = self.world.entities.get(&blocked_by).is_some_and(|item| {
                text(item.data.get("at")) == self.world.location
                    && !self
                        .world
                        .held_ids(actor)
                        .iter()
                        .any(|id| id == &blocked_by)
            });
            if still {
                let name = self
                    .world
                    .entities
                    .get(&blocked_by)
                    .map(|item| item.name.clone())
                    .unwrap_or(blocked_by);
                return Err(format!("you need to take the {name} first"));
            }
        }
        let need_item = text(matched.get("requires_item"));
        if !opened
            && !need_item.is_empty()
            && !self.world.held_ids(actor).iter().any(|id| id == &need_item)
        {
            let name = self
                .world
                .entities
                .get(&need_item)
                .map(|item| item.name.clone())
                .unwrap_or(need_item);
            let place = {
                let named = text(matched.get("name"));
                if named.is_empty() {
                    "it".into()
                } else {
                    named
                }
            };
            return Err(format!("you need {name} to open the {place}"));
        }
        if !opened {
            if let Some(cost) = matched.get("cost").and_then(Value::as_object) {
                self.spend(actor, cost)?;
            }
            if let Some(check) = matched.get("check").filter(|value| value.is_object()) {
                let ability = text(check.get("ability"));
                let dc = check.get("dc").and_then(Value::as_i64).unwrap_or(10);
                let natural = self.world.roll_die(20);
                let bonus = self.proficiency(actor, &ability);
                if natural + bonus < dc && natural != 20 {
                    self.note("The place stays shut.");
                    return Ok(());
                }
                self.award_face_point(actor);
            }
            self.push_scene(actor, "examined", &feature_id);
            let tucked: Vec<String> = self
                .world
                .objects_here()
                .into_iter()
                .filter(|item| {
                    text(item.data.get("feature")) == feature_id && truthy(item.data.get("tucked"))
                })
                .map(|item| item.id.clone())
                .collect();
            for item_id in tucked {
                self.push_scene(actor, "revealed", &item_id);
            }
        }
        self.note("You look closer.");
        Ok(())
    }

    fn talk(&mut self, actor: &str, topic: &str) -> Result<(), String> {
        if topic.is_empty() {
            return Err("a topic is required".into());
        }
        if topic == "stay" {
            self.raise_threat(actor);
            self.draw_threat();
            self.note("The boat pulls away.");
        } else {
            self.note("You speak.");
        }
        Ok(())
    }

    fn raise_threat(&mut self, actor: &str) {
        let token = self
            .world
            .entities
            .get(actor)
            .and_then(|pc| pc.data.get("round_token"))
            .and_then(Value::as_i64)
            .unwrap_or(0);
        let location = self.world.location.clone();
        let Some(pc) = self.world.entities.get_mut(actor) else {
            return;
        };
        let mut scenes = pc
            .data
            .get("scenes")
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        let mut scene = scenes
            .get(&location)
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default();
        if scene.get("threat") != Some(&json!(true)) {
            scene.insert("threat".into(), json!(true));
            scene.insert("combat_round".into(), json!(1));
            scene.insert("attack_from_round".into(), json!(token + 1));
        }
        scenes.insert(location, Value::Object(scene));
        pc.data.insert("scenes".into(), Value::Object(scenes));
    }

    fn draw_threat(&mut self) {
        let draws = self
            .world
            .entities
            .get(&self.world.location)
            .map(|place| text(place.data.get("draws")))
            .unwrap_or_default();
        if draws.is_empty() {
            return;
        }
        let here = self.world.location.clone();
        for entity in self.world.entities.values_mut() {
            if entity.kind == "enemy" && text(entity.data.get("encounter")) == draws {
                entity.data.insert("location".into(), json!(here));
            }
        }
    }

    fn roll_round(&mut self, actor: &str) -> Result<(), String> {
        if self.pending(actor) {
            return Err("You have an incoming attack to resolve first".into());
        }
        let dice = self
            .world
            .entities
            .get(actor)
            .and_then(|pc| pc.data.get("dice"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let mut pool = Map::new();
        for die in &dice {
            let faces = die
                .get("faces")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            if faces.is_empty() {
                continue;
            }
            let value = self.world.roll_die(faces.len() as i64) as usize;
            let face = faces
                .get((value - 1) % faces.len())
                .cloned()
                .unwrap_or(json!({}));
            if let Some(map) = face.as_object() {
                for (attr, pts) in map {
                    let add = pts.as_i64().unwrap_or(0);
                    let now = pool.get(attr).and_then(Value::as_i64).unwrap_or(0) + add;
                    pool.insert(attr.clone(), json!(now));
                }
            }
        }
        if let Some(pc) = self.world.entities.get_mut(actor) {
            pc.data.insert("pool".into(), Value::Object(pool.clone()));
            pc.data.insert("pool_at_roll".into(), Value::Object(pool));
            let token = pc
                .data
                .get("round_token")
                .and_then(Value::as_i64)
                .unwrap_or(0)
                + 1;
            pc.data.insert("round_token".into(), json!(token));
        }
        self.open_enemy_attack(actor)?;
        self.note("The dice are rolled.");
        Ok(())
    }

    fn open_enemy_attack(&mut self, actor: &str) -> Result<(), String> {
        let threat = self.world.scene_value(actor, "threat") == json!(true);
        if !threat {
            return Ok(());
        }
        let token = self
            .world
            .entities
            .get(actor)
            .and_then(|pc| pc.data.get("round_token"))
            .and_then(Value::as_i64)
            .unwrap_or(0);
        let hold = self
            .world
            .scene_value(actor, "attack_from_round")
            .as_i64()
            .unwrap_or(0);
        if hold > 0 && token < hold {
            return Ok(());
        }
        if self.pending(actor) {
            return Ok(());
        }
        let foe = self.world.entities.values().find(|entity| {
            entity.kind == "enemy"
                && text(entity.data.get("location")) == self.world.location
                && entity.data.get("hp").and_then(Value::as_i64).unwrap_or(1) > 0
        });
        let Some(foe) = foe.cloned() else {
            return Ok(());
        };
        let natural = self.world.roll_die(20);
        let to_hit = foe.data.get("to_hit").and_then(Value::as_i64).unwrap_or(0);
        let ac = self
            .world
            .entities
            .get(actor)
            .and_then(|pc| pc.data.get("ac"))
            .and_then(Value::as_i64)
            .unwrap_or(10);
        let reactions = self
            .world
            .entities
            .get(actor)
            .and_then(|pc| pc.data.get("reactions"))
            .cloned()
            .unwrap_or(json!([]));
        let pending = json!({
            "attacker": foe.id,
            "attacker_name": foe.name,
            "target": actor,
            catalogues::pending_die_key(): natural,
            "to_hit": to_hit,
            "ac": ac,
            "defence": 0,
            "effective_ac": ac,
            "would_hit": attack_hits(natural, to_hit, ac),
            "damage": foe.data.get("damage").cloned().unwrap_or(json!(1)),
            "reactions": reactions,
            "used": [],
        });
        if let Some(pc) = self.world.entities.get_mut(actor) {
            pc.data.insert("pending_attack".into(), pending);
        }
        Ok(())
    }

    fn strike(&mut self, actor: &str, target: &str, attribute: &str) -> Result<(), String> {
        if self.pending(actor) {
            return Err("You have an incoming attack to resolve first".into());
        }
        if target.is_empty() {
            return Err("a target is required".into());
        }
        let names = fist_attributes(&self.profile);
        let mut attr = attribute.trim().to_string();
        if attr.is_empty() {
            attr = names
                .iter()
                .find(|name| self.pool_amount(actor, name) >= 1)
                .cloned()
                .unwrap_or_default();
        }
        if attr.is_empty() || self.pool_amount(actor, &attr) < 1 {
            return Err("those dice are not ready".into());
        }
        let mut cost = Map::new();
        cost.insert(attr.clone(), json!(1));
        self.spend(actor, &cost)?;
        let ac = self
            .world
            .entities
            .get(target)
            .and_then(|foe| foe.data.get("ac"))
            .and_then(Value::as_i64)
            .unwrap_or(10);
        let natural = self.world.roll_die(20);
        let hit = attack_hits(natural, 0, ac);
        if hit {
            if let Some(foe) = self.world.entities.get_mut(target) {
                let hp = foe.data.get("hp").and_then(Value::as_i64).unwrap_or(1) - 1;
                foe.data.insert("hp".into(), json!(hp.max(0)));
            }
        }
        if let Some(pc) = self.world.entities.get_mut(actor) {
            let token = pc
                .data
                .get("round_token")
                .and_then(Value::as_i64)
                .unwrap_or(0)
                + 1;
            pc.data.insert("round_token".into(), json!(token));
        }
        self.raise_threat(actor);
        self.note(if hit {
            "The blow lands."
        } else {
            "The blow misses."
        });
        Ok(())
    }

    fn react(&mut self, actor: &str, reaction_id: &str) -> Result<(), String> {
        if !self.pending(actor) {
            return Err("You have no incoming attack".into());
        }
        let pending = self
            .world
            .entities
            .get(actor)
            .and_then(|pc| pc.data.get("pending_attack"))
            .cloned()
            .unwrap_or(Value::Null);
        let reaction = pending
            .get("reactions")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .find(|row| text(row.get("id")) == reaction_id)
            .cloned()
            .ok_or_else(|| format!("no reaction {reaction_id}"))?;
        if let Some(cost) = reaction.get("cost").and_then(Value::as_object) {
            self.spend(actor, cost)?;
        }
        let ability = reaction
            .get("cost")
            .and_then(Value::as_object)
            .and_then(|cost| cost.keys().next().cloned())
            .unwrap_or_default();
        let natural = self.world.roll_die(20);
        let enemy_total = pending
            .get(catalogues::pending_die_key())
            .and_then(Value::as_i64)
            .unwrap_or(0)
            + pending.get("to_hit").and_then(Value::as_i64).unwrap_or(0);
        let success = natural == 20 || natural + self.proficiency(actor, &ability) >= enemy_total;
        let mut next = pending;
        if success {
            let defence = reaction.get("defence").and_then(Value::as_i64).unwrap_or(0);
            let ac = next.get("ac").and_then(Value::as_i64).unwrap_or(10) + defence;
            let face = next
                .get(catalogues::pending_die_key())
                .and_then(Value::as_i64)
                .unwrap_or(0);
            let to_hit = next.get("to_hit").and_then(Value::as_i64).unwrap_or(0);
            next["defence"] = json!(defence);
            next["effective_ac"] = json!(ac);
            next["would_hit"] = json!(attack_hits(face, to_hit, ac));
        } else {
            next["would_hit"] = json!(true);
            next["hit_lands"] = json!(true);
        }
        if let Some(pc) = self.world.entities.get_mut(actor) {
            pc.data.insert("pending_attack".into(), next);
        }
        self.note("You react.");
        Ok(())
    }

    fn resolve(&mut self, actor: &str) -> Result<(), String> {
        if !self.pending(actor) {
            return Err("You have no incoming attack".into());
        }
        let pending = self
            .world
            .entities
            .get(actor)
            .and_then(|pc| pc.data.get("pending_attack"))
            .cloned()
            .unwrap_or(Value::Null);
        let hit = pending.get("hit_lands") == Some(&json!(true))
            || pending.get("would_hit") == Some(&json!(true));
        let mut damage = 0;
        if hit {
            damage = self.damage_of(pending.get("damage"));
            if damage > 0 {
                if let Some(pc) = self.world.entities.get_mut(actor) {
                    let hp = pc.data.get("hp").and_then(Value::as_i64).unwrap_or(10) - damage;
                    pc.data.insert("hp".into(), json!(hp.max(0)));
                }
            }
        }
        self.last_attack = json!({
            "hit": hit,
            "damage": damage,
            "attacker": pending.get("attacker").cloned().unwrap_or(Value::Null),
        });
        if let Some(pc) = self.world.entities.get_mut(actor) {
            pc.data.remove("pending_attack");
        }
        self.note("The blow is resolved.");
        Ok(())
    }

    fn upgrade(
        &mut self,
        actor: &str,
        die: Value,
        face: i64,
        attribute: &str,
    ) -> Result<(), String> {
        if attribute.is_empty() || face < 0 {
            return Err("die, face, and attribute are required".into());
        }
        let points = self
            .world
            .entities
            .get(actor)
            .and_then(|pc| pc.data.get("face_points"))
            .and_then(Value::as_i64)
            .unwrap_or(0);
        if points < 1 {
            return Err("you have no face-points to spend".into());
        }
        let Some(pc) = self.world.entities.get_mut(actor) else {
            return Err("no player".into());
        };
        let mut dice = pc
            .data
            .get("dice")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let index = if let Some(id) = die.as_str() {
            dice.iter()
                .position(|row| text(row.get("id")).eq_ignore_ascii_case(id))
        } else {
            die.as_i64().map(|n| n as usize)
        };
        let Some(index) = index.filter(|n| *n < dice.len()) else {
            return Err("no such die".into());
        };
        let mut faces = dice[index]
            .get("faces")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if face as usize >= faces.len() {
            return Err("no such face".into());
        }
        let mut current = faces[face as usize]
            .as_object()
            .cloned()
            .unwrap_or_default();
        let now = current.get(attribute).and_then(Value::as_i64).unwrap_or(0) + 1;
        current.insert(attribute.to_string(), json!(now));
        faces[face as usize] = Value::Object(current);
        if let Some(map) = dice[index].as_object_mut() {
            map.insert("faces".into(), Value::Array(faces));
        }
        pc.data.insert("dice".into(), Value::Array(dice));
        pc.data.insert("face_points".into(), json!(points - 1));
        Ok(())
    }

    fn pending(&self, actor: &str) -> bool {
        self.world
            .entities
            .get(actor)
            .and_then(|pc| pc.data.get("pending_attack"))
            .is_some_and(|value| value.is_object())
    }

    fn pool_amount(&self, actor: &str, attr: &str) -> i64 {
        self.world
            .entities
            .get(actor)
            .and_then(|pc| pc.data.get("pool"))
            .and_then(|pool| pool.get(attr))
            .and_then(Value::as_i64)
            .unwrap_or(0)
    }

    fn spend(&mut self, actor: &str, cost: &Map<String, Value>) -> Result<(), String> {
        for (attr, need) in cost {
            if self.pool_amount(actor, attr) < need.as_i64().unwrap_or(0) {
                return Err("those dice are not ready".into());
            }
        }
        if let Some(pc) = self.world.entities.get_mut(actor) {
            let mut pool = pc
                .data
                .get("pool")
                .and_then(Value::as_object)
                .cloned()
                .unwrap_or_default();
            for (attr, need) in cost {
                let left = pool.get(attr).and_then(Value::as_i64).unwrap_or(0)
                    - need.as_i64().unwrap_or(0);
                if left <= 0 {
                    pool.remove(attr);
                } else {
                    pool.insert(attr.clone(), json!(left));
                }
            }
            pc.data.insert("pool".into(), Value::Object(pool));
        }
        Ok(())
    }

    fn proficiency(&self, actor: &str, ability: &str) -> i64 {
        let dice = self
            .world
            .entities
            .get(actor)
            .and_then(|pc| pc.data.get("dice"))
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        let mut total = 0;
        for die in dice {
            for face in die
                .get("faces")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
            {
                total += face.get(ability).and_then(Value::as_i64).unwrap_or(0);
            }
        }
        total
    }

    fn award_face_point(&mut self, actor: &str) {
        if !self.pool_sheet() {
            return;
        }
        if let Some(pc) = self.world.entities.get_mut(actor) {
            let now = pc
                .data
                .get("face_points")
                .and_then(Value::as_i64)
                .unwrap_or(0)
                + 1;
            pc.data.insert("face_points".into(), json!(now));
        }
    }

    fn damage_of(&mut self, raw: Option<&Value>) -> i64 {
        match raw {
            Some(Value::Number(number)) => number.as_i64().unwrap_or(0),
            Some(Value::String(text)) => {
                let trimmed = text.trim();
                if let Ok(value) = trimmed.parse::<i64>() {
                    return value;
                }
                if let Some((count, rest)) = trimmed.split_once('d') {
                    let n = count.parse::<i64>().unwrap_or(1).max(1);
                    let (sides, bonus) = if let Some((sides, bonus)) = rest.split_once('+') {
                        (
                            sides.parse::<i64>().unwrap_or(4),
                            bonus.parse::<i64>().unwrap_or(0),
                        )
                    } else {
                        (rest.parse::<i64>().unwrap_or(4), 0)
                    };
                    let mut total = bonus;
                    for _ in 0..n {
                        total += self.world.roll_die(sides);
                    }
                    total
                } else {
                    0
                }
            }
            _ => 1,
        }
    }

    fn resolve_launch_file(&self, file: &str) -> Result<PathBuf, String> {
        let path = PathBuf::from(file);
        if path.is_file() {
            return Ok(path);
        }
        let joined = self.scenarios_dir.join(file);
        if joined.is_file() {
            return Ok(joined);
        }
        if let Some(parent) = self.path.parent() {
            let sibling = parent.join(file);
            if sibling.is_file() {
                return Ok(sibling);
            }
        }
        Err("that scenario is not in the library".into())
    }
}

fn serve(listener: TcpListener, table: Arc<Mutex<Table>>, stop: Arc<AtomicBool>) {
    while !stop.load(Ordering::SeqCst) {
        match listener.accept() {
            Ok((stream, _)) => {
                let _ = stream.set_nonblocking(false);
                let table = Arc::clone(&table);
                thread::spawn(move || {
                    let _ = handle(stream, table);
                });
            }
            Err(err) if err.kind() == std::io::ErrorKind::WouldBlock => {
                thread::sleep(Duration::from_millis(20));
            }
            Err(_) => break,
        }
    }
}

fn handle(mut stream: TcpStream, table: Arc<Mutex<Table>>) -> Result<(), String> {
    stream
        .set_read_timeout(Some(Duration::from_secs(30)))
        .map_err(|err| err.to_string())?;
    let mut raw = Vec::new();
    let mut buf = [0u8; 4096];
    loop {
        let n = stream.read(&mut buf).map_err(|err| err.to_string())?;
        if n == 0 {
            break;
        }
        raw.extend_from_slice(&buf[..n]);
        if raw.windows(4).any(|window| window == b"\r\n\r\n") {
            break;
        }
        if raw.len() > 1024 * 1024 {
            break;
        }
    }
    let Some(split) = raw.windows(4).position(|window| window == b"\r\n\r\n") else {
        return write_json(&mut stream, 400, &json!({"error": "bad request"}), &[]);
    };
    let head = String::from_utf8_lossy(&raw[..split]).into_owned();
    let mut lines = head.lines();
    let request = lines.next().unwrap_or("");
    let mut parts = request.split_whitespace();
    let method = parts.next().unwrap_or("GET").to_string();
    let raw_path = parts.next().unwrap_or("/").to_string();
    let path = raw_path
        .split('?')
        .next()
        .unwrap_or(raw_path.as_str())
        .to_string();
    let query = raw_path
        .split_once('?')
        .map(|(_, query)| query.to_string())
        .unwrap_or_default();
    let mut length = 0usize;
    let mut cookie = String::new();
    let mut content_type = String::new();
    for line in lines {
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        if name.eq_ignore_ascii_case("content-length") {
            length = value.trim().parse().unwrap_or(0);
        }
        if name.eq_ignore_ascii_case("cookie") {
            cookie = value.trim().to_string();
        }
        if name.eq_ignore_ascii_case("content-type") {
            content_type = value.trim().to_string();
        }
    }
    let mut body_bytes = raw[split + 4..].to_vec();
    while body_bytes.len() < length {
        let n = stream.read(&mut buf).map_err(|err| err.to_string())?;
        if n == 0 {
            break;
        }
        body_bytes.extend_from_slice(&buf[..n]);
    }
    if body_bytes.len() > length {
        body_bytes.truncate(length);
    }
    let body: Value = if body_bytes.is_empty() {
        json!({})
    } else {
        serde_json::from_slice(&body_bytes).unwrap_or(json!({}))
    };
    let mut table = table.lock().map_err(|err| err.to_string())?;
    if method == "GET" {
        if let Some(done) = page_http(&mut stream, &table, &path, &query, &cookie)? {
            return Ok(done);
        }
    }
    let supplied = query_value(&query, "k");
    let host = cookie_has(&cookie, "dm_token", &table.token)
        || (!supplied.is_empty() && supplied == table.token);
    let guest = cookie_has(&cookie, "dm_token", &table.guest_token)
        || (!supplied.is_empty() && supplied == table.guest_token);
    if !host && !guest && path != "/api/turn-status" {
        return write_json(&mut stream, 403, &json!({"error": "unauthorized"}), &[]);
    }
    let gm = host && cookie_has(&cookie, "dm_gm", "1");
    let guest_role = guest && !host;
    if method == "GET" {
        if let Some(done) = media_http(&mut stream, &table, &path)? {
            return Ok(done);
        }
    }
    if method == "POST" && path == "/api/transcribe" {
        if body_bytes.len() > crate::voice::MAX_AUDIO_BYTES {
            return write_json(
                &mut stream,
                413,
                &json!({"ok": false, "error": "that recording is too long (5 minutes max)"}),
                &[],
            );
        }
        let result = crate::voice::transcribe_bytes(&body_bytes, &content_type, None, true, None);
        let status = if result.get("ok") == Some(&json!(true)) {
            200
        } else {
            400
        };
        return write_json(&mut stream, status, &result, &[]);
    }
    if method == "POST" && (path == "/api/audio" || path == "/api/portraits") {
        if table.guest_token != table.token && !gm {
            return write_json(
                &mut stream,
                403,
                &json!({"error": "asset uploads are for the host"}),
                &[],
            );
        }
        let name = percent_decode(&query_value(&query, "name"));
        let saved = if path == "/api/audio" {
            crate::audio::store_loop(&table.path.to_string_lossy(), &name, &body_bytes)
        } else {
            crate::portraits::store_portrait(&table.path.to_string_lossy(), &name, &body_bytes)
        };
        return match saved {
            Ok(value) => write_json(&mut stream, 200, &value, &[]),
            Err(error) => write_json(&mut stream, 400, &json!({"error": error}), &[]),
        };
    }
    if path == "/api/platform" {
        return match platform_relay(&method, &body) {
            Ok(value) => write_json(&mut stream, 200, &value, &[]),
            Err((status, error)) => write_json(&mut stream, status, &json!({"error": error}), &[]),
        };
    }
    if path.starts_with("/api/studio/") {
        return studio_http(
            &mut stream,
            &table,
            StudioCall {
                method: &method,
                path: &path,
                query: &query,
                body: &body,
                host,
                guest,
                gm,
            },
        );
    }
    if method == "POST" && path == "/api/scenario" {
        if !gm {
            return write_json(
                &mut stream,
                403,
                &json!({"error": "scenario documents are for the host"}),
                &[],
            );
        }
        return scenario_http(&mut stream, &mut table, &body);
    }
    let reply = route(&mut table, &method, &path, &body, gm, guest_role, &cookie);
    match reply {
        Ok((value, cookies)) => write_json(&mut stream, 200, &value, &cookies),
        Err(error) => write_json(
            &mut stream,
            400,
            &json!({"ok": false, "error": error, "state": table.state(true, "")}),
            &[],
        ),
    }
}

fn route(
    table: &mut Table,
    method: &str,
    path: &str,
    body: &Value,
    gm: bool,
    guest: bool,
    cookie: &str,
) -> Result<(Value, Vec<String>), String> {
    let path = path.split('?').next().unwrap_or(path);
    let claim = cookie_value(cookie, "dm_seat");
    let seated = if guest {
        !claim.is_empty() && table.claims.iter().any(|row| row.seat == claim)
    } else {
        true
    };
    let seat = if guest { claim.clone() } else { table.actor() };
    match (method, path) {
        ("GET", "/api/state") => Ok((table.state(seated, &seat), Vec::new())),
        ("GET", "/api/turn-status") => Ok((json!({"pending": false}), Vec::new())),
        ("GET", "/api/scenario") => {
            if !table.guest_token.is_empty() && table.guest_token != table.token && !gm {
                return Err("scenario documents are for the host".into());
            }
            let mut checked = crate::scenario_check::check_document(&table.document, &table.kit);
            checked["document"] = table.document.clone();
            checked["revision"] = json!(table.revision);
            Ok((checked, Vec::new()))
        }
        ("GET", "/api/library") => Ok((table.library(), Vec::new())),
        ("GET", "/api/seats") => Ok((
            json!({
                "ok": true,
                "access": if guest { "guest" } else { "host" },
                "join_url": table.join_url(),
                "seats": table.roster(),
            }),
            Vec::new(),
        )),
        ("GET", "/api/audio") => Ok((
            json!({
                "ok": true,
                "files": crate::audio::list_loops(&table.path.to_string_lossy()),
            }),
            Vec::new(),
        )),
        ("GET", "/api/portraits") => Ok((
            json!({
                "ok": true,
                "files": crate::portraits::list_portraits(&table.path.to_string_lossy()),
            }),
            Vec::new(),
        )),
        ("GET", "/api/assets") => {
            if !table.guest_token.is_empty() && table.guest_token != table.token && !gm {
                return Err("the asset library is for the host".into());
            }
            Ok((table.assets(), Vec::new()))
        }
        ("GET", "/api/rulesets") => Ok((table.rulesets()?, Vec::new())),
        ("GET", "/api/gm/world") => {
            if !gm {
                return Err("the GM screen is for the host".into());
            }
            Ok((
                json!({
                    "ok": true,
                    "location": table.world.location,
                    "entities": table.world.campaign_entities(),
                }),
                Vec::new(),
            ))
        }
        ("GET", "/api/voice") => Ok((crate::voice::status(None, true), Vec::new())),
        ("POST", "/api/launch") => {
            let file = text(body.get("file"));
            if file.is_empty() {
                return Err("scenario file required".into());
            }
            let scenario = table.resolve_launch_file(&file)?;
            let fresh = body.get("fresh").and_then(Value::as_bool).unwrap_or(false);
            table.load_path(&scenario, fresh, None)?;
            Ok((table.library(), Vec::new()))
        }
        ("POST", "/api/pack") => {
            if !gm {
                return Err("pack import is for the host".into());
            }
            table.studio_post("desk-pack", body)
        }
        ("POST", "/api/character/check") => {
            if body.get("sheet").and_then(Value::as_object).is_none() {
                return Err("a sheet is required".into());
            }
            table.check_character(body)?;
            Ok((table.state(true, &seat), Vec::new()))
        }
        ("POST", "/api/ruleset/check") => {
            if !gm {
                return Err("the rules editor is for the host".into());
            }
            let kernels = body.get("kernels").cloned().unwrap_or(Value::Null);
            let result = crate::kernel_check::validate(&kernels)?;
            Ok((json!({"ok": true, "result": result}), Vec::new()))
        }
        ("POST", "/api/ruleset/preview") => {
            if !gm {
                return Err("the rules editor is for the host".into());
            }
            let result = crate::kernel_check::preview(body)?;
            Ok((json!({"ok": true, "result": result}), Vec::new()))
        }
        ("POST", "/api/gm/act") => {
            if !gm {
                return Err("the GM screen is for the host".into());
            }
            let op = text(body.get("op"));
            if op.is_empty() {
                return Err("a GM power is required".into());
            }
            Err("that GM power is not on this table".into())
        }
        ("POST", "/api/invite/rotate") => {
            if !gm {
                return Err("the invite is for the host".into());
            }
            table.rotate_invite();
            Ok((
                json!({
                    "ok": true,
                    "guest_token": table.guest_token,
                    "join_url": table.join_url(),
                    "state_revision": table.revision_n,
                }),
                Vec::new(),
            ))
        }
        ("POST", "/api/seats/claim") => {
            let seat = {
                let named = text(body.get("seat"));
                if named.is_empty() {
                    table.actor()
                } else {
                    named
                }
            };
            if table
                .claims
                .iter()
                .any(|row| row.seat == seat && guest && row.seat != claim)
            {
                return Err("seat taken".into());
            }
            let claim_id = format!("claim-{seat}");
            if !table.claims.iter().any(|row| row.seat == seat) {
                table.claims.push(SeatClaim {
                    seat: seat.clone(),
                    claim_id: claim_id.clone(),
                });
            }
            Ok((
                json!({"ok": true, "seat": seat, "claim_id": claim_id}),
                vec![format!("dm_seat={seat}"), format!("dm_claim={claim_id}")],
            ))
        }
        ("POST", "/api/seats/release") => {
            if guest {
                table.claims.retain(|row| row.seat != claim);
            } else {
                table.claims.clear();
            }
            Ok((
                json!({"ok": true}),
                vec!["dm_seat=".into(), "dm_claim=".into()],
            ))
        }
        ("POST", "/api/turn") => {
            let spoken = text(body.get("text"));
            if spoken.is_empty() {
                return Err("say what you do".into());
            }
            if spoken.len() > 4000 {
                return Err("that message is too long".into());
            }
            table.turn(&spoken)?;
            Ok((table.state(true, &seat), Vec::new()))
        }
        ("POST", "/api/act") => {
            if guest && !seated {
                return Err("claim a seat first".into());
            }
            let kind = text(body.get("type"));
            if kind.is_empty() {
                return Err("an act type is required".into());
            }
            let path = format!("/api/{kind}");
            Ok((table.act(&path, body, &seat)?, Vec::new()))
        }
        ("POST", action) if action.starts_with("/api/") => {
            if guest && !seated {
                return Err("claim a seat first".into());
            }
            Ok((table.act(action, body, &seat)?, Vec::new()))
        }
        _ => Err(format!("Unknown table path {path}")),
    }
}

fn attack_hits(natural: i64, to_hit: i64, ac: i64) -> bool {
    if natural == 1 {
        return false;
    }
    if natural == 20 {
        return true;
    }
    natural + to_hit >= ac
}

fn fist_attributes(profile: &Value) -> Vec<String> {
    profile
        .get("rules")
        .and_then(|rules| rules.get("fist_attributes"))
        .and_then(Value::as_array)
        .map(|rows| {
            rows.iter()
                .map(|row| text(Some(row)))
                .filter(|row| !row.is_empty())
                .collect()
        })
        .filter(|rows: &Vec<String>| !rows.is_empty())
        .unwrap_or_else(|| {
            catalogues::creation_dice_attributes()
                .iter()
                .take(2)
                .map(|name| (*name).to_string())
                .collect()
        })
}

fn journal_on(entry: &Value) -> String {
    let unlock = entry.get("unlock");
    if let Some(map) = unlock.and_then(Value::as_object) {
        if let Some(value) = map.get("on") {
            return text(Some(value));
        }
        if map.get("true") == Some(&json!(true)) || map.contains_key("true") {
            return "start".into();
        }
    }
    String::new()
}

fn new_campaign_id() -> String {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("solo-{nanos}")
}

fn cookie_has(cookie: &str, key: &str, want: &str) -> bool {
    cookie.split(';').any(|part| {
        part.trim()
            .split_once('=')
            .is_some_and(|(name, value)| name == key && value == want)
    })
}

fn cookie_value(cookie: &str, key: &str) -> String {
    cookie
        .split(';')
        .find_map(|part| {
            part.trim()
                .split_once('=')
                .filter(|(name, _)| *name == key)
                .map(|(_, value)| value.to_string())
        })
        .unwrap_or_default()
}

struct StudioCall<'a> {
    method: &'a str,
    path: &'a str,
    query: &'a str,
    body: &'a Value,
    host: bool,
    guest: bool,
    gm: bool,
}

fn media_http(stream: &mut TcpStream, table: &Table, path: &str) -> Result<Option<()>, String> {
    let scenario = table.path.to_string_lossy();
    if let Some(name) = path.strip_prefix("/audio/") {
        let name = percent_decode(name);
        let Some(found) = crate::audio::resolve_loop(&scenario, &name) else {
            write_json(stream, 404, &json!({"error": "no such loop"}), &[])?;
            return Ok(Some(()));
        };
        let bytes = std::fs::read(&found).map_err(|err| err.to_string())?;
        write_asset(stream, 200, crate::audio::content_type(&name), &bytes, &[])?;
        return Ok(Some(()));
    }
    if let Some(name) = path.strip_prefix("/portrait/") {
        let name = percent_decode(name);
        let Some(found) = crate::portraits::resolve_portrait(&scenario, &name) else {
            write_json(stream, 404, &json!({"error": "no such portrait"}), &[])?;
            return Ok(Some(()));
        };
        let bytes = std::fs::read(&found).map_err(|err| err.to_string())?;
        write_asset(
            stream,
            200,
            crate::portraits::content_type(&name),
            &bytes,
            &[],
        )?;
        return Ok(Some(()));
    }
    Ok(None)
}

fn scenario_http(stream: &mut TcpStream, table: &mut Table, body: &Value) -> Result<(), String> {
    let posted = body.get("document").cloned().unwrap_or(Value::Null);
    let dry = body.get("dry").and_then(Value::as_bool).unwrap_or(false);
    let revision = text(body.get("revision"));
    match board::save_editor_document(&table.path, &posted, &revision, dry, &table.kit) {
        Ok(saved) => {
            if !dry && saved.get("ok") == Some(&json!(true)) {
                table.document = board::load_scenario_document(&table.path, &table.kit)?;
                table.revision = board::document_revision(&table.path, &table.document)?;
                table.title = {
                    let named = text(table.document.get("title"));
                    if named.is_empty() {
                        table.scenario_id.clone()
                    } else {
                        named
                    }
                };
            }
            let status = if saved.get("ok") == Some(&json!(false)) {
                400
            } else {
                200
            };
            write_json(stream, status, &saved, &[])
        }
        Err(error)
            if error == "The scenario changed. Copy any unsaved edits, then reopen the editor." =>
        {
            write_json(stream, 409, &json!({"error": error}), &[])
        }
        Err(error) => write_json(stream, 400, &json!({"error": error}), &[]),
    }
}

fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(value) = u8::from_str_radix(&text[i + 1..i + 3], 16) {
                out.push(value);
                i += 3;
                continue;
            }
        }
        out.push(if bytes[i] == b'+' { b' ' } else { bytes[i] });
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn page_http(
    stream: &mut TcpStream,
    table: &Table,
    path: &str,
    query: &str,
    cookie: &str,
) -> Result<Option<()>, String> {
    if let Some(mime) = static_mime(path) {
        if let Some(bytes) = static_bytes(table, path) {
            write_asset(stream, 200, mime, &bytes, &[])?;
            return Ok(Some(()));
        }
        if path.starts_with("/fonts/") || path.ends_with(".js") || path.ends_with(".css") {
            write_asset(stream, 404, "text/plain; charset=utf-8", b"not found", &[])?;
            return Ok(Some(()));
        }
    }
    let Some((file, gm_page, player_page)) = page_file(path) else {
        return Ok(None);
    };
    let supplied = query_value(query, "k");
    let role = auth_role(table, cookie, &supplied);
    if role.is_none() {
        write_asset(
            stream,
            403,
            "text/plain; charset=utf-8",
            b"Open the tokenised URL printed by the server (it contains ?k=...).",
            &[],
        )?;
        return Ok(Some(()));
    }
    let host = role == Some("host");
    if !table.guest_token.is_empty() && table.guest_token != table.token && gm_page && !host {
        write_asset(
            stream,
            403,
            "text/plain; charset=utf-8",
            b"Open this page with the host credential.",
            &[],
        )?;
        return Ok(Some(()));
    }
    let body = page_body(table, path, file);
    let mut cookies = Vec::new();
    if !supplied.is_empty() && role.is_some() {
        let token = if role == Some("guest") {
            &table.guest_token
        } else {
            &table.token
        };
        cookies.push(format!("dm_token={token}; Path=/; HttpOnly; SameSite=Lax"));
    }
    if gm_page {
        cookies.push("dm_gm=1; Path=/; HttpOnly; SameSite=Lax".into());
    } else if player_page {
        cookies.push("dm_gm=; Path=/; HttpOnly; SameSite=Lax; Max-Age=0".into());
    }
    write_asset(
        stream,
        200,
        "text/html; charset=utf-8",
        body.as_bytes(),
        &cookies,
    )?;
    Ok(Some(()))
}

fn auth_role(table: &Table, cookie: &str, supplied: &str) -> Option<&'static str> {
    let token = if supplied.is_empty() {
        cookie_value(cookie, "dm_token")
    } else {
        supplied.to_string()
    };
    if token == table.token {
        Some("host")
    } else if !table.guest_token.is_empty() && token == table.guest_token {
        Some("guest")
    } else {
        None
    }
}

fn page_file(path: &str) -> Option<(&'static str, bool, bool)> {
    Some(match path {
        "/" | "/play" | "/console" | "/classic" => ("index.html", false, true),
        "/join" => ("join.html", false, true),
        "/gm" | "/classic/gm" => ("gm.html", true, false),
        "/edit" => ("editor.html", true, false),
        "/app" | "/studio" => ("app.html", true, false),
        "/rules" => ("rules.html", true, false),
        _ => return None,
    })
}

fn page_body(table: &Table, path: &str, file: &str) -> String {
    if let Some(root) = table.studio_web_dir.as_ref() {
        if matches!(path, "/" | "/play" | "/console" | "/join" | "/gm") {
            if let Ok(text) = std::fs::read_to_string(root.join("index.html")) {
                return text;
            }
        }
    }
    std::fs::read_to_string(table.web_dir.join(file))
        .unwrap_or_else(|_| format!("<!doctype html><h1>{file} is missing</h1>"))
}

fn static_mime(path: &str) -> Option<&'static str> {
    if path.starts_with("/fonts/") {
        return Some("font/ttf");
    }
    if path.ends_with(".js") {
        return Some("text/javascript; charset=utf-8");
    }
    if path.ends_with(".css") {
        return Some("text/css; charset=utf-8");
    }
    if path.ends_with(".wasm") {
        return Some("application/wasm");
    }
    if path.ends_with(".ttf") {
        return Some("font/ttf");
    }
    None
}

fn static_bytes(table: &Table, path: &str) -> Option<Vec<u8>> {
    if let Some(name) = path.strip_prefix("/fonts/") {
        if matches!(name, "Fraunces.ttf" | "Outfit.ttf") {
            let font = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../studio/assets/fonts")
                .join(name);
            return std::fs::read(font).ok();
        }
        return None;
    }
    if let Some(root) = table.studio_web_dir.as_ref() {
        let name = path.trim_start_matches('/');
        if name == "app.js"
            || name == "app_bg.wasm"
            || name.starts_with("snippets/")
            || name.ends_with(".ttf")
        {
            let target = root.join(name);
            if target.is_file() && target.starts_with(root) {
                return std::fs::read(target).ok();
            }
        }
    }
    let name = path.trim_start_matches('/');
    if name.contains("..") || name.contains('\\') {
        return None;
    }
    if name.ends_with(".js") || name.ends_with(".css") || name.ends_with(".wasm") {
        let target = table.web_dir.join(name);
        if target.is_file() {
            return std::fs::read(target).ok();
        }
    }
    if let Some(stem) = name.strip_prefix("panels/") {
        if stem.ends_with(".js")
            && stem
                .trim_end_matches(".js")
                .chars()
                .all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-')
        {
            return std::fs::read(table.web_dir.join(name)).ok();
        }
    }
    None
}

fn query_value(query: &str, key: &str) -> String {
    for pair in query.split('&') {
        let Some((name, value)) = pair.split_once('=') else {
            continue;
        };
        if name == key {
            return value.to_string();
        }
    }
    String::new()
}

fn write_asset(
    stream: &mut TcpStream,
    status: u16,
    mime: &str,
    body: &[u8],
    cookies: &[String],
) -> Result<(), String> {
    let reason = if status == 200 {
        "OK"
    } else if status == 403 {
        "Forbidden"
    } else {
        "Not Found"
    };
    let mut head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    for cookie in cookies {
        head.push_str(&format!("Set-Cookie: {cookie}\r\n"));
    }
    head.push_str("\r\n");
    stream
        .write_all(head.as_bytes())
        .and_then(|_| stream.write_all(body))
        .and_then(|_| stream.flush())
        .map_err(|err| err.to_string())
}

fn studio_http(stream: &mut TcpStream, table: &Table, call: StudioCall<'_>) -> Result<(), String> {
    let scoped = !table.guest_token.is_empty() && table.guest_token != table.token;
    if !(call.host || call.guest) || (scoped && !call.gm) {
        return write_json(
            stream,
            403,
            &json!({"error": "the host's library is for the host"}),
            &[],
        );
    }
    let Some(studio) = table.studio.as_ref() else {
        return write_json(stream, 404, &json!({"error": "not found"}), &[]);
    };
    let route = call.path.trim_start_matches("/api/studio/");
    if call.method == "GET" {
        return match studio.get(route, call.query) {
            Ok(StudioReply::Json(value)) => write_json(stream, 200, &value, &[]),
            Ok(StudioReply::Bytes { mime, body }) => write_bytes(stream, 200, &mime, &body),
            Err((status, error)) => write_json(stream, status, &json!({"error": error}), &[]),
        };
    }
    if call.method != "POST" {
        return write_json(stream, 404, &json!({"error": "not found"}), &[]);
    }
    if studio_writes(route, call.body) && !call.gm {
        return write_json(
            stream,
            403,
            &json!({"error": "open the table's /gm page to change the host's files"}),
            &[],
        );
    }
    match studio.post(route, call.body, call.gm) {
        Ok(value) => write_json(stream, 200, &value, &[]),
        Err((status, error)) => write_json(stream, status, &json!({"error": error}), &[]),
    }
}

fn studio_writes(route: &str, body: &Value) -> bool {
    if route == "catalog" {
        return matches!(
            body.get("action").and_then(Value::as_str),
            Some("--save" | "--reset")
        );
    }
    if route == "author" {
        return body.get("dry").and_then(Value::as_bool) != Some(true);
    }
    matches!(route, "create-scenario" | "pack")
}

fn platform_relay(method: &str, body: &Value) -> Result<Value, (u16, String)> {
    if method != "POST" {
        return Err((404, "not found".into()));
    }
    let verb = body
        .get("method")
        .and_then(Value::as_str)
        .unwrap_or("GET")
        .to_ascii_uppercase();
    let url = body.get("url").and_then(Value::as_str).unwrap_or("");
    if !matches!(verb.as_str(), "GET" | "POST" | "PUT" | "PATCH" | "DELETE") {
        return Err((403, "that method is not relayed".into()));
    }
    if !relay_allowed(url) {
        return Err((403, "only Enedi platform addresses are relayed".into()));
    }
    let agent = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(300))
        .redirects(0)
        .build();
    let mut call = agent.request(&verb, url);
    if let Some(headers) = body.get("headers").and_then(Value::as_array) {
        for pair in headers {
            let Some(items) = pair.as_array() else {
                continue;
            };
            let (Some(name), Some(value)) = (
                items.first().and_then(Value::as_str),
                items.get(1).and_then(Value::as_str),
            ) else {
                continue;
            };
            if matches!(
                name.to_ascii_lowercase().as_str(),
                "host"
                    | "content-length"
                    | "connection"
                    | "accept-encoding"
                    | "transfer-encoding"
                    | "keep-alive"
                    | "upgrade"
                    | "te"
                    | "trailer"
            ) {
                continue;
            }
            call = call.set(name, value);
        }
    }
    let payload = body
        .get("body")
        .and_then(Value::as_str)
        .filter(|text| !text.is_empty())
        .map(decode_base64)
        .transpose()
        .map_err(|error| (400, error))?;
    let reply = match payload {
        Some(bytes) => call.send_bytes(&bytes),
        None => call.call(),
    };
    let response = match reply {
        Ok(response) | Err(ureq::Error::Status(_, response)) => response,
        Err(_) => return Err((502, "the Enedi platform did not answer".into())),
    };
    let status = response.status();
    let headers: Vec<Value> = response
        .headers_names()
        .into_iter()
        .filter_map(|name| response.header(&name).map(|value| json!([name, value])))
        .collect();
    let mut raw = Vec::new();
    response
        .into_reader()
        .take(16 * 1024 * 1024 + 1)
        .read_to_end(&mut raw)
        .map_err(|_| (502, "the Enedi platform did not answer".into()))?;
    if raw.len() > 16 * 1024 * 1024 {
        return Err((403, "the platform's reply is too large to relay".into()));
    }
    Ok(json!({
        "status": status,
        "headers": headers,
        "body": encode_base64(&raw),
    }))
}

fn relay_allowed(url: &str) -> bool {
    let Some((scheme, rest)) = url.split_once("://") else {
        return false;
    };
    if scheme != "https" && scheme != "http" {
        return false;
    }
    if rest.contains('@') {
        return false;
    }
    let (host_path, _) = rest.split_once('#').unwrap_or((rest, ""));
    let host_path = host_path
        .split_once('?')
        .map(|(head, _)| head)
        .unwrap_or(host_path);
    let (authority, path) = host_path.split_once('/').unwrap_or((host_path, ""));
    let path = format!("/{path}");
    if path.split('/').any(|part| part == "..") || path.contains('\\') {
        return false;
    }
    for base in platform_bases() {
        let Some((base_scheme, base_rest)) = base.split_once("://") else {
            continue;
        };
        let (base_authority, base_path) = base_rest.split_once('/').unwrap_or((base_rest, ""));
        if scheme != base_scheme || !authority.eq_ignore_ascii_case(base_authority) {
            continue;
        }
        let prefix = format!("/{}", base_path.trim_end_matches('/'));
        if prefix == "/" || path == prefix || path.starts_with(&format!("{prefix}/")) {
            return true;
        }
    }
    false
}

fn platform_bases() -> Vec<String> {
    [
        (
            "DM_PLATFORM_AUTH",
            "https://ep-orange-violet-bgpbc8fe.neonauth.c-9.eu-central-1.aws.neon.tech/enedi/auth",
        ),
        (
            "DM_PLATFORM_REST",
            "https://ep-orange-violet-bgpbc8fe.apirest.c-9.eu-central-1.aws.neon.tech/enedi/rest/v1",
        ),
        (
            "DM_PLATFORM_SYNC",
            "https://br-falling-salad-bge6drs1-socialsync.compute.c-9.eu-central-1.aws.neon.tech/",
        ),
        (
            "DM_PLATFORM_SHOP",
            "https://br-falling-salad-bge6drs1-shop.compute.c-9.eu-central-1.aws.neon.tech",
        ),
    ]
    .into_iter()
    .map(|(name, fallback)| std::env::var(name).unwrap_or_else(|_| fallback.to_string()))
    .collect()
}

fn encode_base64(bytes: &[u8]) -> String {
    const TABLE: &[u8] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let a = chunk[0] as u32;
        let b = chunk.get(1).copied().unwrap_or(0) as u32;
        let c = chunk.get(2).copied().unwrap_or(0) as u32;
        let triple = (a << 16) | (b << 8) | c;
        out.push(TABLE[((triple >> 18) & 63) as usize] as char);
        out.push(TABLE[((triple >> 12) & 63) as usize] as char);
        if chunk.len() > 1 {
            out.push(TABLE[((triple >> 6) & 63) as usize] as char);
        } else {
            out.push('=');
        }
        if chunk.len() > 2 {
            out.push(TABLE[(triple & 63) as usize] as char);
        } else {
            out.push('=');
        }
    }
    out
}

fn decode_base64(text: &str) -> Result<Vec<u8>, String> {
    fn value(byte: u8) -> Result<u8, String> {
        match byte {
            b'A'..=b'Z' => Ok(byte - b'A'),
            b'a'..=b'z' => Ok(byte - b'a' + 26),
            b'0'..=b'9' => Ok(byte - b'0' + 52),
            b'+' => Ok(62),
            b'/' => Ok(63),
            _ => Err("the platform body is not base64".into()),
        }
    }
    let clean: Vec<u8> = text
        .bytes()
        .filter(|byte| !byte.is_ascii_whitespace())
        .collect();
    if !clean.len().is_multiple_of(4) {
        return Err("the platform body is not base64".into());
    }
    let mut out = Vec::new();
    for chunk in clean.chunks(4) {
        let pad = chunk.iter().filter(|byte| **byte == b'=').count();
        let a = value(chunk[0])?;
        let b = value(chunk[1])?;
        let c = if chunk[2] == b'=' {
            0
        } else {
            value(chunk[2])?
        };
        let d = if chunk[3] == b'=' {
            0
        } else {
            value(chunk[3])?
        };
        let triple = ((a as u32) << 18) | ((b as u32) << 12) | ((c as u32) << 6) | d as u32;
        out.push((triple >> 16) as u8);
        if pad < 2 {
            out.push((triple >> 8) as u8);
        }
        if pad < 1 {
            out.push(triple as u8);
        }
    }
    Ok(out)
}

fn write_bytes(stream: &mut TcpStream, status: u16, mime: &str, body: &[u8]) -> Result<(), String> {
    let head = format!(
        "HTTP/1.1 {status} OK\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nCache-Control: private, max-age=300\r\nConnection: close\r\n\r\n",
        body.len()
    );
    stream
        .write_all(head.as_bytes())
        .and_then(|_| stream.write_all(body))
        .map_err(|err| err.to_string())
}

fn write_json(
    stream: &mut TcpStream,
    status: u16,
    value: &Value,
    cookies: &[String],
) -> Result<(), String> {
    let body = serde_json::to_vec(value).map_err(|err| err.to_string())?;
    let reason = if status == 200 {
        "OK"
    } else if status == 403 {
        "Forbidden"
    } else if status == 404 {
        "Not Found"
    } else if status == 409 {
        "Conflict"
    } else if status == 413 {
        "Payload Too Large"
    } else if status == 502 {
        "Bad Gateway"
    } else {
        "Bad Request"
    };
    let mut head = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    for cookie in cookies {
        head.push_str(&format!("Set-Cookie: {cookie}; Path=/\r\n"));
    }
    head.push_str("\r\n");
    stream
        .write_all(head.as_bytes())
        .and_then(|_| stream.write_all(&body))
        .and_then(|_| stream.flush())
        .map_err(|err| err.to_string())
}

fn first_text(values: &[Option<&Value>]) -> String {
    for value in values {
        let found = text(*value);
        if !found.is_empty() {
            return found;
        }
    }
    String::new()
}

fn text(value: Option<&Value>) -> String {
    match value {
        Some(Value::String(text)) => text.clone(),
        Some(other) if !other.is_null() => other.to_string().trim_matches('"').to_string(),
        _ => String::new(),
    }
}

fn string_list(value: &Value) -> Vec<String> {
    value
        .as_array()
        .into_iter()
        .flatten()
        .map(|row| {
            if row.is_object() {
                text(row.get("id"))
            } else {
                text(Some(row))
            }
        })
        .filter(|row| !row.is_empty())
        .collect()
}

fn truthy(value: Option<&Value>) -> bool {
    match value {
        Some(Value::Bool(flag)) => *flag,
        Some(Value::Number(number)) => number.as_i64().unwrap_or(0) != 0,
        Some(Value::String(text)) => !text.is_empty(),
        Some(Value::Array(rows)) => !rows.is_empty(),
        Some(Value::Object(map)) => !map.is_empty(),
        _ => false,
    }
}

fn rows<'a>(document: &'a Value, key: &str) -> Vec<&'a Value> {
    document
        .get(key)
        .and_then(Value::as_array)
        .map(|rows| rows.iter().filter(|row| row.is_object()).collect())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{Read, Write};
    use std::net::TcpStream;

    fn nightmare() -> PathBuf {
        PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../engine/scenarios/nightmare_dicebound.yaml")
    }

    fn call(port: u16, token: &str, method: &str, path: &str, body: &str) -> Value {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let request = format!(
            "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nCookie: dm_token={token}; dm_gm=1\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
            body.len()
        );
        stream.write_all(request.as_bytes()).unwrap();
        let mut raw = String::new();
        stream.read_to_string(&mut raw).unwrap();
        let body = raw.split("\r\n\r\n").nth(1).unwrap_or("");
        serde_json::from_str(body.trim()).unwrap()
    }

    #[test]
    fn a_native_table_glances_and_takes_without_python() {
        let dir = std::env::temp_dir().join(format!("enedi-table-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let db = dir.join("campaign.sqlite");
        let host = start(TableConfig {
            scenario: nightmare(),
            database: db,
            token: "table-token".into(),
            guest_token: "guest-token".into(),
            host: "127.0.0.1".into(),
            port: 0,
            seed: Some(23),
            fresh: true,
            manual: true,
            provider: "scripted".into(),
            kit: Value::Null,
            profile: json!({"sheet": "dice"}),
            scenarios_dir: PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../engine/scenarios"),
            studio: None,
            web_dir: PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../engine/dmcore/web"),
            studio_web_dir: None,
        })
        .expect("table");
        let denied = call(host.port, "wrong", "GET", "/api/state", "");
        assert_eq!(denied["error"], json!("unauthorized"));
        let state = call(host.port, "table-token", "GET", "/api/state", "");
        assert_eq!(state["ok"], json!(true), "{state}");
        assert_eq!(state["location"]["id"], json!("the-dock"));
        assert_eq!(state["pc"]["sheet_chosen"], json!(false), "{state}");
        assert_eq!(
            state["character_choice"]["template"],
            json!(creation::schema(&json!({"sheet": "dice"}))["template"]),
            "{state}"
        );
        assert_eq!(
            state["character_choice"]["premades"]
                .as_array()
                .unwrap()
                .len(),
            3,
            "{state}"
        );
        assert_eq!(
            state["character_choice"]["written"]["name"],
            state["pc"]["name"]
        );
        let written = call(
            host.port,
            "table-token",
            "POST",
            "/api/character/choose",
            r#"{"mode":"written"}"#,
        );
        assert_eq!(written["pc"]["sheet_chosen"], json!(true), "{written}");
        assert_eq!(written["character_choice"], json!(null), "{written}");
        call(
            host.port,
            "table-token",
            "POST",
            "/api/character",
            r#"{"skip":true,"hp":15,"sanity":10}"#,
        );
        let glanced = call(host.port, "table-token", "POST", "/api/glance", "{}");
        assert!(
            glanced["ground"]
                .as_array()
                .unwrap()
                .iter()
                .any(|row| row["id"] == "lantern"),
            "{glanced}"
        );
        let taken = call(
            host.port,
            "table-token",
            "POST",
            "/api/take",
            r#"{"item":"lantern"}"#,
        );
        assert!(
            taken["pc"]["hands"]
                .as_array()
                .unwrap()
                .iter()
                .any(|row| row["id"] == "lantern"),
            "{taken}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    struct Shelf;

    impl StudioApi for Shelf {
        fn get(&self, route: &str, _query: &str) -> Result<StudioReply, (u16, String)> {
            if route != "rules" {
                return Err((404, "not found".into()));
            }
            let books: Vec<Value> = (0..4000)
                .map(|n| json!({"id": format!("book-{n}"), "says": "x".repeat(200)}))
                .collect();
            Ok(StudioReply::Json(json!({"books": books})))
        }

        fn post(&self, _route: &str, _body: &Value, _gm: bool) -> Result<Value, (u16, String)> {
            Err((404, "not found".into()))
        }
    }

    #[test]
    fn a_large_studio_catalog_reply_is_not_cut_off() {
        let dir = std::env::temp_dir().join(format!("enedi-shelf-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let host = start(TableConfig {
            scenario: nightmare(),
            database: dir.join("campaign.sqlite"),
            token: "table-token".into(),
            guest_token: "guest-token".into(),
            host: "127.0.0.1".into(),
            port: 0,
            seed: Some(23),
            fresh: true,
            manual: true,
            provider: "scripted".into(),
            kit: Value::Null,
            profile: json!({"sheet": "dice"}),
            scenarios_dir: PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../engine/scenarios"),
            studio: Some(Arc::new(Shelf)),
            web_dir: PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../engine/dmcore/web"),
            studio_web_dir: None,
        })
        .expect("table");
        let rules = call(host.port, "table-token", "GET", "/api/studio/rules", "");
        assert_eq!(rules["books"].as_array().unwrap().len(), 4000);
        let _ = std::fs::remove_dir_all(&dir);
    }

    fn raw(port: u16, path: &str, cookie: &str) -> String {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let request = format!(
            "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nCookie: {cookie}\r\nConnection: close\r\n\r\n"
        );
        stream.write_all(request.as_bytes()).unwrap();
        let mut raw = String::new();
        stream.read_to_string(&mut raw).unwrap();
        raw
    }

    fn raw_bytes(port: u16, path: &str, cookie: &str) -> Vec<u8> {
        let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
        let request = format!(
            "GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nCookie: {cookie}\r\nConnection: close\r\n\r\n"
        );
        stream.write_all(request.as_bytes()).unwrap();
        let mut raw = Vec::new();
        stream.read_to_end(&mut raw).unwrap();
        raw
    }

    #[test]
    fn a_native_table_serves_the_desk_pages() {
        let dir = std::env::temp_dir().join(format!("enedi-pages-{}", std::process::id()));
        let _ = std::fs::create_dir_all(&dir);
        let host = start(TableConfig {
            scenario: nightmare(),
            database: dir.join("campaign.sqlite"),
            token: "table-token".into(),
            guest_token: "guest-token".into(),
            host: "127.0.0.1".into(),
            port: 0,
            seed: Some(23),
            fresh: true,
            manual: true,
            provider: "scripted".into(),
            kit: Value::Null,
            profile: json!({"sheet": "dice"}),
            scenarios_dir: PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../engine/scenarios"),
            studio: None,
            web_dir: PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../engine/dmcore/web"),
            studio_web_dir: None,
        })
        .expect("table");
        let script = raw(host.port, "/ui.js", "");
        assert!(script.starts_with("HTTP/1.1 200"), "{script}");
        assert!(script.contains("text/javascript"), "{script}");
        let desk = raw(host.port, "/desk.js", "");
        assert!(desk.starts_with("HTTP/1.1 200"), "{desk}");
        let wasm = raw_bytes(host.port, "/desk_bg.wasm", "");
        let wasm_head = String::from_utf8_lossy(&wasm[..wasm.len().min(240)]);
        assert!(wasm_head.starts_with("HTTP/1.1 200"), "{wasm_head}");
        assert!(wasm_head.contains("application/wasm"), "{wasm_head}");
        let denied = raw(host.port, "/", "");
        assert!(denied.starts_with("HTTP/1.1 403"), "{denied}");
        let page = raw(host.port, "/?k=table-token", "");
        assert!(page.starts_with("HTTP/1.1 200"), "{page}");
        assert!(page.contains("Set-Cookie: dm_token=table-token"), "{page}");
        assert!(
            page.contains("<!doctype html>") || page.contains("<!DOCTYPE html>"),
            "{page}"
        );
        let guest_gm = raw(host.port, "/gm?k=guest-token", "");
        assert!(guest_gm.starts_with("HTTP/1.1 403"), "{guest_gm}");
        let gm = raw(host.port, "/gm?k=table-token", "");
        assert!(gm.starts_with("HTTP/1.1 200"), "{gm}");
        assert!(gm.contains("Set-Cookie: dm_gm=1"), "{gm}");
        call(
            host.port,
            "table-token",
            "POST",
            "/api/character",
            r#"{"skip":true,"hp":15,"sanity":10}"#,
        );
        let acted = call(
            host.port,
            "table-token",
            "POST",
            "/api/act",
            r#"{"type":"glance"}"#,
        );
        assert!(
            acted["ground"]
                .as_array()
                .unwrap()
                .iter()
                .any(|row| row["id"] == "lantern"),
            "{acted}"
        );
        let empty = call(host.port, "table-token", "POST", "/api/transcribe", "");
        assert_eq!(empty["error"], json!("the recording was empty"));
        let library = call(host.port, "table-token", "GET", "/api/library", "");
        assert!(
            library["scenarios"]
                .as_array()
                .unwrap()
                .iter()
                .any(|row| row["file"] == "nightmare_dicebound.yaml"),
            "{library}"
        );
        let scenario = call(host.port, "table-token", "GET", "/api/scenario", "");
        assert!(
            scenario["document"]["starting_location"].is_string(),
            "{scenario}"
        );
        assert!(
            scenario["revision"].as_str().unwrap().len() > 8,
            "{scenario}"
        );
        let silent = call(host.port, "table-token", "POST", "/api/turn", "{}");
        assert_eq!(silent["error"], json!("say what you do"));
        let turned = call(
            host.port,
            "table-token",
            "POST",
            "/api/turn",
            r#"{"text":"Look around."}"#,
        );
        assert_eq!(turned["location"]["id"], json!("the-dock"), "{turned}");
        let saved = call(
            host.port,
            "table-token",
            "POST",
            "/api/portraits?name=ada.png",
            "png-bytes",
        );
        assert_eq!(saved["name"], json!("ada.png"), "{saved}");
        let portraits = call(host.port, "table-token", "GET", "/api/portraits", "");
        assert!(
            portraits["files"]
                .as_array()
                .unwrap()
                .iter()
                .any(|row| row["id"] == "ada.png"),
            "{portraits}"
        );
        let picture = raw(host.port, "/portrait/ada.png", "dm_token=table-token");
        assert!(picture.starts_with("HTTP/1.1 200"), "{picture}");
        let launched = call(
            host.port,
            "table-token",
            "POST",
            "/api/launch",
            r#"{"file":"nightmare_dicebound.yaml","fresh":false}"#,
        );
        assert!(
            launched["scenarios"]
                .as_array()
                .unwrap()
                .iter()
                .any(|row| row["file"] == "nightmare_dicebound.yaml" && row["running"] == true),
            "{launched}"
        );
        let unread = call(
            host.port,
            "table-token",
            "POST",
            "/api/read",
            r#"{"item":"missing-page"}"#,
        );
        assert_eq!(unread["error"], json!("you have nothing like that to read"));
        let forced = call(
            host.port,
            "table-token",
            "POST",
            "/api/force-exit",
            r#"{"location":"no-such-door"}"#,
        );
        assert_eq!(forced["error"], json!("that door cannot be forced"));
        let invite = call(host.port, "table-token", "POST", "/api/invite/rotate", "{}");
        assert_eq!(invite["ok"], json!(true), "{invite}");
        assert_ne!(invite["guest_token"], json!("guest-token"), "{invite}");
        let portrait_dir = nightmare().with_extension("portraits");
        let _ = std::fs::remove_file(portrait_dir.join("ada.png"));
        let _ = std::fs::remove_dir(&portrait_dir);
        let _ = std::fs::remove_dir_all(&dir);
    }
}
