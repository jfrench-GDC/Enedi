//! Acceptance register. The locked text is the requirement. Status is not.
//!
//! `locks.json` in the worktree is not the authority. `check` compares the
//! worktree with the trusted base, `origin/main` (the pull-request base on
//! GitHub). Rewriting a requirement and its lock together is rejected. A new
//! approval can name the replacement hash, the approver, and the reason. That
//! file is still the same change; code-owner review is what makes it independent.
//!
//! A requirement may be marked complete only when every required evidence
//! category collects a different test that names the requirement, and each of
//! those tests passes. Two evidence strings that collect the same test do not
//! count. A skip, an empty file, or a missing test id does not count.

use std::collections::{BTreeMap, BTreeSet};
use std::env;
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;
use std::thread;

use serde::{Deserialize, Deserializer};
use sha2::{Digest, Sha256};

use super::evidence::{self, collect_identities, identities_overlap, looks_like_test};

const FILES: [&str; 3] = [
    "docs/acceptance/requirements.yaml",
    "docs/acceptance/locks.json",
    "docs/acceptance/approvals.yaml",
];

#[derive(Debug, Clone, Default)]
pub struct Register {
    pub requirements: Vec<Requirement>,
    pub locks: BTreeMap<String, Lock>,
    pub approvals: Vec<Approval>,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Requirement {
    #[serde(default, deserialize_with = "text")]
    pub id: String,
    #[serde(default, deserialize_with = "text")]
    pub title: String,
    #[serde(default, deserialize_with = "or_empty")]
    pub acceptance: Vec<String>,
    #[serde(default, deserialize_with = "or_empty")]
    pub required_evidence: Vec<String>,
    #[serde(default, deserialize_with = "or_empty")]
    pub evidence: BTreeMap<String, String>,
    #[serde(default, deserialize_with = "text")]
    pub status: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct Lock {
    #[serde(default, deserialize_with = "text")]
    pub acceptance_sha256: String,
    #[serde(default, deserialize_with = "or_empty")]
    pub required_evidence: Vec<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, PartialOrd, Ord, Deserialize)]
pub struct Approval {
    #[serde(default, deserialize_with = "text")]
    pub id: String,
    #[serde(default, deserialize_with = "text")]
    pub action: String,
    #[serde(default, deserialize_with = "text")]
    pub acceptance_sha256: String,
    #[serde(default, deserialize_with = "text")]
    pub approver: String,
    #[serde(default, deserialize_with = "text")]
    pub reason: String,
    #[serde(default, deserialize_with = "or_empty")]
    pub evidence_change: bool,
}

#[derive(Default, Deserialize)]
struct RequirementFile {
    #[serde(default, deserialize_with = "or_empty")]
    requirements: Vec<Requirement>,
}

#[derive(Default, Deserialize)]
struct ApprovalFile {
    #[serde(default, deserialize_with = "or_empty")]
    approvals: Vec<Approval>,
}

/// An id such as 24 is a number to YAML. An empty key is nothing.
fn text<'de, D: Deserializer<'de>>(from: D) -> Result<String, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Scalar {
        Text(String),
        Whole(i64),
        Number(f64),
        Flag(bool),
    }
    Ok(match Option::<Scalar>::deserialize(from)? {
        None => String::new(),
        Some(Scalar::Text(value)) => value,
        Some(Scalar::Whole(value)) => value.to_string(),
        Some(Scalar::Number(value)) => value.to_string(),
        Some(Scalar::Flag(value)) => value.to_string(),
    })
}

fn or_empty<'de, D: Deserializer<'de>, T: Default + Deserialize<'de>>(
    from: D,
) -> Result<T, D::Error> {
    Ok(Option::<T>::deserialize(from)?.unwrap_or_default())
}

impl Approval {
    fn removes(&self) -> bool {
        self.action == "remove"
    }

    fn signed(&self) -> bool {
        !self.approver.is_empty() && !self.reason.is_empty()
    }

    /// Leaving the action out means a replacement.
    fn normal(&self) -> Self {
        let mut same = self.clone();
        if same.action.is_empty() {
            same.action = "replace".to_string();
        }
        same
    }

    fn grants_wording(&self, id: &str, digest: &str) -> bool {
        self.id == id && !self.removes() && self.acceptance_sha256 == digest && self.signed()
    }

    fn grants_evidence(&self, id: &str, digest: &str) -> bool {
        self.id == id && self.evidence_change && self.acceptance_sha256 == digest && self.signed()
    }

    fn grants_removal(&self, id: &str) -> bool {
        self.id == id && self.removes() && self.signed()
    }
}

pub fn acceptance_sha(lines: &[String]) -> String {
    Sha256::digest(lines.join("\n").trim().as_bytes())
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect()
}

fn name(id: &str) -> &str {
    if id.is_empty() {
        "?"
    } else {
        id
    }
}

/// A lock without a hash or without categories holds nothing.
fn lock<'a>(locks: &'a BTreeMap<String, Lock>, id: &str) -> Option<&'a Lock> {
    locks
        .get(id)
        .filter(|lock| !lock.acceptance_sha256.is_empty() && !lock.required_evidence.is_empty())
}

fn usable_approvals(approvals: &[Approval], errors: &mut Vec<String>) -> Vec<Approval> {
    let mut usable = Vec::new();
    for item in approvals {
        let id = name(&item.id);
        if !item.signed() {
            errors.push(format!("{id}: approval needs an approver and a reason"));
        } else if !item.removes() && item.acceptance_sha256.is_empty() {
            errors.push(format!("{id}: approval needs the new acceptance hash"));
        } else {
            usable.push(item.clone());
        }
    }
    usable
}

/// Approvals that are not already on the trusted base.
///
/// A copy of a historical approval does not count as a new review. Editing
/// or deleting a historical approval is rejected.
fn fresh_approvals(
    current: &[Approval],
    base: &[Approval],
    errors: &mut Vec<String>,
) -> Vec<Approval> {
    let current: BTreeSet<Approval> = current.iter().map(Approval::normal).collect();
    let base: BTreeSet<Approval> = base.iter().map(Approval::normal).collect();
    let changed: BTreeSet<&str> = base
        .difference(&current)
        .map(|item| name(&item.id))
        .collect();
    errors.extend(
        changed
            .iter()
            .map(|id| format!("{id}: approval record was changed")),
    );
    current.difference(&base).cloned().collect()
}

fn against_base(now: &Register, base: &Register, errors: &mut Vec<String>) {
    let fresh = fresh_approvals(&now.approvals, &base.approvals, errors);
    let current: BTreeMap<&str, &Requirement> = now
        .requirements
        .iter()
        .map(|item| (item.id.as_str(), item))
        .collect();
    let ids: BTreeSet<&str> = base
        .locks
        .keys()
        .map(String::as_str)
        .chain(base.requirements.iter().map(|item| item.id.as_str()))
        .filter(|id| !id.is_empty())
        .collect();
    for id in ids {
        let Some(item) = current.get(id) else {
            if !fresh.iter().any(|grant| grant.grants_removal(id)) {
                errors.push(format!("{id}: requirement was removed without approval"));
            }
            continue;
        };
        let Some(before) = lock(&base.locks, id) else {
            errors.push(format!("{id}: trusted base lock is missing"));
            continue;
        };
        if item.acceptance.is_empty() {
            continue;
        }
        let digest = acceptance_sha(&item.acceptance);
        if digest != before.acceptance_sha256
            && !fresh.iter().any(|grant| grant.grants_wording(id, &digest))
        {
            errors.push(format!(
                "{id}: acceptance text does not match the trusted base and has no new approval"
            ));
        }
        if item.required_evidence != before.required_evidence
            && !fresh.iter().any(|grant| grant.grants_evidence(id, &digest))
        {
            errors.push(format!(
                "{id}: required evidence categories do not match the trusted base"
            ));
        }
        match lock(&now.locks, id) {
            None => errors.push(format!(
                "{id}: acceptance text does not match the lock and has no approval"
            )),
            Some(held) if held.acceptance_sha256 != digest => errors.push(format!(
                "{id}: lock hash does not match the acceptance text"
            )),
            Some(_) => {}
        }
    }
}

fn evidence_file(root: &Path, file: &str) -> Option<PathBuf> {
    let path = Path::new(file);
    if file.is_empty()
        || file.starts_with(['/', '\\'])
        || path.is_absolute()
        || path.components().any(|part| part == Component::ParentDir)
    {
        return None;
    }
    let found = root.join(path).canonicalize().ok()?;
    (found.starts_with(root.canonicalize().ok()?) && found.is_file()).then_some(found)
}

fn evidence_error(id: &str, category: &str, spec: &str, root: &Path) -> Option<String> {
    let named = evidence::split(spec).filter(|named| looks_like_test(named.file));
    let Some(named) = named else {
        return Some(format!(
            "{id}: {category} must be a test file that names {id}"
        ));
    };
    let parts = evidence::parts(named.file);
    let has_crate = parts
        .first()
        .is_some_and(|folder| root.join(folder).join("Cargo.toml").is_file());
    if named.test.is_none() || !has_crate {
        return Some(format!("{id}: {category} needs a crate test name"));
    }
    let Some(found) = evidence_file(root, named.file) else {
        return Some(format!("{id}: marked complete without {category}"));
    };
    let text = fs::read(found).unwrap_or_default();
    if !String::from_utf8_lossy(&text).contains(id) {
        return Some(format!("{id}: {category} does not name {id}"));
    }
    None
}

/// An earlier commit may name a pytest, the evidence of its day. Nothing here can run
/// one, so this reads only that the file was there in that commit and names the
/// requirement. `None` when the spec is no pytest.
fn older_evidence(
    root: &Path,
    commit: &str,
    id: &str,
    category: &str,
    spec: &str,
) -> Option<Option<String>> {
    let file = spec.split("::").next().unwrap_or(spec);
    let name = file.rsplit('/').next().unwrap_or(file);
    if spec.starts_with("cargo:") || !name.ends_with(".py") || !name.contains("test") {
        return None;
    }
    let held = git_show(root, &format!("{commit}:{file}")).is_ok_and(|text| text.contains(id));
    Some((!held).then(|| format!("{id}: {category} does not name {id}")))
}

pub type Runner<'a> = &'a (dyn Fn(&Path, &str) -> evidence::Verdict + Sync);

/// `work` for each item, several side by side, with the results in the same order.
fn side_by_side<T: Send>(items: &[String], work: &(dyn Fn(&str) -> T + Sync)) -> Vec<T> {
    let next = AtomicUsize::new(0);
    let done = Mutex::new(Vec::new());
    let workers = thread::available_parallelism()
        .map_or(1, usize::from)
        .min(items.len());
    thread::scope(|scope| {
        for _ in 0..workers {
            scope.spawn(|| loop {
                let at = next.fetch_add(1, Ordering::Relaxed);
                let Some(item) = items.get(at) else { break };
                let result = work(item);
                done.lock().expect("no worker panics").push((at, result));
            });
        }
    });
    let mut done = done.into_inner().expect("no worker panics");
    done.sort_by_key(|(at, _)| *at);
    done.into_iter().map(|(_, result)| result).collect()
}

/// A requirement's id with the category and the spec of each piece of evidence.
type Named = (String, Vec<(String, String)>);

/// Collect every named test, then run each one that no other category uses.
///
/// Each piece of evidence is its own process, so several run side by side.
/// The browser evidence shares one pair of web servers and runs on its own.
fn run_named_evidence(complete: &[Named], root: &Path, run: Runner, errors: &mut Vec<String>) {
    let specs: Vec<String> = complete
        .iter()
        .flat_map(|(_, named)| named.iter().map(|(_, spec)| spec.clone()))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let nodes = side_by_side(&specs, &|spec| collect_identities(root, spec));
    let nodes: BTreeMap<&String, BTreeSet<String>> = specs.iter().zip(nodes).collect();
    let mut wanted: Vec<(&String, &String, &String)> = Vec::new();
    for (id, named) in complete {
        let mut collected: Vec<(&String, &String)> = Vec::new();
        for (category, spec) in named {
            let prior = collected
                .iter()
                .find(|(_, earlier)| identities_overlap(&nodes[spec], &nodes[*earlier]));
            if let Some((prior, _)) = prior {
                errors.push(format!(
                    "{id}: {category} reuses a test already collected for {prior}"
                ));
                continue;
            }
            collected.push((category, spec));
            wanted.push((id, category, spec));
        }
    }
    // Two requirements may name one test. It is the same run for both.
    let once: BTreeSet<&String> = wanted.iter().map(|(_, _, spec)| *spec).collect();
    let (browser, others): (Vec<String>, Vec<String>) =
        once.into_iter().cloned().partition(|spec| {
            evidence::split(spec).is_some_and(|named| named.file.starts_with("e2e/"))
        });
    let mut results: BTreeMap<String, evidence::Verdict> = BTreeMap::new();
    let judged = side_by_side(&others, &|spec| run(root, spec));
    results.extend(others.into_iter().zip(judged));
    for spec in browser {
        let judged = run(root, &spec);
        results.insert(spec, judged);
    }
    for (id, category, spec) in wanted {
        if let Err(detail) = &results[spec] {
            errors.push(format!("{id}: {category} {detail}"));
        }
    }
}

/// Every problem with a register. `run` is `None` to leave the evidence tests to another
/// run, and `earlier` is the commit of the register when later commits follow it.
fn validate_at(
    now: &Register,
    base: Option<&Register>,
    root: &Path,
    run: Option<Runner>,
    earlier: Option<&str>,
) -> Vec<String> {
    let mut errors = Vec::new();
    let usable = usable_approvals(&now.approvals, &mut errors);
    if let Some(base) = base {
        against_base(now, base, &mut errors);
    }
    let mut seen: BTreeSet<&str> = BTreeSet::new();
    let mut complete: Vec<Named> = Vec::new();
    for item in &now.requirements {
        let id = name(&item.id);
        if !seen.insert(id) {
            errors.push(format!("{id}: duplicate id"));
        }
        if item.acceptance.is_empty() {
            errors.push(format!("{id}: acceptance text is missing"));
            continue;
        }
        let unlocked =
            || format!("{id}: acceptance text does not match the lock and has no approval");
        let Some(held) = lock(&now.locks, id) else {
            errors.push(unlocked());
            continue;
        };
        let digest = acceptance_sha(&item.acceptance);
        if held.acceptance_sha256 != digest
            && !usable.iter().any(|grant| grant.grants_wording(id, &digest))
        {
            errors.push(unlocked());
        }
        if item.required_evidence.is_empty() {
            errors.push(format!("{id}: required evidence categories are missing"));
        } else if item.required_evidence != held.required_evidence
            && !usable
                .iter()
                .any(|grant| grant.id == id && grant.evidence_change)
        {
            errors.push(format!(
                "{id}: required evidence categories do not match the lock"
            ));
        }
        if item.status != "complete" {
            continue;
        }
        let mut used: BTreeSet<&str> = BTreeSet::new();
        let mut named = Vec::new();
        for category in &item.required_evidence {
            let spec = item.evidence.get(category).filter(|spec| !spec.is_empty());
            let Some(spec) = spec else {
                errors.push(format!("{id}: marked complete without {category}"));
                continue;
            };
            if !used.insert(spec) {
                errors.push(format!(
                    "{id}: {category} reuses evidence already used for another category"
                ));
            } else if let Some(problem) = earlier
                .and_then(|commit| older_evidence(root, commit, id, category, spec))
                .unwrap_or_else(|| evidence_error(id, category, spec, root))
            {
                errors.push(problem);
            } else {
                named.push((category.clone(), spec.clone()));
            }
        }
        complete.push((id.to_string(), named));
    }
    if let Some(run) = run {
        run_named_evidence(&complete, root, run, &mut errors);
    }
    if base.is_none() {
        for id in now.locks.keys() {
            if !seen.contains(id.as_str())
                && !usable
                    .iter()
                    .any(|grant| grant.id == *id && grant.removes())
            {
                errors.push(format!("{id}: requirement was removed without approval"));
            }
        }
    }
    errors
}

/// Which copy of the register to read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    Worktree,
    /// The index blobs, including a file whose worktree copy was restored.
    Index,
    Revision(String),
}

fn read(source: &dyn Fn(&str) -> Result<String, String>) -> Result<Register, String> {
    let [requirements, locks, approvals] = FILES;
    let bad = |path: &str, err: String| format!("{path}: {err}");
    let file: RequirementFile = serde_yaml::from_str(&source(requirements)?)
        .map_err(|err| bad(requirements, err.to_string()))?;
    let held: BTreeMap<String, Lock> =
        serde_json::from_str(&source(locks)?).map_err(|err| bad(locks, err.to_string()))?;
    let granted: Option<ApprovalFile> =
        serde_yaml::from_str(&source(approvals)?).map_err(|err| bad(approvals, err.to_string()))?;
    Ok(Register {
        requirements: file.requirements,
        locks: held,
        approvals: granted.unwrap_or_default().approvals,
    })
}

fn git_text(root: &Path, args: &[&str]) -> Option<String> {
    let output = Command::new("git")
        .args(args)
        .current_dir(root)
        .output()
        .ok()?;
    let said = String::from_utf8(output.stdout).ok()?;
    output.status.success().then(|| said.trim().to_string())
}

fn git_show(root: &Path, object: &str) -> Result<String, String> {
    let output = Command::new("git")
        .args(["show", object])
        .current_dir(root)
        .output()
        .map_err(|err| format!("git show {object}: {err}"))?;
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr);
        return Err(format!("git show {object}: {}", detail.trim()));
    }
    String::from_utf8(output.stdout).map_err(|_| format!("{object} is not text"))
}

pub fn load(root: &Path, source: &Source) -> Result<Register, String> {
    let (what, register) = match source {
        Source::Worktree => (
            "acceptance register could not be read".to_string(),
            read(&|path| {
                fs::read_to_string(root.join(path)).map_err(|err| format!("{path}: {err}"))
            }),
        ),
        Source::Index => (
            "staged acceptance register could not be read".to_string(),
            read(&|path| git_show(root, &format!(":{path}"))),
        ),
        Source::Revision(rev) => {
            let rev = safe_rev(rev)?;
            (
                format!("acceptance register at {rev} could not be read"),
                read(&|path| git_show(root, &format!("{rev}:{path}"))),
            )
        }
    };
    register.map_err(|err| format!("{what}: {err}"))
}

const NO_BASE: &str = "trusted base revision is unavailable";

fn safe_rev(rev: &str) -> Result<String, String> {
    let plain = |ch: char| ch.is_ascii_alphanumeric() || "._/-".contains(ch);
    if rev.is_empty() || rev.starts_with('-') || rev.contains("..") || !rev.chars().all(plain) {
        return Err(NO_BASE.to_string());
    }
    Ok(rev.to_string())
}

fn rev_exists(root: &Path, rev: &str) -> bool {
    Command::new("git")
        .args(["rev-parse", "--verify", "--quiet", rev])
        .current_dir(root)
        .output()
        .is_ok_and(|output| output.status.success())
}

/// The revision a lock change is judged against.
///
/// `origin/main` wins over `ACCEPTANCE_BASE` so a local override cannot
/// point the checker at the commit that contains the rewrite. GitHub Actions
/// uses the pull-request base when that ref exists in this checkout.
/// `ACCEPTANCE_BASE` is only for a repository that has no `origin/main`.
fn resolve_base(root: &Path, variable: &dyn Fn(&str) -> Option<String>) -> Result<String, String> {
    if let Some(base) = variable("GITHUB_BASE_REF") {
        let candidate = safe_rev(&format!("origin/{base}"))?;
        if rev_exists(root, &candidate) {
            return Ok(candidate);
        }
    }
    if rev_exists(root, "origin/main") {
        return Ok("origin/main".to_string());
    }
    if let Some(chosen) = variable("ACCEPTANCE_BASE") {
        return safe_rev(&chosen);
    }
    if rev_exists(root, "main") {
        return Ok("main".to_string());
    }
    Err(NO_BASE.to_string())
}

fn from_environment(name: &str) -> Option<String> {
    env::var(name).ok().filter(|value| !value.is_empty())
}

/// `record_only` reads the wording, locks, approvals and evidence names, and leaves
/// the evidence tests to another run.
pub fn check(root: &Path, source: &Source, record_only: bool) -> Vec<String> {
    check_with(root, source, record_only, &from_environment)
}

fn check_with(
    root: &Path,
    source: &Source,
    record_only: bool,
    variable: &dyn Fn(&str) -> Option<String>,
) -> Vec<String> {
    let now = match load(root, source) {
        Ok(now) => now,
        Err(err) => return vec![err],
    };
    let base = resolve_base(root, variable)
        .and_then(|rev| load(root, &Source::Revision(rev)))
        .map_err(|err| match err.as_str() {
            NO_BASE => err,
            _ => format!("{NO_BASE}: {err}"),
        });
    let base = match base {
        Ok(base) => base,
        Err(err) => return vec![err],
    };
    let run: Option<Runner> = if record_only {
        None
    } else {
        Some(&evidence::run)
    };
    // What is checked out has to name evidence that runs today.
    let commit = |rev: &str| {
        git_text(
            root,
            &["rev-parse", "--verify", &format!("{rev}^{{commit}}")],
        )
    };
    let earlier = match source {
        Source::Revision(rev) if record_only && commit(rev) != commit("HEAD") => Some(rev.as_str()),
        _ => None,
    };
    validate_at(&now, Some(&base), root, run, earlier)
}

/// `[--index | --revision COMMIT] [--record-only]`
pub fn main(root: &Path, args: &[String]) -> Result<i32, String> {
    let mut source = Source::Worktree;
    let mut record_only = false;
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        let chosen = match arg.as_str() {
            "--record-only" => {
                record_only = true;
                continue;
            }
            "--index" => Source::Index,
            "--revision" => Source::Revision(
                rest.next()
                    .ok_or("acceptance: --revision needs a commit")?
                    .clone(),
            ),
            other => return Err(format!("acceptance: unknown argument {other}")),
        };
        if source != Source::Worktree {
            return Err("acceptance reads the index or one revision, not both".to_string());
        }
        source = chosen;
    }
    let errors = check(root, &source, record_only);
    if !errors.is_empty() {
        println!("{}", errors.join("\n"));
        return Ok(1);
    }
    println!(
        "{}",
        if record_only {
            "acceptance record holds, evidence not run"
        } else {
            "acceptance register holds"
        }
    );
    Ok(0)
}

#[cfg(test)]
#[path = "register_tests.rs"]
pub mod tests;
