//! The vendor check matches `site/sync_vendor.py --check` and does not copy.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use enedi_vendor_check::{copy_identical, destinations, sha256_hex, stale};

const PYTHON_PROBE: &str = r#"
import sys
from pathlib import Path
import sync_vendor

root = Path(sys.argv[1]).resolve()
site = root / "site"
out = site / "assets" / "enedi"
sync_vendor.SITE = site
sync_vendor.ROOT = root
sync_vendor.OUT = out
sync_vendor.DICE = (root / "engine" / "dmcore" / "web" / "dice.js", out / "vendor" / "dice.js")
sync_vendor.ICON = (root / "brand" / "enedi" / "icon.svg", out / "brand" / "icon.svg")
sync_vendor.COVERS_SRC = root / "engine" / "scenarios" / "library.art" / "rulesets"
sync_vendor.COVERS_OUT = out / "library"
sync_vendor.AUDIO_SRC = root / "engine" / "scenarios" / "nightmare_dicebound.audio"
sync_vendor.AUDIO_OUT = out / "audio"
sync_vendor.MANIFEST = out / "vendor-manifest.json"
dests = [str(dst.relative_to(site)) for _src, dst, _make in sync_vendor.plan()]
print("\n".join(dests))
print("---STALE---")
print("\n".join(sync_vendor.stale()))
"#;

struct Repo {
    root: PathBuf,
}

impl Repo {
    fn new() -> Self {
        static N: AtomicU64 = AtomicU64::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let root = std::env::temp_dir().join(format!(
            "enedi-vendor-check-{}-{nanos}-{n}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(root.join("site")).unwrap();
        Self { root }
    }

    fn site(&self) -> PathBuf {
        self.root.join("site")
    }

    fn write(&self, rel: &str, bytes: impl AsRef<[u8]>) {
        let mut path = self.root.clone();
        for part in rel.split('/') {
            if !part.is_empty() {
                path.push(part);
            }
        }
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).unwrap();
        }
        fs::write(path, bytes).unwrap();
    }

    fn pages(&self, index: &str, data: &str) {
        self.write("site/index.html", index);
        self.write("site/minster-data.js", data);
    }
}

impl Drop for Repo {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn site_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .canonicalize()
        .expect("site directory")
}

fn repo_root() -> PathBuf {
    site_dir().join("..").canonicalize().expect("repository")
}

struct Probe {
    destinations: Vec<String>,
    stale: Vec<String>,
}

fn python_probe(root: &Path) -> Result<Probe, String> {
    let output = Command::new("python3")
        .arg("-B")
        .arg("-c")
        .arg(PYTHON_PROBE)
        .arg(root)
        .current_dir(site_dir())
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .output()
        .map_err(|err| format!("python3: {err}"))?;
    if !output.status.success() {
        return Err(format!(
            "python sync_vendor failed: {}",
            String::from_utf8_lossy(&output.stderr)
        ));
    }
    let text = String::from_utf8(output.stdout).map_err(|err| err.to_string())?;
    let mut parts = text.split("---STALE---");
    let destinations = lines(parts.next().unwrap_or(""));
    let stale = lines(parts.next().ok_or("missing stale marker")?);
    Ok(Probe {
        destinations,
        stale,
    })
}

fn lines(text: &str) -> Vec<String> {
    text.lines()
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect()
}

fn assert_same(repo: &Repo, expected: &[&str]) {
    let rust = stale(&repo.site()).unwrap_or_else(|err| panic!("{err}"));
    let python = python_probe(&repo.root).unwrap_or_else(|err| panic!("{err}"));
    let want: Vec<String> = expected.iter().map(|line| (*line).to_string()).collect();
    assert_eq!(python.stale, want, "python stale list");
    assert_eq!(rust, want, "rust stale list");
}

fn restore(before: &BTreeMap<PathBuf, Vec<u8>>, after: &BTreeMap<PathBuf, Vec<u8>>) {
    for (path, bytes) in before {
        if after.get(path) != Some(bytes) {
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).unwrap();
            }
            fs::write(path, bytes).unwrap();
        }
    }
    for path in after.keys() {
        if !before.contains_key(path) {
            let _ = fs::remove_file(path);
        }
    }
}

fn snapshot(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut out = BTreeMap::new();
    fn walk(dir: &Path, out: &mut BTreeMap<PathBuf, Vec<u8>>) {
        for entry in fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(&path, out);
            } else {
                out.insert(path.clone(), fs::read(&path).unwrap());
            }
        }
    }
    walk(dir, &mut out);
    out
}

fn write_manifest(repo: &Repo, entries: &BTreeMap<String, String>) {
    let mut body = String::from("{");
    for (key, value) in entries {
        if body.len() > 1 {
            body.push(',');
        }
        body.push_str(&format!("\n  \"{key}\": \"{value}\""));
    }
    if !entries.is_empty() {
        body.push('\n');
    }
    body.push_str("}\n");
    repo.write("site/assets/enedi/vendor-manifest.json", body);
}

fn seal(
    repo: &Repo,
    source: &str,
    dest: &str,
    bytes: &[u8],
    manifest: &mut BTreeMap<String, String>,
) {
    repo.write(source, bytes);
    repo.write(&format!("site/{dest}"), bytes);
    manifest.insert(dest.to_string(), sha256_hex(bytes));
}

#[test]
fn a_missing_copy_is_named() {
    let repo = Repo::new();
    repo.pages("<html></html>", "{ \"tracks\": {} }\n");
    assert_same(
        &repo,
        &[
            "assets/enedi/vendor/dice.js: missing",
            "assets/enedi/brand/icon.svg: missing",
        ],
    );
}

#[test]
fn a_changed_source_is_named() {
    let repo = Repo::new();
    repo.pages("<html></html>", "{ \"tracks\": {} }\n");
    let mut manifest = BTreeMap::new();
    repo.write("engine/dmcore/web/dice.js", b"new-dice");
    repo.write("site/assets/enedi/vendor/dice.js", b"old-dice");
    manifest.insert(
        "assets/enedi/vendor/dice.js".to_string(),
        sha256_hex(b"recorded-dice"),
    );
    seal(
        &repo,
        "brand/enedi/icon.svg",
        "assets/enedi/brand/icon.svg",
        b"<svg></svg>",
        &mut manifest,
    );
    write_manifest(&repo, &manifest);
    assert_same(
        &repo,
        &["assets/enedi/vendor/dice.js: source engine/dmcore/web/dice.js changed"],
    );
}

#[test]
fn a_byte_copy_that_differs_is_named() {
    let repo = Repo::new();
    repo.pages("<html></html>", "{ \"tracks\": {} }\n");
    let mut manifest = BTreeMap::new();
    let dice = b"dice-bytes";
    repo.write("engine/dmcore/web/dice.js", dice);
    repo.write("site/assets/enedi/vendor/dice.js", b"copied-wrong");
    manifest.insert("assets/enedi/vendor/dice.js".to_string(), sha256_hex(dice));
    seal(
        &repo,
        "brand/enedi/icon.svg",
        "assets/enedi/brand/icon.svg",
        b"<svg></svg>",
        &mut manifest,
    );
    write_manifest(&repo, &manifest);
    assert_same(
        &repo,
        &["assets/enedi/vendor/dice.js: differs from engine/dmcore/web/dice.js"],
    );
}

#[test]
fn a_cover_is_compared_by_source_hash() {
    let repo = Repo::new();
    repo.pages(
        "<img src=\"assets/enedi/library/alpha.webp\">",
        "{ \"tracks\": {} }\n",
    );
    let mut manifest = BTreeMap::new();
    let png = b"png-bytes";
    repo.write("engine/scenarios/library.art/rulesets/alpha.png", png);
    repo.write("site/assets/enedi/library/alpha.webp", b"webp-bytes-differ");
    manifest.insert(
        "assets/enedi/library/alpha.webp".to_string(),
        sha256_hex(png),
    );
    seal(
        &repo,
        "engine/dmcore/web/dice.js",
        "assets/enedi/vendor/dice.js",
        b"dice",
        &mut manifest,
    );
    seal(
        &repo,
        "brand/enedi/icon.svg",
        "assets/enedi/brand/icon.svg",
        b"icon",
        &mut manifest,
    );
    write_manifest(&repo, &manifest);
    assert_same(&repo, &[]);

    repo.write(
        "engine/scenarios/library.art/rulesets/alpha.png",
        b"png-changed",
    );
    assert_same(
        &repo,
        &["assets/enedi/library/alpha.webp: source engine/scenarios/library.art/rulesets/alpha.png changed"],
    );
}

#[test]
fn a_missing_source_is_skipped_when_the_copy_is_present() {
    let repo = Repo::new();
    repo.pages("<html></html>", "{ \"tracks\": {} }\n");
    repo.write("site/assets/enedi/vendor/dice.js", b"dice");
    repo.write("site/assets/enedi/brand/icon.svg", b"icon");
    assert_same(&repo, &[]);
}

#[test]
fn a_broken_manifest_reports_the_source_changed() {
    let repo = Repo::new();
    repo.pages("<html></html>", "{ \"tracks\": {} }\n");
    let dice = b"dice";
    let icon = b"icon";
    repo.write("engine/dmcore/web/dice.js", dice);
    repo.write("site/assets/enedi/vendor/dice.js", dice);
    repo.write("brand/enedi/icon.svg", icon);
    repo.write("site/assets/enedi/brand/icon.svg", icon);
    repo.write("site/assets/enedi/vendor-manifest.json", b"{");
    assert_same(
        &repo,
        &[
            "assets/enedi/vendor/dice.js: source engine/dmcore/web/dice.js changed",
            "assets/enedi/brand/icon.svg: source brand/enedi/icon.svg changed",
        ],
    );
}

#[test]
fn the_plan_follows_the_page() {
    let repo = Repo::new();
    repo.pages(
        "\
<img src=\"assets/enedi/library/zeta.webp\">
<img src=\"assets/enedi/library/alpha.webp\">
<img src=\"assets/enedi/library/alpha.webp\">
<img src=\"assets/enedi/library/Nope.webp\">
",
        "\
{ \"tracks\": { \"b-track.mp3\": 1, \"a-track.mp3\": 1 },
  \"other\": \"after.mp3\" }
",
    );
    let rust = destinations(&repo.site()).unwrap();
    let python = python_probe(&repo.root).unwrap();
    let want = vec![
        "assets/enedi/vendor/dice.js",
        "assets/enedi/brand/icon.svg",
        "assets/enedi/library/alpha.webp",
        "assets/enedi/library/zeta.webp",
        "assets/enedi/audio/a-track.mp3",
        "assets/enedi/audio/b-track.mp3",
    ];
    assert_eq!(python.destinations, want);
    assert_eq!(rust, want);
    assert!(!rust
        .iter()
        .any(|path| path.contains("Nope") || path.contains("after")));
}

#[test]
fn the_check_does_not_write() {
    let repo = Repo::new();
    repo.pages("<html></html>", "{ \"tracks\": {} }\n");
    repo.write("engine/dmcore/web/dice.js", b"dice");
    let before = snapshot(&repo.root);
    let lines = stale(&repo.site()).unwrap();
    assert!(
        lines.iter().any(|line| line.contains("missing")),
        "{lines:?}"
    );
    assert_eq!(snapshot(&repo.root), before);
    let output = Command::new(env!("CARGO_BIN_EXE_check-vendor"))
        .arg("--check")
        .arg("--site")
        .arg(repo.site())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert_eq!(snapshot(&repo.root), before);
    assert!(!repo
        .site()
        .join("assets/enedi/vendor-manifest.json")
        .exists());
}

#[test]
fn the_published_site_matches_sync_vendor() {
    let site = site_dir();
    let root = repo_root();
    let manifest = fs::read(site.join("assets/enedi/vendor-manifest.json")).unwrap();
    let python = python_probe(&root).unwrap_or_else(|err| panic!("{err}"));
    let rust_dest = destinations(&site).unwrap();
    let rust_stale = stale(&site).unwrap();
    assert_eq!(rust_dest, python.destinations);
    assert_eq!(rust_stale, python.stale);
    assert!(rust_stale.is_empty(), "{rust_stale:?}");
    assert!(rust_dest.contains(&"assets/enedi/vendor/dice.js".to_string()));
    assert!(rust_dest.contains(&"assets/enedi/brand/icon.svg".to_string()));
    assert!(rust_dest.contains(&"assets/enedi/library/dicebound.webp".to_string()));
    assert!(rust_dest.contains(&"assets/enedi/audio/abbey-wind.mp3".to_string()));
    assert!(rust_dest.len() > 4, "{rust_dest:?}");
    assert_eq!(
        fs::read(site.join("assets/enedi/vendor-manifest.json")).unwrap(),
        manifest,
        "reading the published site must not rewrite vendor-manifest.json"
    );
}

#[test]
fn the_command_matches_sync_vendor_on_the_published_site() {
    let site = site_dir();
    let rust = Command::new(env!("CARGO_BIN_EXE_check-vendor"))
        .arg("--site")
        .arg(&site)
        .output()
        .unwrap();
    let python = Command::new("python3")
        .arg("-B")
        .arg(site.join("sync_vendor.py"))
        .arg("--check")
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .output()
        .unwrap();
    assert_eq!(
        rust.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&rust.stderr)
    );
    assert_eq!(
        python.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&python.stderr)
    );
    assert_eq!(rust.stdout, python.stdout);
    assert_eq!(rust.stdout, b"vendored files are current\n");
    assert!(rust.stderr.is_empty());
}

#[test]
fn an_unknown_argument_is_rejected() {
    let output = Command::new(env!("CARGO_BIN_EXE_check-vendor"))
        .arg("--write")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("unknown argument"));
}

#[test]
fn the_python_script_still_copies_and_this_check_is_not_a_gate() {
    let site = site_dir();
    let sync = fs::read_to_string(site.join("sync_vendor.py")).unwrap();
    assert!(sync.contains("def sync"));
    assert!(sync.contains("def stale"));
    assert!(sync.contains("def cover_bytes"));
    assert!(sync.contains("from PIL import Image"));
    let checker = fs::read_to_string(site.join("check_assets.py")).unwrap();
    assert!(checker.contains("import sync_vendor"));
    assert!(checker.contains("sync_vendor.stale"));
    let build = fs::read_to_string(site.join("build_minster.py")).unwrap();
    assert!(
        !build.contains("from PIL") && !build.contains("cover_bytes"),
        "the site build checks vendored copies and does not encode them"
    );
    assert!(
        !build.contains("import sync_vendor") && !build.contains("sync_vendor.sync"),
        "the site build does not copy files"
    );
    assert!(sync.contains("copy-vendor-bytes"));
    assert!(sync.contains("src.suffix == \".png\""));
    assert!(sync.contains("data = make()"));
    let ci = fs::read_to_string(repo_root().join("tools/agent_ci.py")).unwrap();
    assert!(!ci.contains("vendor-check"));
    assert!(!ci.contains("copy-vendor-bytes"));
    assert!(!ci.contains("sync_vendor"));
}

const BUILD_PROBE: &str = r#"
import json
import build_minster

class Result:
    def __init__(self, code):
        self.returncode = code

state = {"n": 0, "command": None, "cwd": None}

def fake_run(command, cwd):
    state["n"] += 1
    state["command"] = list(command)
    state["cwd"] = str(cwd)
    return Result(1 if state["n"] == 1 else 0)

build_minster.subprocess.run = fake_run
try:
    build_minster.require_vendor()
    print("FIRST_OK")
except SystemExit as err:
    print(f"FIRST_EXIT {err.code}")
try:
    build_minster.require_vendor()
    print("SECOND_OK")
except SystemExit as err:
    print(f"SECOND_EXIT {err.code}")
print("---CMD---")
print(json.dumps(state["command"]))
print(state["cwd"])
"#;

#[test]
fn the_site_build_invokes_the_rust_vendor_check() {
    let site = site_dir();
    let root = repo_root();
    let build = fs::read_to_string(site.join("build_minster.py")).unwrap();
    let main = build
        .split_once("if __name__")
        .expect("build_minster.py main")
        .1;
    let assets_at = main.find("require_assets()").expect("asset check call");
    let vendor_at = main.find("require_vendor()").expect("vendor check call");
    let write_at = main.find(".write_text(").expect("excerpt write");
    assert!(
        assets_at < vendor_at && vendor_at < write_at,
        "vendor check must run after the asset check and before the excerpt is written"
    );
    for piece in [
        "\"cargo\"",
        "\"--locked\"",
        "\"--offline\"",
        "\"--manifest-path\"",
        "\"vendor-check\"",
        "\"Cargo.toml\"",
        "\"--site\"",
    ] {
        assert!(
            build.contains(piece),
            "build_minster.py must invoke check-vendor via cargo ({piece} missing)"
        );
    }
    assert!(site.join("sync_vendor.py").is_file());
    let manifest = fs::read(site.join("assets/enedi/vendor-manifest.json")).unwrap();
    let dice = fs::read(site.join("assets/enedi/vendor/dice.js")).unwrap();
    let output = Command::new("python3")
        .arg("-B")
        .arg("-c")
        .arg(BUILD_PROBE)
        .current_dir(&site)
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .output()
        .unwrap();
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(
        output.status.success(),
        "{text}{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        text.contains("FIRST_EXIT 1"),
        "a failing vendor check must fail the build: {text}"
    );
    assert!(
        text.contains("SECOND_OK"),
        "a current vendor check must let the build continue: {text}"
    );
    let cmd = text.split_once("---CMD---").expect("command marker").1;
    assert!(cmd.contains("\"cargo\""));
    assert!(cmd.contains("\"--locked\""));
    assert!(cmd.contains("\"--offline\""));
    assert!(cmd.contains("vendor-check"));
    assert!(cmd.contains(&site.display().to_string()));
    assert!(cmd.contains(&root.display().to_string()));
    assert_eq!(
        fs::read(site.join("assets/enedi/vendor-manifest.json")).unwrap(),
        manifest,
        "invoking the build's vendor check must not rewrite vendor-manifest.json"
    );
    assert_eq!(
        fs::read(site.join("assets/enedi/vendor/dice.js")).unwrap(),
        dice,
        "invoking the build's vendor check must not copy dice.js"
    );
    let ci = fs::read_to_string(root.join("tools/agent_ci.py")).unwrap();
    assert!(!ci.contains("vendor-check"));
    assert!(
        !main.contains("copy-vendor-bytes"),
        "the site build checks vendored copies and does not copy them"
    );
    let package =
        fs::read_to_string(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("Cargo.toml")).unwrap();
    assert!(
        package.contains("default-run = \"check-vendor\""),
        "cargo run must keep selecting the read-only checker"
    );
}

#[test]
fn a_manifest_that_is_not_an_object_fails() {
    let repo = Repo::new();
    repo.pages("<html></html>", "{ \"tracks\": {} }\n");
    repo.write("engine/dmcore/web/dice.js", b"dice");
    repo.write("site/assets/enedi/vendor/dice.js", b"dice");
    repo.write("brand/enedi/icon.svg", b"icon");
    repo.write("site/assets/enedi/brand/icon.svg", b"icon");
    repo.write("site/assets/enedi/vendor-manifest.json", b"[1]");
    let err = stale(&repo.site()).expect_err("a JSON list is not a manifest");
    assert!(err.contains("not a JSON object"), "{err}");
    let python = python_probe(&repo.root);
    assert!(python.is_err(), "python stale() rejects a JSON list");
}

#[test]
fn the_byte_copy_matches_the_source() {
    let repo = Repo::new();
    repo.pages(
        "<html>assets/enedi/library/dicebound.webp</html>",
        "{ \"tracks\": { \"wind.mp3\": 0.2 } }\n",
    );
    repo.write("engine/dmcore/web/dice.js", b"dice-js");
    repo.write("brand/enedi/icon.svg", b"<svg/>");
    repo.write(
        "engine/scenarios/library.art/rulesets/dicebound.png",
        b"not-a-webp",
    );
    repo.write(
        "engine/scenarios/nightmare_dicebound.audio/wind.mp3",
        b"mp3-bytes",
    );
    repo.write("site/assets/enedi/vendor/dice.js", b"stale");
    repo.write("site/assets/enedi/library/keep.webp", b"webp-keep");
    repo.write("site/assets/enedi/vendor-manifest.json", b"{}\n");
    let manifest = fs::read(repo.site().join("assets/enedi/vendor-manifest.json")).unwrap();
    let cover = fs::read(
        repo.root
            .join("engine/scenarios/library.art/rulesets/dicebound.png"),
    )
    .unwrap();
    let written = copy_identical(&repo.site()).unwrap();
    assert_eq!(written, 3);
    assert_eq!(
        fs::read(repo.site().join("assets/enedi/vendor/dice.js")).unwrap(),
        b"dice-js"
    );
    assert_eq!(
        fs::read(repo.site().join("assets/enedi/brand/icon.svg")).unwrap(),
        b"<svg/>"
    );
    assert_eq!(
        fs::read(repo.site().join("assets/enedi/audio/wind.mp3")).unwrap(),
        b"mp3-bytes"
    );
    assert!(
        !repo
            .site()
            .join("assets/enedi/library/dicebound.webp")
            .exists(),
        "a cover must not be encoded or copied"
    );
    assert_eq!(
        fs::read(repo.site().join("assets/enedi/library/keep.webp")).unwrap(),
        b"webp-keep"
    );
    assert_eq!(
        fs::read(repo.site().join("assets/enedi/vendor-manifest.json")).unwrap(),
        manifest
    );
    assert_eq!(
        fs::read(
            repo.root
                .join("engine/scenarios/library.art/rulesets/dicebound.png")
        )
        .unwrap(),
        cover
    );
    assert_eq!(copy_identical(&repo.site()).unwrap(), 0);
    let output = Command::new(env!("CARGO_BIN_EXE_copy-vendor-bytes"))
        .arg("--site")
        .arg(repo.site())
        .output()
        .unwrap();
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert_eq!(output.stdout, b"0\n");
    let refused = Command::new(env!("CARGO_BIN_EXE_copy-vendor-bytes"))
        .output()
        .unwrap();
    assert_eq!(refused.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&refused.stderr).contains("--site is required"));
}

#[test]
fn a_missing_byte_source_copies_nothing() {
    let repo = Repo::new();
    repo.pages("<html></html>", "{ \"tracks\": {} }\n");
    repo.write("brand/enedi/icon.svg", b"<svg/>");
    let err = copy_identical(&repo.site()).expect_err("dice.js has no source");
    assert!(
        err.contains("Source missing: engine/dmcore/web/dice.js"),
        "{err}"
    );
    assert!(!repo.site().join("assets/enedi/vendor/dice.js").exists());
    assert!(!repo.site().join("assets/enedi/brand/icon.svg").exists());
    assert!(!repo
        .site()
        .join("assets/enedi/vendor-manifest.json")
        .exists());
}

#[test]
fn the_published_byte_copies_stay_identical() {
    let site = site_dir();
    let dir = site.join("assets/enedi");
    let before = snapshot(&dir);
    let written = match copy_identical(&site) {
        Ok(written) => written,
        Err(err) => {
            restore(&before, &snapshot(&dir));
            panic!("{err}");
        }
    };
    let after = snapshot(&dir);
    if written != 0 || before != after {
        restore(&before, &after);
    }
    assert_eq!(written, 0, "published byte copies were rewritten");
    assert_eq!(before, after, "published vendored bytes changed");
}

const SYNC_PROBE: &str = r#"
import os
import subprocess
import sys
from pathlib import Path
import sync_vendor

root = Path(sys.argv[1]).resolve()
site = root / "site"
out = site / "assets" / "enedi"
sync_vendor.SITE = site
sync_vendor.ROOT = root
sync_vendor.OUT = out
sync_vendor.DICE = (root / "engine" / "dmcore" / "web" / "dice.js", out / "vendor" / "dice.js")
sync_vendor.ICON = (root / "brand" / "enedi" / "icon.svg", out / "brand" / "icon.svg")
sync_vendor.COVERS_SRC = root / "engine" / "scenarios" / "library.art" / "rulesets"
sync_vendor.COVERS_OUT = out / "library"
sync_vendor.AUDIO_SRC = root / "engine" / "scenarios" / "nightmare_dicebound.audio"
sync_vendor.AUDIO_OUT = out / "audio"
sync_vendor.MANIFEST = out / "vendor-manifest.json"
original = subprocess.run
calls = {"n": 0}

def fake_run(command, cwd=None, **kwargs):
    command = list(command)
    calls["n"] += 1
    if command[:1] != ["cargo"] or "copy-vendor-bytes" not in command:
        raise SystemExit("sync ran " + " ".join(map(str, command)))
    if "--locked" not in command or "--offline" not in command or "--bin" not in command:
        raise SystemExit("byte copy is not the locked offline binary")
    site_arg = command[command.index("--site") + 1]
    return original([os.environ["COPY_BIN"], "--site", site_arg], capture_output=True, text=True)

sync_vendor.subprocess.run = fake_run
first = sync_vendor.sync()
manifest = sync_vendor.MANIFEST.read_bytes()
second = sync_vendor.sync()
same = sync_vendor.MANIFEST.read_bytes() == manifest
print(f"WROTE {first} {second} {int(same)} CALLS {calls['n']}")
"#;

#[test]
fn sync_asks_rust_for_the_byte_copy() {
    let repo = Repo::new();
    repo.pages("<html></html>", "{ \"tracks\": { \"wind.mp3\": 0.2 } }\n");
    repo.write("engine/dmcore/web/dice.js", b"dice-js");
    repo.write("brand/enedi/icon.svg", b"<svg/>");
    repo.write(
        "engine/scenarios/nightmare_dicebound.audio/wind.mp3",
        b"mp3-bytes",
    );
    repo.write("site/assets/enedi/vendor/dice.js", b"stale");
    repo.write("site/assets/enedi/library/keep.webp", b"webp-keep");
    let output = Command::new("python3")
        .arg("-B")
        .arg("-c")
        .arg(SYNC_PROBE)
        .arg(&repo.root)
        .current_dir(site_dir())
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .env("COPY_BIN", env!("CARGO_BIN_EXE_copy-vendor-bytes"))
        .output()
        .unwrap();
    let text = String::from_utf8(output.stdout).unwrap();
    assert!(
        output.status.success(),
        "{text}{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        text.contains("WROTE 3 0 1 CALLS 2"),
        "sync must ask Rust twice and leave a current tree untouched: {text}"
    );
    assert_eq!(
        fs::read(repo.site().join("assets/enedi/vendor/dice.js")).unwrap(),
        b"dice-js"
    );
    assert_eq!(
        fs::read(repo.site().join("assets/enedi/brand/icon.svg")).unwrap(),
        b"<svg/>"
    );
    assert_eq!(
        fs::read(repo.site().join("assets/enedi/audio/wind.mp3")).unwrap(),
        b"mp3-bytes"
    );
    assert_eq!(
        fs::read(repo.site().join("assets/enedi/library/keep.webp")).unwrap(),
        b"webp-keep"
    );
    let manifest =
        fs::read_to_string(repo.site().join("assets/enedi/vendor-manifest.json")).unwrap();
    assert!(manifest.contains(&sha256_hex(b"dice-js")), "{manifest}");
    assert!(manifest.contains(&sha256_hex(b"<svg/>")), "{manifest}");
    assert!(manifest.contains(&sha256_hex(b"mp3-bytes")), "{manifest}");
    assert!(!manifest.contains("keep.webp"), "{manifest}");
    assert!(!manifest.contains("webp"), "{manifest}");
}
