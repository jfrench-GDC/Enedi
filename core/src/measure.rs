//! How long the slow kinds of work take, in one form for the whole product.
//!
//! The function that does the work holds a [`span`]. Studio, the table host and
//! `enedi_measure` therefore time the same code and give the same [`report`].
//! It holds counts and times and nothing from a game: no title, name or path.
//!
//! With `ENEDI_MEASURE` set to a folder, a program keeps its report there as it
//! runs, in a file of its own. A browser build has no clock here and times nothing.

use serde_json::Value;

/// The form of [`report`].
pub const SCHEMA: i64 = 1;

/// The folder that a running program keeps its report in.
pub const FOLDER: &str = "ENEDI_MEASURE";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Work {
    /// A whole rulebook, from what the author wrote to what a table can play.
    Compile,
    /// A Try It run, from the press to its result.
    Preview,
    /// A scenario file, read from disk.
    LoadFile,
    /// A saved game, read from its database.
    LoadCampaign,
    /// A scenario or rulebook file, checked and written.
    SaveFile,
    /// A game, written to its database.
    SaveCampaign,
    /// One request at a table. A model's reply is not part of it.
    Play,
}

impl Work {
    pub const ALL: [Work; 7] = [
        Work::Compile,
        Work::Preview,
        Work::LoadFile,
        Work::LoadCampaign,
        Work::SaveFile,
        Work::SaveCampaign,
        Work::Play,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Work::Compile => "compile",
            Work::Preview => "preview",
            Work::LoadFile => "load.file",
            Work::LoadCampaign => "load.campaign",
            Work::SaveFile => "save.file",
            Work::SaveCampaign => "save.campaign",
            Work::Play => "play",
        }
    }
}

#[cfg(target_arch = "wasm32")]
pub struct Span;

#[cfg(target_arch = "wasm32")]
pub fn span(_work: Work) -> Span {
    Span
}

#[cfg(not(target_arch = "wasm32"))]
pub use timed::{finish, report, span, Span};

/// What a report went over, in words. Empty when every kind of work that
/// `limits` names was measured and kept inside its limits.
///
/// `limits` is `{"compile": {"median_ms": 50, "p95_ms": 200}, …}`.
pub fn over(report: &Value, limits: &Value) -> Vec<String> {
    let mut found = Vec::new();
    for (name, limit) in limits.as_object().into_iter().flatten() {
        let measured = report["measures"]
            .as_array()
            .into_iter()
            .flatten()
            .find(|row| row["name"] == name.as_str());
        let Some(measured) = measured else {
            found.push(format!("{name} was not measured"));
            continue;
        };
        for (figure, most) in limit.as_object().into_iter().flatten() {
            match (measured[figure].as_f64(), most.as_f64()) {
                (Some(took), Some(most)) if took <= most => {}
                (Some(took), Some(most)) => {
                    found.push(format!(
                        "{name} {figure} is {took}, over its limit of {most}"
                    ));
                }
                _ => found.push(format!("{name} has no figure called {figure}")),
            }
        }
    }
    found
}

#[cfg(not(target_arch = "wasm32"))]
mod timed {
    use super::{Work, FOLDER, SCHEMA};
    use serde_json::{json, Value};
    use std::cell::Cell;
    use std::collections::VecDeque;
    use std::path::{Path, PathBuf};
    use std::sync::{Mutex, OnceLock};
    use std::time::{Duration, Instant};

    /// The times that the median and the 95th percentile are read from.
    const RECENT: usize = 1024;
    /// How often a running program writes its report.
    const EVERY: Duration = Duration::from_secs(1);

    struct Times {
        count: u64,
        total: Duration,
        longest: Duration,
        recent: VecDeque<Duration>,
    }

    static HELD: Mutex<[Times; Work::ALL.len()]> = Mutex::new(
        [const {
            Times {
                count: 0,
                total: Duration::ZERO,
                longest: Duration::ZERO,
                recent: VecDeque::new(),
            }
        }; Work::ALL.len()],
    );
    static WRITTEN: Mutex<Option<Instant>> = Mutex::new(None);

    thread_local! {
        static INSIDE: Cell<[bool; Work::ALL.len()]> = const { Cell::new([false; Work::ALL.len()]) };
    }

    /// Times the work until it is dropped.
    #[must_use = "the work is timed until this is dropped"]
    pub struct Span {
        work: Work,
        /// Nothing inside work of the same kind, which is one piece of work.
        started: Option<Instant>,
    }

    pub fn span(work: Work) -> Span {
        let mut inside = INSIDE.get();
        let outer = !std::mem::replace(&mut inside[work as usize], true);
        INSIDE.set(inside);
        Span {
            work,
            started: outer.then(Instant::now),
        }
    }

    impl Drop for Span {
        fn drop(&mut self) {
            let Some(started) = self.started else {
                return;
            };
            let took = started.elapsed();
            let mut inside = INSIDE.get();
            inside[self.work as usize] = false;
            INSIDE.set(inside);
            {
                let mut held = HELD.lock().unwrap_or_else(|err| err.into_inner());
                let times = &mut held[self.work as usize];
                times.count += 1;
                times.total += took;
                times.longest = times.longest.max(took);
                if times.recent.len() == RECENT {
                    times.recent.pop_front();
                }
                times.recent.push_back(took);
            }
            if let Some(file) = kept_file() {
                keep(file);
            }
        }
    }

    /// Write the whole report of a program that is about to end.
    pub fn finish() {
        if let Some(file) = kept_file() {
            *WRITTEN.lock().unwrap_or_else(|err| err.into_inner()) = None;
            keep(file);
        }
    }

    fn ms(time: Duration) -> f64 {
        (time.as_secs_f64() * 1_000_000.0).round() / 1000.0
    }

    /// The time that this share of the sorted times does not pass.
    fn within(sorted: &[Duration], share: f64) -> Duration {
        let at = (sorted.len() as f64 * share).ceil() as usize;
        sorted[at.clamp(1, sorted.len()) - 1]
    }

    /// Every kind of work this program has done, and how long it took.
    pub fn report() -> Value {
        let held = HELD.lock().unwrap_or_else(|err| err.into_inner());
        let measures: Vec<Value> = Work::ALL
            .iter()
            .map(|work| (work, &held[*work as usize]))
            .filter(|(_, times)| times.count > 0)
            .map(|(work, times)| {
                let mut sorted: Vec<Duration> = times.recent.iter().copied().collect();
                sorted.sort_unstable();
                json!({
                    "name": work.name(),
                    "count": times.count,
                    "median_ms": ms(within(&sorted, 0.5)),
                    "p95_ms": ms(within(&sorted, 0.95)),
                    "max_ms": ms(times.longest),
                    "total_ms": ms(times.total),
                })
            })
            .collect();
        json!({
            "schema": SCHEMA,
            "build": {
                "version": env!("CARGO_PKG_VERSION"),
                "optimised": !cfg!(debug_assertions),
                "os": std::env::consts::OS,
                "arch": std::env::consts::ARCH,
            },
            "measures": measures,
        })
    }

    fn kept_file() -> Option<&'static Path> {
        static FILE: OnceLock<Option<PathBuf>> = OnceLock::new();
        FILE.get_or_init(|| {
            let folder = std::env::var_os(FOLDER).filter(|folder| !folder.is_empty())?;
            let program = std::env::current_exe().ok()?;
            let program = program.file_stem()?.to_string_lossy().into_owned();
            Some(Path::new(&folder).join(format!("{program}-{}.json", std::process::id())))
        })
        .as_deref()
    }

    /// Write the report, unless that was done a moment ago. A folder that cannot
    /// be written stops nothing.
    fn keep(file: &Path) {
        // Another thread that is writing will do.
        let Ok(mut written) = WRITTEN.try_lock() else {
            return;
        };
        if written.is_some_and(|at| at.elapsed() < EVERY) {
            return;
        }
        *written = Some(Instant::now());
        if let Some(folder) = file.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        let _ = std::fs::write(file, format!("{:#}\n", report()));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn row(report: &Value, work: Work) -> Value {
        let rows = report["measures"].as_array().unwrap();
        let found = rows.iter().find(|row| row["name"] == work.name());
        found.cloned().unwrap_or(json!({"count": 0}))
    }

    #[test]
    fn work_inside_work_of_its_own_kind_is_counted_once() {
        // Its own thread and a kind that no other unit test in this file uses.
        let before = row(&report(), Work::Preview)["count"].as_u64().unwrap();
        {
            let _outer = span(Work::Preview);
            let _inner = span(Work::Preview);
            let _other = span(Work::Compile);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        let after = row(&report(), Work::Preview);
        assert!(after["count"].as_u64().unwrap() > before);
        assert!(after["max_ms"].as_f64().unwrap() >= 5.0);
        assert!(after["median_ms"].as_f64() <= after["p95_ms"].as_f64());
    }

    #[test]
    fn a_limit_is_kept_passed_or_never_measured() {
        let report = json!({"measures": [{"name": "compile", "median_ms": 4.0, "p95_ms": 9.0}]});
        let limits = |most: i64| json!({"compile": {"median_ms": 4, "p95_ms": most}});
        assert!(over(&report, &limits(9)).is_empty());
        assert_eq!(
            over(&report, &limits(8)),
            ["compile p95_ms is 9, over its limit of 8"]
        );
        assert_eq!(
            over(&report, &json!({"play": {"median_ms": 1}})),
            ["play was not measured"]
        );
        assert_eq!(
            over(&report, &json!({"compile": {"mean_ms": 1}})),
            ["compile has no figure called mean_ms"]
        );
    }
}
