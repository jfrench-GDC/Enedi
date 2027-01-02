//! Logs a person can find, what is kept when Enedi stops by itself, and a report that
//! they choose to send.
//!
//! The log is `logs/enedi.log` beside the saves. It holds starts and stops, the errors
//! that Enedi showed, and what the table host complained of. Nothing leaves the computer
//! by itself: a report is shown in full first, and a person sends it from their browser.

use std::fmt::Write as _;
use std::fs;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, PoisonError};

use rune::{El, TextEdit, col, row, text};
use rune_kit::{Button, ButtonVariant, Checkbox, Kit, TextArea};

use crate::model::Studio;
use crate::shell;

const LOG: &str = "enedi.log";
const OLDER: &str = "enedi-older.log";
/// A log of this size becomes the older one, so the two never take more than twice this.
const FULL: u64 = 1024 * 1024;
/// A crash that nobody has been asked about yet.
const NEW: &str = ".new.txt";
const KEPT_CRASHES: usize = 5;
const LAST_LINES: usize = 60;
const ISSUES: &str = "https://github.com/jfrench-GDC/Enedi/issues/new";
/// Windows hands a browser no longer address than this. GitHub refuses one above 8 KB.
const ADDRESS: usize = if cfg!(windows) { 2000 } else { 6000 };

static FOLDER: OnceLock<PathBuf> = OnceLock::new();
static WRITING: Mutex<()> = Mutex::new(());

/// The open report.
pub struct Open {
    words: TextEdit,
    /// What was kept when Enedi last stopped by itself, if this is about that.
    crash: Option<String>,
    log: String,
    with_log: bool,
    said: String,
}

// ---- The log ----------------------------------------------------------------------

fn stamp() -> String {
    enedi_core::platform::social::unix_iso(crate::platform::now() as i64).replace(".000", "")
}

/// Which Enedi this is. The package says so in `build.json`; a checkout has none.
fn version() -> String {
    let build = fs::read_to_string(crate::hold::engine_root().join("build.json"))
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok());
    let from = build.map_or_else(
        || "from source".to_string(),
        |build| {
            let commit = build["commit"].as_str().unwrap_or_default();
            let short: String = commit.chars().take(8).collect();
            format!("build {}, commit {short}", build["build"])
        },
    );
    format!(
        "Enedi {}, {from}, {} {}",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        std::env::consts::ARCH
    )
}

/// The words without what would give a person or their table away: their home folder's
/// name, the key in an invite link, a model's key and an email address.
fn clean(words: &str) -> String {
    let mut words = words.to_string();
    for name in ["HOME", "USERPROFILE"] {
        if let Ok(home) = std::env::var(name) {
            if home.len() > 3 {
                words = words.replace(&home, "~");
            }
        }
    }
    words
        .split_inclusive(char::is_whitespace)
        .map(|word| {
            let bare = word.trim_end();
            let space = &word[bare.len()..];
            let inner = bare.trim_start_matches(|c: char| !c.is_alphanumeric());
            if let Some((page, _)) = bare.split_once('?').filter(|_| bare.contains("://")) {
                format!("{page}?[hidden]{space}")
            } else if inner.starts_with("sk-") || inner.starts_with("sk_") {
                format!("[key]{space}")
            } else if bare
                .split_once('@')
                .is_some_and(|(name, host)| !name.is_empty() && host.contains('.'))
            {
                format!("[email]{space}")
            } else {
                word.to_string()
            }
        })
        .collect()
}

fn write_in(folder: &Path, words: &str) -> std::io::Result<()> {
    let _one = WRITING.lock().unwrap_or_else(PoisonError::into_inner);
    fs::create_dir_all(folder)?;
    let file = folder.join(LOG);
    if fs::metadata(&file).is_ok_and(|held| held.len() > FULL) {
        fs::rename(&file, folder.join(OLDER))?;
    }
    let line = clean(words).trim().replace(['\n', '\r'], " / ");
    let mut log = fs::File::options().create(true).append(true).open(file)?;
    writeln!(log, "{} {line}", stamp())
}

/// Write a line in the log. Does nothing until [`start`] has opened it, so tests write none.
pub fn note(words: &str) {
    if let Some(folder) = FOLDER.get() {
        // A full disk must not stop a game.
        let _ = write_in(folder, words);
    }
}

fn is_trouble(status: &str) -> bool {
    let status = status.to_lowercase();
    let signs = ["could not", "cannot", "can't", "did not", "failed", "error"];
    signs.iter().any(|sign| status.contains(sign)) || status.contains("table stopped")
}

/// Keep the errors that Enedi shows, each once. Called on every frame.
pub fn watch(status: &str) {
    static LAST: Mutex<String> = Mutex::new(String::new());
    let mut last = LAST.lock().unwrap_or_else(PoisonError::into_inner);
    if *last != status {
        status.clone_into(&mut last);
        if is_trouble(status) {
            note(&format!("shown: {status}"));
        }
    }
}

fn last_lines(folder: &Path) -> String {
    let read = |name| fs::read(folder.join(name)).unwrap_or_default();
    let mut log = read(OLDER);
    log.extend(read(LOG));
    let log = String::from_utf8_lossy(&log);
    let lines: Vec<&str> = log.lines().collect();
    lines[lines.len().saturating_sub(LAST_LINES)..].join("\n")
}

// ---- When Enedi stops by itself ---------------------------------------------------

/// Open the log, and keep what went wrong if Enedi stops by itself.
pub fn start() {
    let folder = crate::hold::data_root().join("logs");
    if FOLDER.set(folder.clone()).is_err() {
        return;
    }
    note(&format!("started {}", version()));
    let before = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |why| {
        // Studio goes on when a background thread stops, so that is only a line.
        if std::thread::current().name() == Some("main") {
            let trace = std::backtrace::Backtrace::force_capture();
            let _ = keep_crash(&folder, &format!("{why}\n\n{trace}"));
        }
        note(&format!("stopped by a fault: {why}"));
        before(why);
    }));
}

pub fn finish() {
    note("closed");
}

/// The crashes that were kept, oldest first. Their names start with the time.
fn crashes(folder: &Path) -> Vec<PathBuf> {
    let mut found: Vec<PathBuf> = fs::read_dir(folder)
        .into_iter()
        .flatten()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            name.starts_with("crash-") && name.ends_with(".txt")
        })
        .collect();
    found.sort();
    found
}

fn keep_crash(folder: &Path, why: &str) -> std::io::Result<()> {
    fs::create_dir_all(folder)?;
    let time = stamp().replace([':', '-'], "");
    let words = format!("{}\n{}\n\n{}\n", version(), stamp(), clean(why));
    fs::write(folder.join(format!("crash-{time}{NEW}")), words)?;
    let kept = crashes(folder);
    for old in &kept[..kept.len().saturating_sub(KEPT_CRASHES)] {
        fs::remove_file(old)?;
    }
    Ok(())
}

/// The newest crash that nobody was asked about. Asking once is enough, so all of them
/// count as asked about afterwards. The files stay.
fn take_crash(folder: &Path) -> Option<String> {
    let mut newest = None;
    for path in crashes(folder) {
        let name = path.file_name()?.to_string_lossy().into_owned();
        if let Some(time) = name.strip_suffix(NEW) {
            newest = fs::read_to_string(&path).ok();
            let _ = fs::rename(&path, folder.join(format!("{time}.txt")));
        }
    }
    newest
}

// ---- The report -------------------------------------------------------------------

impl Open {
    fn about(folder: &Path, crash: Option<String>) -> Self {
        Self {
            words: TextEdit::new(""),
            crash,
            log: last_lines(folder),
            with_log: true,
            said: String::new(),
        }
    }

    /// Everything but the person's own words.
    fn facts(&self) -> String {
        let mut facts = version();
        if let Some(crash) = &self.crash {
            let _ = write!(facts, "\n\nEnedi stopped by itself:\n{}", crash.trim());
        }
        if self.with_log && !self.log.is_empty() {
            let _ = write!(facts, "\n\nThe last lines of the log:\n{}", self.log);
        }
        facts
    }

    fn report(&self) -> String {
        let words = self.words.text.trim();
        if words.is_empty() {
            self.facts()
        } else {
            format!("{words}\n\n{}", self.facts())
        }
    }

    /// GitHub's page for a new report, filled in with as much as an address can hold.
    fn address(&self) -> String {
        let words = self.words.text.trim();
        let first = words.lines().next().unwrap_or_default();
        let title: String = match (first.is_empty(), &self.crash) {
            (false, _) => first.chars().take(80).collect(),
            (true, Some(_)) => "Enedi stopped by itself".into(),
            (true, None) => "A problem in Enedi".into(),
        };
        let start = format!("{ISSUES}?title={}&body=", escaped(&title));
        let mut body = String::new();
        for letter in self.report().chars() {
            let next = escaped(letter.encode_utf8(&mut [0; 4]));
            if start.len() + body.len() + next.len() > ADDRESS {
                break;
            }
            body.push_str(&next);
        }
        start + &body
    }
}

fn escaped(words: &str) -> String {
    let mut out = String::new();
    for byte in words.bytes() {
        if byte.is_ascii_alphanumeric() || b"-._~".contains(&byte) {
            out.push(byte as char);
        } else {
            let _ = write!(out, "%{byte:02X}");
        }
    }
    out
}

fn show_folder(folder: &Path) -> Result<(), String> {
    let program = if cfg!(target_os = "macos") {
        "open"
    } else if cfg!(windows) {
        "explorer"
    } else {
        "xdg-open"
    };
    let shown = folder.display();
    fs::create_dir_all(folder).map_err(|err| format!("Could not make {shown}: {err}"))?;
    if cfg!(test) {
        return Ok(());
    }
    std::process::Command::new(program)
        .arg(folder)
        .spawn()
        .map(|_| ())
        .map_err(|err| format!("Could not open {shown}: {err}"))
}

fn logs() -> PathBuf {
    let folder = FOLDER.get().cloned();
    folder.unwrap_or_else(|| crate::hold::data_root().join("logs"))
}

impl Studio {
    /// Ask about the last crash, once, when Enedi opens again.
    pub fn ask_about_crash(&mut self) {
        if let Some(folder) = FOLDER.get() {
            self.ask_about_crash_in(folder);
        }
    }

    fn ask_about_crash_in(&mut self, folder: &Path) {
        if let Some(crash) = take_crash(folder) {
            self.problem = Some(Open::about(folder, Some(crash)));
        }
    }

    pub fn report_problem(&mut self) {
        self.problem = Some(Open::about(&logs(), None));
    }

    fn open_logs(&mut self) {
        if let Err(why) = show_folder(&logs()) {
            self.status = why;
        }
    }

    fn post_problem(&mut self, tx: &mut rune::Tx) {
        let Some(open) = self.problem.as_mut() else {
            return;
        };
        // An address holds only part of a long report, so all of it is at hand to paste.
        tx.copy(open.report());
        open.said = match crate::platform::open_link(&open.address()) {
            Ok(()) => "Your browser has the report. Nothing is sent until you press Create there. \
                       The whole report is copied too, in case some of it did not fit."
                .into(),
            Err(why) => format!("{why} The report is copied, so you can paste it yourself."),
        };
    }

    fn copy_report(&mut self, tx: &mut rune::Tx) {
        if let Some(open) = self.problem.as_mut() {
            tx.copy(open.report());
            open.said = "The report is copied.".into();
        }
    }
}

/// The words on the Account page.
pub fn section(k: &Kit) -> El {
    col()
        .w_full()
        .min_w(0.0)
        .gap(10.0)
        .child(shell::kicker(k, "Help"))
        .child(shell::prose(
            k,
            "Enedi keeps a log on this computer. It is never sent by itself.",
        ))
        .child(
            row()
                .gap(8.0)
                .child(
                    Button::new("Report a problem")
                        .variant(ButtonVariant::Outline)
                        .on_press(|s: &mut Studio| s.report_problem())
                        .build(k)
                        .key("report-problem"),
                )
                .child(
                    Button::new("Show the logs")
                        .variant(ButtonVariant::Ghost)
                        .on_press(|s: &mut Studio| s.open_logs())
                        .build(k)
                        .key("show-logs"),
                ),
        )
}

pub fn panel(s: &Studio, window: (f32, f32)) -> Option<El> {
    let open = s.problem.as_ref()?;
    let k = &shell::paper_kit();
    let (title, says) = if open.crash.is_some() {
        (
            "Enedi stopped by itself",
            "That was a fault in Enedi. Your saved games are kept, but edits you had not saved may be \
             gone. A report helps us mend it.",
        )
    } else {
        (
            "Report a problem",
            "Say what you did and what went wrong. The rest helps us find the cause.",
        )
    };
    let body = col()
        .w_full()
        .min_w(0.0)
        .gap(14.0)
        .child(shell::prose(k, says))
        .child(
            TextArea::new(&open.words)
                .label("What happened")
                .placeholder("What you did, and what went wrong")
                .width(None)
                .rows(4)
                .on_edit(|s: &mut Studio| {
                    &mut s.problem.as_mut().expect("the report is open").words
                })
                .build(k)
                .key("problem-words"),
        )
        .child(
            Checkbox::new(open.with_log)
                .label("Include the last lines of the log")
                .on_toggle(|s: &mut Studio| {
                    if let Some(open) = s.problem.as_mut() {
                        open.with_log = !open.with_log;
                    }
                })
                .build(k)
                .key("problem-log"),
        )
        .child(shell::kicker(k, "Sent with your words"))
        .child(
            text(open.facts())
                .font(k.ty.small)
                .color(shell::quiet(k))
                .wrap()
                .w_full()
                .min_w(0.0)
                .key("problem-facts"),
        );
    let said = if open.said.is_empty() {
        "Reports are public on GitHub, and sending one needs a free GitHub account."
    } else {
        &open.said
    };
    let footer = col()
        .w_full()
        .gap(12.0)
        .child(shell::prose(k, said).key("problem-said"))
        .child(
            row()
                .w_full()
                .justify_end()
                .gap(8.0)
                .child(
                    Button::new(if open.crash.is_some() {
                        "Don't send"
                    } else {
                        "Close"
                    })
                    .variant(ButtonVariant::Ghost)
                    .on_press(|s: &mut Studio| s.problem = None)
                    .build(k)
                    .key("problem-close"),
                )
                .child(
                    Button::new("Copy the report")
                        .variant(ButtonVariant::Outline)
                        .on_press_tx(|s: &mut Studio, tx| s.copy_report(tx))
                        .build(k)
                        .key("problem-copy"),
                )
                .child(
                    Button::new("Open it on GitHub")
                        .variant(ButtonVariant::Submit)
                        .on_press_tx(|s: &mut Studio, tx| s.post_problem(tx))
                        .build(k)
                        .key("problem-send"),
                ),
        );
    Some(shell::dialog(
        "problem",
        title,
        window,
        body,
        footer,
        |s: &mut Studio| s.problem = None,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::native_table::tests::temp_root;
    use rune::Runtime;

    const SIZE: (f32, f32) = (1280.0, 900.0);

    fn opened(studio: Studio) -> Runtime<Studio> {
        let mut rt = Runtime::new(studio, crate::view, SIZE, rune::Env::default());
        frames(&mut rt);
        rt
    }

    fn frames(rt: &mut Runtime<Studio>) {
        for _ in 0..30 {
            rt.frame(1.0 / 60.0);
        }
    }

    fn press(rt: &mut Runtime<Studio>, key: &str) {
        let (x, y) = rt.find(key).unwrap_or_else(|| panic!("missing {key}"));
        assert!(x < SIZE.0 && y < SIZE.1, "{key} is off the window");
        rt.pointer_down(x, y);
        rt.pointer_up(x, y);
        frames(rt);
    }

    #[test]
    fn the_log_keeps_one_line_for_each_event_and_never_grows_past_two_files() {
        let folder = temp_root("problem-log");
        write_in(&folder, "table: first\nsecond").unwrap();
        let log = fs::read_to_string(folder.join(LOG)).unwrap();
        assert!(log.ends_with("Z table: first / second\n"), "{log}");
        fs::write(folder.join(LOG), vec![b'a'; FULL as usize + 1]).unwrap();
        write_in(&folder, "after").unwrap();
        assert_eq!(fs::metadata(folder.join(OLDER)).unwrap().len(), FULL + 1);
        assert_eq!(last_lines(&folder).lines().count(), 1);
        for n in 0..LAST_LINES + 5 {
            write_in(&folder, &format!("line {n}")).unwrap();
        }
        let last = last_lines(&folder);
        assert_eq!(last.lines().count(), LAST_LINES);
        assert!(
            last.ends_with("line 64") && !last.contains("line 4\n"),
            "{last}"
        );
        let _ = fs::remove_dir_all(&folder);
    }

    #[test]
    fn what_gives_a_person_away_is_left_out() {
        let home = std::env::var("HOME").or_else(|_| std::env::var("USERPROFILE"));
        let words = format!(
            "Could not open {}/a b.yaml, asked http://10.0.0.2:81/join?k=abc by ada@example.com \
             with \"sk-12345\" at 9",
            home.unwrap()
        );
        assert_eq!(
            clean(&words),
            "Could not open ~/a b.yaml, asked http://10.0.0.2:81/join?[hidden] by [email] \
             with [key] at 9"
        );
        assert!(is_trouble("Could not open it.") && !is_trouble("Saved."));
    }

    #[test]
    fn a_crash_is_asked_about_once_and_only_the_newest_are_kept() {
        let folder = temp_root("problem-crash");
        fs::create_dir_all(&folder).unwrap();
        for n in 0..7 {
            let name = format!("crash-2020010{n}T000000Z{NEW}");
            fs::write(folder.join(name), "an older one").unwrap();
        }
        keep_crash(&folder, "panicked at the lantern").unwrap();
        assert_eq!(crashes(&folder).len(), KEPT_CRASHES);
        let mut studio = Studio::sample();
        studio.ask_about_crash_in(&folder);
        let open = studio.problem.as_ref().unwrap();
        assert!(open.report().contains("panicked at the lantern"));
        studio.problem = None;
        studio.ask_about_crash_in(&folder);
        assert!(studio.problem.is_none(), "it asked twice");
        assert_eq!(crashes(&folder).len(), KEPT_CRASHES, "the files are gone");
        let _ = fs::remove_dir_all(&folder);
    }

    #[test]
    fn a_report_fits_an_address_and_starts_with_the_persons_words() {
        let mut open = Open::about(Path::new("/nowhere"), None);
        open.words = TextEdit::new("The dock & the lamp\nIt went dark.");
        open.log = "é ".repeat(9000);
        let address = open.address();
        assert!(address.len() <= ADDRESS);
        let start = format!("{ISSUES}?title=The%20dock%20%26%20the%20lamp&body=The%20dock");
        assert!(address.starts_with(&start), "{address}");
        assert!(crate::platform::open_link(&address).is_ok());
        open.with_log = false;
        assert!(!open.report().contains('é'));
        assert!(open.report().contains("Enedi "));
    }

    #[test]
    fn a_person_writes_a_report_reads_it_and_closes_it() {
        let mut studio = Studio::sample();
        studio.show_account();
        let mut rt = opened(studio);
        // The section is the last one on the page.
        rt.set_wheel_glide(false);
        rt.wheel(600.0, 600.0, -4000.0);
        frames(&mut rt);
        press(&mut rt, "report-problem");
        press(&mut rt, "problem-words");
        for letter in "The lamp went out".chars() {
            rt.key(rune::KeyEvent {
                key: rune::Key::Text(letter.to_string()),
                mods: rune::Mods::default(),
            });
        }
        frames(&mut rt);
        let open = rt.state.problem.as_ref().unwrap();
        assert!(open.report().starts_with("The lamp went out"));
        press(&mut rt, "problem-log");
        assert!(!rt.state.problem.as_ref().unwrap().with_log);
        press(&mut rt, "problem-send");
        let said = rt.state.problem.as_ref().unwrap().said.clone();
        assert!(said.starts_with("Your browser has the report."), "{said}");
        press(&mut rt, "problem-close");
        assert!(rt.state.problem.is_none());
    }

    /// `cargo test shoot_problem -- --ignored` writes the pictures to /tmp/shots.
    #[test]
    #[ignore]
    fn shoot_problem() {
        use rune::render::{Gpu, OFFSCREEN_FORMAT, Offscreen, Renderer};
        let gpu = Gpu::headless();
        let (w, h) = (SIZE.0 as u32, SIZE.1 as u32);
        let mut renderer = Renderer::new(&gpu.device, OFFSCREEN_FORMAT);
        let target = Offscreen::new(&gpu.device, w, h);
        fs::create_dir_all("/tmp/shots").unwrap();
        let mut studio = Studio::sample();
        studio.show_account();
        let mut rt = opened(studio);
        for font in [
            &include_bytes!("../assets/fonts/IMFeENrm28P.ttf")[..],
            include_bytes!("../assets/fonts/IMFeENsc28P.ttf"),
            include_bytes!("../assets/fonts/Alegreya-Regular.ttf"),
            include_bytes!("../assets/fonts/Alegreya-Medium.ttf"),
        ] {
            rt.add_font(font.to_vec());
        }
        rt.set_font_families("Alegreya", "ui-monospace");
        let mut shoot = |rt: &mut Runtime<Studio>, name: &str| {
            rt.invalidate();
            frames(rt);
            renderer.render_runtime_to_offscreen(&gpu.device, &gpu.queue, &target, rt);
            let path = format!("/tmp/shots/problem-{name}.png");
            rune::render::write_png(Path::new(&path), w, h, &target.read(&gpu.device)).unwrap();
        };
        rt.set_wheel_glide(false);
        rt.wheel(600.0, 600.0, -4000.0);
        shoot(&mut rt, "account");
        rt.state.report_problem();
        shoot(&mut rt, "report");
        let crash = format!(
            "{}\n\npanicked at studio/src/desk.rs:10:5:\nno lamp",
            version()
        );
        let mut open = Open::about(Path::new("/nowhere"), Some(crash));
        open.log = "2027-01-02T03:04:05Z started Enedi\n".repeat(LAST_LINES);
        rt.state.problem = Some(open);
        shoot(&mut rt, "crash");
    }
}
