//! Starts the table server and talks to it for the studio desks.
//!
//! The engines stay in `dmcore`. The player and GM faces are drawn in the studio.
//! The browser build only talks to the table that served it; it never starts one.
#![cfg_attr(target_arch = "wasm32", allow(dead_code))]

use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::process::{Child, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::Duration;
use web_time::Instant;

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
    /// Studio started or joined the native host, not `dmcore.serve`.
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

/// Arguments for `dmcore.serve`. The token travels in `DM_TABLE_TOKEN`, never on the command line.
/// Desktop Play starts `enedi_host`. These arguments stay for the ignored Python transport tests.
#[cfg(not(target_arch = "wasm32"))]
pub fn serve_args(file: &str, port: u16, launch: &Launch) -> Vec<String> {
    let mut args = vec![
        "-m".to_string(),
        "dmcore.serve".to_string(),
        "--scenario".to_string(),
        crate::hold::scenarios_dir()
            .join(file)
            .to_string_lossy()
            .into_owned(),
        "--host".to_string(),
        table_bind_host(launch.lan).to_string(),
        "--port".to_string(),
        port.to_string(),
        "--force".to_string(),
        "--role-scoped".to_string(),
        "--db".to_string(),
        crate::hold::data_root()
            .join("studio.sqlite")
            .to_string_lossy()
            .into_owned(),
        "--provider".to_string(),
        launch.provider.clone(),
    ];
    if !launch.model.is_empty() {
        args.push("--model".into());
        args.push(launch.model.clone());
    }
    if launch.provider == "routed" && !launch.decider.is_empty() {
        args.push("--decider".into());
        args.push(launch.decider.clone());
    }
    if launch.manual {
        args.push("--manual".into());
    }
    args
}

static CANCEL_START: AtomicBool = AtomicBool::new(false);

pub fn cancel_start() {
    CANCEL_START.store(true, Ordering::SeqCst);
    #[cfg(not(target_arch = "wasm32"))]
    crate::native_table::cancel_start();
}

fn start_cancelled() -> bool {
    CANCEL_START.load(Ordering::SeqCst)
}

pub fn start(file: &str, scenario_id: &str, launch: &Launch, fresh: bool) -> Result<Desk, String> {
    CANCEL_START.store(false, Ordering::SeqCst);
    #[cfg(not(target_arch = "wasm32"))]
    {
        return crate::native_table::start(
            file,
            scenario_id,
            launch,
            fresh,
            crate::hold::data_root()
                .join("studio.sqlite")
                .to_string_lossy()
                .as_ref(),
        );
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

#[cfg(not(target_arch = "wasm32"))]
fn start_in(
    file: &str,
    scenario_id: &str,
    launch: &Launch,
    fresh: bool,
    database: &str,
    seed: Option<u32>,
) -> Result<Desk, String> {
    let engine_dir = crate::hold::engine_root();
    let scenario = crate::hold::scenarios_dir().join(file);
    if !scenario.is_file() {
        return Err(format!("{file} is not in the scenario folder."));
    }
    let port = free_port()?;
    let token = private_token()?;
    let mut child = crate::hold::python_command();
    let mut args = serve_args(file, port, launch);
    if let Some(index) = args.iter().position(|arg| arg == "--db") {
        args[index + 1] = database.to_string();
    }
    child.args(args).current_dir(&engine_dir);
    if fresh {
        child.arg("--reset");
    }
    if let Some(seed) = seed {
        child.arg("--seed").arg(seed.to_string());
    }
    child.env("DM_TABLE_TOKEN", &token);
    if !launch.ollama_url.is_empty() {
        child.env("DM_OLLAMA_URL", &launch.ollama_url);
    }
    if !launch.api_url.is_empty() {
        child.env("DM_OPENAI_URL", &launch.api_url);
    }
    if !launch.api_key.is_empty() {
        child.env("DM_OPENAI_KEY", &launch.api_key);
    }
    let mut child = child
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|err| format!("The table server did not start: {err}"))?;

    let log = Arc::new(Mutex::new(String::new()));
    if let Some(stderr) = child.stderr.take() {
        let log = Arc::clone(&log);
        thread::spawn(move || {
            let mut stderr = stderr;
            let mut buf = String::new();
            let _ = stderr.read_to_string(&mut buf);
            if let Ok(mut slot) = log.lock() {
                *slot = buf;
            }
        });
    }

    let deadline = Instant::now() + Duration::from_secs(40);
    let addr: SocketAddr = format!("127.0.0.1:{port}")
        .parse()
        .map_err(|_| format!("Bad port {port}"))?;
    loop {
        if start_cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            return Err("The table start was cancelled.".into());
        }
        if let Some(status) = child.try_wait().map_err(|err| err.to_string())? {
            let detail = log
                .lock()
                .ok()
                .and_then(|text| {
                    text.lines()
                        .rev()
                        .find(|line| !line.trim().is_empty())
                        .map(str::to_string)
                })
                .unwrap_or_else(|| format!("the server stopped ({status})"));
            return Err(detail);
        }
        if TcpStream::connect_timeout(&addr, Duration::from_millis(200)).is_ok() {
            return Ok(Desk {
                scenario_id: scenario_id.to_string(),
                port,
                token,
                host: Some((child, launch.clone())),
                log: Some(log),
                gm_page: false,
                native: false,
            });
        }
        if Instant::now() >= deadline {
            let _ = child.kill();
            let _ = child.wait();
            return Err("The table server did not open a port.".into());
        }
        thread::sleep(Duration::from_millis(150));
    }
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
}

struct Inbox {
    queue: Mutex<Vec<Job>>,
    pending: Mutex<Option<DeskNote>>,
    editor: Mutex<Option<EditorNote>>,
    /// Path and body of the table action currently in flight.
    inflight: Mutex<Option<(String, String)>>,
    cookies: Mutex<String>,
    busy: AtomicBool,
    generation: AtomicU64,
}

fn inbox() -> &'static Inbox {
    static INBOX: OnceLock<Inbox> = OnceLock::new();
    INBOX.get_or_init(|| Inbox {
        queue: Mutex::new(Vec::new()),
        pending: Mutex::new(None),
        editor: Mutex::new(None),
        inflight: Mutex::new(None),
        cookies: Mutex::new(String::new()),
        busy: AtomicBool::new(false),
        generation: AtomicU64::new(0),
    })
}

pub fn clear_seat() {
    let box_ = inbox();
    box_.generation.fetch_add(1, Ordering::SeqCst);
    if let Ok(mut cookies) = box_.cookies.lock() {
        cookies.clear();
    }
    if let Ok(mut pending) = box_.pending.lock() {
        *pending = None;
    }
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
pub fn kick(port: u16, token: &str, gm: bool, action: Option<(String, Value)>) -> bool {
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
    });
    drop(queue);
    start_worker();
    true
}

pub fn take_note() -> Option<DeskNote> {
    inbox()
        .pending
        .lock()
        .unwrap_or_else(|err| err.into_inner())
        .take()
}

fn start_worker() {
    let box_ = inbox();
    if box_.busy.swap(true, Ordering::SeqCst) {
        return;
    }
    #[cfg(not(target_arch = "wasm32"))]
    thread::spawn(|| crate::net::block_on(drain()));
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
        *inbox()
            .inflight
            .lock()
            .unwrap_or_else(|err| err.into_inner()) = None;
        if job.editor != 1 && job.generation == inbox().generation.load(Ordering::SeqCst) {
            *inbox()
                .pending
                .lock()
                .unwrap_or_else(|err| err.into_inner()) = Some(note);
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
                #[cfg(target_arch = "wasm32")]
                crate::commands::settle_last(true);
                if job.editor == 0
                    && value.get("system").is_some()
                    && value.get("transcript").is_some()
                {
                    return with_world(
                        job,
                        DeskNote {
                            state: Some(value),
                            ..DeskNote::default()
                        },
                    )
                    .await;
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
                #[cfg(target_arch = "wasm32")]
                crate::commands::settle_last(true);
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

#[cfg(not(target_arch = "wasm32"))]
fn native_job(job: &Job) -> DeskNote {
    if job.editor != 0 {
        return DeskNote {
            error: Some("The native host does not open the live scenario editor.".into()),
            ..DeskNote::default()
        };
    }
    let http_state =
        crate::native_table::desk_http(job.port, &job.token, job.gm, "GET", "/api/state", None);
    if http_state.is_ok() {
        if let Some((path, body)) = &job.action {
            let parsed = serde_json::from_str(body).unwrap_or(Value::Null);
            match crate::native_table::desk_http(
                job.port,
                &job.token,
                job.gm,
                "POST",
                path,
                Some(&parsed),
            ) {
                Ok(state) if state.get("system").is_some() || state.get("pc").is_some() => {
                    return DeskNote {
                        state: Some(state.clone()),
                        gm: job.gm.then_some(state),
                        ..DeskNote::default()
                    };
                }
                Ok(_) => {}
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
                state: Some(state.clone()),
                gm: job.gm.then_some(state),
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

fn free_port() -> Result<u16, String> {
    let listener =
        std::net::TcpListener::bind("127.0.0.1:0").map_err(|err| format!("No free port: {err}"))?;
    listener
        .local_addr()
        .map(|addr| addr.port())
        .map_err(|err| format!("No free port: {err}"))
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
        #[cfg(not(target_arch = "wasm32"))]
        {
            let args = serve_args(
                "scene.yaml",
                9,
                &Launch {
                    provider: "scripted".into(),
                    model: String::new(),
                    decider: String::new(),
                    ollama_url: String::new(),
                    api_url: String::new(),
                    api_key: String::new(),
                    manual: false,
                    lan: false,
                },
            );
            let host = |args: &[String]| {
                args.iter()
                    .position(|arg| arg == "--host")
                    .and_then(|i| args.get(i + 1))
                    .cloned()
            };
            assert_eq!(host(&args).as_deref(), Some("127.0.0.1"));
            assert!(!args.iter().any(|arg| arg == "--token" || arg == "token"));
            let lan = serve_args(
                "scene.yaml",
                9,
                &Launch {
                    provider: "scripted".into(),
                    model: String::new(),
                    decider: String::new(),
                    ollama_url: String::new(),
                    api_url: String::new(),
                    api_key: String::new(),
                    manual: false,
                    lan: true,
                },
            );
            assert_eq!(host(&lan).as_deref(), Some("0.0.0.0"));
        }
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
    fn a_procedure_scenario_uses_the_native_host_and_a_catalog_scenario_does_not() {
        crate::native_table::tests::a_procedure_scenario_uses_the_native_host_and_a_catalog_scenario_does_not();
    }

    #[cfg(not(target_arch = "wasm32"))]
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
    fn studio_procedure_tables_reconnect_across_a_restart() {
        crate::native_table::tests::studio_procedure_tables_reconnect_across_a_restart();
    }

    #[cfg(not(target_arch = "wasm32"))]
    #[test]
    #[ignore = "requires Python with the engine dependencies installed"]
    fn dicebound_transport_switch_and_resume() {
        struct Workspace(std::path::PathBuf);
        impl Drop for Workspace {
            fn drop(&mut self) {
                let _ = std::fs::remove_dir_all(&self.0);
            }
        }
        let root = Workspace(std::env::temp_dir().join(format!(
            "studio-dicebound-{}-{}",
            std::process::id(),
            web_time::SystemTime::now().duration_since(web_time::UNIX_EPOCH).unwrap().as_nanos(),
        )));
        std::fs::create_dir(&root.0).unwrap();
        let db = root.0.join("campaign.sqlite");
        let launch = Launch {
            provider: "scripted".into(),
            model: String::new(),
            decider: String::new(),
            ollama_url: String::new(),
            api_url: String::new(),
            api_key: String::new(),
            manual: false,
            lan: false,
        };
        let file = "nightmare_dicebound.yaml";
        let scenarios = crate::hold::source_tree().join("../engine/scenarios");
        let fixture = root.0.join(file);
        std::fs::copy(scenarios.join(file), &fixture).unwrap();
        std::fs::copy(
            scenarios.join("minster_journal.yaml"),
            root.0.join("minster_journal.yaml"),
        )
        .unwrap();
        let mut scene = crate::catalog::read_scenario(&fixture).unwrap();
        let before = std::fs::read(&fixture).unwrap();
        scene.title = "Dicebound Studio parity playtest".into();
        let checked = crate::catalog::apply_board_in(&scene, true, false, &root.0).unwrap();
        assert_eq!(checked["ok"], true, "{checked}");
        assert_eq!(std::fs::read(&fixture).unwrap(), before);
        let saved = crate::catalog::apply_board_in(&scene, false, false, &root.0).unwrap();
        assert_eq!(saved["ok"], true, "{saved}");
        let mut desk = start_in(
            fixture.to_str().unwrap(),
            &scene.id,
            &launch,
            false,
            db.to_str().unwrap(),
            Some(23),
        )
        .unwrap();
        let get = |desk: &Desk| {
            request(desk.port, desk.token(), true, "GET", "/api/state", None)
                .map_err(|err| err.message)
                .unwrap()
        };
        let initial = get(&desk);
        let campaign_id = initial["campaign_id"].clone();
        assert_eq!(initial["scenario"], scene.title);
        assert_eq!(initial["scenario_revision"], saved["revision"]);
        let post = |path: &str, body: &str| {
            request(desk.port, desk.token(), false, "POST", path, Some(body))
                .map_err(|err| err.message)
                .unwrap()
        };
        post("/api/character", r#"{"skip":true,"hp":15,"sanity":10}"#);
        let glanced = post("/api/glance", "{}");
        assert!(
            glanced["ground"]
                .as_array()
                .unwrap()
                .iter()
                .any(|entry| entry["id"] == "lantern")
        );
        let taken = post("/api/take", r#"{"item":"lantern"}"#);
        assert!(
            taken["pc"]["hands"]
                .as_array()
                .unwrap()
                .iter()
                .any(|entry| entry["id"] == "lantern")
        );
        let stowed = post("/api/unequip", r#"{"item":"lantern"}"#);
        assert!(
            !stowed["pc"]["hands"]
                .as_array()
                .unwrap()
                .iter()
                .any(|entry| entry["id"] == "lantern")
        );
        let equipped = post("/api/equip", r#"{"item":"lantern"}"#);
        assert!(
            equipped["pc"]["hands"]
                .as_array()
                .unwrap()
                .iter()
                .any(|entry| entry["id"] == "lantern")
        );
        let journal_row = |state: &Value| {
            state["journal_codex"]["scenario"]
                .as_array()
                .unwrap()
                .iter()
                .find(|entry| entry["id"] == "scenario:dock-arrival")
                .cloned()
                .unwrap()
        };
        assert_eq!(journal_row(&equipped)["status"], "new");
        let reviewed = post("/api/journal/review", r#"{"id":"scenario:dock-arrival"}"#);
        assert_eq!(journal_row(&reviewed)["status"], "reviewed");
        let examined = post("/api/examine", r#"{"feature":"barrel"}"#);
        assert_eq!(examined["pc"]["face_points"], 1);
        post("/api/talk", r#"{"topic":"stay"}"#);
        let round = post("/api/round", "{}");
        assert_eq!(round["pc"]["round"], 1);
        let foe = round["enemies"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["name"] == "Red Townsman")
            .unwrap();
        let strike = serde_json::json!({"target": foe["id"], "attribute": "Brawn"});
        let attacked = post("/api/strike", &strike.to_string());
        assert_eq!(attacked["pc"]["pool"]["Brawn"], 2);
        assert_eq!(attacked["pc"]["pending_attack"]["would_hit"], true);
        let blocked = post("/api/react", r#"{"reaction":"block"}"#);
        assert_eq!(blocked["pc"]["pool"]["Brawn"], 1);
        assert_eq!(blocked["pc"]["pending_attack"]["would_hit"], false);
        let resolved = post("/api/resolve", "{}");
        assert!(resolved["pc"]["pending_attack"].is_null());
        assert_eq!(resolved["last_attack"]["damage"], 0);
        let upgraded = post(
            "/api/upgrade",
            r#"{"die":"iron","face":4,"attribute":"Brawn"}"#,
        );
        assert_eq!(upgraded["pc"]["dice"][0]["faces"][4]["Brawn"], 1);
        assert_eq!(upgraded["pc"]["face_points"], 0);
        let port = desk.port;
        desk.switch("the_haunting.yaml", "the-haunting", true)
            .unwrap();
        assert_ne!(get(&desk)["campaign_id"], campaign_id);
        desk.switch(file, &scene.id, false).unwrap();
        assert_eq!(desk.port, port);
        assert_eq!(get(&desk)["transcript"], upgraded["transcript"]);
        drop(desk);
        let desk = start_in(
            fixture.to_str().unwrap(),
            &scene.id,
            &launch,
            false,
            db.to_str().unwrap(),
            None,
        )
        .unwrap();
        let restarted = get(&desk);
        assert_eq!(restarted["campaign_id"], campaign_id);
        assert_eq!(restarted["scenario_revision"], saved["revision"]);
        assert_eq!(restarted["pc"]["round"], upgraded["pc"]["round"]);
        assert_eq!(restarted["pc"]["hands"], upgraded["pc"]["hands"]);
        assert_eq!(restarted["pc"]["dice"], upgraded["pc"]["dice"]);
        assert_eq!(journal_row(&restarted)["status"], "reviewed");
        assert_eq!(restarted["transcript"], upgraded["transcript"]);

        // A separate guest connection uses the join credential and must claim a seat
        // before receiving any view of Signal Accord's table.
        let mut desk = desk;
        desk.switch("signal_accord.yaml", "signal-accord", true)
            .unwrap();
        clear_seat();
        let host_state = get(&desk);
        let invite = host_state["join_url"].as_str().unwrap();
        let host_link = format!("http://127.0.0.1:{}/join?k={}", desk.port, desk.token());
        assert!(join_local(&host_link).is_err());
        let guest = join_local(invite).unwrap();
        let guest_state = || {
            crate::net::block_on(call(
                guest.port,
                guest.token(),
                false,
                "GET",
                "/api/state",
                None,
            ))
            .unwrap()
        };
        let unseated = guest_state();
        assert_eq!(unseated["seated"], false);
        let seat = unseated["seats"]
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["open"] == true)
            .unwrap()["id"]
            .clone();
        let claim = serde_json::json!({"seat": seat}).to_string();
        let guest_post = |path| {
            crate::net::block_on(call(
                guest.port,
                guest.token(),
                false,
                "POST",
                path,
                Some(&claim),
            ))
            .unwrap()
        };
        guest_post("/api/seats/claim");
        assert_eq!(guest_state()["pc"]["id"], seat);
        guest_post("/api/seats/claim");
        assert!(guest_state().get("party_sheets").is_none());
        guest_post("/api/seats/release");
        assert_eq!(guest_state()["seated"], false);
        drop(guest);
        clear_seat();
        assert_eq!(get(&desk)["campaign_id"], host_state["campaign_id"]);
    }
}
