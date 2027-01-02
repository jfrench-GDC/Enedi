//! Starts the native table host and talks to it for the studio desks.
//!
//! The player and GM faces are drawn in the studio. The browser build only
//! talks to the table that served it; it never starts one.
#![cfg_attr(target_arch = "wasm32", allow(dead_code))]

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::process::Child;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::Duration;

use serde_json::Value;

pub struct Desk {
    pub scenario_id: String,
    pub port: u16,
    token: String,
    host: Option<(Child, Launch)>,
    /// The host's stderr, filled when it exits.
    log: Option<Arc<Mutex<String>>>,
    /// A browser page opened at the table's GM address; the server's GM cookie grants the role.
    gm_page: bool,
    /// Studio started or joined the native host.
    native: bool,
}

impl Desk {
    pub fn token(&self) -> &str {
        &self.token
    }

    pub fn uses(&self, launch: &Launch) -> bool {
        self.host
            .as_ref()
            .is_some_and(|(_, current)| current == launch)
    }

    pub fn is_guest(&self) -> bool {
        self.host.is_none() && !self.gm_page
    }

    pub fn is_native(&self) -> bool {
        self.native
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn native(
        scenario_id: String,
        port: u16,
        token: String,
        child: Child,
        launch: Launch,
        log: Arc<Mutex<String>>,
    ) -> Self {
        Self {
            scenario_id,
            port,
            token,
            host: Some((child, launch)),
            log: Some(log),
            gm_page: false,
            native: true,
        }
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub(crate) fn guest_native(scenario_id: String, port: u16, token: String) -> Self {
        Self {
            scenario_id,
            port,
            token,
            host: None,
            log: None,
            gm_page: false,
            native: true,
        }
    }

    pub fn is_gm_page(&self) -> bool {
        self.gm_page
    }

    /// The host has exited: its last error line, or the exit status.
    pub fn stopped(&mut self) -> Option<String> {
        let (child, _) = self.host.as_mut()?;
        let status = child.try_wait().ok()??;
        let detail = self.log.as_ref().and_then(|log| {
            log.lock()
                .ok()?
                .lines()
                .rev()
                .find(|line| !line.trim().is_empty())
                .map(str::to_string)
        });
        Some(detail.unwrap_or_else(|| format!("the server stopped ({status})")))
    }

    pub fn switch(&mut self, file: &str, scenario_id: &str, fresh: bool) -> Result<(), String> {
        if self.native {
            return Err("Start the native table again to change campaigns.".into());
        }
        let body = serde_json::json!({ "file": file, "fresh": fresh });
        #[cfg(not(target_arch = "wasm32"))]
        request(
            self.port,
            &self.token,
            true,
            "POST",
            "/api/launch",
            Some(&body.to_string()),
        )
        .map_err(|refusal| refusal.message)?;
        #[cfg(target_arch = "wasm32")]
        crate::net::table_json::<Value>("POST", "/api/launch", Some(&body))?;
        self.scenario_id = scenario_id.to_string();
        Ok(())
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
impl Desk {
    pub(crate) fn host_process(&mut self) -> Option<&mut Child> {
        self.host.as_mut().map(|(child, _)| child)
    }
}

impl Drop for Desk {
    fn drop(&mut self) {
        if self.native {
            if let Some((child, _)) = self.host.as_mut() {
                #[cfg(not(target_arch = "wasm32"))]
                crate::native_table::shutdown_host(self.port, child);
                #[cfg(target_arch = "wasm32")]
                {
                    let _ = child.kill();
                    let _ = child.wait();
                }
            } else {
                #[cfg(not(target_arch = "wasm32"))]
                crate::native_table::forget_token(self.port, &self.token);
            }
            return;
        }
        if let Some((child, _)) = self.host.as_mut() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn private_host(host: &str) -> bool {
    if host == "127.0.0.1" || host.eq_ignore_ascii_case("localhost") {
        return true;
    }
    let Ok(parts) = host
        .split('.')
        .map(|part| part.parse::<u8>())
        .collect::<Result<Vec<_>, _>>()
    else {
        return false;
    };
    matches!(
        parts.as_slice(),
        [10, ..] | [172, 16..=31, ..] | [192, 168, ..] | [169, 254, ..] | [127, ..]
    )
}

pub(crate) fn parse_local_invite(invite: &str) -> Result<(u16, &str), String> {
    let error =
        || "Paste a Studio guest invite from this LAN (http://ip:port/join?k=…).".to_string();
    let rest = invite.trim().strip_prefix("http://").ok_or_else(error)?;
    let (host_port, token) = rest.split_once("/join?k=").ok_or_else(error)?;
    let (host, port) = host_port.rsplit_once(':').ok_or_else(error)?;
    if !private_host(host) {
        return Err(error());
    }
    let port: u16 = port.parse().ok().filter(|n| *n != 0).ok_or_else(error)?;
    if token.is_empty()
        || token.len() > 128
        || !token
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_')
    {
        return Err(error());
    }
    Ok((port, token))
}

/// The browser build's desk: the table that served the page. The browser
/// already holds its token (and GM) cookies from `/?k=` or `/gm?k=`.
#[cfg(target_arch = "wasm32")]
pub fn page() -> Desk {
    Desk {
        scenario_id: String::new(),
        port: 0,
        token: crate::net::page_param("k").unwrap_or_default(),
        host: None,
        log: None,
        gm_page: matches!(
            crate::net::page_path().as_str(),
            "/gm" | "/edit" | "/app" | "/studio" | "/rules"
        ),
        native: false,
    }
}

/// The scenario file the page's table is running, when this browser may read the host's library.
#[cfg(target_arch = "wasm32")]
pub fn running_file() -> Option<String> {
    let library: Value = crate::net::table_json("GET", "/api/library", None).ok()?;
    library["running_file"]
        .as_str()
        .filter(|file| !file.is_empty())
        .map(str::to_string)
}

pub fn join_local(invite: &str) -> Result<Desk, String> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        if let Ok(desk) = crate::native_table::join(invite) {
            return Ok(desk);
        }
    }
    let (port, token) = parse_local_invite(invite)?;
    let roster = request_with_timeout(
        port,
        token,
        false,
        "GET",
        "/api/seats",
        None,
        Duration::from_secs(2),
        false,
    )
    .map_err(|error| error.message)?;
    if roster["access"] != "guest" {
        return Err("That link is not a Studio guest invite.".into());
    }
    Ok(Desk {
        scenario_id: String::new(),
        port,
        token: token.to_string(),
        host: None,
        log: None,
        gm_page: false,
        native: false,
    })
}

/// The model the next table asks. Empty model fields leave the server's usual choice.
#[derive(Clone, PartialEq, Eq)]
pub struct Launch {
    pub provider: String,
    pub model: String,
    pub decider: String,
    pub ollama_url: String,
    pub api_url: String,
    pub api_key: String,
    pub manual: bool,
    /// Listen on the local network so guests can join. Solo tables stay on this computer.
    pub lan: bool,
}

fn table_bind_host(lan: bool) -> &'static str {
    #[cfg(not(target_arch = "wasm32"))]
    {
        enedi_core::table_host::bind_host(lan)
    }
    #[cfg(target_arch = "wasm32")]
    {
        if lan { "0.0.0.0" } else { "127.0.0.1" }
    }
}

/// Arguments for the native table host. The token is not an argument.
pub fn native_host_args(database: &str, campaign_id: &str, bind: &str) -> Vec<String> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        crate::native_table::native_host_args(database, campaign_id, bind, None, false)
    }
    #[cfg(target_arch = "wasm32")]
    {
        vec![
            "--db".to_string(),
            database.to_string(),
            "--campaign".to_string(),
            campaign_id.to_string(),
            "--bind".to_string(),
            bind.to_string(),
        ]
    }
}

pub fn cancel_start() {
    #[cfg(not(target_arch = "wasm32"))]
    crate::native_table::cancel_start();
}

/// The file Studio's own campaigns are saved in.
pub fn campaign_database() -> String {
    crate::hold::data_root()
        .join("studio.sqlite")
        .to_string_lossy()
        .into_owned()
}

pub fn start(file: &str, scenario_id: &str, launch: &Launch, fresh: bool) -> Result<Desk, String> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        return crate::native_table::start(file, scenario_id, launch, fresh, &campaign_database());
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (file, scenario_id, launch, fresh);
        Err("The browser desk does not start a table.".into())
    }
}

fn started_slot() -> &'static Mutex<Option<Result<Desk, String>>> {
    static STARTED: OnceLock<Mutex<Option<Result<Desk, String>>>> = OnceLock::new();
    STARTED.get_or_init(|| Mutex::new(None))
}

static LAUNCHING: AtomicBool = AtomicBool::new(false);

/// Start the table server on a worker thread. Collect it with [`take_started`].
pub fn start_in_background(file: &str, scenario_id: &str, launch: &Launch, fresh: bool) -> bool {
    if LAUNCHING.swap(true, Ordering::SeqCst) {
        return false;
    }
    let (file, scenario_id, launch) = (file.to_string(), scenario_id.to_string(), launch.clone());
    thread::spawn(move || {
        let result = start(&file, &scenario_id, &launch, fresh);
        *started_slot().lock().unwrap_or_else(|err| err.into_inner()) = Some(result);
        LAUNCHING.store(false, Ordering::SeqCst);
    });
    true
}

pub fn launching() -> bool {
    LAUNCHING.load(Ordering::SeqCst)
}

pub fn take_started() -> Option<Result<Desk, String>> {
    started_slot()
        .lock()
        .unwrap_or_else(|err| err.into_inner())
        .take()
}

pub(crate) fn private_token() -> Result<String, String> {
    let mut secret = [0u8; 24];
    getrandom::fill(&mut secret)
        .map_err(|err| format!("Could not generate a private table token: {err}"))?;
    Ok(secret.iter().map(|byte| format!("{byte:02x}")).collect())
}

#[cfg(all(test, not(target_arch = "wasm32")))]
fn start_in(
    file: &str,
    scenario_id: &str,
    launch: &Launch,
    fresh: bool,
    database: &str,
) -> Result<Desk, String> {
    crate::native_table::start(file, scenario_id, launch, fresh, database)
}

/// A finished table read. `error` is the engine's refusal.
#[derive(Default)]
pub struct DeskNote {
    pub state: Option<Value>,
    pub error: Option<String>,
    /// The GM world, read alongside the state on the GM face.
    pub gm: Option<Value>,
    pub message: Option<String>,
    /// True when this note is the reply to a desk action, not a plain refresh.
    pub acted: bool,
    /// The line that got no reply, for the box it was typed in.
    pub unsaid: Option<String>,
}

/// A scenario document fetched or saved for the in-play editor.
pub struct EditorNote {
    pub document: Option<Value>,
    pub revision: Option<String>,
    pub files: Vec<String>,
    pub error: Option<String>,
    pub saved: bool,
}

struct Job {
    generation: u64,
    port: u16,
    token: String,
    gm: bool,
    action: Option<(String, String)>,
    /// 0 keeps the table. 1 loads the editor. 2 saves the editor, then refreshes state.
    editor: u8,
    /// The player pressed this action, so a roll it stops on is thrown at once.
    throws: bool,
}

impl Job {
    /// `state` stopped on the roll this press asked for.
    fn holds_own_roll(&self, state: &Value) -> bool {
        self.throws && state["roll_continue"] == Value::Bool(true)
    }
}

const THROW: &str = r#"{"type":"continue_roll"}"#;

struct Inbox {
    queue: Mutex<Vec<Job>>,
    /// Finished reads the desk has not seen yet, oldest first.
    pending: Mutex<Vec<DeskNote>>,
    editor: Mutex<Option<EditorNote>>,
    /// Path and body of the table action currently in flight.
    inflight: Mutex<Option<(String, String)>>,
    cookies: Mutex<String>,
    busy: AtomicBool,
    generation: AtomicU64,
}

impl Inbox {
    fn new() -> Self {
        Self {
            queue: Mutex::new(Vec::new()),
            pending: Mutex::new(Vec::new()),
            editor: Mutex::new(None),
            inflight: Mutex::new(None),
            cookies: Mutex::new(String::new()),
            busy: AtomicBool::new(false),
            generation: AtomicU64::new(0),
        }
    }
}

#[cfg(not(test))]
fn inbox() -> &'static Inbox {
    static INBOX: OnceLock<Inbox> = OnceLock::new();
    INBOX.get_or_init(Inbox::new)
}

// Studio has one table at a time, but its tests run side by side in one process. With a
// shared inbox, one test's request would switch off the buttons that another presses. So
// each test has its own, which its worker thread takes over.
#[cfg(test)]
thread_local! {
    static INBOX: std::cell::Cell<&'static Inbox> =
        std::cell::Cell::new(Box::leak(Box::new(Inbox::new())));
}

#[cfg(test)]
fn inbox() -> &'static Inbox {
    INBOX.get()
}

pub fn clear_seat() {
    let box_ = inbox();
    box_.generation.fetch_add(1, Ordering::SeqCst);
    if let Ok(mut cookies) = box_.cookies.lock() {
        cookies.clear();
    }
    if let Ok(mut pending) = box_.pending.lock() {
        pending.clear();
    }
}

/// Ask the table to stop waiting for the model. This does not queue behind the
/// line it stops, whose own request then ends and brings the desk up to date.
pub fn stop_turn(port: u16, token: &str, gm: bool) {
    let token = token.to_string();
    #[cfg(not(target_arch = "wasm32"))]
    thread::spawn(move || {
        crate::native_table::desk_http(
            port,
            &token,
            gm,
            "POST",
            "/api/turn/stop",
            Some(&Value::Null),
        )
    });
    #[cfg(target_arch = "wasm32")]
    crate::net::spawn(async move {
        let _ = call(port, &token, gm, "POST", "/api/turn/stop", Some("{}")).await;
    });
}

pub fn busy() -> bool {
    inbox().busy.load(Ordering::SeqCst)
}

/// The table action in flight or still queued. Plain state reads do not count.
pub fn pending_action() -> Option<(String, String)> {
    let box_ = inbox();
    if let Some(action) = box_
        .inflight
        .lock()
        .unwrap_or_else(|err| err.into_inner())
        .clone()
    {
        return Some(action);
    }
    let queue = box_.queue.lock().unwrap_or_else(|err| err.into_inner());
    queue.iter().rev().find_map(|job| {
        if job.editor == 0 {
            job.action.clone()
        } else {
            None
        }
    })
}

/// Load the scenario document and the audio list. Does not replace table state.
pub fn fetch_editor(port: u16, token: &str, gm: bool) {
    let box_ = inbox();
    box_.queue
        .lock()
        .unwrap_or_else(|err| err.into_inner())
        .push(Job {
            generation: box_.generation.load(Ordering::SeqCst),
            port,
            token: token.to_string(),
            gm,
            action: None,
            editor: 1,
            throws: false,
        });
    start_worker();
}

/// POST `{ document }` to `/api/scenario`, then refresh table state.
pub fn save_editor(port: u16, token: &str, gm: bool, body: Value) {
    let box_ = inbox();
    box_.queue
        .lock()
        .unwrap_or_else(|err| err.into_inner())
        .push(Job {
            generation: box_.generation.load(Ordering::SeqCst),
            port,
            token: token.to_string(),
            gm,
            action: Some(("/api/scenario".into(), body.to_string())),
            editor: 2,
            throws: false,
        });
    start_worker();
}

pub fn take_editor() -> Option<EditorNote> {
    inbox()
        .editor
        .lock()
        .unwrap_or_else(|err| err.into_inner())
        .take()
}

/// Queue a state read, or an action followed by a state read.
/// A later plain read replaces one already waiting, so switching faces still fetches.
/// `throws` marks a player's own press: the table holds each roll for its seat,
/// and that press already asked for the dice.
pub fn kick(
    port: u16,
    token: &str,
    gm: bool,
    action: Option<(String, Value)>,
    throws: bool,
) -> bool {
    let box_ = inbox();
    let mut queue = box_.queue.lock().unwrap_or_else(|err| err.into_inner());
    if action.is_none() {
        if let Some(waiting) = queue
            .iter_mut()
            .rev()
            .find(|job| job.editor == 0 && job.action.is_none())
        {
            waiting.port = port;
            waiting.token = token.to_string();
            waiting.gm = gm;
            waiting.generation = box_.generation.load(Ordering::SeqCst);
            return true;
        }
    }
    if let Some((path, body)) = action
        .as_ref()
        .filter(|(path, _)| path == "/api/character/check")
    {
        let rolls = |text: &str| {
            serde_json::from_str::<Value>(text)
                .ok()
                .and_then(|body| {
                    body.get("roll")
                        .and_then(Value::as_str)
                        .map(|roll| !roll.is_empty())
                })
                .unwrap_or(false)
        };
        let waiting = queue.iter_mut().rev().find(|job| {
            job.editor == 0
                && job
                    .action
                    .as_ref()
                    .is_some_and(|(queued, sent)| queued == path && !rolls(sent))
        });
        if let Some(job) = waiting {
            job.action = Some((path.clone(), body.to_string()));
            return true;
        }
    }
    queue.push(Job {
        generation: box_.generation.load(Ordering::SeqCst),
        port,
        token: token.to_string(),
        gm,
        action: action.map(|(path, body)| (path, body.to_string())),
        editor: 0,
        throws,
    });
    drop(queue);
    start_worker();
    true
}

/// Every finished read since the last call, oldest first.
pub fn take_notes() -> Vec<DeskNote> {
    std::mem::take(
        &mut *inbox()
            .pending
            .lock()
            .unwrap_or_else(|err| err.into_inner()),
    )
}

/// Leave a note for the desk. A newer read takes the place of an unseen plain
/// one, but never of a reply to an action: its refusal is said only once.
fn leave(pending: &mut Vec<DeskNote>, note: DeskNote) {
    if note.state.is_some() {
        pending.pop_if(|last| !last.acted && last.error.is_none() && last.message.is_none());
    }
    pending.push(note);
}

fn start_worker() {
    let box_ = inbox();
    if box_.busy.swap(true, Ordering::SeqCst) {
        return;
    }
    #[cfg(not(target_arch = "wasm32"))]
    thread::spawn(move || {
        #[cfg(test)]
        INBOX.set(box_);
        crate::net::block_on(drain());
    });
    #[cfg(target_arch = "wasm32")]
    crate::net::spawn(drain());
}

async fn drain() {
    loop {
        let job = {
            let mut queue = inbox().queue.lock().unwrap_or_else(|err| err.into_inner());
            if queue.is_empty() {
                None
            } else {
                Some(queue.remove(0))
            }
        };
        let Some(job) = job else {
            inbox().busy.store(false, Ordering::SeqCst);
            let empty = inbox()
                .queue
                .lock()
                .unwrap_or_else(|err| err.into_inner())
                .is_empty();
            if empty || inbox().busy.swap(true, Ordering::SeqCst) {
                break;
            }
            continue;
        };
        if job.editor == 0 {
            if let Some(action) = job.action.clone() {
                *inbox()
                    .inflight
                    .lock()
                    .unwrap_or_else(|err| err.into_inner()) = Some(action);
            }
        }
        let mut note = run_job(&job).await;
        note.acted = job.action.is_some();
        note.unsaid = job
            .action
            .as_ref()
            .filter(|(path, _)| path == "/api/turn" && note.error.is_some())
            .and_then(|(_, body)| serde_json::from_str::<Value>(body).ok())
            .and_then(|body| body["text"].as_str().map(str::to_owned));
        *inbox()
            .inflight
            .lock()
            .unwrap_or_else(|err| err.into_inner()) = None;
        if job.editor != 1 && job.generation == inbox().generation.load(Ordering::SeqCst) {
            leave(
                &mut inbox()
                    .pending
                    .lock()
                    .unwrap_or_else(|err| err.into_inner()),
                note,
            );
        }
    }
}

async fn run_job(job: &Job) -> DeskNote {
    #[cfg(not(target_arch = "wasm32"))]
    if crate::native_table::looks_native(job.port) {
        return native_job(job);
    }
    if job.editor == 1 {
        let document = call(job.port, &job.token, job.gm, "GET", "/api/scenario", None).await;
        let audio = call(job.port, &job.token, job.gm, "GET", "/api/audio", None).await;
        let mut note = EditorNote {
            document: None,
            revision: None,
            files: Vec::new(),
            error: None,
            saved: false,
        };
        match document {
            Ok(value) => {
                note.revision = value
                    .get("revision")
                    .and_then(Value::as_str)
                    .map(str::to_owned);
                note.document = value.get("document").cloned().or(Some(value));
            }
            Err(err) => note.error = Some(err),
        }
        if let Ok(value) = audio {
            note.files = audio_names(&value);
        }
        if job.generation == inbox().generation.load(Ordering::SeqCst) {
            *inbox().editor.lock().unwrap_or_else(|err| err.into_inner()) = Some(note);
        }
        return DeskNote::default();
    }
    let mut message = None;
    if let Some((path, body)) = &job.action {
        match ask(job.port, &job.token, job.gm, "POST", path, Some(body)).await {
            Ok(value) => {
                if job.editor == 0
                    && value.get("system").is_some()
                    && value.get("transcript").is_some()
                {
                    let mut note = DeskNote::default();
                    if job.holds_own_roll(&value) {
                        let act = Some(THROW);
                        match call(job.port, &job.token, job.gm, "POST", "/api/act", act).await {
                            Ok(thrown) => note.state = Some(thrown),
                            Err(error) => note.error = Some(error),
                        }
                    }
                    if note.state.is_none() {
                        note.state = Some(value);
                    }
                    return with_world(job, note).await;
                }
                message = value
                    .get("message")
                    .and_then(Value::as_str)
                    .filter(|m| !m.is_empty())
                    .map(str::to_owned);
                if job.editor == 2 && job.generation == inbox().generation.load(Ordering::SeqCst) {
                    *inbox().editor.lock().unwrap_or_else(|err| err.into_inner()) =
                        Some(EditorNote {
                            revision: value
                                .get("revision")
                                .and_then(Value::as_str)
                                .map(str::to_owned),
                            document: value.get("document").cloned().or(Some(value)),
                            files: Vec::new(),
                            error: None,
                            saved: true,
                        });
                }
            }
            Err(err) => {
                if job.editor == 2 && job.generation == inbox().generation.load(Ordering::SeqCst) {
                    *inbox().editor.lock().unwrap_or_else(|err| err.into_inner()) =
                        Some(EditorNote {
                            document: None,
                            revision: None,
                            files: Vec::new(),
                            error: Some(err.message.clone()),
                            saved: false,
                        });
                }
                return with_world(
                    job,
                    DeskNote {
                        state: err.state,
                        error: Some(err.message),
                        ..DeskNote::default()
                    },
                )
                .await;
            }
        }
    }
    let note = match call(job.port, &job.token, job.gm, "GET", "/api/state", None).await {
        Ok(state) => DeskNote {
            state: Some(state),
            message,
            ..DeskNote::default()
        },
        Err(err) => DeskNote {
            error: Some(err),
            message,
            ..DeskNote::default()
        },
    };
    with_world(job, note).await
}

/// Read or save the scenario on a native table for the design sheet.
#[cfg(not(target_arch = "wasm32"))]
fn native_editor(job: &Job) -> EditorNote {
    let ask = |method: &str, path: &str, body: Option<&Value>| {
        crate::native_table::desk_http(job.port, &job.token, job.gm, method, path, body)
    };
    let answer = match &job.action {
        Some((path, body)) => {
            let body = serde_json::from_str(body).unwrap_or(Value::Null);
            ask("POST", path, Some(&body))
        }
        None => ask("GET", "/api/scenario", None),
    };
    let mut note = EditorNote {
        document: None,
        revision: None,
        files: Vec::new(),
        error: None,
        saved: false,
    };
    match answer {
        Ok(mut value) => {
            note.revision = value["revision"].as_str().map(str::to_owned);
            note.document = value.get_mut("document").map(Value::take);
            note.saved = job.action.is_some();
        }
        Err(error) => note.error = Some(error),
    }
    if job.action.is_none() {
        note.files = ask("GET", "/api/audio", None)
            .map(|value| audio_names(&value))
            .unwrap_or_default();
    }
    note
}

#[cfg(not(target_arch = "wasm32"))]
fn native_job(job: &Job) -> DeskNote {
    if job.editor != 0 {
        let note = native_editor(job);
        if job.generation == inbox().generation.load(Ordering::SeqCst) {
            *inbox().editor.lock().unwrap_or_else(|err| err.into_inner()) = Some(note);
        }
        if job.editor == 1 {
            return DeskNote::default();
        }
    }
    let http_state =
        crate::native_table::desk_http(job.port, &job.token, job.gm, "GET", "/api/state", None);
    if http_state.is_ok() {
        let mut message = None;
        if let Some((path, body)) = job.action.as_ref().filter(|_| job.editor == 0) {
            let parsed = serde_json::from_str(body).unwrap_or(Value::Null);
            match crate::native_table::desk_http(
                job.port,
                &job.token,
                job.gm,
                "POST",
                path,
                Some(&parsed),
            ) {
                // New game answers with the GM's view, so the player's screen reads its own.
                Ok(state)
                    if (state.get("system").is_some() || state.get("pc").is_some())
                        && (job.gm || state.get("party_sheets").is_none()) =>
                {
                    let mut state = state;
                    let mut error = None;
                    if job.holds_own_roll(&state) {
                        let act = serde_json::from_str(THROW).ok();
                        match crate::native_table::desk_http(
                            job.port,
                            &job.token,
                            job.gm,
                            "POST",
                            "/api/act",
                            act.as_ref(),
                        ) {
                            Ok(thrown) => state = thrown,
                            Err(refused) => error = Some(refused),
                        }
                    }
                    return DeskNote {
                        state: Some(state),
                        gm: native_world(job),
                        error,
                        ..DeskNote::default()
                    };
                }
                Ok(reply) => {
                    message = reply["message"]
                        .as_str()
                        .filter(|text| !text.is_empty())
                        .map(str::to_owned);
                }
                Err(error) => {
                    return DeskNote {
                        error: Some(error),
                        state: crate::native_table::desk_http(
                            job.port,
                            &job.token,
                            job.gm,
                            "GET",
                            "/api/state",
                            None,
                        )
                        .ok(),
                        ..DeskNote::default()
                    };
                }
            }
        }
        return match crate::native_table::desk_http(
            job.port,
            &job.token,
            job.gm,
            "GET",
            "/api/state",
            None,
        ) {
            Ok(state) => DeskNote {
                state: Some(state),
                gm: native_world(job),
                message,
                ..DeskNote::default()
            },
            Err(error) => DeskNote {
                error: Some(error),
                ..DeskNote::default()
            },
        };
    }
    if let Some((path, body)) = &job.action {
        let parsed = serde_json::from_str(body).unwrap_or(Value::Null);
        if let Err(error) =
            crate::native_table::act_desk(job.port, &job.token, job.gm, path, &parsed)
        {
            return DeskNote {
                error: Some(error),
                state: crate::native_table::project_desk(job.port, &job.token, job.gm).ok(),
                ..DeskNote::default()
            };
        }
    }
    match crate::native_table::project_desk(job.port, &job.token, job.gm) {
        Ok(state) => DeskNote {
            state: Some(state.clone()),
            gm: job.gm.then_some(state),
            ..DeskNote::default()
        },
        Err(error) => DeskNote {
            error: Some(error),
            ..DeskNote::default()
        },
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn native_world(job: &Job) -> Option<Value> {
    let read = || {
        crate::native_table::desk_http(job.port, &job.token, job.gm, "GET", "/api/gm/world", None)
    };
    job.gm.then(read).and_then(Result::ok)
}

/// The GM face reads the whole world beside the table state.
async fn with_world(job: &Job, mut note: DeskNote) -> DeskNote {
    if job.gm && job.editor == 0 {
        note.gm = call(job.port, &job.token, job.gm, "GET", "/api/gm/world", None)
            .await
            .ok();
    }
    note
}

async fn call(
    port: u16,
    token: &str,
    gm: bool,
    method: &str,
    path: &str,
    body: Option<&str>,
) -> Result<Value, String> {
    ask(port, token, gm, method, path, body)
        .await
        .map_err(|err| err.message)
}

/// One request from the desk queue: a socket on the desktop, `fetch` in the browser.
async fn ask(
    port: u16,
    token: &str,
    gm: bool,
    method: &str,
    path: &str,
    body: Option<&str>,
) -> Result<Value, TableRefusal> {
    #[cfg(not(target_arch = "wasm32"))]
    {
        request(port, token, gm, method, path, body)
    }
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (port, token, gm);
        let (status, text) = crate::net::fetch(
            method,
            path,
            body.map(|text| ("application/json", text.as_bytes())),
        )
        .await?;
        parse_reply(status, &text)
    }
}

struct TableRefusal {
    message: String,
    state: Option<Value>,
}

impl From<String> for TableRefusal {
    fn from(message: String) -> Self {
        Self {
            message,
            state: None,
        }
    }
}

fn request(
    port: u16,
    token: &str,
    gm: bool,
    method: &str,
    path: &str,
    body: Option<&str>,
) -> Result<Value, TableRefusal> {
    request_with_timeout(
        port,
        token,
        gm,
        method,
        path,
        body,
        Duration::from_secs(180),
        true,
    )
}

fn request_with_timeout(
    port: u16,
    token: &str,
    gm: bool,
    method: &str,
    path: &str,
    body: Option<&str>,
    timeout: Duration,
    send_seat: bool,
) -> Result<Value, TableRefusal> {
    request_bytes(
        port,
        token,
        gm,
        method,
        path,
        body.map(|text| ("application/json", text.as_bytes())),
        timeout,
        send_seat,
    )
}

fn request_bytes(
    port: u16,
    token: &str,
    gm: bool,
    method: &str,
    path: &str,
    body: Option<(&str, &[u8])>,
    timeout: Duration,
    send_seat: bool,
) -> Result<Value, TableRefusal> {
    let addr: SocketAddr = format!("127.0.0.1:{port}")
        .parse()
        .map_err(|_| format!("Bad port {port}"))?;
    let mut stream = TcpStream::connect_timeout(&addr, timeout.min(Duration::from_secs(5)))
        .map_err(|err| format!("The table did not answer: {err}"))?;
    stream
        .set_read_timeout(Some(timeout))
        .map_err(|err| err.to_string())?;
    stream
        .set_write_timeout(Some(timeout.min(Duration::from_secs(10))))
        .map_err(|err| err.to_string())?;
    let seat = inbox()
        .cookies
        .lock()
        .unwrap_or_else(|err| err.into_inner())
        .clone();
    let mut cookie = format!("dm_token={token}");
    if send_seat && !seat.is_empty() {
        cookie.push_str("; ");
        cookie.push_str(&seat);
    }
    if gm {
        cookie.push_str("; dm_gm=1");
    }
    let mut head = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nCookie: {cookie}\r\nConnection: close\r\nAccept: application/json\r\n"
    );
    if let Some((mime, data)) = body {
        head.push_str(&format!(
            "Content-Type: {mime}\r\nContent-Length: {}\r\n",
            data.len()
        ));
    }
    head.push_str("\r\n");
    stream
        .write_all(head.as_bytes())
        .map_err(|err| format!("The table did not take the request: {err}"))?;
    if let Some((_, data)) = body {
        stream
            .write_all(data)
            .map_err(|err| format!("The table did not take the upload: {err}"))?;
    }
    let mut raw = Vec::new();
    stream
        .read_to_end(&mut raw)
        .map_err(|err| format!("The table closed the reply: {err}"))?;
    parse_http(&raw)
}

pub fn transcribe(port: u16, token: &str, file: &std::path::Path) -> Result<String, String> {
    let mime = match file
        .extension()
        .and_then(|ext| ext.to_str())
        .unwrap_or("")
        .to_ascii_lowercase()
        .as_str()
    {
        "wav" => "audio/wav",
        "m4a" | "mp4" => "audio/mp4",
        "ogg" | "opus" => "audio/ogg",
        "webm" => "audio/webm",
        "flac" => "audio/flac",
        "mp3" => "audio/mpeg",
        _ => return Err("Choose a WAV, M4A, Ogg, WebM, FLAC, or MP3 recording.".into()),
    };
    const LIMIT: usize = 25 * 1024 * 1024;
    let mut data = Vec::new();
    std::fs::File::open(file)
        .and_then(|f| f.take((LIMIT + 1) as u64).read_to_end(&mut data))
        .map_err(|err| format!("Could not read the recording: {err}"))?;
    if data.is_empty() || data.len() > LIMIT {
        return Err("Choose a non-empty recording under 25 MiB.".into());
    }
    transcribe_audio(port, token, mime, &data)
}

pub fn transcribe_audio(port: u16, token: &str, mime: &str, data: &[u8]) -> Result<String, String> {
    let reply = request_bytes(
        port,
        token,
        false,
        "POST",
        "/api/transcribe",
        Some((mime, data)),
        Duration::from_secs(180),
        false,
    )
    .map_err(|err| err.message)?;
    reply
        .get("text")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|text| !text.is_empty())
        .map(str::to_owned)
        .ok_or_else(|| "No speech was transcribed.".into())
}

/// Send a WAV clip off the frame. A dropped receiver is a cancel: the words are
/// thrown away when they come.
pub fn transcribe_later(
    port: u16,
    token: String,
    wav: Vec<u8>,
) -> std::sync::mpsc::Receiver<Result<String, String>> {
    let (send, receive) = std::sync::mpsc::channel();
    #[cfg(not(target_arch = "wasm32"))]
    crate::net::background(move || {
        let _ = send.send(transcribe_audio(port, &token, "audio/wav", &wav));
    });
    #[cfg(target_arch = "wasm32")]
    {
        // The page's own cookies name the person, so the port and token are not used.
        let _ = (port, token);
        crate::net::spawn(async move {
            let said =
                crate::net::fetch("POST", "/api/transcribe", Some(("audio/wav", &wav))).await;
            let _ = send.send(said.and_then(|(_, body)| transcript_of(&body)));
        });
    }
    receive
}

/// Ask for the words so far of a clip that is still being spoken.
pub fn live_words_later(
    port: u16,
    token: String,
    wav: Vec<u8>,
) -> std::sync::mpsc::Receiver<crate::model::Heard> {
    const PATH: &str = "/api/transcribe?live=1";
    let (send, receive) = std::sync::mpsc::channel();
    #[cfg(not(target_arch = "wasm32"))]
    crate::net::background(move || {
        let body = Some(("audio/wav", wav.as_slice()));
        let patience = Duration::from_secs(60);
        let said = request_bytes(port, &token, false, "POST", PATH, body, patience, false);
        let _ = send.send(said.map_err(|err| err.message).and_then(|r| live_words(&r)));
    });
    #[cfg(target_arch = "wasm32")]
    {
        let _ = (port, token);
        crate::net::spawn(async move {
            let said = crate::net::fetch("POST", PATH, Some(("audio/wav", &wav))).await;
            let _ = send.send(said.and_then(|(_, body)| {
                let reply: Value = serde_json::from_str(&body).map_err(|err| err.to_string())?;
                live_words(&reply)
            }));
        });
    }
    receive
}

/// The words in a reply about unfinished speech. There may be none yet, and a
/// busy model has not listened.
fn live_words(reply: &Value) -> crate::model::Heard {
    if reply["busy"] == true {
        return Ok(None);
    }
    match reply["text"].as_str() {
        Some(words) => Ok(Some(words.trim().to_owned())),
        None => Err(reply["error"].as_str().unwrap_or_default().to_owned()),
    }
}

#[cfg(test)]
#[test]
fn a_request_of_another_test_leaves_this_ones_buttons_on() {
    let (sent, started) = std::sync::mpsc::channel();
    let (done, wait) = std::sync::mpsc::channel::<()>();
    let other = thread::spawn(move || {
        inbox().busy.store(true, Ordering::SeqCst);
        sent.send(busy()).unwrap();
        let _ = wait.recv();
    });
    assert!(started.recv().unwrap());
    assert!(!busy(), "another test's request is under way here");
    done.send(()).unwrap();
    other.join().unwrap();
}

#[cfg(test)]
#[test]
fn unfinished_speech_may_have_no_words_yet() {
    let read = |reply: &str| live_words(&serde_json::from_str(reply).unwrap());
    assert_eq!(read(r#"{"ok":true,"text":""}"#), Ok(Some(String::new())));
    assert_eq!(
        read(r#"{"ok":true,"text":"I look"}"#),
        Ok(Some("I look".into()))
    );
    assert_eq!(read(r#"{"ok":true,"busy":true}"#), Ok(None));
    assert_eq!(
        read(r#"{"ok":false,"error":"no model"}"#),
        Err("no model".into())
    );
}

/// The words in a dictation reply, or the table's reason for having none.
#[cfg(any(test, target_arch = "wasm32"))]
fn transcript_of(body: &str) -> Result<String, String> {
    let reply: Value = serde_json::from_str(body)
        .map_err(|_| "The table sent a reply the desk could not read.".to_string())?;
    let field = |name: &str| {
        reply
            .get(name)
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|text| !text.is_empty())
            .map(str::to_owned)
    };
    match field("error") {
        Some(error) => Err(error),
        None => field("text").ok_or_else(|| "No speech was transcribed.".into()),
    }
}

#[cfg(test)]
#[test]
fn a_dictation_reply_gives_words_or_the_tables_reason() {
    assert_eq!(
        transcript_of(r#"{"ok":true,"text":" I look. "}"#),
        Ok("I look.".into())
    );
    assert_eq!(
        transcript_of(r#"{"ok":false,"error":"the recording was empty"}"#),
        Err("the recording was empty".into())
    );
    assert!(transcript_of(r#"{"ok":true,"text":" "}"#).is_err());
    assert!(transcript_of("<html>").is_err());
}

fn parse_http(raw: &[u8]) -> Result<Value, TableRefusal> {
    let text = String::from_utf8_lossy(raw);
    let Some((head, body)) = text.split_once("\r\n\r\n") else {
        return Err("The table sent an incomplete reply.".to_string().into());
    };
    let mut status: u16 = 0;
    let mut seat = Vec::new();
    for (index, line) in head.lines().enumerate() {
        if index == 0 {
            status = line
                .split_whitespace()
                .nth(1)
                .and_then(|code| code.parse().ok())
                .unwrap_or(0);
            continue;
        }
        let Some((name, value)) = line.split_once(':') else {
            continue;
        };
        if name.eq_ignore_ascii_case("set-cookie") {
            let pair = value.trim().split(';').next().unwrap_or("").trim();
            let Some((key, _)) = pair.split_once('=') else {
                continue;
            };
            if key == "dm_seat" || key == "dm_claim" {
                seat.push(pair.to_string());
            }
        }
    }
    if !seat.is_empty() {
        let mut cookies = inbox()
            .cookies
            .lock()
            .unwrap_or_else(|err| err.into_inner());
        *cookies = seat.join("; ");
    }
    parse_reply(status, body)
}

fn parse_reply(status: u16, body: &str) -> Result<Value, TableRefusal> {
    let value: Value = serde_json::from_str(body.trim()).map_err(|_| {
        if status == 0 {
            "The table sent no state.".to_string()
        } else {
            format!("The table replied {status}.")
        }
    })?;
    if status >= 400 {
        return Err(TableRefusal {
            message: refusal(&value),
            state: value
                .get("state")
                .filter(|state| state.is_object())
                .cloned(),
        });
    }
    Ok(value)
}

fn refusal(value: &Value) -> String {
    if let Some(rows) = value.get("issues").and_then(Value::as_array) {
        let parts: Vec<_> = rows
            .iter()
            .filter_map(Value::as_str)
            .filter(|line| !line.is_empty())
            .map(str::to_string)
            .collect();
        if !parts.is_empty() {
            return parts.join(" · ");
        }
    }
    value
        .get("error")
        .and_then(Value::as_str)
        .unwrap_or("The table refused that.")
        .to_string()
}

fn audio_names(value: &Value) -> Vec<String> {
    let rows = value
        .get("files")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    let mut names = Vec::new();
    for row in rows {
        let name = match &row {
            Value::String(text) => text.clone(),
            Value::Object(_) => row
                .get("id")
                .and_then(Value::as_str)
                .or_else(|| row.get("name").and_then(Value::as_str))
                .unwrap_or("")
                .to_string(),
            _ => String::new(),
        };
        if !name.is_empty() && !names.contains(&name) {
            names.push(name);
        }
    }
    names
}

#[cfg(test)]
mod live_tests {
    use super::*;

    #[test]
    fn voice_import_uses_raw_audio_and_returns_only_draft_text() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        let server = thread::spawn(move || {
            use std::io::BufRead;
            let (mut client, _) = listener.accept().unwrap();
            let mut reader = std::io::BufReader::new(&mut client);
            let mut head = String::new();
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap() == 0 || line == "\r\n" {
                    break;
                }
                head.push_str(&line);
            }
            assert!(head.starts_with("POST /api/transcribe HTTP/1.1\r\n"));
            assert!(head.contains("Content-Type: audio/wav\r\n"));
            let mut audio = [0; 5];
            reader.read_exact(&mut audio).unwrap();
            assert_eq!(audio, [b'R', b'I', b'F', b'F', 0xff]);
            client
                .write_all(b"HTTP/1.1 200 OK\r\n\r\n{\"ok\":true,\"text\":\"open the door\"}")
                .unwrap();
        });
        let file =
            std::env::temp_dir().join(format!("studio-voice-{}-{port}.wav", std::process::id()));
        std::fs::write(&file, [b'R', b'I', b'F', b'F', 0xff]).unwrap();
        let result = transcribe(port, "test", &file);
        std::fs::remove_file(file).unwrap();
        assert_eq!(result.unwrap(), "open the door");
        server.join().unwrap();
    }

    #[test]
    fn local_invites_accept_only_the_supported_origin_and_token() {
        assert_eq!(
            parse_local_invite(" http://127.0.0.1:8080/join?k=guest_A-2 ").unwrap(),
            (8080, "guest_A-2")
        );
        assert_eq!(
            parse_local_invite("http://192.168.1.20:9000/join?k=phoneToken").unwrap(),
            (9000, "phoneToken")
        );
        assert_eq!(
            parse_local_invite("http://10.0.0.8:8000/join?k=a-b_1").unwrap(),
            (8000, "a-b_1")
        );
        for invite in [
            "http://example.test:8080/join?k=token",
            "http://8.8.8.8:8080/join?k=token",
            "http://127.0.0.1:0/join?k=token",
            "http://127.0.0.1:8080/join?k=bad;dm_gm=1",
            "http://127.0.0.1:8080/join?k=good&other=x",
        ] {
            assert!(parse_local_invite(invite).is_err(), "{invite}");
        }
        assert_eq!(table_bind_host(false), "127.0.0.1");
        assert_eq!(table_bind_host(true), "0.0.0.0");
        let native = native_host_args("studio.sqlite", "table", "127.0.0.1:0");
        assert_eq!(
            native,
            vec![
                "--db",
                "studio.sqlite",
                "--campaign",
                "table",
                "--bind",
                "127.0.0.1:0",
            ]
        );
        assert!(!native.iter().any(|arg| arg == "--token" || arg == "token"));
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_procedure_scenario_and_a_catalog_scenario_both_use_the_native_host() {
        crate::native_table::tests::a_procedure_scenario_and_a_catalog_scenario_both_use_the_native_host();
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn studio_launches_a_catalog_table_on_the_native_host() {
        crate::native_table::tests::studio_launches_a_catalog_table_on_the_native_host();
    }

    #[test]
    fn a_solo_player_makes_a_character_and_finishes_a_roll_after_a_restart() {
        crate::native_table::tests::a_solo_player_makes_a_character_and_finishes_a_roll_after_a_restart();
    }

    #[test]
    fn a_person_runs_a_table_from_the_gm_desk() {
        crate::native_table::tests::a_person_runs_a_table_from_the_gm_desk();
    }

    #[test]
    fn a_solo_player_opens_a_written_game() {
        crate::native_table::tests::a_solo_player_opens_a_written_game();
    }

    #[test]
    fn studio_starts_the_native_host_for_a_catalog_table() {
        crate::native_table::tests::studio_starts_the_native_host_for_a_catalog_table();
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn studio_catalog_table_keeps_play_across_a_restart() {
        crate::native_table::tests::studio_catalog_table_keeps_play_across_a_restart();
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_saved_campaign_stays_on_its_version_until_it_is_moved() {
        crate::native_table::tests::a_saved_campaign_stays_on_its_version_until_it_is_moved();
    }

    #[test]
    fn studio_catalog_table_plays_a_round_and_keeps_it_across_a_restart() {
        crate::native_table::tests::studio_catalog_table_plays_a_round_and_keeps_it_across_a_restart();
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn studio_join_link_serves_the_desk_without_the_account_overlay() {
        crate::native_table::tests::studio_join_link_serves_the_desk_without_the_account_overlay();
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn studio_launches_the_native_host_and_keeps_player_secrets_out() {
        crate::native_table::tests::studio_launches_the_native_host_and_keeps_player_secrets_out();
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn two_local_guests_keep_separate_seats() {
        crate::native_table::tests::two_local_guests_keep_separate_seats();
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_shared_screen_is_covered_until_the_next_player_has_it() {
        crate::native_table::tests::a_shared_screen_is_covered_until_the_next_player_has_it();
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_keyboard_alone_finishes_a_hidden_draft_and_an_interrupted_move() {
        crate::native_table::tests::a_keyboard_alone_finishes_a_hidden_draft_and_an_interrupted_move();
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn studio_procedure_tables_reconnect_across_a_restart() {
        crate::native_table::tests::studio_procedure_tables_reconnect_across_a_restart();
    }

    /// One scenario through the parts of the Studio model: written on the board,
    /// saved, kept when a save is refused, opened again, and played.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn requirement_27_a_scenario_is_written_saved_reopened_and_played() {
        use crate::catalog::{apply_board_in, read_scenario};
        use crate::model::Studio;

        let root = std::env::temp_dir().join(format!("studio-model-27-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("rulesets")).unwrap();
        std::fs::write(
            root.join("rulesets/harbour.json"),
            r#"{"id": "harbour", "procedures": {"procedures": [{"id": "mark", "steps": []}]}}"#,
        )
        .unwrap();
        let path = root.join("pier.yaml");
        std::fs::write(
            &path,
            "id: pier\ntitle: Pier\nruleset: harbour\nstarting_location: quay\n\
             locations:\n- {id: quay, name: Quay}\nparty:\n- {id: ada, name: Ada}\n",
        )
        .unwrap();
        let open = || {
            let mut studio = Studio::sample();
            let mut scene = read_scenario(&path).expect("the file opens");
            scene.built_in = false;
            studio.scenarios = vec![scene];
            studio.open_scenario_board("pier");
            studio
        };
        let save =
            |studio: &Studio| apply_board_in(studio.open_scenario().unwrap(), false, false, &root);

        // A second window opens the file before the first one saves it.
        let mut late = open();
        let mut studio = open();
        studio.add_place();
        studio.set_draft("name", "The Boathouse");
        let place = studio.open_scenario().unwrap().places[1].id.clone();
        studio.connect("quay", &place);
        studio.add_layer();
        studio.add_clock();
        studio.set_draft("clock.0.text", "A bell rings.");
        studio.add_feature_here();
        studio.select_place(&place);
        studio.add_person();
        studio.set_draft("name", "Mara");
        studio.add_item();
        studio.set_draft("name", "A ledger");
        studio.add_weapon();
        studio.set_draft("name", "A rope");
        studio.set_draft("kind", "tool");
        studio.add_weapon();
        studio.add_threat();
        studio.set_draft("enemies", r#"[{"id": "rat", "name": "Rat", "hp": 2}]"#);
        studio.add_sheet();
        studio.add_aim();
        studio.set_draft("name", "Cross the water");
        studio.add_fact();
        studio.set_draft("text", "The tide turns at nine.");
        // A fact not written yet is part of a draft too.
        studio.add_fact();
        studio.set_draft("text", "");
        assert!(studio.has_unsaved());
        let saved = save(&studio).expect("the first window saves");
        assert_eq!(saved["ok"], true, "{saved}");
        let warned = saved["warnings"].to_string();
        assert!(warned.contains("a fact has no text"), "{warned}");
        let written = std::fs::read_to_string(&path).unwrap();

        late.select_place("quay");
        late.set_draft("name", "Lost Quay");
        let refused = save(&late);
        assert!(
            !refused.as_ref().is_ok_and(|reply| reply["ok"] == true),
            "{refused:?}"
        );
        assert_eq!(std::fs::read_to_string(&path).unwrap(), written);
        assert_eq!(late.open_scenario().unwrap().places[0].name, "Lost Quay");

        let again = open();
        let scene = again.open_scenario().unwrap();
        assert_eq!(scene.places[1].name, "The Boathouse");
        assert_eq!(scene.places[0].exits, [place.clone()]);
        assert_eq!(scene.facts[0].text, "The tide turns at nine.");
        assert_eq!(scene.people[0].name, "Mara");
        assert_eq!(scene.aims[0].name, "Cross the water");
        let count = |scene: &crate::model::Scenario| {
            let place = &scene.places[1];
            let rows = [place.layers.len(), place.clock.len(), place.features.len()];
            let lists = [scene.items.len(), scene.threats.len(), scene.sheets.len()];
            (rows, lists)
        };
        let kinds: Vec<_> = scene.items.iter().map(|item| item.kind.as_str()).collect();
        assert_eq!(kinds, ["clue", "tool", "weapon"]);
        assert_eq!(count(scene), count(studio.open_scenario().unwrap()));
        assert_eq!(count(scene), ([1, 1, 1], [3, 1, 2]));

        // So is an encounter with no enemies, and the party can walk into its place.
        let mut draft = open();
        draft.add_threat();
        draft.set_draft("place", &place);
        let saved = save(&draft).expect("the draft saves");
        assert_eq!(saved["ok"], true, "{saved}");
        let warned = saved["warnings"].to_string();
        assert!(warned.contains("no enemies and no trigger"), "{warned}");

        let desk = crate::native_table::tests::start_pier(&path, &root.join("pier.sqlite"));
        let ask = |method: &str, path: &str, body: Option<&Value>| {
            crate::native_table::desk_http(desk.port, desk.token(), true, method, path, body)
        };
        let moved = serde_json::json!({"location": place});
        ask("POST", "/api/move", Some(&moved)).expect("the party walks through the new door");
        let state = ask("GET", "/api/state", None).unwrap();
        assert_eq!(state["location"]["id"], place, "{state}");
        drop(desk);
        let _ = std::fs::remove_dir_all(&root);
    }

    /// Removing a place takes its exits with it, so the scenario still saves.
    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_scenario_saves_after_a_linked_place_is_removed() {
        use crate::catalog::{apply_board_in, read_scenario};
        use crate::model::Studio;

        let root = std::env::temp_dir().join(format!("studio-removed-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("house.yaml");
        std::fs::write(
            &path,
            "id: house\ntitle: House\nstarting_location: bedroom\n\
             locations:\n- {id: bedroom, name: Bedroom}\nparty:\n- {id: ada, name: Ada}\n",
        )
        .unwrap();
        let mut studio = Studio::sample();
        let mut scene = read_scenario(&path).expect("the file opens");
        scene.built_in = false;
        studio.scenarios = vec![scene];
        studio.open_scenario_board("house");
        let add = |studio: &mut Studio, name: &str| {
            studio.add_place();
            studio.set_draft("name", name);
            let places = &studio.open_scenario().unwrap().places;
            places.last().unwrap().id.clone()
        };
        let both = |studio: &mut Studio, a: &str, b: &str| {
            studio.connect(a, b);
            studio.connect(b, a);
        };
        let upstairs = add(&mut studio, "Upstairs Hallway");
        let cellar = add(&mut studio, "Cellar");
        let downstairs = add(&mut studio, "Downstairs Hallway");
        both(&mut studio, "bedroom", &upstairs);
        both(&mut studio, &upstairs, &downstairs);
        both(&mut studio, &downstairs, &cellar);
        let attic = add(&mut studio, "Attic");
        studio.connect(&attic, &upstairs);
        studio.mark_place_as_end(&cellar);
        studio.select_place(&cellar);
        studio.add_person();
        studio.set_draft("name", "Mara");
        studio.set_draft("place", &cellar);
        studio.add_item();
        studio.set_draft("name", "A ledger");
        studio.set_draft("at", &cellar);
        studio.add_threat();
        studio.set_draft("trigger", "A step creaks.");
        studio.set_draft("place", &cellar);
        let scene = studio.open_scenario().unwrap();
        assert_eq!(scene.people[0].place, cellar);
        assert_eq!(scene.items[0].at, cellar);
        assert_eq!(scene.threats[0].place, cellar);
        // The board still offers to link back to the place about to go.
        studio.board_reverse = Some((downstairs.clone(), cellar.clone()));

        studio.board_remove_place(&cellar);
        assert!(studio.status.contains("Mara"), "{}", studio.status);
        assert!(studio.status.contains("A ledger"), "{}", studio.status);
        studio.board_accept_reverse();

        let saved = apply_board_in(studio.open_scenario().unwrap(), false, false, &root)
            .expect("the scenario saves");
        assert_eq!(saved["ok"], true, "{saved}");
        // A place nothing leads to yet is part of a draft, so it saves with a warning.
        let warned = saved["warnings"].to_string();
        assert!(warned.contains("Attic"), "{warned}");
        assert!(!warned.contains("Hallway"), "{warned}");
        let scene = read_scenario(&path).expect("the saved file opens");
        assert!(scene.places.iter().any(|row| row.name == "Attic"));
        let hall = scene.places.iter().find(|row| row.id == downstairs);
        assert_eq!(hall.unwrap().exits, [upstairs]);
        assert_eq!(scene.ending, "");
        assert_eq!(scene.people[0].place, "");
        assert_eq!(scene.items[0].at, "");
        assert_eq!(scene.threats[0].place, "");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn a_later_read_does_not_hide_the_reply_to_an_action() {
        let read = |turn: u64| DeskNote {
            state: Some(serde_json::json!({"turn": turn})),
            ..DeskNote::default()
        };
        let mut pending = Vec::new();
        leave(&mut pending, read(1));
        leave(
            &mut pending,
            DeskNote {
                error: Some("The GM was stopped.".into()),
                unsaid: Some("I listen at the door.".into()),
                acted: true,
                ..read(2)
            },
        );
        leave(&mut pending, read(3));
        leave(&mut pending, read(4));
        let turns: Vec<_> = pending
            .iter()
            .map(|note| note.state.as_ref().unwrap()["turn"].clone())
            .collect();
        assert_eq!(turns, [2, 4], "only plain reads give way");
        assert_eq!(pending[0].error.as_deref(), Some("The GM was stopped."));
        assert_eq!(pending[0].unsaid.as_deref(), Some("I listen at the door."));
    }

    #[test]
    fn requirement_28_the_design_sheet_saves_on_a_table_with_attached_rules() {
        let root = std::env::temp_dir().join(format!("studio-design-28-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let scenario = root.join("pier.yaml");
        std::fs::write(
            &scenario,
            "id: pier\ntitle: Pier\nstarting_location: quay\nlocations:\n- {id: quay, name: Quay}\n\
             party:\n- {id: ada, name: Ada}\nprocedures:\n- id: mark\n  steps: []\n",
        )
        .unwrap();
        let desk = crate::native_table::tests::start_pier(&scenario, &root.join("pier.sqlite"));
        let mut job = Job {
            generation: 0,
            port: desk.port,
            token: desk.token().to_string(),
            gm: true,
            action: None,
            editor: 1,
            throws: false,
        };
        let opened = native_editor(&job);
        assert_eq!(opened.error, None);
        let mut document = opened.document.unwrap();
        document["locations"][0]["name"] = serde_json::json!("The Long Pier");
        let save = |document: &Value, revision: &Option<String>| {
            Some((
                "/api/scenario".to_string(),
                serde_json::json!({"document": document, "revision": revision}).to_string(),
            ))
        };
        job.editor = 2;
        job.action = save(&document, &opened.revision);
        let saved = native_editor(&job);
        assert!(
            saved.saved && saved.revision != opened.revision,
            "{:?}",
            saved.error
        );
        assert!(
            std::fs::read_to_string(&scenario)
                .unwrap()
                .contains("The Long Pier")
        );

        // The sheet that was open before the save cannot write over it.
        let stale = native_editor(&job);
        assert!(!stale.saved);
        assert!(stale.error.unwrap().contains("changed on disk"));
        let state = crate::native_table::desk_http(
            desk.port,
            desk.token(),
            true,
            "GET",
            "/api/state",
            None,
        )
        .unwrap();
        assert!(state.to_string().contains("The Long Pier"), "{state}");
        drop(desk);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    fn catalog_tables_start_on_the_native_host() {
        let launch = Launch {
            provider: "scripted".into(),
            model: String::new(),
            decider: String::new(),
            ollama_url: String::new(),
            api_url: String::new(),
            api_key: String::new(),
            manual: true,
            lan: false,
        };
        let root = std::env::temp_dir().join(format!(
            "studio-catalog-table-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        std::fs::create_dir_all(&root).unwrap();
        let db = root.join("campaign.sqlite");
        let desk = start_in(
            "nightmare_dicebound.yaml",
            "minster-requiem",
            &launch,
            true,
            db.to_str().unwrap(),
        )
        .expect("catalog table starts");
        assert!(desk.native);
        let _ = std::fs::remove_dir_all(&root);
    }
}
