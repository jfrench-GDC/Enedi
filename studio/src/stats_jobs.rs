//! Background process transport for Studio Stats. Dashboard, list, versions,
//! and dossier read the campaign file in process. Replay and batch still start
//! the remaining playtest runner. The query subprocess stays warm; at most one
//! read is running and one (the latest) can be queued.

use rune::Waker;
use serde_json::Value;
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{Arc, Mutex, mpsc};
use std::thread;

pub type Result = std::result::Result<Value, String>;

fn command() -> Command {
    let engine_dir = crate::hold::engine_root();
    let mut command = crate::hold::python_command();
    command
        .args(["-u", "-m", "dmcore.playtest_stats", "--db"])
        .arg(crate::hold::data_root().join("studio.sqlite"))
        .arg("--root")
        .arg(crate::hold::scenarios_dir())
        .env("PYTHONPATH", &engine_dir)
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .current_dir(engine_dir);
    command
}

fn native_query(args: &[String]) -> Option<Result> {
    let db = crate::hold::data_root().join("studio.sqlite");
    match enedi_core::stats::query(
        db.to_str().unwrap_or(""),
        crate::hold::scenarios_dir().to_str().unwrap_or(""),
        args,
    ) {
        Ok(Some(value)) => Some(Ok(value)),
        Ok(None) => None,
        Err(error) => Some(Err(error)),
    }
}

fn run_once(args: &[String]) -> Result {
    if let Some(result) = native_query(args) {
        return result;
    }
    let output = command()
        .args(args)
        .output()
        .map_err(|err| format!("Could not start Stats: {err}"))?;
    if !output.status.success() {
        let error = String::from_utf8_lossy(&output.stderr);
        return Err(if error.trim().is_empty() {
            format!("Stats exited with {}.", output.status)
        } else {
            error.trim().to_owned()
        });
    }
    serde_json::from_slice(&output.stdout).map_err(|err| format!("Invalid Stats response: {err}"))
}

pub fn start_job(
    args: Vec<String>,
    wake: Option<Waker>,
) -> std::io::Result<mpsc::Receiver<Result>> {
    let (send, receive) = mpsc::channel();
    thread::Builder::new()
        .name("stats-job".into())
        .spawn(move || {
            let _ = send.send(run_once(&args));
            if let Some(wake) = wake {
                wake();
            }
        })?;
    Ok(receive)
}

struct QueryProcess {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
}

impl QueryProcess {
    fn start() -> std::io::Result<Self> {
        let mut child = command()
            .arg("--worker")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit())
            .spawn()?;
        Ok(Self {
            input: child.stdin.take().expect("piped stdin"),
            output: BufReader::new(child.stdout.take().expect("piped stdout")),
            child,
        })
    }

    fn query(&mut self, args: &[String]) -> std::io::Result<Result> {
        serde_json::to_writer(&mut self.input, args)?;
        self.input.write_all(b"\n")?;
        self.input.flush()?;
        let mut line = String::new();
        if self.output.read_line(&mut line)? == 0 {
            return Err(std::io::ErrorKind::UnexpectedEof.into());
        }
        let mut reply: Value = serde_json::from_str(&line)?;
        Ok(match reply.get("ok").and_then(Value::as_bool) {
            Some(true) => reply
                .get_mut("value")
                .map(Value::take)
                .ok_or("Missing Stats result.".into()),
            Some(false) => Err(reply["error"]
                .as_str()
                .unwrap_or("Stats query failed.")
                .into()),
            None => Err("Invalid Stats worker response.".into()),
        })
    }
}

impl Drop for QueryProcess {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

type Request = (u64, Vec<String>);
pub struct Reader {
    // The mutex guards only the request slot, never a subprocess call.
    pending: Arc<Mutex<Option<Request>>>,
    notify: mpsc::SyncSender<()>,
    pub replies: mpsc::Receiver<(u64, Result)>,
}

impl Reader {
    pub fn start(wake: Option<Waker>) -> std::io::Result<Self> {
        let mut process = None;
        Self::start_with(wake, move |args| {
            if let Some(result) = native_query(args) {
                return result;
            }
            let response = (|| {
                if process.is_none() {
                    process = Some(QueryProcess::start()?);
                }
                process.as_mut().unwrap().query(args)
            })();
            match response {
                Ok(result) => result,
                Err(err) => {
                    process = None;
                    Err(format!(
                        "Stats worker connection failed: {err}. Try Refresh."
                    ))
                }
            }
        })
    }

    fn start_with(
        wake: Option<Waker>,
        mut query: impl FnMut(&[String]) -> Result + Send + 'static,
    ) -> std::io::Result<Self> {
        let pending = Arc::new(Mutex::new(None::<Request>));
        let slot = Arc::clone(&pending);
        let (notify, requests) = mpsc::sync_channel(1);
        let (send, replies) = mpsc::channel();
        thread::Builder::new()
            .name("stats-reader".into())
            .spawn(move || {
                while requests.recv().is_ok() {
                    let Some((id, args)) = slot.lock().unwrap().take() else {
                        continue;
                    };
                    if send.send((id, query(&args))).is_err() {
                        break;
                    }
                    if let Some(wake) = &wake {
                        wake();
                    }
                }
            })?;
        Ok(Self {
            pending,
            notify,
            replies,
        })
    }

    pub fn submit(&self, id: u64, args: Vec<String>) -> std::result::Result<(), String> {
        *self.pending.lock().unwrap() = Some((id, args));
        match self.notify.try_send(()) {
            Ok(()) | Err(mpsc::TrySendError::Full(())) => Ok(()),
            Err(mpsc::TrySendError::Disconnected(())) => Err("Stats worker stopped.".into()),
        }
    }

    pub fn cancel_pending(&self) {
        *self.pending.lock().unwrap() = None;
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        self.cancel_pending();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    #[test]
    fn stats_reader_coalesces_new_requests_without_waiting_for_the_inflight_query() {
        let timeout = Duration::from_secs(3);
        let (ready, started) = mpsc::channel();
        let (resume, paused) = mpsc::channel();
        let worker = Reader::start_with(None, move |args| {
            ready.send(args[0].clone()).unwrap();
            if args[0] == "first" {
                paused.recv_timeout(timeout).unwrap();
            }
            Ok(Value::String(args[0].clone()))
        })
        .unwrap();
        worker.submit(1, vec!["first".into()]).unwrap();
        assert_eq!(started.recv_timeout(timeout).unwrap(), "first");
        worker.submit(2, vec!["superseded".into()]).unwrap();
        worker.submit(3, vec!["latest".into()]).unwrap();
        resume.send(()).unwrap();
        assert_eq!(started.recv_timeout(timeout).unwrap(), "latest");
        assert_eq!(worker.replies.recv_timeout(timeout).unwrap().0, 1);
        let (id, value) = worker.replies.recv_timeout(timeout).unwrap();
        assert_eq!(id, 3);
        assert_eq!(value.unwrap(), "latest");
    }
}
