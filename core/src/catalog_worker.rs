//! Catalogue builtins stay in Python. The native host owns HTTP and asks this
//! worker to apply glance, take, strike, and the other catalogue desk actions.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use serde_json::{json, Value};

use crate::store::Store;

pub struct CatalogWorker {
    child: Child,
    stdin: Mutex<ChildStdin>,
    stdout: Mutex<BufReader<ChildStdout>>,
}

impl CatalogWorker {
    pub fn start(
        scenario: &Path,
        database: &str,
        campaign_id: &str,
        reset: bool,
        seed: Option<&str>,
        manual: bool,
        extra: &[String],
    ) -> Result<Self, String> {
        let catalog_db = catalog_database(database);
        if let Some(parent) = Path::new(&catalog_db).parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        adopt_saved_tables(database, &catalog_db)?;
        let mut command = worker_command("--catalog-worker", scenario);
        command
            .arg("--db")
            .arg(&catalog_db)
            .arg("--campaign")
            .arg(campaign_id)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit());
        command.args(extra);
        if manual {
            command.arg("--manual");
        }
        if reset {
            command.arg("--reset");
        }
        if let Some(seed) = seed.filter(|value| !value.is_empty()) {
            command.arg("--seed").arg(seed);
        }
        let mut child = command
            .spawn()
            .map_err(|err| format!("the catalogue worker did not start: {err}"))?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| "the catalogue worker has no stdin".to_string())?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "the catalogue worker has no stdout".to_string())?;
        let mut reader = BufReader::new(stdout);
        let mut ready = String::new();
        reader
            .read_line(&mut ready)
            .map_err(|err| format!("the catalogue worker did not start: {err}"))?;
        if !ready.contains("enedi-catalog-worker ready") {
            let _ = child.kill();
            let _ = child.wait();
            return Err(format!(
                "the catalogue worker did not start: {}",
                ready.trim()
            ));
        }
        Ok(Self {
            child,
            stdin: Mutex::new(stdin),
            stdout: Mutex::new(reader),
        })
    }

    /// Whether the process has ended. Its pipes close a moment before it does,
    /// so `wait` is how long to give it.
    pub fn stopped(&mut self, wait: Duration) -> bool {
        let deadline = Instant::now() + wait;
        while matches!(self.child.try_wait(), Ok(None)) {
            if Instant::now() >= deadline {
                return false;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        true
    }

    pub fn request(&self, body: Value) -> Result<(u16, Value), String> {
        let mut stdin = self.stdin.lock().map_err(|err| err.to_string())?;
        let mut stdout = self.stdout.lock().map_err(|err| err.to_string())?;
        writeln!(stdin, "{body}").map_err(|err| format!("the catalogue worker stopped: {err}"))?;
        stdin
            .flush()
            .map_err(|err| format!("the catalogue worker stopped: {err}"))?;
        let mut line = String::new();
        stdout
            .read_line(&mut line)
            .map_err(|err| format!("the catalogue worker stopped: {err}"))?;
        if line.is_empty() {
            return Err("the catalogue worker stopped".into());
        }
        let reply: Value = serde_json::from_str(line.trim())
            .map_err(|err| format!("the catalogue worker sent a bad reply: {err}"))?;
        let status = reply.get("status").and_then(Value::as_u64).unwrap_or(500) as u16;
        let payload = reply.get("body").cloned().unwrap_or(json!({}));
        Ok((status, payload))
    }
}

impl Drop for CatalogWorker {
    fn drop(&mut self) {
        if let Ok(mut stdin) = self.stdin.lock() {
            let _ = writeln!(stdin, "{}", json!({"op": "shutdown"}));
            let _ = stdin.flush();
        }
        let deadline = Instant::now() + Duration::from_secs(2);
        loop {
            match self.child.try_wait() {
                Ok(Some(_)) => return,
                Ok(None) if Instant::now() < deadline => {
                    std::thread::sleep(Duration::from_millis(20));
                }
                _ => break,
            }
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn worker_command(mode: &str, scenario: &Path) -> Command {
    let engine = engine_dir();
    let scenario = scenario
        .canonicalize()
        .unwrap_or_else(|_| scenario.to_path_buf());
    let mut command = Command::new(python_program());
    command
        .arg("-m")
        .arg("dmcore.serve")
        .arg(mode)
        .arg("--scenario")
        .arg(scenario)
        .current_dir(&engine)
        .env("PYTHONPATH", python_path(&engine))
        .env("PYTHONUTF8", "1")
        .env("PYTHONIOENCODING", "utf-8")
        .env("PYTHONUNBUFFERED", "1");
    // A campaign on an earlier package version plays that version's files.
    // The desk goes on serving the library in DM_CONTENT.
    if let Ok(content) = std::env::var("ENEDI_TABLE_CONTENT") {
        command.env("DM_CONTENT", content);
    }
    command
}

/// Where a program that is not the host keeps the interpreter, the engine and
/// its content. An environment variable still wins.
pub struct Home {
    pub python: String,
    pub engine: PathBuf,
    pub content: PathBuf,
}

static HOME: OnceLock<Home> = OnceLock::new();

/// Say where they are, once, before the first call that needs them.
pub fn set_home(home: impl FnOnce() -> Home) {
    HOME.get_or_init(home);
}

/// Run one Stats command on catalogue games. The builtins that ran a game are
/// the ones that replay it, so a replay is a second game and not a second look
/// at the log.
pub fn stats(database: &str, args: &[String]) -> Result<Value, String> {
    let engine = engine_dir();
    let mut command = Command::new(python_program());
    command
        .args(["-m", "dmcore.playtest_stats", "--db"])
        .arg(absolute(database))
        .args(args)
        .current_dir(&engine)
        .env("PYTHONPATH", python_path(&engine))
        .env("PYTHONUTF8", "1")
        .env("PYTHONIOENCODING", "utf-8");
    if let (Some(home), Err(_)) = (HOME.get(), std::env::var("DM_CONTENT")) {
        command.env("DM_CONTENT", &home.content);
    }
    let done = command
        .stdin(Stdio::null())
        .output()
        .map_err(|err| format!("The catalog engine did not start: {err}"))?;
    if !done.status.success() {
        let said = String::from_utf8_lossy(&done.stderr);
        let last = said.lines().rfind(|line| !line.trim().is_empty());
        let last = last.unwrap_or("it stopped without a reason");
        return Err(format!("The catalog engine did not finish: {last}"));
    }
    serde_json::from_slice(&done.stdout)
        .map_err(|err| format!("The catalog engine gave an answer that cannot be read: {err}"))
}

pub(crate) fn absolute(path: &str) -> PathBuf {
    std::path::absolute(path).unwrap_or_else(|_| PathBuf::from(path))
}

/// What the catalogue builtins find wrong with a scenario.
pub fn check(scenario: &Path) -> Result<Vec<String>, String> {
    let done = worker_command("--catalog-check", scenario)
        .stderr(Stdio::inherit())
        .output()
        .map_err(|err| format!("the catalogue check did not start: {err}"))?;
    let text = String::from_utf8_lossy(&done.stdout);
    text.lines()
        .last()
        .and_then(|line| serde_json::from_str(line).ok())
        .ok_or_else(|| "the catalogue check did not finish".into())
}

pub fn catalog_database(database: &str) -> String {
    format!("{database}.catalog.sqlite")
}

/// Tables saved before the native host kept catalogue play in the main file.
/// The worker starts from a copy of them, and the main file keeps its own.
pub(crate) fn adopt_saved_tables(database: &str, catalog_db: &str) -> Result<(), String> {
    if Path::new(catalog_db).exists() || !Path::new(database).is_file() {
        return Ok(());
    }
    let failed = |err: String| format!("the saved tables could not be copied: {err}");
    let store = Store::open(database).map_err(failed)?;
    let saved: i64 = store
        .connection()
        .query_row("SELECT COUNT(*) FROM campaigns", [], |row| row.get(0))
        .map_err(|err| failed(err.to_string()))?;
    if saved == 0 {
        return Ok(());
    }
    // The copy gets its name only when it is whole.
    let part = format!("{catalog_db}.part");
    let _ = std::fs::remove_file(&part);
    store
        .connection()
        .execute("VACUUM INTO ?1", [&part])
        .map_err(|err| failed(err.to_string()))?;
    let copy = Store::open(&part).map_err(failed)?;
    // Seats and invites belong to the host.
    copy.connection()
        .execute("DELETE FROM session_host", [])
        .map_err(|err| failed(err.to_string()))?;
    copy.close().map_err(|err| failed(err.1))?;
    std::fs::rename(&part, catalog_db).map_err(|err| failed(err.to_string()))
}

/// The folder whose scenarios and rulesets this table plays.
pub(crate) fn content_dir() -> PathBuf {
    let named = ["ENEDI_TABLE_CONTENT", "DM_CONTENT"]
        .iter()
        .find_map(|name| std::env::var(name).ok().filter(|path| !path.is_empty()));
    match (named, HOME.get()) {
        (Some(path), _) => PathBuf::from(path),
        (None, Some(home)) => home.content.clone(),
        (None, None) => engine_dir(),
    }
}

fn python_program() -> String {
    if let Ok(path) = std::env::var("DM_PYTHON") {
        if !path.is_empty() {
            return path;
        }
    }
    if let Some(home) = HOME.get() {
        return home.python.clone();
    }
    "python3".into()
}

pub(crate) fn engine_dir() -> PathBuf {
    if let Ok(path) = std::env::var("DM_ENGINE_DIR") {
        let path = PathBuf::from(path);
        if path.is_dir() {
            return path;
        }
    }
    if let Some(home) = HOME.get() {
        return home.engine.clone();
    }
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            for rel in ["engine", "../engine", "../../engine", "../../../engine"] {
                let candidate = dir.join(rel);
                if candidate.join("dmcore").is_dir() {
                    return candidate;
                }
            }
        }
    }
    PathBuf::from("engine")
}

fn python_path(engine: &Path) -> String {
    let engine = engine.to_string_lossy();
    match std::env::var("PYTHONPATH") {
        Ok(existing) if !existing.is_empty() => format!("{engine}:{existing}"),
        _ => engine.into_owned(),
    }
}
