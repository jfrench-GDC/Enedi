//! Background jobs for Studio Stats. Dashboard, list, versions, dossier,
//! replay, and batch read or write the campaign file in process.

use rune::Waker;
use serde_json::Value;
use std::sync::{Arc, Mutex, mpsc};
use std::thread;

pub type Result = std::result::Result<Value, String>;

fn native_query(args: &[String]) -> Result {
    #[cfg(target_arch = "wasm32")]
    {
        let _ = args;
        Err("Stats reads the native campaign file.".into())
    }
    #[cfg(not(target_arch = "wasm32"))]
    {
        enedi_core::catalog_worker::set_home(|| enedi_core::catalog_worker::Home {
            python: crate::native_table::worker_python(),
            engine: crate::hold::engine_root(),
            content: crate::hold::content_root(),
        });
        let db = crate::hold::data_root().join("studio.sqlite");
        match enedi_core::stats::query(
            db.to_str().unwrap_or(""),
            crate::hold::scenarios_dir().to_str().unwrap_or(""),
            args,
        ) {
            Ok(Some(value)) => Ok(value),
            Ok(None) => Err("Stats does not know that command.".into()),
            Err(error) => Err(error),
        }
    }
}

fn run_once(args: &[String]) -> Result {
    native_query(args)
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

type Request = (u64, Vec<String>);
pub struct Reader {
    // The mutex guards only the request slot, never a subprocess call.
    pending: Arc<Mutex<Option<Request>>>,
    notify: mpsc::SyncSender<()>,
    pub replies: mpsc::Receiver<(u64, Result)>,
}

impl Reader {
    pub fn start(wake: Option<Waker>) -> std::io::Result<Self> {
        Self::start_with(wake, native_query)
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
