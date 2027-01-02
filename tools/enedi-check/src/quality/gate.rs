//! The milestone gate, and the slices of it that CI jobs run.
//!
//! `cargo enedi gate` from the repository root. Each command is printed before
//! it runs, with the folder and the settings it runs with. The gate stops at the
//! first command that fails. The counts it prints are what the tool printed.
//! `--list` prints the commands and does not run them.
//!
//! Packaging, signing, Studio's browser build and installing dependencies stay in
//! the workflows. They are setup or publish steps, not this gate.

use std::io::{BufRead, BufReader, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;

use crate::process::without_cargo_env;

/// The tables that people play, in core/tests/play. `cargo test` in core leaves them out.
const TABLES: [&str; 2] = ["--test", "play"];

/// The files there that start the table program or play whole shipped games. A system
/// that does not run the whole suite runs the others: what a table does with the rules.
const NOT_RULES: [&str; 11] = [
    "gm_hand::",
    "gm_screen::",
    "nothing_left_over::",
    "older_rulebooks",
    "rebuilt_",
    "shipped_",
    "table_cli::",
    "table_desk::",
    "table_seats::",
    "table_studio::",
    "teams_and_roles::",
];

/// The Studio tests that write a book and play it at a table.
const STUDIO_BOOK: &str = "tests::play_rules::";

/// These repeat tests that --core and --studio run. The acceptance register runs them
/// as evidence, so only the full gate has them here.
const PROOFS: [&str; 4] = ["--test", "proofs", "--", "--test-threads=1"];

const USAGE: &str = "\
usage: cargo enedi gate [--all] [--core] [--engine] [--rules] [--studio] [--studio-book] [--list]

  --all          the whole gate, which is also the default
  --core         cargo fmt --check, cargo test and clippy in core/
  --engine       cargo test in web/, then the tables that people play
  --rules        the tests of what a table does with the rules (the Windows job)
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
}

fn options(args: &[String]) -> Result<Options, String> {
    let mut chosen = Options::default();
    for arg in args {
        match arg.as_str() {
            "--all" => chosen.all = true,
            "--core" => chosen.core = true,
            "--engine" => chosen.engine = true,
            "--rules" => chosen.rules = true,
            "--studio" => chosen.studio = true,
            "--studio-book" => chosen.studio_book = true,
            "--list" => chosen.list = true,
            other => return Err(format!("gate: unknown argument {other}\n{USAGE}")),
        }
    }
    let one = chosen.core || chosen.engine || chosen.rules || chosen.studio || chosen.studio_book;
    chosen.all |= !one;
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

fn studio(only: Option<&str>) -> Step {
    let mut words = vec!["cargo", "test"];
    words.extend(only);
    Step {
        folder: "studio",
        settings: vec![("RUNE_PERF_WARN", "0".to_string())],
        ..step(&words)
    }
}

fn plan(chosen: &Options) -> Vec<Step> {
    let core = ["--locked", "--manifest-path", "core/Cargo.toml"];
    let cargo = |command: &'static str, more: &[&'static str]| {
        step(&[&["cargo", command], &core[..], more].concat())
    };
    let mut steps = Vec::new();
    if chosen.all || chosen.engine {
        steps.push(step(&[
            "cargo",
            "test",
            "--locked",
            "--manifest-path",
            "web/Cargo.toml",
        ]));
        steps.push(cargo("test", &TABLES));
    }
    if chosen.rules {
        let mut words = [&TABLES[..], &["--"]].concat();
        words.extend(NOT_RULES.iter().flat_map(|file| ["--skip", *file]));
        steps.push(cargo("test", &words));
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
        // An ordinary run leaves these two files of tests out. Named beside --all-targets
        // they are left out too, without a word, so they have a run of their own.
        let named = ["--test", "play", "--test", "proofs"];
        steps.push(cargo(
            "clippy",
            &[&named[..], &["--", "-D", "warnings"]].concat(),
        ));
    }
    if chosen.all || chosen.studio || chosen.studio_book {
        // Studio's tests start this program. Building it here keeps them off a missing
        // or an out-of-date one.
        steps.push(cargo("build", &["--bin", "enedi_host"]));
    }
    if chosen.all || chosen.studio {
        steps.push(studio(None));
    }
    if chosen.studio_book {
        steps.push(studio(Some(STUDIO_BOOK)));
    }
    if chosen.all {
        steps.push(cargo("test", &PROOFS));
    }
    steps
}

/// A line with cargo's own counts, one for each test target.
fn is_summary(line: &str) -> bool {
    line.starts_with("test result:")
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
    let steps = plan(&chosen);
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
        let steps = plan(&options(&args).unwrap());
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
        assert!(whole.iter().any(|line| line.ends_with("--test play")));
        assert!(whole.last().unwrap().contains("--test proofs"));
        assert!(whole
            .iter()
            .any(|line| line.starts_with("$ (working-directory: studio) ")));
        for targets in ["--all-targets", "--test play --test proofs"] {
            let clippy = format!(
                "$ cargo clippy --locked --manifest-path core/Cargo.toml {targets} -- -D warnings"
            );
            assert!(whole.contains(&clippy), "{clippy}");
        }
    }

    /// A file that starts the table program and is not left out would run on Windows,
    /// and a name here that no file has would leave nothing out.
    #[test]
    fn the_rules_slice_leaves_out_the_files_that_start_the_table_program() {
        let folder = repo().join("core/tests/play");
        let mut unused = NOT_RULES.to_vec();
        for file in std::fs::read_dir(folder).unwrap() {
            let path = file.unwrap().path();
            let name = path.file_stem().unwrap().to_string_lossy().into_owned();
            let left_out = |start: &&str| format!("{name}::").starts_with(*start);
            unused.retain(|start| !left_out(start));
            let Ok(text) = std::fs::read_to_string(&path) else {
                continue;
            };
            if text.contains("use crate::program::") && text.contains("#[test]") {
                assert!(NOT_RULES.iter().any(left_out), "{name}");
            }
        }
        assert_eq!(unused, Vec::<&str>::new());
        let rules = lines(&["--rules"]);
        assert_eq!(rules.len(), 1);
        assert!(
            rules[0].contains("--test play -- --skip gm_hand::"),
            "{rules:?}"
        );
    }

    #[test]
    fn a_wrong_argument_is_refused() {
        for args in [&["--par"][..], &["--engine", "--part", "1/4"]] {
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
        assert!(!is_summary("test saves ... ok"));
        assert!(!is_summary("the write failed in the store"));
    }
}
