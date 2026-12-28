//! Catalogue builtins stay in Python. The native host owns HTTP and asks this
//! worker to apply glance, take, strike, and the other catalogue desk actions.

use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::Mutex;

use serde_json::{json, Value};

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
    ) -> Result<Self, String> {
        let python = python_program();
        let engine = engine_dir();
        let catalog_db = catalog_database(database);
        if let Some(parent) = Path::new(&catalog_db).parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        let mut command = Command::new(&python);
        command
            .arg("-m")
            .arg("dmcore.serve")
            .arg("--catalog-worker")
            .arg("--scenario")
            .arg(scenario)
            .arg("--db")
            .arg(&catalog_db)
            .arg("--campaign")
            .arg(campaign_id)
            .current_dir(&engine)
            .env("PYTHONPATH", python_path(&engine))
            .env("PYTHONUTF8", "1")
            .env("PYTHONIOENCODING", "utf-8")
            .env("PYTHONUNBUFFERED", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit());
        // A campaign on an earlier package version plays that version's files.
        // The desk goes on serving the library in DM_CONTENT.
        if let Ok(content) = std::env::var("ENEDI_TABLE_CONTENT") {
            command.env("DM_CONTENT", content);
        }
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
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(2);
        loop {
            match self.child.try_wait() {
                Ok(Some(_)) => return,
                Ok(None) if std::time::Instant::now() < deadline => {
                    std::thread::sleep(std::time::Duration::from_millis(20));
                }
                _ => break,
            }
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

pub(crate) fn catalog_database(database: &str) -> String {
    format!("{database}.catalog.sqlite")
}

fn python_program() -> String {
    if let Ok(path) = std::env::var("DM_PYTHON") {
        if !path.is_empty() {
            return path;
        }
    }
    "python3".into()
}

fn engine_dir() -> PathBuf {
    if let Ok(path) = std::env::var("DM_ENGINE_DIR") {
        let path = PathBuf::from(path);
        if path.is_dir() {
            return path;
        }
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
