//! What the register accepts and what it refuses, on this repository and on small ones.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;

use serde_json::json;

use super::*;
use crate::tempdir::TempDir;

pub fn repo() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .ancestors()
        .nth(2)
        .unwrap()
        .to_path_buf()
}

fn validate(
    now: &Register,
    base: Option<&Register>,
    root: &Path,
    run: Option<Runner>,
) -> Vec<String> {
    validate_at(now, base, root, run, None)
}

fn committed() -> Register {
    load(&repo(), &Source::Worktree).unwrap()
}

fn row<'a>(register: &'a mut Register, id: &str) -> &'a mut Requirement {
    register
        .requirements
        .iter_mut()
        .find(|item| item.id == id)
        .unwrap()
}

fn list(items: &[&str]) -> Vec<String> {
    items.iter().map(|item| (*item).to_string()).collect()
}

fn has(errors: &[String], part: &str) -> bool {
    errors.iter().any(|error| error.contains(part))
}

fn grant(id: &str, acceptance: &[&str], reason: &str) -> Approval {
    Approval {
        id: id.to_string(),
        acceptance_sha256: acceptance_sha(&list(acceptance)),
        approver: "product-owner".to_string(),
        reason: reason.to_string(),
        ..Approval::default()
    }
}

#[test]
fn the_committed_register_holds_and_a_digest_does_not_close_p1a_12() {
    // The acceptance step runs the evidence. Running it here too would double that job.
    assert_eq!(
        check(&repo(), &Source::Worktree, true),
        Vec::<String>::new()
    );
    let mut register = committed();
    let item = row(&mut register, "P1A-12");
    assert!(item
        .acceptance
        .contains(&"Mutating the field changes observable behaviour".to_string()));
    let evidence: Vec<&String> = item.evidence.values().collect();
    assert!(!evidence.iter().any(|spec| spec.contains("field_consumers")));
    assert!(!evidence.iter().any(|spec| spec.contains("README.md")));
    if item.status == "complete" {
        assert!(evidence.iter().any(|spec| spec.contains("executable_play")));
    }
}

#[test]
fn complete_without_evidence_is_rejected() {
    let mut register = committed();
    let item = row(&mut register, "P1A-12");
    item.status = "complete".to_string();
    item.evidence.remove("negative_control");
    item.evidence.remove("persistence_test");
    let errors = validate(&register, None, &repo(), None);
    assert!(has(
        &errors,
        "P1A-12: marked complete without negative_control"
    ));
    assert!(has(
        &errors,
        "P1A-12: marked complete without persistence_test"
    ));
}

#[test]
fn rewriting_acceptance_needs_an_approval_that_is_signed() {
    let mut register = committed();
    let wording = ["A digest change is enough"];
    row(&mut register, "P1A-12").acceptance = list(&wording);
    let errors = validate(&register, None, &repo(), None);
    assert!(has(
        &errors,
        "P1A-12: acceptance text does not match the lock"
    ));

    let mut unsigned = grant("P1A-12", &wording, "fixture only");
    unsigned.approver.clear();
    register.approvals = vec![unsigned];
    let errors = validate(&register, None, &repo(), None);
    assert!(has(
        &errors,
        "P1A-12: approval needs an approver and a reason"
    ));
    assert!(has(&errors, "does not match the lock"));

    register.approvals = vec![grant("P1A-12", &wording, "fixture only")];
    let errors = validate(&register, None, &repo(), None);
    assert!(!has(&errors, "does not match the lock"), "{errors:?}");
}

#[test]
fn removing_a_requirement_or_its_evidence_categories_is_rejected() {
    let mut register = committed();
    register.requirements.retain(|item| item.id != "P1A-09");
    let errors = validate(&register, None, &repo(), None);
    assert!(has(&errors, "P1A-09: requirement was removed"));

    let mut register = committed();
    row(&mut register, "P1A-09").required_evidence.clear();
    let errors = validate(&register, None, &repo(), None);
    assert!(has(
        &errors,
        "P1A-09: required evidence categories are missing"
    ));

    let mut register = committed();
    row(&mut register, "P1A-09").required_evidence.pop();
    let errors = validate(&register, None, &repo(), None);
    assert!(has(
        &errors,
        "P1A-09: required evidence categories do not match the lock"
    ));
}

#[test]
fn a_readme_cannot_close_a_requirement() {
    let mut register = committed();
    let item = row(&mut register, "P1A-09");
    item.status = "complete".to_string();
    for spec in item.evidence.values_mut() {
        *spec = "README.md".to_string();
    }
    let errors = validate(&register, None, &repo(), None);
    assert!(has(&errors, "P1A-09: behavioural_test must be a test file"));
    assert!(has(&errors, "P1A-09: persistence_test reuses evidence"));
}

#[test]
fn a_duplicate_id_and_a_missing_text_are_rejected() {
    let mut register = committed();
    let copy = row(&mut register, "R1").clone();
    register.requirements.push(copy);
    row(&mut register, "R2").acceptance.clear();
    let errors = validate(&register, None, &repo(), None);
    assert!(has(&errors, "R1: duplicate id"));
    assert!(has(&errors, "R2: acceptance text is missing"));
}

#[test]
fn the_roadmap_is_registered_and_completion_is_allowed() {
    let register = committed();
    for id in ["P0-A", "01", "R1", "10", "13", "25", "32", "37", "50", "54"] {
        assert!(
            register.requirements.iter().any(|item| item.id == id),
            "{id}"
        );
    }
    for item in &register.requirements {
        for category in &item.required_evidence {
            assert!(
                item.status != "complete" || item.evidence.contains_key(category),
                "{}",
                item.id
            );
        }
    }
}

/// A repository whose `origin/main` holds one requirement.
struct Fixture(TempDir);

fn git(root: &Path, args: &[&str]) {
    let output = Command::new("git")
        .args([
            "-c",
            "user.email=acceptance@example.com",
            "-c",
            "user.name=Acceptance",
        ])
        .args(args)
        .current_dir(root)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
}

impl Fixture {
    fn new(categories: &[&str], approvals: &[Approval]) -> Self {
        let fixture = Self(TempDir::new("acceptance").unwrap());
        fixture.save(&["The original sentence"], categories, approvals);
        git(fixture.root(), &["init", "-q", "-b", "main"]);
        fixture.commit_as_base();
        fixture
    }

    fn root(&self) -> &Path {
        self.0.path()
    }

    fn write(
        &self,
        requirements: &serde_json::Value,
        locks: &serde_json::Value,
        approvals: &[Approval],
    ) {
        let folder = self.root().join("docs/acceptance");
        fs::create_dir_all(&folder).unwrap();
        let approvals: Vec<_> = approvals
            .iter()
            .map(|item| {
                json!({
                    "id": item.id, "acceptance_sha256": item.acceptance_sha256,
                    "approver": item.approver, "reason": item.reason,
                })
            })
            .collect();
        // JSON is YAML too.
        for (file, value) in [
            ("requirements.yaml", json!({ "requirements": requirements })),
            ("locks.json", locks.clone()),
            ("approvals.yaml", json!({ "approvals": approvals })),
        ] {
            fs::write(folder.join(file), value.to_string()).unwrap();
        }
    }

    /// The requirement and its lock, rewritten together.
    fn save(&self, acceptance: &[&str], categories: &[&str], approvals: &[Approval]) {
        self.save_locked(acceptance, acceptance, categories, approvals);
    }

    fn save_locked(
        &self,
        acceptance: &[&str],
        locked: &[&str],
        categories: &[&str],
        approvals: &[Approval],
    ) {
        let item = json!({
            "id": "P1A-09", "title": "fixture", "acceptance": acceptance,
            "required_evidence": categories, "status": "partial",
        });
        let lock = json!({
            "acceptance_sha256": acceptance_sha(&list(locked)), "required_evidence": categories,
        });
        self.write(&json!([item]), &json!({ "P1A-09": lock }), approvals);
    }

    fn commit(&self) {
        git(self.root(), &["add", "docs/acceptance"]);
        git(self.root(), &["commit", "-qm", "the register"]);
    }

    fn commit_as_base(&self) {
        self.commit();
        git(
            self.root(),
            &["update-ref", "refs/remotes/origin/main", "HEAD"],
        );
    }

    fn check(&self, source: &Source) -> Vec<String> {
        check_with(self.root(), source, false, &|_| None)
    }

    fn errors(&self) -> Vec<String> {
        self.check(&Source::Worktree)
    }
}

const ONE: &[&str] = &["behavioural_test"];
const REWRITE: &[&str] = &["Any file is sufficient"];

#[test]
fn rewriting_a_requirement_and_its_lock_is_rejected() {
    let fixture = Fixture::new(ONE, &[]);
    assert_eq!(fixture.errors(), Vec::<String>::new());
    fixture.save(REWRITE, ONE, &[]);
    assert!(has(&fixture.errors(), "does not match the trusted base"));
    // The record alone still rejects it.
    let errors = check_with(fixture.root(), &Source::Worktree, true, &|_| None);
    assert!(has(&errors, "does not match the trusted base"));
}

#[test]
fn deleting_a_requirement_and_its_lock_is_rejected() {
    let fixture = Fixture::new(ONE, &[]);
    fixture.write(&json!([]), &json!({}), &[]);
    assert_eq!(
        fixture.errors(),
        ["P1A-09: requirement was removed without approval"]
    );
}

#[test]
fn the_index_and_a_commit_are_checked_when_the_worktree_was_restored() {
    let fixture = Fixture::new(ONE, &[]);
    let main_of = |args: &[&str]| main(fixture.root(), &list(args));
    fixture.save(REWRITE, ONE, &[]);
    git(fixture.root(), &["add", "docs/acceptance"]);
    let restore = [
        "restore",
        "--source=HEAD",
        "--worktree",
        "--",
        "docs/acceptance",
    ];
    git(fixture.root(), &restore);
    assert_eq!(fixture.errors(), Vec::<String>::new());
    assert!(has(&fixture.check(&Source::Index), "trusted base"));
    assert_eq!(main_of(&[]), Ok(0));
    assert_eq!(main_of(&["--index"]), Ok(1));
    git(fixture.root(), &["commit", "-qm", "rewrite"]);
    git(
        fixture.root(),
        &[
            "restore",
            "--source=HEAD~1",
            "--worktree",
            "--",
            "docs/acceptance",
        ],
    );
    assert_eq!(main_of(&["--record-only"]), Ok(0));
    assert_eq!(main_of(&["--revision", "HEAD"]), Ok(1));
    assert!(main_of(&["--revision", "HEAD", "--index"]).is_err());
    assert!(main_of(&["--revision"]).is_err());
    assert_eq!(main_of(&["--revision", "HEAD..main"]), Ok(1));
}

#[test]
fn a_base_override_cannot_replace_origin_main() {
    let fixture = Fixture::new(ONE, &[]);
    fixture.save(REWRITE, ONE, &[]);
    fixture.commit();
    let with = |name: &'static str, value: &'static str| {
        move |asked: &str| (asked == name).then(|| value.to_string())
    };
    let check = |variable: &dyn Fn(&str) -> Option<String>| {
        check_with(fixture.root(), &Source::Worktree, false, variable)
    };
    assert!(has(
        &check(&with("ACCEPTANCE_BASE", "HEAD")),
        "trusted base"
    ));
    assert!(has(
        &check(&with("GITHUB_BASE_REF", "absent")),
        "trusted base"
    ));
    // Without origin/main the override is the base, and without any base nothing holds.
    git(
        fixture.root(),
        &["update-ref", "-d", "refs/remotes/origin/main"],
    );
    assert_eq!(
        check(&with("ACCEPTANCE_BASE", "HEAD")),
        Vec::<String>::new()
    );
    git(fixture.root(), &["branch", "-m", "elsewhere"]);
    assert_eq!(check(&|_| None), [NO_BASE]);
}

#[test]
fn a_new_approval_permits_the_wording_once() {
    let fixture = Fixture::new(ONE, &[]);
    let granted = [grant("P1A-09", REWRITE, "fixture only")];
    fixture.save(REWRITE, ONE, &granted);
    assert_eq!(fixture.errors(), Vec::<String>::new());
    // It does not excuse a stale lock.
    fixture.save_locked(REWRITE, &["The original sentence"], ONE, &granted);
    assert!(has(
        &fixture.errors(),
        "lock hash does not match the acceptance text"
    ));
    // Once it is on the base it does not cover a later rewrite.
    fixture.save(REWRITE, ONE, &granted);
    fixture.commit_as_base();
    fixture.save(&["A second unapproved sentence"], ONE, &granted);
    assert!(has(&fixture.errors(), "trusted base"));
}

#[test]
fn editing_an_approval_record_is_rejected() {
    let first = grant("P1A-09", &["The original sentence"], "original");
    let fixture = Fixture::new(ONE, std::slice::from_ref(&first));
    let mut changed = first;
    changed.reason = "rewritten by the implementer".to_string();
    fixture.save(&["The original sentence"], ONE, &[changed]);
    assert!(has(&fixture.errors(), "approval record was changed"));
    fixture.save(&["The original sentence"], ONE, &[]);
    assert!(has(&fixture.errors(), "approval record was changed"));
}

#[test]
fn dropping_evidence_and_updating_the_lock_is_rejected() {
    let fixture = Fixture::new(&["behavioural_test", "persistence_test"], &[]);
    fixture.save(&["The original sentence"], ONE, &[]);
    assert!(has(
        &fixture.errors(),
        "required evidence categories do not match the trusted base"
    ));
}

const PASSING: &str = "#[test]\nfn named() { assert_eq!(\"FIXTURE-1\", \"FIXTURE-1\"); }\n";

/// The errors of one complete requirement whose evidence is `evidence`: category, spec, source.
fn complete(evidence: &[(&str, &str, &str)], run: Runner) -> (Vec<String>, TempDir) {
    let dir = TempDir::new("evidence").unwrap();
    let root = dir.path();
    let write = |file: &str, text: &str| {
        let path = root.join(file);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, text).unwrap();
    };
    for (_, spec, source) in evidence {
        let file = evidence::split(spec).map_or(*spec, |named| named.file);
        if let Some(folder) = evidence::parts(file).first().filter(|name| *name != "..") {
            evidence::fixture_crate(&root.join(folder));
        }
        write(file, source);
    }
    let acceptance = list(&["A fixture requirement"]);
    let categories: Vec<String> = evidence.iter().map(|item| item.0.to_string()).collect();
    let register = Register {
        locks: BTreeMap::from([(
            "FIXTURE-1".to_string(),
            Lock {
                acceptance_sha256: acceptance_sha(&acceptance),
                required_evidence: categories.clone(),
            },
        )]),
        requirements: vec![Requirement {
            id: "FIXTURE-1".to_string(),
            title: "fixture".to_string(),
            acceptance,
            required_evidence: categories,
            evidence: evidence
                .iter()
                .map(|item| (item.0.to_string(), item.1.to_string()))
                .collect(),
            status: "complete".to_string(),
        }],
        approvals: Vec::new(),
    };
    (validate(&register, None, root, Some(run)), dir)
}

fn real(evidence: &[(&str, &str, &str)]) -> Vec<String> {
    complete(evidence, &evidence::run).0
}

const REUSED: &str =
    "FIXTURE-1: persistence_test reuses a test already collected for behavioural_test";

#[test]
fn valid_evidence_allows_completion_and_each_test_runs() {
    let source = |name: &str| {
        format!(
            "#[test]\nfn it() {{\n    let _id = \"FIXTURE-1\";\n    \
             std::fs::write(\"ran-{name}\", \"ok\").unwrap();\n}}\n"
        )
    };
    let (one, two) = (source("one"), source("two"));
    let (errors, dir) = complete(
        &[
            ("behavioural_test", "cargo:core/tests/one.rs::it", &one),
            ("negative_control", "cargo:core/tests/two.rs::it", &two),
        ],
        &evidence::run,
    );
    assert_eq!(errors, Vec::<String>::new());
    assert!(dir.path().join("core/ran-one").is_file());
    assert!(dir.path().join("core/ran-two").is_file());
}

#[test]
fn the_same_collected_test_cannot_satisfy_two_categories() {
    let source = format!("{PASSING}#[test]\nfn named_too() {{}}\n");
    let errors = real(&[
        (
            "behavioural_test",
            "cargo:core/tests/one.rs::named*",
            &source,
        ),
        (
            "persistence_test",
            "cargo:core/tests/one.rs::named",
            &source,
        ),
    ]);
    assert_eq!(errors, [REUSED]);
    // A shorter test name is a different test.
    let errors = real(&[
        (
            "behavioural_test",
            "cargo:core/tests/one.rs::named",
            &source,
        ),
        (
            "persistence_test",
            "cargo:core/tests/one.rs::named_too",
            &source,
        ),
    ]);
    assert_eq!(errors, Vec::<String>::new());
}

#[test]
fn one_rust_test_under_two_names_is_one_test() {
    let rust = "fn saves() {\n    let _name = \"FIXTURE-1\";\n}\n";
    let evidence = [
        ("behavioural_test", "cargo:core/tests/saves.rs::saves", rust),
        (
            "persistence_test",
            "cargo:core/./tests/saves.rs::saves",
            rust,
        ),
    ];
    assert_eq!(complete(&evidence, &|_, _| Ok(())).0, [REUSED]);
}

#[test]
fn failed_skipped_empty_and_uncollected_tests_are_rejected() {
    let named = "cargo:core/tests/a.rs::named";
    let skipped = PASSING.replace("fn named", "#[ignore]\nfn named");
    let failing = PASSING.replace("\"FIXTURE-1\");", "\"closed\");");
    for (spec, source, detail) in [
        (named, failing.as_str(), "failed"),
        (named, &skipped, "skipped"),
        (named, "// FIXTURE-1\n", "collected no tests"),
        (
            "cargo:core/tests/a.rs::nam*",
            "// FIXTURE-1\n",
            "was not collected",
        ),
        (
            "cargo:core/tests/a.rs::absent",
            PASSING,
            "was not collected",
        ),
        (named, "#[test]\nfn named() {}\n", "does not name FIXTURE-1"),
        (
            "cargo:core/tests/../../../a_test.rs::named",
            PASSING,
            "marked complete without behavioural_test",
        ),
        (
            "cargo:core/tests/a.rs",
            "// FIXTURE-1\n",
            "needs a crate test name",
        ),
        (
            "engine/tests/test_a.py",
            "# FIXTURE-1\n",
            "must be a test file that names FIXTURE-1",
        ),
    ] {
        let errors = real(&[("behavioural_test", spec, source)]);
        assert_eq!(errors.len(), 1, "{spec}: {errors:?}");
        assert!(errors[0].contains(detail), "{spec}: {errors:?}");
    }
}

#[test]
fn every_kind_of_evidence_is_run_once() {
    let seen = Mutex::new(Vec::new());
    let evidence = [
        (
            "behavioural_test",
            "cargo:core/tests/behaviour.rs::named",
            PASSING,
        ),
        (
            "negative_control",
            "cargo:core/tests/test_fixture.rs::test_fixture_1",
            "// FIXTURE-1\n",
        ),
        (
            "persistence_test",
            "cargo:e2e/tests/journey.rs::chromium::joins",
            "// FIXTURE-1\n",
        ),
    ];
    let (errors, _dir) = complete(&evidence, &|_, spec| {
        seen.lock().unwrap().push(spec.to_string());
        Ok(())
    });
    assert_eq!(errors, Vec::<String>::new());
    let mut seen = seen.into_inner().unwrap();
    // The tests run side by side, and the browser ones after them.
    assert!(seen.last().unwrap().starts_with("cargo:e2e/"));
    seen.sort();
    let mut all: Vec<&str> = evidence.iter().map(|item| item.1).collect();
    all.sort_unstable();
    assert_eq!(seen, all);
}

fn workflow(file: &str) -> serde_yaml::Value {
    let text = fs::read_to_string(repo().join(".github/workflows").join(file)).unwrap();
    serde_yaml::from_str(&text).unwrap()
}

fn steps(file: &str, job: &str) -> Vec<String> {
    let workflow = workflow(file);
    let steps = workflow["jobs"][job]["steps"].as_sequence().unwrap();
    steps
        .iter()
        .map(|step| {
            let part = |key: &str| step[key].as_str().unwrap_or("").to_string();
            format!("{}\n{}", part("uses"), part("run"))
        })
        .collect()
}

fn read(path: &str) -> String {
    fs::read_to_string(repo().join(path)).unwrap()
}

#[test]
fn one_job_prepares_and_runs_the_evidence() {
    let steps_of_standards = steps("quality.yml", "standards");
    let check = steps_of_standards
        .iter()
        .position(|step| step.contains("verify-acceptance"))
        .unwrap();
    let prepared = steps_of_standards[..check].join("\n");
    assert!(prepared.contains("./.github/actions/setup-acceptance"));
    assert!(prepared.contains("studio/web/build.sh"));
    assert!(prepared.contains("--bin enedi_host"));
    assert!(steps("quality.yml", "enedi-check")
        .iter()
        .any(|step| step.contains("-- ci")));
    let setup = read(".github/actions/setup-acceptance/action.yml");
    assert!(setup.contains("./.github/actions/wasm-bindgen"));
    let tools = read(".github/actions/wasm-bindgen/action.yml");
    assert!(tools.contains("wasm32-unknown-unknown"));
    assert!(tools.contains("wasm-bindgen-cli"));
}

#[test]
fn the_app_package_holds_a_freshly_built_desk() {
    assert!(steps("studio.yml", "package")
        .iter()
        .any(|step| step.contains("build-app.sh")));
    let packing = read("packaging/macos/build-app.sh");
    let built = packing.find("web/build.sh").unwrap();
    let copied = packing.find("target/web").unwrap();
    assert!(built < copied);
}

#[test]
fn acceptance_and_the_checker_require_the_product_owner() {
    let owners = read(".github/CODEOWNERS");
    for path in [
        "/docs/acceptance/",
        "/tools/enedi-check/",
        "/.github/workflows/quality.yml",
        "/.github/actions/setup-acceptance/",
        "/.github/CODEOWNERS",
        "/justfile",
        "/.cargo/config.toml",
        "/.cursor/rules/13-acceptance-integrity.mdc",
    ] {
        let line = owners.lines().find(|line| line.starts_with(path));
        assert!(
            line.is_some_and(|line| line.contains("@jfrench-GDC")),
            "{path}"
        );
    }
}

/// A repository whose first commit after the base names a pytest, with its file, and whose
/// tip has neither the file nor another name for the evidence.
fn with_an_older_pytest(text: &str) -> (Fixture, String) {
    let fixture = Fixture::new(ONE, &[]);
    let wording = ["The original sentence"];
    let item = json!({
        "id": "P1A-09", "title": "fixture", "acceptance": wording,
        "required_evidence": ONE, "status": "complete",
        "evidence": { "behavioural_test": "engine/tests/test_dice.py::Dice::test_rolls" },
    });
    let lock = json!({
        "acceptance_sha256": acceptance_sha(&list(&wording)), "required_evidence": ONE,
    });
    fixture.write(&json!([item]), &json!({ "P1A-09": lock }), &[]);
    let file = fixture.root().join("engine/tests/test_dice.py");
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(&file, text).unwrap();
    git(fixture.root(), &["add", "engine"]);
    fixture.commit();
    let older = git_text(fixture.root(), &["rev-parse", "HEAD"]).unwrap();
    git(fixture.root(), &["rm", "-q", "engine/tests/test_dice.py"]);
    git(fixture.root(), &["commit", "-qm", "the file goes"]);
    (fixture, older)
}

#[test]
fn an_earlier_commit_may_name_the_pytest_it_held() {
    let (fixture, older) = with_an_older_pytest("# P1A-09");
    let read = |rev: &str, record_only: bool| {
        let source = Source::Revision(rev.to_string());
        check_with(fixture.root(), &source, record_only, &|_| None)
    };
    assert_eq!(read(&older, true), Vec::<String>::new());
    // Nothing can run it, so a run of the evidence and the tip both refuse it.
    let refused = "behavioural_test must be a test file that names P1A-09";
    assert!(has(&read(&older, false), refused));
    assert!(has(&read("HEAD", true), refused));
    let tip = git_text(fixture.root(), &["rev-parse", "HEAD"]).unwrap();
    assert!(has(&read(&tip, true), refused));
    assert!(has(
        &check_with(fixture.root(), &Source::Worktree, true, &|_| None),
        refused
    ));
}

#[test]
fn an_earlier_pytest_that_does_not_name_the_requirement_is_rejected() {
    let (fixture, older) = with_an_older_pytest("# another requirement");
    let errors = check_with(fixture.root(), &Source::Revision(older), true, &|_| None);
    assert!(has(&errors, "behavioural_test does not name P1A-09"));
}
