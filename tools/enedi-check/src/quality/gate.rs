//! The milestone gate, and the slices of it that CI jobs run.
//!
//! `cargo enedi gate` from the repository root. Each command is printed before
//! it runs, with the folder and the settings it runs with. The gate stops at the
//! first command that fails. The counts it prints are what the tool printed.
//! `--list` prints the commands and does not run them.
//!
//! Packaging, signing, Studio's browser build and installing dependencies stay in
//! the workflows. They are setup or publish steps, not this gate.

use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;

use super::python;
use crate::process::without_cargo_env;

/// What a table does with the rules, for a system that does not run the whole
/// suite. The test_m2_*.py files belong to it too.
const RULES: [&str; 3] = [
    "tests/test_table_authority.py",
    "tests/test_automation_modes.py",
    "tests/test_requirement_50_regression.py",
];

/// The Studio tests that write a book and play it at a table.
const STUDIO_BOOK: &str = "tests::play_rules::";

/// This file repeats tests that --core and --studio run. The acceptance register runs
/// it as evidence, so only the full gate has it here.
const STUDIO_REPEATS: &str = "tests/test_m5_requirements.py";

const USAGE: &str = "\
usage: cargo enedi gate [--all] [--core] [--engine [--part N/M]] [--rules] [--studio] [--studio-book] [--list]

  --all          the whole gate, which is also the default
  --core         cargo fmt --check, cargo test and clippy in core/
  --engine       cargo test in web/, then the engine tests
  --part N/M     with --engine: part N of M, for machines that share the suite
  --rules        the engine tests of what a table does with the rules (the Windows job)
  --studio       cargo test in studio/
  --studio-book  the Studio tests that write a book and play it (the Windows job)
  --list         print the commands and do not run them";

#[derive(Debug, Default, PartialEq, Eq)]
struct Options {
    core: bool,
    engine: bool,
    rules: bool,
    studio: bool,
    studio_book: bool,
    all: bool,
    list: bool,
    part: Option<String>,
}

fn options(args: &[String]) -> Result<Options, String> {
    let mut chosen = Options::default();
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        match arg.as_str() {
            "--all" => chosen.all = true,
            "--core" => chosen.core = true,
            "--engine" => chosen.engine = true,
            "--rules" => chosen.rules = true,
            "--studio" => chosen.studio = true,
            "--studio-book" => chosen.studio_book = true,
            "--list" => chosen.list = true,
            "--part" => {
                let part = rest.next().ok_or("--part needs N/M")?;
                let numbers = part
                    .split_once('/')
                    .and_then(|(n, m)| Some((n.parse::<u32>().ok()?, m.parse::<u32>().ok()?)));
                if !numbers.is_some_and(|(n, m)| n >= 1 && n <= m) {
                    return Err(format!("--part {part} is not a part such as 1/4"));
                }
                chosen.part = Some(part.clone());
            }
            other => return Err(format!("gate: unknown argument {other}\n{USAGE}")),
        }
    }
    let one = chosen.core || chosen.engine || chosen.rules || chosen.studio || chosen.studio_book;
    chosen.all |= !one;
    if chosen.part.is_some() && (!chosen.engine || chosen.all) {
        return Err("--part goes with --engine".to_string());
    }
    Ok(chosen)
}

/// One process.
#[derive(Debug, Clone)]
struct Step {
    argv: Vec<String>,
    /// Relative to the repository root. Empty is the root itself.
    folder: &'static str,
    settings: Vec<(&'static str, String)>,
}

fn step(argv: &[&str]) -> Step {
    Step {
        argv: argv.iter().map(|word| (*word).to_string()).collect(),
        folder: "",
        settings: Vec::new(),
    }
}

impl Step {
    fn line(&self) -> String {
        let mut line = "$ ".to_string();
        if !self.folder.is_empty() {
            line += &format!("(working-directory: {}) ", self.folder);
        }
        for (name, value) in &self.settings {
            line += &format!("{name}={} ", quoted(value));
        }
        let words: Vec<String> = self.argv.iter().map(|word| quoted(word)).collect();
        line + &words.join(" ")
    }
}

fn quoted(word: &str) -> String {
    let plain = |ch: char| ch.is_ascii_alphanumeric() || "@%+=:,./-_\\".contains(ch);
    if !word.is_empty() && word.chars().all(plain) {
        word.to_string()
    } else {
        format!("'{}'", word.replace('\'', "'\"'\"'"))
    }
}

struct Python {
    program: String,
    /// With pytest-xdist one worker runs for each processor. Without it the same
    /// tests run one after another.
    side_by_side: bool,
}

impl Python {
    fn find() -> Self {
        let program = python();
        let side_by_side = Command::new(&program)
            .args(["-c", "import xdist"])
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|status| status.success());
        Self {
            program,
            side_by_side,
        }
    }

    fn pytest(&self, spread: bool, args: &[&str]) -> Step {
        let mut words = vec![
            self.program.as_str(),
            "-u",
            "-m",
            "pytest",
            "-q",
            "-p",
            "no:cacheprovider",
        ];
        if spread && self.side_by_side {
            // An idle worker takes tests from a busy one.
            words.extend(["-n", "auto", "--dist", "worksteal"]);
        }
        words.extend(args);
        Step {
            folder: "engine",
            settings: vec![("PYTHONDONTWRITEBYTECODE", "1".to_string())],
            ..step(&words)
        }
    }
}

fn studio(python: &Python, only: Option<&str>) -> Step {
    let mut words = vec!["cargo", "test"];
    words.extend(only);
    Step {
        folder: "studio",
        // Studio's own lookup can select an unrelated installation of Python.
        settings: vec![
            ("RUNE_PERF_WARN", "0".to_string()),
            ("DM_PYTHON", python.program.clone()),
        ],
        ..step(&words)
    }
}

fn rules_files(root: &Path) -> Result<Vec<String>, String> {
    let folder = root.join("engine/tests");
    let entries = fs::read_dir(&folder).map_err(|err| format!("{}: {err}", folder.display()))?;
    let mut files: Vec<String> = entries
        .filter_map(|entry| entry.ok()?.file_name().into_string().ok())
        .filter(|name| name.starts_with("test_m2_") && name.ends_with(".py"))
        .map(|name| format!("tests/{name}"))
        .collect();
    files.sort();
    Ok(RULES.map(str::to_string).into_iter().chain(files).collect())
}

fn plan(root: &Path, chosen: &Options, python: &Python) -> Result<Vec<Step>, String> {
    let core = ["--locked", "--manifest-path", "core/Cargo.toml"];
    let cargo = |command: &'static str, more: &[&'static str]| {
        step(&[&["cargo", command], &core[..], more].concat())
    };
    let mut steps = Vec::new();
    if chosen.all || chosen.engine || chosen.rules || chosen.studio || chosen.studio_book {
        // The engine and Studio tests start these programs. Building them here keeps
        // the tests off a missing or an out-of-date one.
        steps.push(cargo(
            "build",
            &["--bin", "enedi_host", "--example", "test_table"],
        ));
    }
    if chosen.all || chosen.engine {
        // Only the engine suite is split. The website's tests run beside part 1.
        let part = chosen.part.as_deref();
        if part.is_none_or(|part| part.starts_with("1/")) {
            steps.push(step(&[
                "cargo",
                "test",
                "--locked",
                "--manifest-path",
                "web/Cargo.toml",
            ]));
        }
        let ignore = format!("--ignore={STUDIO_REPEATS}");
        let share = part.map(|part| format!("--part={part}"));
        let mut args = vec!["-rs", "--durations=15", ignore.as_str()];
        if let Some(share) = &share {
            args.extend([share.as_str(), "tests"]);
        }
        steps.push(python.pytest(true, &args));
    }
    if chosen.rules {
        let files = rules_files(root)?;
        let files: Vec<&str> = files.iter().map(String::as_str).collect();
        steps.push(python.pytest(true, &files));
    }
    if chosen.all || chosen.core {
        steps.push(step(&[
            "cargo",
            "fmt",
            "--manifest-path",
            "core/Cargo.toml",
            "--check",
        ]));
        steps.push(cargo("test", &[]));
        steps.push(cargo("clippy", &["--all-targets", "--", "-D", "warnings"]));
    }
    if chosen.all || chosen.studio {
        steps.push(studio(python, None));
    }
    if chosen.studio_book {
        steps.push(studio(python, Some(STUDIO_BOOK)));
    }
    if chosen.all {
        steps.push(python.pytest(false, &[STUDIO_REPEATS]));
    }
    Ok(steps)
}

/// A line with a tool's own counts: cargo's for each target, or pytest's last one.
fn is_summary(line: &str) -> bool {
    let counts = [" passed", " failed", " skipped", " error"];
    line.starts_with("test result:")
        || (line.contains(" in ")
            && line
                .trim_start_matches('=')
                .trim_start()
                .starts_with(|ch: char| ch.is_ascii_digit())
            && counts.iter().any(|word| line.contains(word)))
}

/// Print what the process prints, as it prints it, and keep the lines with counts.
fn echo(pipe: impl Read) -> Vec<String> {
    let mut pipe = BufReader::new(pipe);
    let mut kept = Vec::new();
    let mut line = Vec::new();
    while pipe.read_until(b'\n', &mut line).is_ok_and(|read| read > 0) {
        let text = String::from_utf8_lossy(&line);
        print!("{text}");
        if is_summary(text.trim()) {
            kept.push(text.trim().to_string());
        }
        line.clear();
    }
    kept
}

fn run(root: &Path, step: &Step) -> i32 {
    println!("{}", step.line());
    let folder: PathBuf = root.join(step.folder);
    let mut command = Command::new(&step.argv[0]);
    command
        .args(&step.argv[1..])
        .current_dir(folder)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    without_cargo_env(&mut command);
    command.envs(step.settings.iter().map(|(name, value)| (name, value)));
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(err) => {
            println!("{}: {err}", step.argv[0]);
            return 127;
        }
    };
    let errors = child.stderr.take();
    let errors = thread::spawn(move || errors.map(echo));
    let counts = child.stdout.take().map(echo).unwrap_or_default();
    let _ = errors.join();
    let code = child.wait().map_or(1, |status| status.code().unwrap_or(1));
    if counts.is_empty() {
        println!("counts: exit {code}, no pass/fail summary in the output");
    }
    for line in counts {
        println!("counts: {line}");
    }
    code
}

pub fn main(root: &Path, args: &[String]) -> Result<i32, String> {
    if args.iter().any(|arg| arg == "--help") {
        println!("{USAGE}");
        return Ok(0);
    }
    let chosen = options(args)?;
    if !root.join("core/Cargo.toml").is_file() {
        return Err(format!("{} has no core/Cargo.toml", root.display()));
    }
    let steps = plan(root, &chosen, &Python::find())?;
    if chosen.list {
        steps.iter().for_each(|step| println!("{}", step.line()));
        return Ok(0);
    }
    for step in &steps {
        let code = run(root, step);
        if code != 0 {
            println!("agent gate: failed (exit {code})");
            return Ok(code);
        }
    }
    println!("agent gate: passed");
    Ok(0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::quality::register::tests::repo;

    fn lines(args: &[&str]) -> Vec<String> {
        let args: Vec<String> = args.iter().map(|arg| (*arg).to_string()).collect();
        let python = Python {
            program: "python".to_string(),
            side_by_side: true,
        };
        let steps = plan(&repo(), &options(&args).unwrap(), &python).unwrap();
        steps.iter().map(Step::line).collect()
    }

    #[test]
    fn the_whole_gate_holds_every_slice() {
        let whole = lines(&[]);
        assert_eq!(whole, lines(&["--all", "--core"]));
        for slice in ["--core", "--engine", "--studio"] {
            for line in lines(&[slice]) {
                assert!(whole.contains(&line), "{line}");
            }
        }
        assert!(whole[0].contains("--bin enedi_host --example test_table"));
        assert!(whole.last().unwrap().ends_with(STUDIO_REPEATS));
        assert!(whole
            .iter()
            .any(|line| line.starts_with("$ (working-directory: studio) ")));
        assert!(whole.contains(
            &"$ cargo clippy --locked --manifest-path core/Cargo.toml --all-targets -- -D warnings"
                .to_string()
        ));
    }

    #[test]
    fn the_parts_of_the_engine_suite_run_the_website_once() {
        let first = lines(&["--engine", "--part", "1/4"]);
        let second = lines(&["--engine", "--part", "2/4"]);
        assert_eq!((first.len(), second.len()), (3, 2));
        assert!(second[1].ends_with("--part=2/4 tests"));
    }

    #[test]
    fn a_wrong_argument_is_refused() {
        for args in [
            &["--par"][..],
            &["--engine", "--part"],
            &["--engine", "--part", "5/4"],
            &["--part", "1/4"],
        ] {
            let args: Vec<String> = args.iter().map(|arg| (*arg).to_string()).collect();
            assert!(options(&args).is_err(), "{args:?}");
        }
    }

    #[test]
    fn a_step_reports_its_own_exit_and_a_missing_program_fails() {
        let cargo = |arg: &str| run(&repo(), &step(&["cargo", arg]));
        assert_eq!(cargo("--version"), 0);
        assert_ne!(cargo("no-such-command"), 0);
        assert_eq!(run(&repo(), &step(&["no-such-program"])), 127);
    }

    #[test]
    fn counts_come_from_the_summary_lines() {
        assert!(is_summary("test result: ok. 3 passed; 0 failed"));
        assert!(is_summary("663 passed, 1 skipped in 201.40s (0:03:21)"));
        assert!(is_summary("== 1 failed, 2 passed in 0.10s =="));
        assert!(!is_summary("test saves ... ok"));
        assert!(!is_summary("the write failed in the store"));
    }
}
