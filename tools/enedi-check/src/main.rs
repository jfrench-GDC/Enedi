//! Fast local checks shared by git hooks, `just`, and CI.
//!
//! `gate` is the milestone gate and `quality` the named bundles. A hook is neither.
//! A skipped check is printed as `skip` or `note` and is never called passed.

mod acceptance;
mod architecture;
mod bare;
mod dependencies;
mod design;
mod gitops;
mod inventory;
mod migration;
mod process;
mod quality;
mod report;
mod tempdir;
mod testing;

use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs;
use std::io::{IsTerminal, Read};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use serde::Deserialize;

use gitops::{all_paths, introduced_lines, parse_name_status, parse_push_lines, Change, RefUpdate};
use process::{combined, run_command, Exec};
use report::Report;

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
    size_allowance: SizeAllowance,
    push: PushCfg,
    inventory: inventory::Settings,
}

/// The register runs every requirement's test and compiles Studio for some of them.
/// On GitHub that takes 7 to 10 minutes.
const ACCEPTANCE_LIMIT: Duration = Duration::from_secs(1200);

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

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
struct SizeAllowance {
    files: Vec<AllowedSize>,
}

#[derive(Debug, Clone, Deserialize)]
struct AllowedSize {
    path: String,
    max_bytes: u64,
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
        }
    }
}

impl Default for PythonImpl {
    fn default() -> Self {
        Self {
            roots: vec![
                "engine/".to_string(),
                "studio/".to_string(),
                "site/".to_string(),
                "packaging/".to_string(),
            ],
            exempt_roots: vec![
                "engine/tests/".to_string(),
                "tools/".to_string(),
                "e2e/".to_string(),
            ],
            ownership_ledger: "docs/ownership.md".to_string(),
        }
    }
}

impl Default for ArchitectureCfg {
    fn default() -> Self {
        Self {
            mode: "warn".to_string(),
            paths: vec!["studio/src/".to_string()],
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
            tape_cwd: ".".to_string(),
            tape_command: [
                "cargo",
                "test",
                "--locked",
                "--manifest-path",
                "core/Cargo.toml",
                "--test",
                "executor_tapes",
            ]
            .into_iter()
            .map(str::to_string)
            .collect(),
            tape_triggers: vec![
                "core/src/executor.rs".to_string(),
                "engine/tests/golden/".to_string(),
            ],
            persistence_files: vec![
                "core/src/store.rs".to_string(),
                "core/src/host_store.rs".to_string(),
            ],
            persistence_cwd: ".".to_string(),
            persistence_command: [
                "cargo",
                "test",
                "--locked",
                "--manifest-path",
                "core/Cargo.toml",
                "--lib",
                "host_store::tests",
            ]
            .into_iter()
            .map(str::to_string)
            .collect(),
            design_token_files: vec![
                "design/tokens.yaml".to_string(),
                "design/system/tokens.css".to_string(),
                "design/system/tokens.rs".to_string(),
            ],
        }
    }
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
    let mut root_arg: Option<PathBuf> = None;
    let mut positionals: Vec<String> = Vec::new();
    let mut args = env::args().skip(1);
    while let Some(arg) = args.next() {
        if arg == "--root" {
            let path = args
                .next()
                .ok_or_else(|| "--root needs a path".to_string())?;
            root_arg = Some(PathBuf::from(path));
        } else if positionals.is_empty() && (arg == "--help" || arg == "-h") {
            print_usage();
            return Ok(0);
        } else {
            positionals.push(arg);
        }
    }
    let command = positionals.first().cloned().ok_or_else(|| {
        print_usage();
        "missing command".to_string()
    })?;
    let root = repo_root(root_arg)?;
    let rest = &positionals[1..];
    match command.as_str() {
        "bare" => return bare::main(rest),
        "acceptance" => return quality::register::main(&root, rest),
        "contrast" => return quality::contrast::main(&root),
        "gate" => return quality::gate::main(&root, rest),
        "quality" => return quality::bundles::main(&root, rest),
        "review-note" => return quality::review_note::main(rest),
        "visual-diff" => return quality::visual_diff::main(rest),
        _ => {}
    }
    let quality = load_quality(&root)?;
    match command.as_str() {
        "check" => Ok(scan_changes(&root, &quality, View::Worktree, false)),
        "pre-commit" => Ok(scan_changes(&root, &quality, View::Index, false)),
        "migration" => Ok(scan_changes(&root, &quality, View::Worktree, true)),
        "commit-msg" => {
            let path = positionals
                .get(1)
                .ok_or_else(|| "commit-msg needs the message file".to_string())?;
            Ok(commit_msg(&root, &quality, Path::new(path))?)
        }
        "pre-push" => {
            let outgoing = positionals.get(1).is_some_and(|arg| arg == "--outgoing");
            if positionals.len() > 2 || (positionals.len() > 1 && !outgoing) {
                return Err("pre-push accepts only --outgoing".to_string());
            }
            Ok(pre_push(&root, &quality, outgoing))
        }
        "ci" => {
            if positionals.len() > 1 {
                return Err("ci reads the GitHub event from the environment".to_string());
            }
            Ok(run_ci(&root, &quality))
        }
        "diff" => {
            let base = positionals
                .get(1)
                .ok_or_else(|| "diff needs a base revision and a head revision".to_string())?;
            let head = positionals
                .get(2)
                .ok_or_else(|| "diff needs a head revision".to_string())?;
            if positionals.len() > 3 {
                return Err("diff takes a base revision and a head revision".to_string());
            }
            Ok(scan_range(&root, &quality, base, head))
        }
        "inventory" => list_inventory(&root, &quality, &positionals[1..]),
        other => Err(format!("unknown command {other}")),
    }
}

/// The non-Rust files of HEAD against their list. `--complete` also fails while
/// any of them still has to leave, and `--json` writes the inventory down.
fn list_inventory(root: &Path, quality: &Quality, args: &[String]) -> Result<i32, String> {
    let mut complete = false;
    let mut out = None;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--complete" => complete = true,
            "--json" => out = Some(args.next().ok_or("--json needs a file")?),
            other => return Err(format!("inventory does not know {other}")),
        }
    }
    let ledger = &quality.inventory.ledger;
    let ledger = inventory::parse(&git_show(root, "HEAD", ledger)?)?;
    let files = inventory::tracked(root, "HEAD")?;
    let mut report = Report::new();
    record_group(&mut report, "inventory", inventory::faults(&ledger, &files));
    for left in inventory::unfinished(&ledger) {
        if complete {
            report.fail("complete", left);
        } else {
            report.note("complete", left);
        }
    }
    if let Some(path) = out {
        let commit = git_text(root, &["rev-parse", "HEAD"])?;
        let body = inventory::report(&ledger, &files, commit.trim());
        let text = serde_json::to_string_pretty(&body).map_err(|err| err.to_string())?;
        fs::write(path, text).map_err(|err| format!("write {path}: {err}"))?;
    }
    Ok(report.finish())
}

/// The staged files against their list. On GitHub the `inventory` command reads the
/// checked-out commit once. A range does not, because a merge that GitHub makes of two
/// branches could then never be put right.
fn run_inventory(root: &Path, quality: &Quality, view: &View, report: &mut Report) {
    let path = &quality.inventory.ledger;
    if path.is_empty() || !matches!(view, View::Index | View::Worktree) {
        return;
    }
    let found = git_show(root, "", path)
        .and_then(|text| inventory::parse(&text))
        .and_then(|ledger| {
            let files = inventory::tracked(root, "")?;
            Ok(inventory::faults(&ledger, &files))
        });
    match found {
        Ok(hits) => {
            let hits = hits.into_iter().map(|hit| format!("{hit}; see {path}"));
            record_group(report, "inventory", hits.collect());
        }
        Err(err) => report.fail("inventory", format!("{path}: {err}")),
    }
}

fn print_usage() {
    eprintln!(
        "usage: enedi-check [--root DIR] COMMAND
  check|pre-commit|commit-msg FILE|pre-push [--outgoing]|migration|diff BASE HEAD|ci
  gate [--help]
  quality [NAME]
  acceptance [--index|--revision COMMIT] [--record-only]
  contrast
  inventory [--complete] [--json FILE]
  visual-diff BEFORE AFTER [MAX] [--report FILE]
  review-note --log FILE --sha COMMIT --pr NUMBER [--runner NAME] [--dry-run]
  bare take|check   (GitHub machines only: deletes Python and Node)"
    );
}

#[derive(Clone)]
enum View {
    Worktree,
    Index,
    /// `base` is the parent side of the diff. Blobs are read from `head`.
    Revision {
        base: String,
        head: String,
    },
    /// Compare both paths and patch against Git's automatic merge result.
    Merge {
        base: String,
        head: String,
        diff_mode: &'static str,
    },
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
    let mut report = Report::new();
    match acceptance::commit_message_error(
        &text,
        &quality.commit_message.generic_words,
        &quality.commit_message.generic_phrases,
    ) {
        Some(error) => report.fail("commit-msg", error),
        None => report.ok("commit-msg", "message explains the change"),
    }
    match persistent_gaps(root, quality, &text) {
        Ok(gaps) => {
            for gap in gaps {
                report.fail("commit-msg", gap);
            }
        }
        Err(err) => report.fail("commit-msg", err),
    }
    if let Some(note) = acceptance::requirement_id_note(&text) {
        report.note("commit-msg", note);
    }
    Ok(report.finish())
}

/// The index is about to become a commit. Each category that would need an
/// exception must carry its own trailer, because CI reads the commit and not
/// the environment. `Acceptance-Change:` does not satisfy any of them.
fn persistent_gaps(root: &Path, quality: &Quality, message: &str) -> Result<Vec<String>, String> {
    if !git_ok(root, &["rev-parse", "--is-inside-work-tree"]) {
        return Ok(Vec::new());
    }
    let changes = collect_changes(root, &View::Index)?;
    if changes.is_empty() {
        return Ok(Vec::new());
    }
    let diff = diff_text(root, &View::Index, &changes)?;
    let evidence = acceptance::exception_evidence(message);
    let mut gaps = Vec::new();
    let paths = all_paths(&changes);
    if !acceptance::protected_paths(&paths, &quality.protected.paths).is_empty()
        && evidence.protected.is_none()
    {
        gaps.push(
            "protected files need a Fixture-Update: sentence in the commit message so CI applies the same exception"
                .to_string(),
        );
    }
    if !testing::weakened_assertions(&diff).is_empty() && evidence.testing.is_none() {
        gaps.push(
            "an assertion deletion needs a Testing-Change: sentence in the commit message so CI applies the same exception"
                .to_string(),
        );
    }
    let added: Vec<String> = changes
        .iter()
        .filter(|change| matches!(change.status, 'A' | 'R' | 'C'))
        .map(|change| change.path.clone())
        .collect();
    let ownership_added = ownership_grew(&diff, &quality.python_implementation.ownership_ledger);
    let python_hits = migration::new_python_without_ownership(
        &added,
        &quality.python_implementation.roots,
        &quality.python_implementation.exempt_roots,
        ownership_added,
        false,
    );
    if !python_hits.is_empty() && evidence.migration.is_none() {
        gaps.push(
            "new Python implementation needs a Migration-Change: sentence in the commit message so CI applies the same exception"
                .to_string(),
        );
    }
    let introduced = added_lines(&diff);
    let tokens = load_tokens(root, &quality.design.token_files);
    let mut colours = false;
    for (path, lines) in &introduced {
        if !design::is_colour_file(path) || design::allow_path(path, &quality.design.allow_prefixes)
        {
            continue;
        }
        for line in lines {
            if !design::off_token_hex(path, line, &tokens, &quality.design.allow_prefixes)
                .is_empty()
            {
                colours = true;
            }
        }
    }
    if colours && evidence.design.is_none() {
        gaps.push(
            "an off-token colour needs a Design-Change: sentence in the commit message so CI applies the same exception"
                .to_string(),
        );
    }
    Ok(gaps)
}

struct Exceptions {
    protected: bool,
    testing: bool,
    migration: bool,
    design: bool,
    source: EvidenceSource,
}

#[derive(Clone, Copy)]
enum EvidenceSource {
    Environment,
    CommitMessage,
}

impl EvidenceSource {
    fn protected(self) -> &'static str {
        match self {
            Self::Environment => "ENEDI_CHANGE_REASON",
            Self::CommitMessage => "Fixture-Update",
        }
    }

    fn testing(self) -> &'static str {
        match self {
            Self::Environment => "ENEDI_CHANGE_TESTING",
            Self::CommitMessage => "Testing-Change",
        }
    }

    fn migration(self) -> &'static str {
        match self {
            Self::Environment => "ENEDI_CHANGE_MIGRATION",
            Self::CommitMessage => "Migration-Change",
        }
    }

    fn design(self) -> &'static str {
        match self {
            Self::Environment => "ENEDI_CHANGE_DESIGN",
            Self::CommitMessage => "Design-Change",
        }
    }
}

/// Local hooks read the environment. A recorded commit is judged from its own
/// trailers, so `diff` and GitHub Actions do not inherit a shell variable.
enum Evidence {
    Environment,
    Message(String),
}

fn exceptions(quality: &Quality) -> Exceptions {
    Exceptions {
        protected: sentence_env(&quality.protected.reason_env),
        testing: sentence_env("ENEDI_CHANGE_TESTING"),
        migration: sentence_env("ENEDI_CHANGE_MIGRATION"),
        design: sentence_env("ENEDI_CHANGE_DESIGN"),
        source: EvidenceSource::Environment,
    }
}

fn resolve_gate(quality: &Quality, evidence: &Evidence) -> (Exceptions, Option<String>) {
    match evidence {
        Evidence::Environment => {
            let reason = env::var(&quality.protected.reason_env)
                .ok()
                .filter(|value| !value.trim().is_empty());
            (exceptions(quality), reason)
        }
        Evidence::Message(message) => {
            let found = acceptance::exception_evidence(message);
            (
                Exceptions {
                    protected: found.protected.is_some(),
                    testing: found.testing.is_some(),
                    migration: found.migration.is_some(),
                    design: found.design.is_some(),
                    source: EvidenceSource::CommitMessage,
                },
                found.protected,
            )
        }
    }
}

fn sentence_env(name: &str) -> bool {
    env::var(name)
        .ok()
        .filter(|value| !value.trim().is_empty())
        .is_some_and(|value| acceptance::reason_is_sentence(&value))
}

fn scan_changes(root: &Path, quality: &Quality, view: View, migration_only: bool) -> i32 {
    inspect(root, quality, view, migration_only, &Evidence::Environment)
}

fn inspect(
    root: &Path,
    quality: &Quality,
    view: View,
    migration_only: bool,
    evidence: &Evidence,
) -> i32 {
    let changes = match collect_changes(root, &view) {
        Ok(changes) => changes,
        Err(err) => {
            eprintln!("enedi-check: {err}");
            return 2;
        }
    };
    if changes.is_empty() {
        match view {
            View::Index => println!("enedi-check: nothing staged"),
            View::Revision { .. } => println!("enedi-check: no changes in this commit"),
            View::Merge { .. } => {
                println!("enedi-check: merge commit has no conflict resolution to check")
            }
            View::Worktree => println!("enedi-check: worktree clean"),
        }
        return 0;
    }
    let diff = match diff_text(root, &view, &changes) {
        Ok(diff) => diff,
        Err(err) => {
            eprintln!("enedi-check: {err}");
            return 2;
        }
    };
    finish_scan(
        root,
        quality,
        &view,
        &changes,
        &diff,
        migration_only,
        evidence,
    )
}

fn scan_range(root: &Path, quality: &Quality, base: &str, head: &str) -> i32 {
    if !git_ok(root, &["rev-parse", "--verify", "--quiet", base]) {
        eprintln!("enedi-check: base revision {base} is not in this repository");
        return 2;
    }
    if !git_ok(root, &["rev-parse", "--verify", "--quiet", head]) {
        eprintln!("enedi-check: head revision {head} is not in this repository");
        return 2;
    }
    let listed = match git_text(root, &["rev-list", "--reverse", &format!("{base}..{head}")]) {
        Ok(text) => text,
        Err(err) => {
            eprintln!("enedi-check: {err}");
            return 2;
        }
    };
    let commits: Vec<String> = listed
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect();
    if commits.is_empty() {
        println!("enedi-check: no changes in range");
        return 0;
    }
    let mut code = 0;
    for commit in commits {
        let parents = match commit_parents(root, &commit) {
            Ok(parents) => parents,
            Err(err) => {
                eprintln!("enedi-check: {err}");
                return 2;
            }
        };
        let message = match git_text(root, &["log", "-1", "--format=%B", &commit]) {
            Ok(message) => message,
            Err(err) => {
                eprintln!("enedi-check: {err}");
                return 2;
            }
        };
        let base = if let Some(parent) = parents.first() {
            parent.clone()
        } else {
            match empty_tree(root) {
                Ok(tree) => tree,
                Err(err) => {
                    eprintln!("enedi-check: {err}");
                    return 2;
                }
            }
        };
        // A combined name-status diff includes clean edits at opposite ends
        // of one file. Recreate the automatic merge to isolate manual edits.
        // Git only supports remerge diffs for two parents. Keep combined
        // checks for octopus merges, which Git would otherwise skip.
        let view = if parents.len() >= 2 {
            View::Merge {
                base,
                head: commit.clone(),
                diff_mode: if parents.len() == 2 {
                    "--remerge-diff"
                } else {
                    "--cc"
                },
            }
        } else {
            View::Revision {
                base,
                head: commit.clone(),
            }
        };
        println!("enedi-check: commit {commit}");
        let one = inspect(root, quality, view, false, &Evidence::Message(message));
        if one == 2 {
            return 2;
        }
        if one != 0 {
            code = one;
        }
    }
    code
}

fn commit_parents(root: &Path, commit: &str) -> Result<Vec<String>, String> {
    let text = git_text(root, &["log", "-1", "--format=%P", commit])?;
    Ok(text.split_whitespace().map(str::to_string).collect())
}

fn run_ci(root: &Path, quality: &Quality) -> i32 {
    let event = env::var("GITHUB_EVENT_NAME").unwrap_or_default();
    let before = env::var("ENEDI_CI_BEFORE").unwrap_or_default();
    let base_ref = env::var("GITHUB_BASE_REF").unwrap_or_default();
    let pr_head = env::var("ENEDI_CI_PR_HEAD").unwrap_or_default();
    let sha = env::var("GITHUB_SHA").unwrap_or_default();
    let default_branch = env::var("ENEDI_CI_DEFAULT_BRANCH").unwrap_or_else(|_| "main".to_string());
    let range = match gitops::select_ci_range(
        &event,
        &before,
        &base_ref,
        &pr_head,
        &sha,
        &default_branch,
    ) {
        Ok(range) => range,
        Err(err) => {
            eprintln!("enedi-check: {err}");
            return 2;
        }
    };
    println!("enedi-check: range {} {}", range.base, range.head);
    scan_range(root, quality, &range.base, &range.head)
}

fn finish_scan(
    root: &Path,
    quality: &Quality,
    view: &View,
    changes: &[Change],
    diff: &str,
    migration_only: bool,
    evidence: &Evidence,
) -> i32 {
    let added = added_lines(diff);
    let (gate, reason) = resolve_gate(quality, evidence);
    let clock = Clock::new(Duration::from_millis(quality.budgets.pre_commit_ms));
    let mut report = Report::new();
    if migration_only {
        run_migration(root, quality, changes, diff, &gate, &mut report);
        return report.finish();
    }
    run_pre_commit_family(
        root,
        quality,
        view,
        changes,
        diff,
        &added,
        reason.as_deref(),
        &gate,
        &clock,
        &mut report,
    );
    report.finish()
}

#[allow(clippy::too_many_arguments)]
fn run_pre_commit_family(
    root: &Path,
    quality: &Quality,
    view: &View,
    changes: &[Change],
    diff: &str,
    added: &BTreeMap<String, Vec<String>>,
    reason: Option<&str>,
    gate: &Exceptions,
    clock: &Clock,
    report: &mut Report,
) {
    let paths = all_paths(changes);
    report.note(
        "diff",
        "content checks flag lines this change introduces; existing debt stays where it is",
    );
    scan_blobs(root, quality, view, changes, diff, report);
    let protected = acceptance::protected_paths(&paths, &quality.protected.paths);
    if protected.is_empty() {
        report.ok("protected", "no findings");
    } else if gate.protected {
        report.warn(
            "protected",
            format!(
                "{} accepted for {}",
                gate.source.protected(),
                protected.join(", ")
            ),
        );
    } else {
        for hit in acceptance::protected_without_reason(&paths, &quality.protected.paths, reason) {
            report.fail("protected", hit);
        }
    }
    let assertion_hits = if gate.testing {
        Vec::new()
    } else {
        testing::weakened_assertions(diff)
    };
    if gate.testing && diff_removes_test_line(diff) {
        report.warn(
            "testing",
            format!(
                "{} accepted; assertion-deletion heuristic not applied",
                gate.source.testing()
            ),
        );
    } else if diff.contains("+++ ") || diff.contains("+++ b/") {
        heuristic(report, false, "testing", assertion_hits, "");
    }
    run_migration(root, quality, changes, diff, gate, report);
    run_architecture(quality, added, report);
    run_design(
        root,
        quality,
        added,
        gate.design,
        gate.source.design(),
        report,
    );
    run_denylist(root, quality, view, changes, report);
    run_inventory(root, quality, view, report);
    if clock.over() {
        report.skip(
            "rustfmt",
            format!(
                "not run, pre-commit budget of {}ms elapsed",
                quality.budgets.pre_commit_ms
            ),
        );
    } else {
        run_rustfmt(root, view, changes, clock.left(), report);
    }
    if acceptance::touches_acceptance(&paths, &quality.acceptance.directory) {
        let mut argv = own_command(root, "acceptance");
        match view {
            View::Index => argv.push("--index".to_string()),
            // A range reads every commit's own record. The evidence tests would run on
            // the checked-out tree each time, and the standards job runs them on it once.
            View::Revision { head, .. } | View::Merge { head, .. } => {
                argv.push("--revision".to_string());
                argv.push(head.clone());
                argv.push("--record-only".to_string());
            }
            View::Worktree => {}
        }
        run_command_check(
            root,
            "acceptance",
            &argv,
            root,
            ACCEPTANCE_LIMIT,
            true,
            report,
        );
    }
}

/// Another command of this program, as a process that can be stopped at its limit.
fn own_command(root: &Path, name: &str) -> Vec<String> {
    let program = env::current_exe().map_or_else(
        |_| "enedi-check".to_string(),
        |path| path.display().to_string(),
    );
    vec![
        program,
        "--root".to_string(),
        root.display().to_string(),
        name.to_string(),
    ]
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
    gate: &Exceptions,
    report: &mut Report,
) {
    let reason_ok = gate.migration;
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
            format!(
                "{} accepted for new Python implementation",
                gate.source.migration()
            ),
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
    via: &str,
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
    let allowed = format!("{via} accepted for a new hex colour");
    heuristic(report, reason_ok, "design", hits, &allowed);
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
    view: &View,
    changes: &[Change],
    report: &mut Report,
) {
    for change in changes {
        if !change.path.ends_with("Cargo.toml") || change.status == 'D' {
            continue;
        }
        let new_text = match file_text(root, &change.path, view) {
            Ok(text) => text,
            Err(err) => {
                report.fail("dependencies", format!("{}: {err}", change.path));
                continue;
            }
        };
        let old_rev = match view {
            View::Revision { base, .. } | View::Merge { base, .. } => base.as_str(),
            _ => "HEAD",
        };
        let old_text = git_show(root, old_rev, &change.path).unwrap_or_default();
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
    view: &View,
    changes: &[Change],
    diff: &str,
    report: &mut Report,
) {
    let introduced = introduced_lines(diff);
    let all_new: BTreeSet<String> = changes
        .iter()
        .filter(|change| change.status == 'A')
        .map(|change| change.path.clone())
        .collect();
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
        let size = match file_size(root, &change.path, view) {
            Ok(size) => size,
            Err(err) => {
                report.fail("read", format!("{}: {err}", change.path));
                continue;
            }
        };
        let limit = size_limit(root, quality, view, &change.path);
        if let Some(hit) = reject_oversized(
            &change.path,
            size,
            limit,
            &quality.generated.directories,
            &quality.generated.suffixes,
        ) {
            large.push(hit);
            continue;
        }
        let bytes = match file_bytes(root, &change.path, view) {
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
        conflict.extend(keep_introduced(
            conflict_markers(&change.path, &text),
            &introduced,
            &all_new,
        ));
        whitespace.extend(keep_introduced(
            trailing_whitespace(&change.path, &text),
            &introduced,
            &all_new,
        ));
        secrets.extend(keep_introduced(
            secret_hits(&change.path, &text),
            &introduced,
            &all_new,
        ));
        if change.path.ends_with(".rs")
            || change.path.ends_with(".py")
            || change.path.ends_with(".js")
        {
            debug.extend(keep_introduced(
                testing::accidental_debug(&change.path, &text),
                &introduced,
                &all_new,
            ));
        }
        if is_structured(&change.path) {
            if let Err(err) = dependencies::structured_parses(&change.path, &text) {
                if parse_is_new(root, view, &change.path, &text) {
                    parse.push(format!("{}: {err}", change.path));
                }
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

fn size_limit(root: &Path, quality: &Quality, view: &View, path: &str) -> u64 {
    let allowed = quality
        .size_allowance
        .files
        .iter()
        .find(|file| file.path == path);
    let Some(file) = allowed else {
        return quality.budgets.large_file_bytes;
    };
    // An allowance covers an update of a fixture that already exists on the
    // parent side. A new path still uses the default limit.
    let parent = match view {
        View::Revision { base, .. } | View::Merge { base, .. } => base.as_str(),
        _ => "HEAD",
    };
    if git_ok(root, &["cat-file", "-e", &format!("{parent}:{path}")]) {
        file.max_bytes
    } else {
        quality.budgets.large_file_bytes
    }
}

fn keep_introduced(
    hits: Vec<String>,
    introduced: &BTreeMap<String, BTreeSet<usize>>,
    all_new: &BTreeSet<String>,
) -> Vec<String> {
    hits.into_iter()
        .filter(|hit| hit_is_introduced(hit, introduced, all_new))
        .collect()
}

fn hit_is_introduced(
    hit: &str,
    introduced: &BTreeMap<String, BTreeSet<usize>>,
    all_new: &BTreeSet<String>,
) -> bool {
    let Some((path, rest)) = hit.split_once(':') else {
        return true;
    };
    if all_new.contains(path) {
        return true;
    }
    let Some(digits) = rest.split(|ch: char| !ch.is_ascii_digit()).next() else {
        return false;
    };
    let Ok(line) = digits.parse::<usize>() else {
        return false;
    };
    introduced
        .get(path)
        .is_some_and(|lines| lines.contains(&line))
}

fn parse_is_new(root: &Path, view: &View, path: &str, new_text: &str) -> bool {
    let old = match view {
        View::Revision { base, .. } | View::Merge { base, .. } => git_show(root, base, path).ok(),
        _ => git_show(root, "HEAD", path).ok(),
    };
    match old {
        Some(old) => {
            dependencies::structured_parses(path, &old).is_ok()
                && dependencies::structured_parses(path, new_text).is_err()
        }
        None => true,
    }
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

fn run_rustfmt(
    root: &Path,
    view: &View,
    changes: &[Change],
    timeout: Duration,
    report: &mut Report,
) {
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
    let snapshot = match materialize(root, view, changes) {
        Ok(snapshot) => snapshot,
        Err(err) => {
            report.fail("rustfmt", format!("not run, staged snapshot failed: {err}"));
            return;
        }
    };
    let base = snapshot.as_deref().unwrap_or(root);
    for (edition, files) in by_edition {
        let mut command = Command::new("rustfmt");
        command
            .arg("--check")
            .arg("--edition")
            .arg(&edition)
            .arg("--color")
            .arg("never");
        for file in &files {
            command.arg(base.join(file));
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
    if let Some(dir) = snapshot {
        let _ = fs::remove_dir_all(dir);
    }
}

/// Index and revision checks format the blob Git will record, not the worktree.
///
/// rustfmt follows `mod` declarations. A snapshot that only contains the
/// changed file fails a comment-only edit of a crate root because the sibling
/// modules are absent. The snapshot therefore contains every tracked Rust file
/// in that file's crate, read from the same view, and rustfmt checks only the
/// paths that changed. A module that the crate takes from another crate by a
/// `path` attribute is included too.
fn materialize(root: &Path, view: &View, changes: &[Change]) -> Result<Option<PathBuf>, String> {
    if matches!(view, View::Worktree) {
        return Ok(None);
    }
    let dir = tempdir::unique_dir("enedi-check-snapshot")?;
    let mut files = BTreeSet::new();
    for change in changes {
        if change.status == 'D' || !change.path.ends_with(".rs") {
            continue;
        }
        if let Some(crate_dir) = crate_directory(root, view, &change.path) {
            for path in rust_in_crate(root, view, &crate_dir)? {
                files.insert(path);
            }
        }
        expand_modules(root, view, &change.path, &mut files)?;
    }
    // A crate can share a module of another crate through a `path` attribute.
    let mut shared = Vec::new();
    for path in &files {
        if let Ok(text) = file_text(root, path, view) {
            shared.extend(path_modules(path, &text));
        }
    }
    for path in shared {
        if blob_exists(root, view, &path) {
            expand_modules(root, view, &path, &mut files)?;
        }
    }
    for path in &files {
        let bytes = match file_bytes(root, path, view) {
            Ok(bytes) => bytes,
            Err(err) => {
                let _ = fs::remove_dir_all(&dir);
                return Err(err);
            }
        };
        let dest = dir.join(path);
        if let Some(parent) = dest.parent() {
            if let Err(err) = fs::create_dir_all(parent) {
                let _ = fs::remove_dir_all(&dir);
                return Err(err.to_string());
            }
        }
        if let Err(err) = fs::write(&dest, bytes) {
            let _ = fs::remove_dir_all(&dir);
            return Err(format!("{}: {err}", dest.display()));
        }
    }
    Ok(Some(dir))
}

fn crate_directory(root: &Path, view: &View, file: &str) -> Option<String> {
    let mut dir = Path::new(file).parent().map(Path::to_path_buf);
    while let Some(current) = dir {
        let manifest = if current.as_os_str().is_empty() {
            "Cargo.toml".to_string()
        } else {
            current
                .join("Cargo.toml")
                .to_string_lossy()
                .replace('\\', "/")
        };
        if blob_exists(root, view, &manifest) {
            return Some(current.to_string_lossy().replace('\\', "/"));
        }
        if current.as_os_str().is_empty() {
            break;
        }
        dir = current.parent().map(Path::to_path_buf);
    }
    None
}

fn rust_in_crate(root: &Path, view: &View, crate_dir: &str) -> Result<Vec<String>, String> {
    let prefix = crate_dir.trim_matches('/');
    let bytes = match view {
        View::Index if prefix.is_empty() => git_bytes(root, &["ls-files", "-z"])?,
        View::Index => git_bytes(root, &["ls-files", "-z", "--", prefix])?,
        View::Revision { head, .. } | View::Merge { head, .. } if prefix.is_empty() => {
            git_bytes(root, &["ls-tree", "-r", "--name-only", "-z", head])?
        }
        View::Revision { head, .. } | View::Merge { head, .. } => git_bytes(
            root,
            &["ls-tree", "-r", "--name-only", "-z", head, "--", prefix],
        )?,
        View::Worktree => return Err("worktree rustfmt does not snapshot".to_string()),
    };
    let mut files = Vec::new();
    for path in String::from_utf8_lossy(&bytes).split('\0') {
        if path.is_empty() || !path.ends_with(".rs") {
            continue;
        }
        if path.split('/').any(|part| part == "target") {
            continue;
        }
        files.push(path.to_string());
    }
    Ok(files)
}

fn expand_modules(
    root: &Path,
    view: &View,
    start: &str,
    files: &mut BTreeSet<String>,
) -> Result<(), String> {
    let mut queue = vec![start.to_string()];
    while let Some(path) = queue.pop() {
        if !path.ends_with(".rs") || !files.insert(path.clone()) {
            continue;
        }
        let Ok(text) = file_text(root, &path, view) else {
            continue;
        };
        let parent = Path::new(&path)
            .parent()
            .unwrap_or(Path::new(""))
            .to_string_lossy()
            .replace('\\', "/");
        for name in module_names(&text) {
            let stem = if parent.is_empty() {
                name
            } else {
                format!("{parent}/{name}")
            };
            for candidate in [format!("{stem}.rs"), format!("{stem}/mod.rs")] {
                if blob_exists(root, view, &candidate) {
                    queue.push(candidate);
                }
            }
        }
    }
    Ok(())
}

/// The files that `#[path = "..."]` names, from the repository root.
fn path_modules(file: &str, text: &str) -> Vec<String> {
    let parent = Path::new(file).parent().unwrap_or(Path::new(""));
    text.lines()
        .filter_map(|line| {
            let named = line
                .trim()
                .strip_prefix("#[path = \"")?
                .strip_suffix("\"]")?;
            let mut parts: Vec<&str> = Vec::new();
            let joined = parent.join(named).to_string_lossy().replace('\\', "/");
            for part in joined.split('/') {
                match part {
                    "" | "." => {}
                    ".." => {
                        parts.pop()?;
                    }
                    part => parts.push(part),
                }
            }
            Some(parts.join("/"))
        })
        .collect()
}

fn module_names(text: &str) -> Vec<String> {
    let mut names = Vec::new();
    for line in text.lines() {
        let trimmed = line.trim();
        if trimmed.starts_with("//") || trimmed.starts_with('#') {
            continue;
        }
        let Some(rest) = trimmed
            .strip_prefix("pub mod ")
            .or_else(|| trimmed.strip_prefix("mod "))
        else {
            continue;
        };
        let rest = rest.trim().trim_end_matches(';').trim();
        if rest.contains('{') || rest.contains(' ') || rest.is_empty() {
            continue;
        }
        if rest
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_')
        {
            names.push(rest.to_string());
        }
    }
    names
}

fn blob_exists(root: &Path, view: &View, path: &str) -> bool {
    file_bytes(root, path, view).is_ok()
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

fn pre_push(root: &Path, quality: &Quality, outgoing: bool) -> i32 {
    let updates = match read_push_updates(root, outgoing) {
        Ok(updates) => updates,
        Err(err) => {
            eprintln!("enedi-check: {err}");
            return 2;
        }
    };
    if updates.is_empty() {
        println!("enedi-check: nothing to push");
        return 0;
    }
    let mut code = 0;
    for update in &updates {
        let one = push_one(root, quality, update);
        if one != 0 {
            code = one;
        }
    }
    code
}

fn read_push_updates(root: &Path, outgoing: bool) -> Result<Vec<RefUpdate>, String> {
    // `--outgoing` is `just check-push`. Git's hook does not pass it, so an
    // empty hook stdin still means Git is not updating any ref.
    if outgoing || std::io::stdin().is_terminal() {
        return synthesize_head_push(root);
    }
    let mut text = String::new();
    std::io::stdin()
        .read_to_string(&mut text)
        .map_err(|err| format!("read push refs: {err}"))?;
    parse_push_lines(&text)
}

fn synthesize_head_push(root: &Path) -> Result<Vec<RefUpdate>, String> {
    let local_sha = git_text(root, &["rev-parse", "HEAD"])?.trim().to_string();
    if local_sha.is_empty() {
        return Err("HEAD has no commit to push".to_string());
    }
    let branch = git_text(root, &["rev-parse", "--abbrev-ref", "HEAD"])?
        .trim()
        .to_string();
    let remote_sha = if git_ok(root, &["rev-parse", "--verify", "--quiet", "@{upstream}"]) {
        git_text(root, &["rev-parse", "@{upstream}"])?
            .trim()
            .to_string()
    } else {
        "0".repeat(local_sha.len())
    };
    Ok(vec![RefUpdate {
        local_ref: format!("refs/heads/{branch}"),
        local_sha,
        remote_ref: format!("refs/heads/{branch}"),
        remote_sha,
    }])
}

fn push_one(repo: &Path, quality: &Quality, update: &RefUpdate) -> i32 {
    if gitops::is_delete(update) {
        println!(
            "enedi-check: {} deletes {}; no content to check",
            update.local_ref, update.remote_ref
        );
        return 0;
    }
    if !git_ok(
        repo,
        &[
            "rev-parse",
            "--verify",
            "--quiet",
            &format!("{}^{{commit}}", update.local_sha),
        ],
    ) {
        eprintln!(
            "enedi-check: {} commit {} is not in this repository",
            update.local_ref, update.local_sha
        );
        return 2;
    }
    let files = match files_in_update(repo, update) {
        Ok(files) => files,
        Err(err) => {
            eprintln!("enedi-check: {err}");
            return 2;
        }
    };
    if !files.iter().any(|path| push_relevant(path, quality)) {
        println!(
            "enedi-check: no pre-push paths changed on {}",
            update.local_ref
        );
        return 0;
    }
    let checkout = match checkout_commit(repo, &update.local_sha) {
        Ok(checkout) => checkout,
        Err(err) => {
            eprintln!("enedi-check: {err}");
            return 2;
        }
    };
    let code = push_tree(repo, &checkout.path, quality, update, &files);
    drop(checkout);
    code
}

fn files_in_update(repo: &Path, update: &RefUpdate) -> Result<Vec<String>, String> {
    let base = if gitops::is_zero_sha(&update.remote_sha) {
        if git_ok(repo, &["rev-parse", "--verify", "--quiet", "origin/main"]) {
            git_text(repo, &["merge-base", "origin/main", &update.local_sha])?
                .trim()
                .to_string()
        } else {
            empty_tree(repo)?
        }
    } else {
        update.remote_sha.clone()
    };
    let raw = git_bytes(
        repo,
        &["diff", "--name-status", "-z", &base, &update.local_sha],
    )?;
    let changes = parse_name_status(&raw)?;
    Ok(all_paths(&changes))
}

fn empty_tree(repo: &Path) -> Result<String, String> {
    let output = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["hash-object", "-t", "tree", "--stdin"])
        .stdin(Stdio::null())
        .output()
        .map_err(|err| format!("git hash-object failed: {err}"))?;
    if !output.status.success() {
        return Err("could not hash an empty tree".to_string());
    }
    let sha = String::from_utf8_lossy(&output.stdout).trim().to_string();
    if sha.is_empty() {
        return Err("could not hash an empty tree".to_string());
    }
    Ok(sha)
}

struct Checkout {
    path: PathBuf,
    repo: PathBuf,
    temporary: bool,
}

impl Drop for Checkout {
    fn drop(&mut self) {
        if !self.temporary {
            return;
        }
        let _ = Command::new("git")
            .arg("-C")
            .arg(&self.repo)
            .args(["worktree", "remove", "--force"])
            .arg(&self.path)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
        let _ = fs::remove_dir_all(&self.path);
    }
}

fn checkout_commit(repo: &Path, sha: &str) -> Result<Checkout, String> {
    let head = git_text(repo, &["rev-parse", "HEAD"])?.trim().to_string();
    if sha == head && worktree_clean(repo) {
        return Ok(Checkout {
            path: repo.to_path_buf(),
            repo: repo.to_path_buf(),
            temporary: false,
        });
    }
    let dir = tempdir::unique_dir("enedi-check-push")?;
    fs::remove_dir(&dir).map_err(|err| format!("prepare {}: {err}", dir.display()))?;
    let output = Command::new("git")
        .arg("-C")
        .arg(repo)
        .args(["worktree", "add", "--detach"])
        .arg(&dir)
        .arg(sha)
        .output()
        .map_err(|err| format!("git worktree add failed to start: {err}"))?;
    if !output.status.success() {
        return Err(format!(
            "could not check out {sha} to validate the push: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        ));
    }
    Ok(Checkout {
        path: dir,
        repo: repo.to_path_buf(),
        temporary: true,
    })
}

fn worktree_clean(root: &Path) -> bool {
    git_ok(root, &["diff", "--quiet", "HEAD"])
        && git_ok(root, &["diff", "--cached", "--quiet"])
        && git_bytes(root, &["ls-files", "--others", "--exclude-standard", "-z"])
            .map(|bytes| bytes.iter().all(|byte| *byte == 0))
            .unwrap_or(false)
}

fn push_tree(
    _repo: &Path,
    root: &Path,
    quality: &Quality,
    update: &RefUpdate,
    files: &[String],
) -> i32 {
    let mut report = Report::new();
    report.note(
        "pre-push",
        format!(
            "{} {}..{}",
            update.local_ref,
            short_sha(&update.remote_sha),
            short_sha(&update.local_sha)
        ),
    );
    if acceptance::touches_acceptance(files, &quality.acceptance.directory) {
        let mut argv = own_command(root, "acceptance");
        argv.push("--revision".to_string());
        argv.push(update.local_sha.clone());
        run_command_check(
            root,
            "acceptance",
            &argv,
            root,
            ACCEPTANCE_LIMIT,
            true,
            &mut report,
        );
    }
    // The register has a limit of its own, so the time it takes is not taken from the checks below.
    let clock = Clock::new(Duration::from_millis(quality.budgets.pre_push_ms));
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
            &own_command(root, "contrast"),
            root,
            clock.left().max(Duration::from_secs(5)),
            true,
            &mut report,
        );
    } else if design_changed {
        report.note(
            "design",
            "design/ changed; contrast was not run because design token files did not change, and the token generator was not run because tokens.css stays unimported",
        );
    }
    let mut saw_lock = false;
    for path in files {
        if path.ends_with("Cargo.lock") {
            saw_lock = true;
            check_lockfile(root, path, &mut report);
        }
    }
    if saw_lock {
        report.advisory(
            "vulnerability-audit",
            "not run here; the dependency-audit workflow runs the network audit",
        );
    }
    fmt_changed(root, files, &["core/", "studio/"], &clock, &mut report);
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
                "not run, pre-push budget elapsed before the crash tests of the store",
            );
        } else {
            let cwd = root.join(&quality.push.persistence_cwd);
            run_command_check(
                root,
                "persistence",
                &quality.push.persistence_command,
                &cwd,
                clock.left(),
                true,
                &mut report,
            );
        }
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
                true,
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
        "not run here; cargo clippy on core can exceed 2 minutes and stays on cargo enedi gate",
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
            // A push of several commits lists a file that a later one moved or removed.
            prefixes.iter().any(|prefix| path.starts_with(prefix))
                && path.ends_with(".rs")
                && root.join(path).is_file()
        })
        .map(|path| Change {
            status: 'M',
            path: path.clone(),
            previous: None,
        })
        .collect();
    if rust.is_empty() {
        return;
    }
    if clock.over() {
        report.skip("rustfmt", "not run, pre-push budget elapsed");
        return;
    }
    run_rustfmt(root, &View::Worktree, &rust, clock.left(), report);
}

fn short_sha(sha: &str) -> String {
    if gitops::is_zero_sha(sha) {
        return "new".to_string();
    }
    sha.chars().take(12).collect()
}

fn cargo_check(root: &Path, label: &str, args: &[&str], clock: &Clock, report: &mut Report) {
    if clock.left() < Duration::from_secs(15) {
        report.skip(label, "not run, pre-push budget elapsed before cargo check");
        return;
    }
    let mut command = Command::new("cargo");
    process::without_cargo_env(&mut command);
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
        report.advisory(
            "cargo-metadata",
            format!("not run, no Cargo.toml beside {path}"),
        );
        return;
    };
    if !root.join(&manifest).exists() {
        report.advisory("cargo-metadata", format!("not run, {manifest} is absent"));
        return;
    }
    let mut command = Command::new("cargo");
    process::without_cargo_env(&mut command);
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
            {
                report.advisory("cargo-metadata", "not run, needs network");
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

fn collect_changes(root: &Path, view: &View) -> Result<Vec<Change>, String> {
    match view {
        View::Index => parse_name_status(&git_bytes(
            root,
            &["diff", "--cached", "--name-status", "-z"],
        )?),
        View::Revision { base, head } => parse_name_status(&git_bytes(
            root,
            &["diff", "--name-status", "-z", base, head],
        )?),
        View::Merge {
            head, diff_mode, ..
        } => parse_name_status(&git_bytes(
            root,
            &["show", "--format=", diff_mode, "--name-status", "-z", head],
        )?),
        View::Worktree => {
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
                        previous: None,
                    });
                }
            }
            Ok(changes)
        }
    }
}

fn diff_text(root: &Path, view: &View, changes: &[Change]) -> Result<String, String> {
    let mut text = match view {
        View::Index => git_text(root, &["diff", "--cached", "-U0", "--no-color"])?,
        View::Revision { base, head } => {
            git_text(root, &["diff", "-U0", "--no-color", base, head])?
        }
        View::Merge {
            head, diff_mode, ..
        } => git_text(
            root,
            &["show", "--format=", diff_mode, "-U0", "--no-color", head],
        )?,
        View::Worktree => {
            if git_ok(root, &["rev-parse", "--verify", "--quiet", "HEAD"]) {
                git_text(root, &["diff", "HEAD", "-U0", "--no-color"])?
            } else {
                git_text(root, &["diff", "--cached", "-U0", "--no-color"])?
            }
        }
    };
    if matches!(view, View::Worktree) {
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

fn object_spec(view: &View, path: &str) -> Option<String> {
    match view {
        View::Index => Some(format!(":{path}")),
        View::Revision { head, .. } | View::Merge { head, .. } => Some(format!("{head}:{path}")),
        View::Worktree => None,
    }
}

fn file_bytes(root: &Path, path: &str, view: &View) -> Result<Vec<u8>, String> {
    if let Some(spec) = object_spec(view, path) {
        return git_bytes(root, &["show", &spec]);
    }
    fs::read(root.join(path)).map_err(|err| err.to_string())
}

fn file_text(root: &Path, path: &str, view: &View) -> Result<String, String> {
    Ok(String::from_utf8_lossy(&file_bytes(root, path, view)?).to_string())
}

fn file_size(root: &Path, path: &str, view: &View) -> Result<u64, String> {
    if let Some(spec) = object_spec(view, path) {
        let text = git_text(root, &["cat-file", "-s", &spec])?;
        return text
            .trim()
            .parse::<u64>()
            .map_err(|_| format!("could not read the size of {path}"));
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
    use super::{conflict_markers, fmt_changed, load_quality, reject_oversized, Clock, Report};
    use std::fs;
    use std::thread;
    use std::time::Duration;

    fn scratch(name: &str) -> std::path::PathBuf {
        crate::tempdir::unique_dir(&format!("enedi-check-{name}")).unwrap()
    }

    #[test]
    fn a_push_formats_the_files_it_leaves_and_skips_the_ones_it_moved() {
        let root = std::env::temp_dir().join(format!("enedi-check-fmt-{}", std::process::id()));
        std::fs::create_dir_all(root.join("core/src")).unwrap();
        std::fs::write(root.join("core/src/new.rs"), "fn  untidy( ){}\n").unwrap();
        let clock = Clock::new(Duration::from_secs(60));
        let failed = |paths: &[&str]| {
            let files: Vec<String> = paths.iter().map(|path| path.to_string()).collect();
            let mut report = Report::new();
            fmt_changed(&root, &files, &["core/"], &clock, &mut report);
            report.finish() != 0
        };
        assert!(!failed(&["core/src/old.rs"]));
        assert!(failed(&["core/src/old.rs", "core/src/new.rs"]));
        std::fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn temporary_directories_do_not_share_a_name() {
        let mut handles = Vec::new();
        for _ in 0..32 {
            handles.push(thread::spawn(|| {
                crate::tempdir::unique_dir("enedi-check-collision")
            }));
        }
        let mut paths = std::collections::BTreeSet::new();
        for handle in handles {
            let path = handle.join().unwrap().unwrap();
            assert!(path.is_dir(), "{}", path.display());
            assert!(paths.insert(path.clone()), "{}", path.display());
        }
        for path in paths {
            let _ = fs::remove_dir_all(path);
        }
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
        assert!(quality
            .size_allowance
            .files
            .iter()
            .any(|file| file.path.ends_with("procedure_tapes.json") && file.max_bytes > 1_048_576));
        assert!(quality
            .python_implementation
            .roots
            .iter()
            .any(|root| root == "site/"));
        assert!(quality
            .python_implementation
            .roots
            .iter()
            .any(|root| root == "engine/"));
    }
}
