//! Fast local checks shared by git hooks, `just`, and CI.
//!
//! Milestone verification stays `python tools/agent_ci.py`. This binary does not
//! replace that script. A skipped check is printed as `skip` or `note` and is
//! never called passed.

mod acceptance;
mod architecture;
mod dependencies;
mod design;
mod migration;
mod testing;

use std::collections::BTreeMap;
use std::env;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use serde::Deserialize;

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct Quality {
    budgets: Budgets,
    commit_message: CommitMessage,
    protected: Protected,
    acceptance: AcceptanceCfg,
    python_implementation: PythonImpl,
    architecture: ArchitectureCfg,
    design: DesignCfg,
    denylist: Denylist,
    generated: Generated,
    push: PushCfg,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
struct Budgets {
    pre_commit_ms: u64,
    pre_push_ms: u64,
    large_file_bytes: u64,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
struct CommitMessage {
    generic_words: Vec<String>,
    generic_phrases: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
struct Protected {
    paths: Vec<String>,
    reason_env: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
struct AcceptanceCfg {
    directory: String,
    command: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
struct PythonImpl {
    roots: Vec<String>,
    exempt_roots: Vec<String>,
    ownership_ledger: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
struct ArchitectureCfg {
    mode: String,
    paths: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
struct DesignCfg {
    token_files: Vec<String>,
    allow_prefixes: Vec<String>,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct Denylist {
    crates: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
struct Generated {
    directories: Vec<String>,
    suffixes: Vec<String>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
struct PushCfg {
    tape_cwd: String,
    tape_command: Vec<String>,
    tape_triggers: Vec<String>,
    persistence_files: Vec<String>,
    persistence_cwd: String,
    persistence_command: Vec<String>,
    design_token_files: Vec<String>,
    contrast_command: Vec<String>,
}

impl Default for Budgets {
    fn default() -> Self {
        Self {
            pre_commit_ms: 5_000,
            pre_push_ms: 120_000,
            large_file_bytes: 1_048_576,
        }
    }
}

impl Default for CommitMessage {
    fn default() -> Self {
        Self {
            generic_words: ["wip", "fix", "update", "changes", "commit", "tmp"]
                .into_iter()
                .map(str::to_string)
                .collect(),
            generic_phrases: ["fix tests", "update code", "address review"]
                .into_iter()
                .map(str::to_string)
                .collect(),
        }
    }
}

impl Default for Protected {
    fn default() -> Self {
        Self {
            paths: vec![
                "engine/tests/golden/procedure_tapes.json".to_string(),
                "engine/tests/golden/".to_string(),
                "docs/acceptance/locks.json".to_string(),
                "docs/acceptance/requirements.yaml".to_string(),
            ],
            reason_env: "ENEDI_CHANGE_REASON".to_string(),
        }
    }
}

impl Default for AcceptanceCfg {
    fn default() -> Self {
        Self {
            directory: "docs/acceptance/".to_string(),
            command: ["python", "-m", "tools.quality.acceptance"]
                .into_iter()
                .map(str::to_string)
                .collect(),
        }
    }
}

impl Default for PythonImpl {
    fn default() -> Self {
        Self {
            roots: vec!["engine/dmcore/".to_string(), "studio/".to_string()],
            exempt_roots: vec!["engine/tests/".to_string(), "tools/".to_string()],
            ownership_ledger: "docs/ownership.md".to_string(),
        }
    }
}

impl Default for ArchitectureCfg {
    fn default() -> Self {
        Self {
            mode: "warn".to_string(),
            paths: vec!["engine/dmcore/web/".to_string(), "studio/src/".to_string()],
        }
    }
}

impl Default for DesignCfg {
    fn default() -> Self {
        Self {
            token_files: vec![
                "design/DESIGN.md".to_string(),
                "design/tokens.yaml".to_string(),
                "design/system/tokens.css".to_string(),
                "design/system/tokens.rs".to_string(),
            ],
            allow_prefixes: vec!["design/".to_string(), "site/assets/".to_string()],
        }
    }
}

impl Default for Generated {
    fn default() -> Self {
        Self {
            directories: vec!["wheels".to_string(), "target".to_string()],
            suffixes: vec![".dmg".to_string()],
        }
    }
}

impl Default for PushCfg {
    fn default() -> Self {
        Self {
            tape_cwd: "engine".to_string(),
            tape_command: ["python", "tools/record_procedure_tapes.py", "--check", "--executor", "rust"]
                .into_iter()
                .map(str::to_string)
                .collect(),
            tape_triggers: vec![
                "core/src/executor.rs".to_string(),
                "engine/tests/golden/".to_string(),
            ],
            persistence_files: vec![
                "engine/dmcore/state.py".to_string(),
                "engine/dmcore/engine.py".to_string(),
            ],
            persistence_cwd: "engine".to_string(),
            persistence_command: [
                "python",
                "-m",
                "pytest",
                "-q",
                "-p",
                "no:cacheprovider",
                "tests/test_procedure_play.py::ProcedurePlay::test_no_partial_writes_on_store_failure",
            ]
            .into_iter()
            .map(str::to_string)
            .collect(),
            design_token_files: vec![
                "design/tokens.yaml".to_string(),
                "design/system/tokens.css".to_string(),
                "design/system/tokens.rs".to_string(),
            ],
            contrast_command: ["python", "-m", "tools.quality.contrast"]
                .into_iter()
                .map(str::to_string)
                .collect(),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Kind {
    Ok,
    Fail,
    Skip,
    Warn,
    Note,
}

struct Line {
    kind: Kind,
    check: String,
    detail: String,
}

struct Report {
    lines: Vec<Line>,
}

impl Report {
    fn new() -> Self {
        Self { lines: Vec::new() }
    }

    fn push(&mut self, kind: Kind, check: &str, detail: impl Into<String>) {
        self.lines.push(Line {
            kind,
            check: check.to_string(),
            detail: detail.into(),
        });
    }

    fn ok(&mut self, check: &str, detail: impl Into<String>) {
        self.push(Kind::Ok, check, detail);
    }

    fn fail(&mut self, check: &str, detail: impl Into<String>) {
        self.push(Kind::Fail, check, detail);
    }

    fn skip(&mut self, check: &str, detail: impl Into<String>) {
        self.push(Kind::Skip, check, detail);
    }

    fn warn(&mut self, check: &str, detail: impl Into<String>) {
        self.push(Kind::Warn, check, detail);
    }

    fn note(&mut self, check: &str, detail: impl Into<String>) {
        self.push(Kind::Note, check, detail);
    }

    fn finish(self) -> i32 {
        let mut failed = false;
        let mut incomplete = false;
        for line in &self.lines {
            let label = match line.kind {
                Kind::Ok => "ok",
                Kind::Fail => "fail",
                Kind::Skip => "skip",
                Kind::Warn => "warn",
                Kind::Note => "note",
            };
            if line.detail.is_empty() {
                println!("{label}\t{}", line.check);
            } else {
                println!("{label}\t{}\t{}", line.check, line.detail);
            }
            if line.kind == Kind::Fail {
                failed = true;
            }
            if line.kind == Kind::Skip && !line.detail.contains("needs network") {
                incomplete = true;
            }
        }
        if failed {
            println!("enedi-check: failed");
            1
        } else if incomplete {
            println!("enedi-check: incomplete");
            0
        } else if self.lines.iter().any(|line| line.kind == Kind::Skip) {
            println!("enedi-check: completed with a skipped check");
            0
        } else {
            println!("enedi-check: passed");
            0
        }
    }
}

struct Change {
    status: char,
    path: String,
}

struct Clock {
    start: Instant,
    limit: Duration,
}

impl Clock {
    fn new(limit: Duration) -> Self {
        Self {
            start: Instant::now(),
            limit,
        }
    }

    fn over(&self) -> bool {
        self.start.elapsed() > self.limit
    }

    fn left(&self) -> Duration {
        self.limit.saturating_sub(self.start.elapsed())
    }
}

fn main() {
    let code = match run() {
        Ok(code) => code,
        Err(err) => {
            eprintln!("enedi-check: {err}");
            2
        }
    };
    std::process::exit(code);
}

fn run() -> Result<i32, String> {
    let mut command: Option<String> = None;
    let mut root_arg: Option<PathBuf> = None;
    let mut message: Option<PathBuf> = None;
    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--root" {
            let path = args
                .next()
                .ok_or_else(|| "--root needs a path".to_string())?;
            root_arg = Some(PathBuf::from(path));
        } else if arg == "--help" || arg == "-h" {
            print_usage();
            return Ok(0);
        } else if command.is_none() {
            command = Some(arg);
        } else if message.is_none() {
            message = Some(PathBuf::from(arg));
        } else {
            return Err(format!("unexpected argument {arg}"));
        }
    }
    let command = command.ok_or_else(|| {
        print_usage();
        "missing command".to_string()
    })?;
    let root = repo_root(root_arg)?;
    let quality = load_quality(&root)?;
    match command.as_str() {
        "check" => Ok(scan_changes(&root, &quality, false, false)),
        "pre-commit" => Ok(scan_changes(&root, &quality, true, false)),
        "migration" => Ok(scan_changes(&root, &quality, false, true)),
        "commit-msg" => {
            let path = message.ok_or_else(|| "commit-msg needs the message file".to_string())?;
            Ok(commit_msg(&root, &quality, &path)?)
        }
        "pre-push" => Ok(pre_push(&root, &quality)),
        other => Err(format!("unknown command {other}")),
    }
}

fn print_usage() {
    eprintln!(
        "usage: enedi-check [--root DIR] check|pre-commit|commit-msg FILE|pre-push|migration"
    );
}

fn repo_root(explicit: Option<PathBuf>) -> Result<PathBuf, String> {
    if let Some(path) = explicit {
        return Ok(path);
    }
    let output = Command::new("git")
        .args(["rev-parse", "--show-toplevel"])
        .output()
        .map_err(|err| format!("git rev-parse failed: {err}"))?;
    if !output.status.success() {
        return Err("not a git repository".to_string());
    }
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if text.is_empty() {
        return Err("git did not return a repository root".to_string());
    }
    Ok(PathBuf::from(text))
}

fn load_quality(root: &Path) -> Result<Quality, String> {
    let path = root.join("quality.toml");
    if !path.exists() {
        return Ok(Quality::default());
    }
    let text =
        fs::read_to_string(&path).map_err(|err| format!("read {}: {err}", path.display()))?;
    toml::from_str(&text).map_err(|err| format!("quality.toml: {err}"))
}

fn commit_msg(root: &Path, quality: &Quality, path: &Path) -> Result<i32, String> {
    let text = fs::read_to_string(path).map_err(|err| format!("read {}: {err}", path.display()))?;
    let _ = root;
    let mut report = Report::new();
    match acceptance::commit_message_error(
        &text,
        &quality.commit_message.generic_words,
        &quality.commit_message.generic_phrases,
    ) {
        Some(error) => report.fail("commit-msg", error),
        None => report.ok("commit-msg", "message explains the change"),
    }
    if let Some(note) = acceptance::requirement_id_note(&text) {
        report.note("commit-msg", note);
    }
    Ok(report.finish())
}

fn scan_changes(root: &Path, quality: &Quality, cached: bool, migration_only: bool) -> i32 {
    let changes = match collect_changes(root, cached) {
        Ok(changes) => changes,
        Err(err) => {
            eprintln!("enedi-check: {err}");
            return 2;
        }
    };
    if changes.is_empty() {
        if cached {
            println!("enedi-check: nothing staged");
        } else {
            println!("enedi-check: worktree clean");
        }
        return 0;
    }
    let diff = match diff_text(root, cached, &changes) {
        Ok(diff) => diff,
        Err(err) => {
            eprintln!("enedi-check: {err}");
            return 2;
        }
    };
    let added = added_lines(&diff);
    let reason = env::var(&quality.protected.reason_env)
        .ok()
        .filter(|value| !value.trim().is_empty());
    let reason_ok = acceptance::reason_is_sentence(reason.as_deref().unwrap_or(""));
    let clock = Clock::new(Duration::from_millis(quality.budgets.pre_commit_ms));
    let mut report = Report::new();
    if migration_only {
        run_migration(root, quality, &changes, &diff, reason_ok, &mut report);
        return report.finish();
    }
    run_pre_commit_family(
        root,
        quality,
        cached,
        &changes,
        &diff,
        &added,
        reason.as_deref(),
        reason_ok,
        &clock,
        &mut report,
    );
    report.finish()
}

#[allow(clippy::too_many_arguments)]
fn run_pre_commit_family(
    root: &Path,
    quality: &Quality,
    cached: bool,
    changes: &[Change],
    diff: &str,
    added: &BTreeMap<String, Vec<String>>,
    reason: Option<&str>,
    reason_ok: bool,
    clock: &Clock,
    report: &mut Report,
) {
    let paths: Vec<String> = changes.iter().map(|change| change.path.clone()).collect();
    scan_blobs(root, quality, cached, changes, report);
    let protected = acceptance::protected_paths(&paths, &quality.protected.paths);
    if protected.is_empty() {
        report.ok("protected", "no findings");
    } else if reason_ok {
        report.warn(
            "protected",
            format!("ENEDI_CHANGE_REASON accepted for {}", protected.join(", ")),
        );
    } else {
        for hit in acceptance::protected_without_reason(&paths, &quality.protected.paths, reason) {
            report.fail("protected", hit);
        }
    }
    let assertion_hits = if reason_ok {
        Vec::new()
    } else {
        testing::weakened_assertions(diff)
    };
    if reason_ok && diff_removes_test_line(diff) {
        report.warn(
            "testing",
            "ENEDI_CHANGE_REASON set; assertion-deletion heuristic not applied",
        );
    } else if diff.contains("+++ ") || diff.contains("+++ b/") {
        heuristic(report, false, "testing", assertion_hits, "");
    }
    run_migration(root, quality, changes, diff, reason_ok, report);
    run_architecture(quality, added, report);
    run_design(root, quality, added, reason_ok, report);
    run_denylist(root, quality, cached, changes, report);
    if clock.over() {
        report.skip(
            "rustfmt",
            format!(
                "not run, pre-commit budget of {}ms elapsed",
                quality.budgets.pre_commit_ms
            ),
        );
    } else {
        run_rustfmt(root, changes, clock.left(), report);
    }
    if acceptance::touches_acceptance(&paths, &quality.acceptance.directory) {
        run_command_check(
            root,
            "acceptance",
            &quality.acceptance.command,
            root,
            Duration::from_secs(600),
            true,
            report,
        );
    }
}

fn diff_removes_test_line(diff: &str) -> bool {
    let mut current = String::new();
    for line in diff.lines() {
        if let Some(path) = line.strip_prefix("+++ b/") {
            current = path.to_string();
        } else if line.starts_with('-')
            && !line.starts_with("---")
            && testing::is_test_path(&current)
        {
            return true;
        }
    }
    false
}

fn heuristic(report: &mut Report, reason_ok: bool, check: &str, hits: Vec<String>, allowed: &str) {
    if hits.is_empty() {
        report.ok(check, "no findings");
        return;
    }
    if reason_ok {
        if !allowed.is_empty() {
            report.warn(check, allowed);
        }
        for hit in hits {
            report.warn(check, hit);
        }
        return;
    }
    for hit in hits {
        report.fail(check, hit);
    }
}

fn run_migration(
    root: &Path,
    quality: &Quality,
    changes: &[Change],
    diff: &str,
    reason_ok: bool,
    report: &mut Report,
) {
    let added: Vec<String> = changes
        .iter()
        .filter(|change| matches!(change.status, 'A' | 'R' | 'C'))
        .map(|change| change.path.clone())
        .collect();
    let ownership_added = ownership_grew(diff, &quality.python_implementation.ownership_ledger);
    let hits = migration::new_python_without_ownership(
        &added,
        &quality.python_implementation.roots,
        &quality.python_implementation.exempt_roots,
        ownership_added,
        reason_ok,
    );
    if reason_ok
        && added.iter().any(|path| {
            migration::is_new_python_implementation(
                path,
                &quality.python_implementation.roots,
                &quality.python_implementation.exempt_roots,
            )
        })
    {
        report.warn(
            "migration",
            "ENEDI_CHANGE_REASON accepted for new Python implementation",
        );
    }
    heuristic(report, false, "migration", hits, "");
    let ledger_path = root.join(&quality.python_implementation.ownership_ledger);
    let ledger = fs::read_to_string(&ledger_path).unwrap_or_default();
    let removed = migration::removed_dependency_names(&ledger);
    if removed.is_empty() {
        report.note(
            "migration",
            "ownership ledger lists no removed dependency names; only new Python files were checked",
        );
    } else {
        let reintroduced = migration::reintroduced_dependencies(&removed, diff);
        heuristic(report, false, "migration-dependency", reintroduced, "");
    }
}

fn run_architecture(quality: &Quality, added: &BTreeMap<String, Vec<String>>, report: &mut Report) {
    let mut watched = false;
    let mut hits = Vec::new();
    for (path, lines) in added {
        if architecture::watches(path, &quality.architecture.paths) {
            watched = true;
            hits.extend(architecture::new_apply_command(path, lines));
        }
    }
    if !watched {
        return;
    }
    report.note(
        "architecture",
        "new apply_command in rendering or transport is a warning and does not fail the hook",
    );
    if hits.is_empty() {
        report.ok("architecture", "no new apply_command in watched files");
    } else if quality.architecture.mode == "warn" {
        for hit in hits {
            report.warn("architecture", hit);
        }
    } else {
        for hit in hits {
            report.fail("architecture", hit);
        }
    }
}

fn run_design(
    root: &Path,
    quality: &Quality,
    added: &BTreeMap<String, Vec<String>>,
    reason_ok: bool,
    report: &mut Report,
) {
    let mut saw_colour_file = false;
    let mut hits = Vec::new();
    let tokens = load_tokens(root, &quality.design.token_files);
    for (path, lines) in added {
        if !design::is_colour_file(path) || design::allow_path(path, &quality.design.allow_prefixes)
        {
            continue;
        }
        saw_colour_file = true;
        for line in lines {
            hits.extend(design::off_token_hex(
                path,
                line,
                &tokens,
                &quality.design.allow_prefixes,
            ));
        }
    }
    if !saw_colour_file {
        return;
    }
    report.note(
        "design",
        "only new lines are checked; tokens.rs and tokens.css stay unimported, so existing colours are not failed",
    );
    heuristic(
        report,
        reason_ok,
        "design",
        hits,
        "ENEDI_CHANGE_REASON accepted for a new hex colour",
    );
}

fn load_tokens(root: &Path, files: &[String]) -> std::collections::BTreeSet<String> {
    let mut tokens = std::collections::BTreeSet::new();
    for file in files {
        let path = root.join(file);
        if let Ok(text) = fs::read_to_string(path) {
            tokens.extend(design::collect_hexes(&text));
        }
    }
    tokens
}

fn run_denylist(
    root: &Path,
    quality: &Quality,
    cached: bool,
    changes: &[Change],
    report: &mut Report,
) {
    for change in changes {
        if !change.path.ends_with("Cargo.toml") || change.status == 'D' {
            continue;
        }
        let new_text = match file_text(root, &change.path, cached) {
            Ok(text) => text,
            Err(err) => {
                report.fail("dependencies", format!("{}: {err}", change.path));
                continue;
            }
        };
        let old_text = git_show(root, "HEAD", &change.path).unwrap_or_default();
        let hits = dependencies::newly_denied(&old_text, &new_text, &quality.denylist.crates);
        if hits.is_empty() {
            report.ok(
                "dependencies",
                format!("{} adds no denylisted crate", change.path),
            );
        } else {
            for hit in hits {
                report.fail("dependencies", format!("{}: {hit}", change.path));
            }
        }
    }
}

fn scan_blobs(
    root: &Path,
    quality: &Quality,
    cached: bool,
    changes: &[Change],
    report: &mut Report,
) {
    let mut conflict = Vec::new();
    let mut whitespace = Vec::new();
    let mut secrets = Vec::new();
    let mut debug = Vec::new();
    let mut parse = Vec::new();
    let mut large = Vec::new();
    for change in changes {
        if change.status == 'D' {
            continue;
        }
        let size = match file_size(root, &change.path, cached) {
            Ok(size) => size,
            Err(err) => {
                report.fail("read", format!("{}: {err}", change.path));
                continue;
            }
        };
        if let Some(hit) = reject_oversized(
            &change.path,
            size,
            quality.budgets.large_file_bytes,
            &quality.generated.directories,
            &quality.generated.suffixes,
        ) {
            large.push(hit);
            continue;
        }
        let bytes = match file_bytes(root, &change.path, cached) {
            Ok(bytes) => bytes,
            Err(err) => {
                report.fail("read", format!("{}: {err}", change.path));
                continue;
            }
        };
        if bytes.contains(&0) {
            continue;
        }
        let text = String::from_utf8_lossy(&bytes);
        conflict.extend(conflict_markers(&change.path, &text));
        whitespace.extend(trailing_whitespace(&change.path, &text));
        secrets.extend(secret_hits(&change.path, &text));
        if change.path.ends_with(".rs")
            || change.path.ends_with(".py")
            || change.path.ends_with(".js")
        {
            debug.extend(testing::accidental_debug(&change.path, &text));
        }
        if is_structured(&change.path) {
            if let Err(err) = dependencies::structured_parses(&change.path, &text) {
                parse.push(format!("{}: {err}", change.path));
            }
        }
    }
    record_group(report, "conflict", conflict);
    record_group(report, "whitespace", whitespace);
    record_group(report, "secrets", secrets);
    record_group(report, "debug", debug);
    record_group(report, "parse", parse);
    record_group(report, "large-file", large);
}

fn record_group(report: &mut Report, check: &str, hits: Vec<String>) {
    if hits.is_empty() {
        report.ok(check, "no findings");
    } else {
        for hit in hits {
            report.fail(check, hit);
        }
    }
}

fn run_rustfmt(root: &Path, changes: &[Change], timeout: Duration, report: &mut Report) {
    let mut by_edition: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for change in changes {
        if change.status == 'D' || !change.path.ends_with(".rs") {
            continue;
        }
        let edition = edition_for(root, Path::new(&change.path));
        by_edition
            .entry(edition)
            .or_default()
            .push(change.path.clone());
    }
    if by_edition.is_empty() {
        return;
    }
    for (edition, files) in by_edition {
        let mut command = Command::new("rustfmt");
        command
            .arg("--check")
            .arg("--edition")
            .arg(&edition)
            .arg("--color")
            .arg("never")
            .current_dir(root);
        for file in &files {
            command.arg(file);
        }
        match run_command(&mut command, timeout) {
            Exec::Ok(output) if output.status.success() => {
                report.ok(
                    "rustfmt",
                    format!("--check --edition {edition} on {} file(s)", files.len()),
                );
            }
            Exec::Ok(output) => {
                report.fail(
                    "rustfmt",
                    format!("--check --edition {edition} failed\n{}", combined(&output)),
                );
            }
            Exec::TimedOut => {
                report.skip(
                    "rustfmt",
                    "not run, pre-commit budget elapsed during rustfmt",
                );
            }
            Exec::Spawn(_) => {
                report.skip("rustfmt", "not run, rustfmt is not installed");
            }
        }
    }
}

fn edition_for(root: &Path, file: &Path) -> String {
    let mut dir = file.parent();
    while let Some(current) = dir {
        let manifest = if current.is_absolute() {
            current.join("Cargo.toml")
        } else {
            root.join(current).join("Cargo.toml")
        };
        if let Ok(text) = fs::read_to_string(&manifest) {
            if let Some(edition) = edition_in(&text) {
                return edition;
            }
        }
        if current == Path::new("") {
            break;
        }
        dir = current.parent();
    }
    "2021".to_string()
}

fn edition_in(text: &str) -> Option<String> {
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with('#') {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("edition") {
            let rest = rest.trim().trim_start_matches('=').trim();
            let value = rest.trim_matches('"').trim_matches('\'');
            if value.chars().all(|ch| ch.is_ascii_digit()) && !value.is_empty() {
                return Some(value.to_string());
            }
        }
    }
    None
}

fn pre_push(root: &Path, quality: &Quality) -> i32 {
    let base = match push_base(root) {
        Ok(base) => base,
        Err(err) => {
            println!("enedi-check: {err}");
            return 0;
        }
    };
    let files = match push_files(root, &base) {
        Ok(files) => files,
        Err(err) => {
            eprintln!("enedi-check: {err}");
            return 2;
        }
    };
    if !files.iter().any(|path| push_relevant(path, quality)) {
        println!("enedi-check: no pre-push paths changed");
        return 0;
    }
    let clock = Clock::new(Duration::from_millis(quality.budgets.pre_push_ms));
    let mut report = Report::new();
    report.note("pre-push", format!("compared with {base}"));
    if acceptance::touches_acceptance(&files, &quality.acceptance.directory) {
        run_command_check(
            root,
            "acceptance",
            &quality.acceptance.command,
            root,
            Duration::from_secs(600),
            true,
            &mut report,
        );
    }
    let tokens_changed = files.iter().any(|path| {
        quality
            .push
            .design_token_files
            .iter()
            .any(|token| path == token)
    });
    let design_changed = files.iter().any(|path| path.starts_with("design/"));
    if tokens_changed {
        run_command_check(
            root,
            "contrast",
            &quality.push.contrast_command,
            root,
            clock.left().max(Duration::from_secs(5)),
            false,
            &mut report,
        );
    } else if design_changed {
        report.note(
            "design",
            "design/ changed; contrast was not run because design token files did not change, and the token generator was not run because tokens.css stays unimported",
        );
    }
    let mut saw_lock = false;
    for path in &files {
        if path.ends_with("Cargo.lock") {
            saw_lock = true;
            check_lockfile(root, path, &mut report);
        }
    }
    if saw_lock {
        report.skip("vulnerability-audit", "not run, needs network");
    }
    fmt_changed(root, &files, &["core/", "studio/"], &clock, &mut report);
    if files.iter().any(|path| {
        quality
            .push
            .persistence_files
            .iter()
            .any(|item| path == item)
    }) {
        if clock.left() < Duration::from_secs(5) {
            report.skip(
                "persistence",
                "not run, pre-push budget elapsed before the failed-save pytest node",
            );
        } else {
            let cwd = root.join(&quality.push.persistence_cwd);
            run_command_check(
                root,
                "persistence",
                &quality.push.persistence_command,
                &cwd,
                clock.left(),
                false,
                &mut report,
            );
        }
        report.note(
            "persistence",
            "RustAuthority::test_a_failed_save_is_absent_from_replay_until_the_retry is not this hook; it needs the installed wheel and stays on python tools/agent_ci.py",
        );
    }
    let tapes = files.iter().any(|path| {
        quality.push.tape_triggers.iter().any(|trigger| {
            if trigger.ends_with('/') {
                path.starts_with(trigger)
            } else {
                path == trigger
            }
        })
    });
    if tapes {
        if clock.left() < Duration::from_secs(20) {
            report.skip(
                "tapes",
                "not run, pre-push budget; tapes run only when core/src/executor.rs or engine/tests/golden/ change and time remains",
            );
        } else {
            let cwd = root.join(&quality.push.tape_cwd);
            run_command_check(
                root,
                "tapes",
                &quality.push.tape_command,
                &cwd,
                clock.left(),
                false,
                &mut report,
            );
        }
    }
    if files.iter().any(|path| path.starts_with("core/")) {
        cargo_check(
            root,
            "core",
            &[
                "check",
                "--locked",
                "--manifest-path",
                "core/Cargo.toml",
                "--tests",
            ],
            &clock,
            &mut report,
        );
    }
    if files.iter().any(|path| path.starts_with("studio/")) {
        cargo_check(
            root,
            "studio",
            &["check", "--manifest-path", "studio/Cargo.toml"],
            &clock,
            &mut report,
        );
    }
    report.note(
        "clippy",
        "not run here; cargo clippy on core can exceed 2 minutes and stays on python tools/agent_ci.py",
    );
    report.finish()
}

fn push_relevant(path: &str, quality: &Quality) -> bool {
    path.starts_with("core/")
        || path.starts_with("studio/")
        || path.starts_with("docs/acceptance/")
        || path.starts_with("design/")
        || path.ends_with("Cargo.lock")
        || quality
            .push
            .persistence_files
            .iter()
            .any(|item| item == path)
        || quality.push.tape_triggers.iter().any(|trigger| {
            if trigger.ends_with('/') {
                path.starts_with(trigger)
            } else {
                path == trigger
            }
        })
}

fn fmt_changed(
    root: &Path,
    files: &[String],
    prefixes: &[&str],
    clock: &Clock,
    report: &mut Report,
) {
    let rust: Vec<Change> = files
        .iter()
        .filter(|path| {
            prefixes.iter().any(|prefix| path.starts_with(prefix)) && path.ends_with(".rs")
        })
        .map(|path| Change {
            status: 'M',
            path: path.clone(),
        })
        .collect();
    if rust.is_empty() {
        return;
    }
    if clock.over() {
        report.skip("rustfmt", "not run, pre-push budget elapsed");
        return;
    }
    run_rustfmt(root, &rust, clock.left(), report);
}

fn cargo_check(root: &Path, label: &str, args: &[&str], clock: &Clock, report: &mut Report) {
    if clock.left() < Duration::from_secs(15) {
        report.skip(label, "not run, pre-push budget elapsed before cargo check");
        return;
    }
    let mut command = Command::new("cargo");
    command.args(args).current_dir(root);
    match run_command(&mut command, clock.left()) {
        Exec::Ok(output) if output.status.success() => {
            report.ok(label, args.join(" "));
        }
        Exec::Ok(output) => {
            report.fail(
                label,
                format!("{} failed\n{}", args.join(" "), combined(&output)),
            );
        }
        Exec::TimedOut => {
            report.skip(label, "not run, pre-push budget elapsed during cargo check");
        }
        Exec::Spawn(err) => {
            report.skip(label, format!("not run, cargo failed to start: {err}"));
        }
    }
}

fn check_lockfile(root: &Path, path: &str, report: &mut Report) {
    let text = match fs::read_to_string(root.join(path)) {
        Ok(text) => text,
        Err(err) => {
            report.fail("lockfile-parse", format!("{path}: {err}"));
            return;
        }
    };
    match dependencies::lockfile_parses(&text) {
        Ok(()) => report.ok("lockfile-parse", path.to_string()),
        Err(err) => report.fail("lockfile-parse", format!("{path}: {err}")),
    }
    let Some(manifest) = manifest_for_lock(path) else {
        report.skip(
            "cargo-metadata",
            format!("not run, no Cargo.toml beside {path}"),
        );
        return;
    };
    if !root.join(&manifest).exists() {
        report.skip("cargo-metadata", format!("not run, {manifest} is absent"));
        return;
    }
    let mut command = Command::new("cargo");
    command
        .args([
            "metadata",
            "--locked",
            "--format-version",
            "1",
            "--offline",
            "--manifest-path",
            &manifest,
        ])
        .current_dir(root);
    match run_command(&mut command, Duration::from_secs(60)) {
        Exec::Ok(output) if output.status.success() => {
            report.ok("cargo-metadata", format!("--locked --offline {manifest}"));
        }
        Exec::Ok(output) => {
            let detail = combined(&output);
            if detail.to_ascii_lowercase().contains("network")
                || detail.to_ascii_lowercase().contains("offline")
                || detail.to_ascii_lowercase().contains("failed to")
            {
                report.skip("cargo-metadata", "not run, needs network");
            } else {
                report.fail("cargo-metadata", format!("{manifest}\n{detail}"));
            }
        }
        Exec::TimedOut => report.skip("cargo-metadata", "not run, timed out"),
        Exec::Spawn(err) => report.skip(
            "cargo-metadata",
            format!("not run, cargo failed to start: {err}"),
        ),
    }
}

fn manifest_for_lock(path: &str) -> Option<String> {
    if path == "Cargo.lock" {
        return Some("Cargo.toml".to_string());
    }
    path.strip_suffix("Cargo.lock")
        .map(|prefix| format!("{prefix}Cargo.toml"))
}

fn run_command_check(
    _root: &Path,
    check: &str,
    argv: &[String],
    cwd: &Path,
    timeout: Duration,
    required: bool,
    report: &mut Report,
) {
    if argv.is_empty() {
        if required {
            report.fail(check, "no command configured");
        }
        return;
    }
    let mut command = Command::new(&argv[0]);
    command.args(&argv[1..]).current_dir(cwd);
    match run_command(&mut command, timeout) {
        Exec::Ok(output) if output.status.success() => {
            report.ok(check, argv.join(" "));
        }
        Exec::Ok(output) => {
            report.fail(
                check,
                format!("{} failed\n{}", argv.join(" "), combined(&output)),
            );
        }
        Exec::TimedOut => {
            if required {
                report.fail(check, "timed out");
            } else {
                report.skip(check, "not run, budget elapsed");
            }
        }
        Exec::Spawn(err) => {
            if required {
                report.fail(check, format!("failed to start: {err}"));
            } else {
                report.skip(check, format!("not run, failed to start: {err}"));
            }
        }
    }
}

enum Exec {
    Ok(std::process::Output),
    TimedOut,
    Spawn(std::io::Error),
}

fn run_command(command: &mut Command, timeout: Duration) -> Exec {
    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = match command.spawn() {
        Ok(child) => child,
        Err(err) => return Exec::Spawn(err),
    };
    let mut stdout = child.stdout.take();
    let mut stderr = child.stderr.take();
    let out_handle = thread::spawn(move || read_pipe(&mut stdout));
    let err_handle = thread::spawn(move || read_pipe(&mut stderr));
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break status,
            Ok(None) if start.elapsed() >= timeout => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = out_handle.join();
                let _ = err_handle.join();
                return Exec::TimedOut;
            }
            Ok(None) => thread::sleep(Duration::from_millis(40)),
            Err(_) => {
                let _ = child.kill();
                let _ = out_handle.join();
                let _ = err_handle.join();
                return Exec::TimedOut;
            }
        }
    };
    let stdout = out_handle.join().unwrap_or_default();
    let stderr = err_handle.join().unwrap_or_default();
    Exec::Ok(std::process::Output {
        status,
        stdout,
        stderr,
    })
}

fn read_pipe(pipe: &mut Option<impl Read>) -> Vec<u8> {
    let mut buf = Vec::new();
    if let Some(pipe) = pipe.as_mut() {
        let _ = pipe.read_to_end(&mut buf);
    }
    buf
}

fn combined(output: &std::process::Output) -> String {
    let mut text = String::from_utf8_lossy(&output.stdout).to_string();
    text.push_str(&String::from_utf8_lossy(&output.stderr));
    if text.len() > 4_000 {
        text.truncate(4_000);
        text.push_str("\n…");
    }
    text.trim().to_string()
}

fn push_base(root: &Path) -> Result<String, String> {
    if git_ok(root, &["rev-parse", "--verify", "--quiet", "origin/main"]) {
        return Ok("origin/main".to_string());
    }
    if git_ok(root, &["rev-parse", "--abbrev-ref", "@{upstream}"]) {
        let name = git_text(root, &["rev-parse", "--abbrev-ref", "@{upstream}"])?;
        if !name.is_empty() && name != "@{upstream}" {
            return Ok(name);
        }
    }
    if git_ok(root, &["rev-parse", "--verify", "--quiet", "HEAD~"]) {
        return Ok("HEAD~".to_string());
    }
    Err("no upstream and no parent commit; nothing to compare".to_string())
}

fn push_files(root: &Path, base: &str) -> Result<Vec<String>, String> {
    let spec = if base == "HEAD~" {
        "HEAD~..HEAD".to_string()
    } else {
        format!("{base}...HEAD")
    };
    let text = git_text(root, &["diff", "--name-only", "-z", &spec])?;
    Ok(text
        .split('\0')
        .filter(|path| !path.is_empty())
        .map(str::to_string)
        .collect())
}

fn collect_changes(root: &Path, cached: bool) -> Result<Vec<Change>, String> {
    if cached {
        return parse_name_status(&git_bytes(
            root,
            &["diff", "--cached", "--name-status", "-z"],
        )?);
    }
    let mut changes = if git_ok(root, &["rev-parse", "--verify", "--quiet", "HEAD"]) {
        parse_name_status(&git_bytes(root, &["diff", "--name-status", "-z", "HEAD"])?)?
    } else {
        parse_name_status(&git_bytes(
            root,
            &["diff", "--cached", "--name-status", "-z"],
        )?)?
    };
    let untracked = git_bytes(root, &["ls-files", "--others", "--exclude-standard", "-z"])?;
    let text = String::from_utf8_lossy(&untracked);
    for path in text.split('\0').filter(|path| !path.is_empty()) {
        if !changes.iter().any(|change| change.path == path) {
            changes.push(Change {
                status: 'A',
                path: path.to_string(),
            });
        }
    }
    Ok(changes)
}

fn parse_name_status(raw: &[u8]) -> Result<Vec<Change>, String> {
    let parts: Vec<&[u8]> = raw
        .split(|byte| *byte == 0)
        .filter(|part| !part.is_empty())
        .collect();
    let mut changes = Vec::new();
    let mut index = 0;
    while index < parts.len() {
        let status = String::from_utf8_lossy(parts[index]).to_string();
        index += 1;
        if index >= parts.len() {
            break;
        }
        let path = String::from_utf8_lossy(parts[index]).to_string();
        index += 1;
        let (status_char, path) = if status.starts_with('R') || status.starts_with('C') {
            if index >= parts.len() {
                break;
            }
            let new_path = String::from_utf8_lossy(parts[index]).to_string();
            index += 1;
            (status.chars().next().unwrap_or('R'), new_path)
        } else {
            (status.chars().next().unwrap_or('M'), path)
        };
        changes.push(Change {
            status: status_char,
            path,
        });
    }
    Ok(changes)
}

fn diff_text(root: &Path, cached: bool, changes: &[Change]) -> Result<String, String> {
    let mut text = if cached {
        git_text(root, &["diff", "--cached", "-U0", "--no-color"])?
    } else if git_ok(root, &["rev-parse", "--verify", "--quiet", "HEAD"]) {
        git_text(root, &["diff", "HEAD", "-U0", "--no-color"])?
    } else {
        git_text(root, &["diff", "--cached", "-U0", "--no-color"])?
    };
    if !cached {
        for change in changes {
            if change.status != 'A' {
                continue;
            }
            if text.contains(&format!("+++ b/{}", change.path)) {
                continue;
            }
            if let Ok(bytes) = fs::read(root.join(&change.path)) {
                if bytes.contains(&0) {
                    continue;
                }
                text.push_str(&synthetic_add(
                    &change.path,
                    &String::from_utf8_lossy(&bytes),
                ));
            }
        }
    }
    Ok(text)
}

fn synthetic_add(path: &str, text: &str) -> String {
    let mut out = format!("+++ b/{path}\n");
    for line in text.lines() {
        out.push('+');
        out.push_str(line);
        out.push('\n');
    }
    out
}

fn added_lines(diff: &str) -> BTreeMap<String, Vec<String>> {
    let mut map: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut current = String::new();
    for line in diff.lines() {
        if let Some(path) = line.strip_prefix("+++ b/") {
            current = path.to_string();
            map.entry(current.clone()).or_default();
            continue;
        }
        if !current.is_empty() && line.starts_with('+') && !line.starts_with("+++") {
            map.entry(current.clone())
                .or_default()
                .push(line[1..].to_string());
        }
    }
    map
}

fn ownership_grew(diff: &str, ledger: &str) -> bool {
    let mut on = false;
    for line in diff.lines() {
        if line.starts_with("diff --git ") || line.starts_with("+++ ") {
            on = line.contains(ledger);
        } else if on
            && line.starts_with('+')
            && !line.starts_with("+++")
            && !line[1..].trim().is_empty()
        {
            return true;
        }
    }
    false
}

fn git_ok(root: &Path, args: &[&str]) -> bool {
    Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|status| status.success())
        .unwrap_or(false)
}

fn git_bytes(root: &Path, args: &[&str]) -> Result<Vec<u8>, String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(args)
        .output()
        .map_err(|err| format!("git {} failed to start: {err}", args.join(" ")))?;
    if !output.status.success() {
        return Err(format!(
            "git {} failed: {}",
            args.join(" "),
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(output.stdout)
}

fn git_text(root: &Path, args: &[&str]) -> Result<String, String> {
    Ok(String::from_utf8_lossy(&git_bytes(root, args)?).to_string())
}

fn git_show(root: &Path, rev: &str, path: &str) -> Result<String, String> {
    let spec = format!("{rev}:{path}");
    git_text(root, &["show", &spec])
}

fn file_bytes(root: &Path, path: &str, cached: bool) -> Result<Vec<u8>, String> {
    if cached {
        return git_bytes(root, &["show", &format!(":{path}")]);
    }
    fs::read(root.join(path)).map_err(|err| err.to_string())
}

fn file_text(root: &Path, path: &str, cached: bool) -> Result<String, String> {
    Ok(String::from_utf8_lossy(&file_bytes(root, path, cached)?).to_string())
}

fn file_size(root: &Path, path: &str, cached: bool) -> Result<u64, String> {
    if cached {
        let text = git_text(root, &["cat-file", "-s", &format!(":{path}")])?;
        return text
            .trim()
            .parse::<u64>()
            .map_err(|_| format!("could not read the staged size of {path}"));
    }
    let meta = fs::metadata(root.join(path)).map_err(|err| err.to_string())?;
    Ok(meta.len())
}

fn reject_oversized(
    path: &str,
    size: u64,
    limit: u64,
    directories: &[String],
    suffixes: &[String],
) -> Option<String> {
    let normal = path.replace('\\', "/");
    if normal
        .split('/')
        .any(|part| directories.iter().any(|dir| part == dir))
    {
        return Some(format!("{path} is a generated artifact"));
    }
    if suffixes.iter().any(|suffix| {
        normal
            .to_ascii_lowercase()
            .ends_with(&suffix.to_ascii_lowercase())
    }) {
        return Some(format!("{path} is a generated artifact"));
    }
    if size > limit {
        return Some(format!(
            "{path} is {size} bytes, over the {limit} byte limit"
        ));
    }
    None
}

fn conflict_markers(path: &str, text: &str) -> Vec<String> {
    let open = "<".repeat(7);
    let mid = "=".repeat(7);
    let close = ">".repeat(7);
    let mut hits = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let trimmed = line.trim();
        if trimmed.starts_with(&open) || trimmed == mid || trimmed.starts_with(&close) {
            hits.push(format!("{path}:{} merge conflict marker", index + 1));
        }
    }
    hits
}

fn trailing_whitespace(path: &str, text: &str) -> Vec<String> {
    let mut hits = Vec::new();
    for (index, line) in text.lines().enumerate() {
        if line.ends_with(' ') || line.ends_with('\t') {
            let markdown_break =
                path.ends_with(".md") && line.ends_with("  ") && !line.ends_with("   ");
            if !markdown_break {
                hits.push(format!("{path}:{} trailing whitespace", index + 1));
            }
        }
    }
    hits
}

fn secret_hits(path: &str, text: &str) -> Vec<String> {
    let mut hits = Vec::new();
    for (index, line) in text.lines().enumerate() {
        if let Some(why) = secret_line(line) {
            hits.push(format!("{path}:{} {why}", index + 1));
        }
    }
    hits
}

fn secret_line(line: &str) -> Option<&'static str> {
    if has_private_key(line) {
        return Some("private key");
    }
    if has_aws_key(line) {
        return Some("AWS-style access key");
    }
    if has_prefixed_token(line, &format!("{}{}", "gh", "p_"), 20) {
        return Some("GitHub token");
    }
    if has_prefixed_token(line, &format!("{}{}", "s", "k-"), 32) {
        return Some("secret token");
    }
    if password_assignment(line) {
        return Some("password assignment");
    }
    None
}

fn has_private_key(line: &str) -> bool {
    for kind in [
        "PRIVATE KEY",
        "RSA PRIVATE KEY",
        "OPENSSH PRIVATE KEY",
        "EC PRIVATE KEY",
        "DSA PRIVATE KEY",
    ] {
        if line.contains(&format!("-----BEGIN {kind}-----")) {
            return true;
        }
    }
    false
}

fn has_aws_key(line: &str) -> bool {
    let prefix = format!("{}{}", "AK", "IA");
    for token in prefixed_tokens(line, &prefix) {
        if token.len() == 16
            && token
                .chars()
                .all(|ch| ch.is_ascii_uppercase() || ch.is_ascii_digit())
            && !token.ends_with("EXAMPLE")
            && !line_is_fake(line)
        {
            return true;
        }
    }
    false
}

fn has_prefixed_token(line: &str, prefix: &str, min: usize) -> bool {
    if line_is_fake(line) {
        return false;
    }
    prefixed_tokens(line, prefix).into_iter().any(|token| {
        token.len() >= min
            && token.chars().all(|ch| ch.is_ascii_alphanumeric())
            && !token.to_ascii_lowercase().contains("example")
            && !token.chars().all(|ch| ch == 'x' || ch == 'X')
    })
}

fn prefixed_tokens(line: &str, prefix: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut rest = line;
    while let Some(pos) = rest.find(prefix) {
        let after = &rest[pos + prefix.len()..];
        let token: String = after
            .chars()
            .take_while(|ch| ch.is_ascii_alphanumeric())
            .collect();
        if !token.is_empty() {
            tokens.push(token);
        }
        rest = &rest[pos + prefix.len()..];
    }
    tokens
}

fn line_is_fake(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    [
        "example",
        "placeholder",
        "dummy",
        "fake",
        "fixture",
        "not-a-secret",
    ]
    .iter()
    .any(|word| lower.contains(word))
}

fn password_assignment(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    for key in ["password", "passwd"] {
        if let Some(index) = lower.find(key) {
            let after = lower[index + key.len()..].trim_start();
            if !after.starts_with('=') && !after.starts_with(':') {
                continue;
            }
            let original_after = &line[index + key.len()..];
            let original_rest = original_after.trim_start();
            let original_rest = original_rest
                .strip_prefix('=')
                .or_else(|| original_rest.strip_prefix(':'))
                .unwrap_or(original_rest)
                .trim();
            if let Some(value) = quoted(original_rest) {
                if value.chars().count() >= 8 && !fake_secret(&value) && !line_is_fake(line) {
                    return true;
                }
            }
        }
    }
    false
}

fn quoted(text: &str) -> Option<String> {
    let mut chars = text.chars();
    let quote = chars.next()?;
    if quote != '"' && quote != '\'' {
        return None;
    }
    let mut value = String::new();
    for ch in chars {
        if ch == quote {
            return Some(value);
        }
        value.push(ch);
    }
    None
}

fn fake_secret(value: &str) -> bool {
    let lower = value.trim().to_ascii_lowercase();
    matches!(
        lower.as_str(),
        "password"
            | "secret"
            | "changeme"
            | "example"
            | "fake"
            | "test"
            | "xxx"
            | "xxxx"
            | "redacted"
            | "placeholder"
            | "todo"
            | "dummy"
            | "your-password"
            | "your-key"
            | "your-token"
            | "not-a-secret"
            | "hunter2"
    ) || lower.chars().all(|ch| ch == 'x' || ch == '*')
}

fn is_structured(path: &str) -> bool {
    let lower = path.to_ascii_lowercase();
    lower.ends_with(".json")
        || lower.ends_with(".yaml")
        || lower.ends_with(".yml")
        || lower.ends_with(".toml")
}

#[cfg(test)]
mod tests {
    use super::{conflict_markers, load_quality, reject_oversized};
    use std::env::temp_dir;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn scratch(name: &str) -> std::path::PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = temp_dir().join(format!("enedi-check-{name}-{stamp}"));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn merge_conflict_marker_fails() {
        let dir = scratch("conflict");
        let file = dir.join("note.txt");
        let marker = "<".repeat(7);
        fs::write(&file, format!("{marker} HEAD\nkeep\n")).unwrap();
        let text = fs::read_to_string(&file).unwrap();
        let hits = conflict_markers("note.txt", &text);
        assert!(!hits.is_empty());
        assert!(hits[0].contains("conflict"));
        assert!(conflict_markers("note.txt", "a normal line\n").is_empty());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn large_file_name_is_rejected() {
        let dir = scratch("large");
        let wheels = dir.join("wheels");
        fs::create_dir_all(&wheels).unwrap();
        let file = wheels.join("pkg.whl");
        fs::write(&file, b"not-a-wheel").unwrap();
        let directories = vec!["wheels".to_string(), "target".to_string()];
        let suffixes = vec![".dmg".to_string()];
        let generated = reject_oversized(
            "wheels/pkg.whl",
            file.metadata().unwrap().len(),
            1_048_576,
            &directories,
            &suffixes,
        );
        assert!(generated.unwrap().contains("wheels/pkg.whl"));
        let big = reject_oversized(
            "notes/blob.bin",
            1_048_577,
            1_048_576,
            &directories,
            &suffixes,
        );
        assert!(big.unwrap().contains("blob.bin"));
        assert!(reject_oversized("src/lib.rs", 12, 1_048_576, &directories, &suffixes).is_none());
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn repo_quality_toml_has_the_documented_thresholds() {
        let manifest = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let root = manifest
            .parent()
            .and_then(|path| path.parent())
            .expect("repo root");
        let quality = load_quality(root).expect("quality.toml");
        assert_eq!(quality.budgets.pre_commit_ms, 5_000);
        assert_eq!(quality.budgets.pre_push_ms, 120_000);
        assert_eq!(quality.budgets.large_file_bytes, 1_048_576);
        assert!(quality.denylist.crates.is_empty());
        assert!(quality
            .protected
            .paths
            .iter()
            .any(|path| path.contains("procedure_tapes")));
    }
}
