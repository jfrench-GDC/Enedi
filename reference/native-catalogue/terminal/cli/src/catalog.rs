//! Catalog and builtin CLI play. The native CLI owns the session loop.
//! A Python worker decides catalog gameplay and does not listen for HTTP.

use std::io::{BufRead, BufReader, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

use serde_json::{json, Value};

use crate::args::Args;

pub fn run(
    args: &Args,
    input: &mut dyn BufRead,
    output: &mut dyn Write,
    error: &mut dyn Write,
) -> Result<i32, String> {
    if args.rust_import {
        return Err("catalog and builtin scenarios are not imported by this CLI".into());
    }
    let mut worker = Worker::start(args)?;
    if args.validate {
        writeln!(
            output,
            "Scenario {:?} is a catalog campaign. This CLI hosts it through the catalog worker.",
            args.scenario.display().to_string()
        )
        .map_err(|err| err.to_string())?;
        worker.shutdown();
        return Ok(0);
    }
    if args.print_state {
        let state = worker.call(json!({"op": "state", "gm": true, "role": "host"}))?;
        writeln!(
            output,
            "{}",
            serde_json::to_string_pretty(&state).map_err(|err| err.to_string())?
        )
        .map_err(|err| err.to_string())?;
        worker.shutdown();
        return Ok(0);
    }
    if args.demo {
        let glanced = worker.call(json!({
            "op": "play",
            "path": "/api/glance",
            "body": {},
            "gm": false,
            "role": "host",
        }))?;
        writeln!(output, "Catalog demo glanced the opening scene.")
            .map_err(|err| err.to_string())?;
        if glanced.get("ok") == Some(&Value::Bool(false)) {
            writeln!(
                error,
                "{}",
                glanced
                    .get("error")
                    .and_then(Value::as_str)
                    .unwrap_or("glance failed")
            )
            .map_err(|err| err.to_string())?;
        }
        let state = worker.call(json!({"op": "state", "gm": true, "role": "host"}))?;
        writeln!(
            output,
            "{}",
            serde_json::to_string_pretty(&state).map_err(|err| err.to_string())?
        )
        .map_err(|err| err.to_string())?;
        worker.shutdown();
        return Ok(0);
    }
    if !args.manual {
        worker.shutdown();
        return Err(
            "A human-led --manual game does not need a model. AI providers are not available in this CLI."
                .into(),
        );
    }
    writeln!(
        output,
        "Catalog table ready. Commands: look, glance, state, take ITEM, move PLACE, quit."
    )
    .map_err(|err| err.to_string())?;
    for line in input.lines() {
        let line = line.map_err(|err| err.to_string())?;
        let line = line.trim();
        if line.is_empty() {
            continue;
        }
        if line == "quit" || line == "exit" {
            break;
        }
        let reply = if line == "state" {
            worker.call(json!({"op": "state", "gm": true, "role": "host"}))?
        } else if line == "look" || line == "glance" {
            worker.call(json!({
                "op": "play",
                "path": if line == "look" { "/api/look" } else { "/api/glance" },
                "body": {},
                "role": "host",
            }))?
        } else if let Some(item) = line.strip_prefix("take ") {
            worker.call(json!({
                "op": "play",
                "path": "/api/take",
                "body": {"item": item.trim()},
                "role": "host",
            }))?
        } else if let Some(place) = line.strip_prefix("move ") {
            worker.call(json!({
                "op": "play",
                "path": "/api/move",
                "body": {"location": place.trim()},
                "role": "host",
            }))?
        } else {
            writeln!(error, "unknown catalog command {line:?}").map_err(|err| err.to_string())?;
            continue;
        };
        if reply.get("ok") == Some(&Value::Bool(false)) {
            writeln!(
                error,
                "{}",
                reply
                    .get("error")
                    .and_then(Value::as_str)
                    .unwrap_or("the action was refused")
            )
            .map_err(|err| err.to_string())?;
            continue;
        }
        writeln!(
            output,
            "{}",
            reply
                .get("location")
                .or_else(|| reply.pointer("/pc/location"))
                .and_then(Value::as_str)
                .unwrap_or("ok")
        )
        .map_err(|err| err.to_string())?;
    }
    worker.shutdown();
    Ok(0)
}

struct Worker {
    child: Child,
    stdin: ChildStdin,
    stdout: BufReader<ChildStdout>,
}

impl Worker {
    fn start(args: &Args) -> Result<Self, String> {
        let python = std::env::var("DM_PYTHON").unwrap_or_else(|_| "python3".into());
        let scenario = args
            .scenario
            .canonicalize()
            .unwrap_or_else(|_| args.scenario.clone());
        let engine = engine_root(&scenario);
        let mut command = Command::new(python);
        command
            .current_dir(&engine)
            .args([
                "-m",
                "dmcore.serve",
                "--worker",
                "--scenario",
                &scenario.to_string_lossy(),
                "--db",
                &args.db,
                "--campaign",
                args.campaign.as_deref().unwrap_or("cli"),
                "--provider",
                "scripted",
                "--manual",
                "--force",
            ])
            .env("PYTHONUNBUFFERED", "1")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped());
        if let Some(seed) = args.seed {
            command.arg("--seed").arg(seed.to_string());
        }
        let mut child = command
            .spawn()
            .map_err(|err| format!("could not start the catalog worker: {err}"))?;
        let stdin = child
            .stdin
            .take()
            .ok_or_else(|| "the catalog worker has no stdin".to_string())?;
        let stdout = child
            .stdout
            .take()
            .ok_or_else(|| "the catalog worker has no stdout".to_string())?;
        let mut stderr = child.stderr.take();
        let mut stdout = BufReader::new(stdout);
        let mut ready = String::new();
        let body = loop {
            ready.clear();
            stdout
                .read_line(&mut ready)
                .map_err(|err| format!("the catalog worker did not start: {err}"))?;
            if ready.trim().is_empty() {
                return Err(worker_start_error(&mut child, &mut stderr, ""));
            }
            if let Ok(body) = serde_json::from_str::<Value>(ready.trim()) {
                break body;
            }
        };
        if body.get("ok") != Some(&Value::Bool(true)) {
            return Err(worker_start_error(&mut child, &mut stderr, ready.trim()));
        }
        Ok(Self {
            child,
            stdin,
            stdout,
        })
    }

    fn call(&mut self, request: Value) -> Result<Value, String> {
        let line = serde_json::to_string(&request).map_err(|err| err.to_string())?;
        writeln!(self.stdin, "{line}").map_err(|err| err.to_string())?;
        self.stdin.flush().map_err(|err| err.to_string())?;
        let mut reply = String::new();
        self.stdout
            .read_line(&mut reply)
            .map_err(|err| err.to_string())?;
        serde_json::from_str(reply.trim()).map_err(|err| err.to_string())
    }

    fn shutdown(&mut self) {
        let _ = self.call(json!({"op": "shutdown"}));
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

fn worker_start_error(
    child: &mut Child,
    stderr: &mut Option<std::process::ChildStderr>,
    detail: &str,
) -> String {
    let _ = child.kill();
    let _ = child.wait();
    let mut err = String::new();
    if let Some(pipe) = stderr.as_mut() {
        let _ = pipe.read_to_string(&mut err);
    }
    let extra = [detail.trim(), err.trim()]
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join(": ");
    if extra.is_empty() {
        "the catalog worker did not start".into()
    } else {
        format!("the catalog worker did not start: {extra}")
    }
}

fn engine_root(scenario: &Path) -> PathBuf {
    scenario
        .parent()
        .and_then(Path::parent)
        .map(Path::to_path_buf)
        .unwrap_or_else(|| PathBuf::from("."))
}
