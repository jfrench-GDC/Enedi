//! Behaviour of the site asset check. A missing, empty, or escaping reference
//! fails. A file the pages do not name does not. The published site matches
//! `site/check_assets.py`.

use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use enedi_asset_check::{inspect, Findings};

struct TempSite {
    dir: PathBuf,
}

impl TempSite {
    fn new() -> Self {
        static N: AtomicU64 = AtomicU64::new(0);
        let n = N.fetch_add(1, Ordering::Relaxed);
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0);
        let dir = std::env::temp_dir().join(format!(
            "enedi-asset-check-{}-{nanos}-{n}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        write_demo(&dir);
        Self { dir }
    }

    fn path(&self) -> &Path {
        &self.dir
    }

    fn write(&self, rel: &str, bytes: impl AsRef<[u8]>) {
        put(&self.dir, rel, bytes.as_ref());
    }

    fn check(&self) -> Findings {
        inspect(&self.dir).unwrap_or_else(|err| panic!("{err}"))
    }
}

impl Drop for TempSite {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

fn write_demo(dir: &Path) {
    let art = "assets/enedi/dice/";
    let play = "assets/enedi/play/";
    let js = format!(
        "const art = \"{art}\";\nconst play = \"{play}\";\nconst ROW_ICON = {{ letter: \"letter.webp\", ask: \"speech.webp\", knife: \"speech.webp\" }};\n"
    );
    fs::write(dir.join("minster.js"), js).unwrap();
    fs::write(
        dir.join("minster-data.js"),
        "{\n  \"tracks\": { \"dock-waves.mp3\": 1.0 }\n}\n",
    )
    .unwrap();
    let mut rels = Vec::new();
    for mark in ["brawn", "finesse", "vision", "insight", "empty"] {
        rels.push(format!("{art}{mark}.svg"));
    }
    rels.push(format!("{art}used-overlay.svg"));
    for face in 1..=20 {
        rels.push(format!("{art}d20/bone-{face}.svg"));
        rels.push(format!("{art}d20/obsidian-{face}.svg"));
    }
    rels.push(format!("{play}letter.webp"));
    rels.push(format!("{play}speech.webp"));
    rels.push("assets/enedi/audio/dock-waves.mp3".into());
    for rel in rels {
        put(dir, &rel, b"x");
    }
}

fn put(dir: &Path, rel: &str, bytes: &[u8]) {
    let path = dir.join(rel);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).unwrap();
    }
    fs::write(path, bytes).unwrap();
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

#[test]
fn a_missing_picture_is_named_with_its_page() {
    let site = TempSite::new();
    site.write("index.html", br#"<img src="assets/gone.svg" alt="">"#);
    let findings = site.check();
    assert_eq!(
        findings.missing,
        vec!["assets/gone.svg  (named in index.html)".to_string()]
    );
    assert!(findings.outside.is_empty());
    let message = findings.failure().expect("missing file fails");
    assert_eq!(
        message,
        "Missing site assets:\n  assets/gone.svg  (named in index.html)"
    );
}

#[test]
fn an_empty_file_is_missing() {
    let site = TempSite::new();
    site.write("index.html", br#"<img src="assets/empty.svg" alt="">"#);
    site.write("assets/empty.svg", b"");
    let findings = site.check();
    assert_eq!(
        findings.missing,
        vec!["assets/empty.svg  (named in index.html)".to_string()]
    );
}

#[test]
fn remote_and_fragment_references_are_ignored() {
    let site = TempSite::new();
    site.write(
        "index.html",
        br##"
        <a href="#main">skip</a>
        <a href="https://example.com/a.png">remote</a>
        <a href="//cdn.example/a.png">protocol</a>
        <a href="mailto:play@example.com">mail</a>
        <img src="data:image/svg+xml,x">
        <a href="javascript:void(0)">js</a>
        "##,
    );
    let findings = site.check();
    assert!(findings.failure().is_none(), "{findings:?}");
    assert!(findings
        .referenced
        .iter()
        .all(|path| !path.contains("example.com")));
}

#[test]
fn a_path_that_leaves_the_site_is_reported() {
    let site = TempSite::new();
    site.write("index.html", br#"<a href="../secret.txt">out</a>"#);
    site.write("sections.js", br#"const gone = "../other.txt";"#);
    let findings = site.check();
    assert!(findings.missing.is_empty(), "{findings:?}");
    assert!(
        findings
            .outside
            .iter()
            .any(|line| line == "../secret.txt  (named in index.html)"),
        "{:?}",
        findings.outside
    );
    assert!(
        findings
            .outside
            .iter()
            .any(|line| line == "../other.txt  (named in sections.js)"),
        "{:?}",
        findings.outside
    );
    assert!(
        findings
            .outside
            .iter()
            .any(|line| line.contains("secret.txt") && line.starts_with('/')),
        "resolved path should be absolute: {:?}",
        findings.outside
    );
    let message = findings.failure().expect("outside reference fails");
    assert!(message.starts_with(
        "References that leave site/ (copy the file into site/assets/enedi and name it there; see sync_vendor.py):\n  "
    ));
}

#[test]
fn a_root_absolute_reference_is_outside() {
    let site = TempSite::new();
    site.write(
        "index.html",
        br#"<img src="/enedi-asset-check-not-in-site.svg" alt="">"#,
    );
    let findings = site.check();
    assert!(findings.missing.is_empty(), "{findings:?}");
    assert!(
        findings.outside.iter().any(|line| {
            line.contains("/enedi-asset-check-not-in-site.svg  (named in index.html)")
        }),
        "{:?}",
        findings.outside
    );
    assert!(findings.outside.iter().all(|line| !line.starts_with("../")));
}

#[test]
fn srcset_keeps_the_file_and_drops_the_descriptor() {
    let site = TempSite::new();
    site.write(
        "index.html",
        br#"<source srcset="assets/a.webp 1x, assets/b.webp 2x">"#,
    );
    site.write("assets/a.webp", b"a");
    site.write("assets/b.webp", b"b");
    let findings = site.check();
    assert!(findings.failure().is_none(), "{findings:?}");
    assert!(findings.referenced.contains("assets/a.webp"));
    assert!(findings.referenced.contains("assets/b.webp"));
    assert!(!findings
        .referenced
        .iter()
        .any(|path| path == "1x" || path == "2x"));
}

#[test]
fn a_css_url_is_a_named_file() {
    let site = TempSite::new();
    site.write(
        "minster.css",
        "body { background: url(\"assets/enedi/mark.svg\"); mask: url(assets/plain.svg); }\n",
    );
    site.write("assets/enedi/mark.svg", b"m");
    site.write("assets/plain.svg", b"p");
    let findings = site.check();
    assert!(findings.failure().is_none(), "{findings:?}");
    assert!(findings.referenced.contains("assets/enedi/mark.svg"));
    assert!(findings.referenced.contains("assets/plain.svg"));
}

#[test]
fn a_script_literal_is_required_and_a_query_literal_is_not() {
    let site = TempSite::new();
    let mut js = fs::read_to_string(site.path().join("minster.js")).unwrap();
    js.push_str("const keep = \"assets/keep.svg\";\nconst skip = \"assets/skip.svg?v=1\";\n");
    fs::write(site.path().join("minster.js"), js).unwrap();
    let findings = site.check();
    assert!(
        findings
            .missing
            .iter()
            .any(|line| line == "assets/keep.svg  (named in minster.js)"),
        "{:?}",
        findings.missing
    );
    assert!(findings
        .missing
        .iter()
        .all(|line| !line.contains("skip.svg")));
    assert!(!findings
        .referenced
        .iter()
        .any(|path| path.contains("skip.svg")));
}

#[test]
fn a_query_on_an_attribute_names_the_file() {
    let site = TempSite::new();
    site.write(
        "index.html",
        br#"<img src="assets/keep.svg?v=1#top" alt="">"#,
    );
    site.write("assets/keep.svg", b"k");
    let findings = site.check();
    assert!(findings.failure().is_none(), "{findings:?}");
    assert!(findings.referenced.contains("assets/keep.svg"));
}

#[test]
fn a_built_die_face_is_required() {
    let site = TempSite::new();
    fs::remove_file(site.path().join("assets/enedi/dice/d20/obsidian-20.svg")).unwrap();
    let findings = site.check();
    assert_eq!(
        findings.missing,
        vec!["assets/enedi/dice/d20/obsidian-20.svg  (named in minster.js (d20))".to_string()]
    );
    assert_eq!(
        findings
            .referenced
            .iter()
            .filter(|path| path.contains("d20/"))
            .count(),
        40
    );
}

#[test]
fn the_spent_die_overlay_is_required() {
    let site = TempSite::new();
    fs::remove_file(site.path().join("assets/enedi/dice/used-overlay.svg")).unwrap();
    let findings = site.check();
    assert_eq!(
        findings.missing,
        vec!["assets/enedi/dice/used-overlay.svg  (named in minster.js (spent die))".to_string()]
    );
}

#[test]
fn the_hardcoded_marks_stay_required() {
    let site = TempSite::new();
    let js = "\
const art = \"assets/enedi/dice/\";
const play = \"assets/enedi/play/\";
const marks = [\"onlyone\"];
const ROW_ICON = { letter: \"letter.webp\", ask: \"speech.webp\", knife: \"speech.webp\" };
";
    fs::write(site.path().join("minster.js"), js).unwrap();
    fs::remove_file(site.path().join("assets/enedi/dice/brawn.svg")).unwrap();
    let findings = site.check();
    assert!(
        findings
            .missing
            .iter()
            .any(|line| line == "assets/enedi/dice/brawn.svg  (named in minster.js (pool dice))"),
        "{:?}",
        findings.missing
    );
    assert!(findings
        .missing
        .iter()
        .all(|line| !line.contains("onlyone")));
    assert!(!findings
        .referenced
        .iter()
        .any(|path| path.contains("onlyone")));
}

#[test]
fn a_row_icon_is_required_once_when_two_rows_share_it() {
    let site = TempSite::new();
    fs::remove_file(site.path().join("assets/enedi/play/speech.webp")).unwrap();
    let findings = site.check();
    assert_eq!(
        findings.missing,
        vec!["assets/enedi/play/speech.webp  (named in minster.js (row icons))".to_string()]
    );
}

#[test]
fn a_track_inside_the_block_is_required_and_one_outside_is_not() {
    let site = TempSite::new();
    fs::write(
        site.path().join("minster-data.js"),
        "{\n  \"loose\": \"other.mp3\",\n  \"tracks\": { \"dock-waves.mp3\": 1.0 }\n}\n",
    )
    .unwrap();
    fs::remove_file(site.path().join("assets/enedi/audio/dock-waves.mp3")).unwrap();
    let findings = site.check();
    assert_eq!(
        findings.missing,
        vec!["assets/enedi/audio/dock-waves.mp3  (named in minster-data.js (tracks))".to_string()]
    );
    assert!(findings
        .referenced
        .iter()
        .all(|path| !path.contains("other.mp3")));
}

#[test]
fn two_pages_that_name_one_file_share_a_line() {
    let site = TempSite::new();
    site.write("index.html", br#"<img src="assets/shared.svg" alt="">"#);
    site.write(
        "minster.css",
        "body { background: url(\"assets/shared.svg\"); }\n",
    );
    let findings = site.check();
    assert_eq!(
        findings.missing,
        vec!["assets/shared.svg  (named in index.html, minster.css)".to_string()]
    );
}

#[test]
fn an_unreferenced_file_and_a_directory_stay_quiet() {
    let site = TempSite::new();
    site.write("assets/enedi/play/unused.webp", b"u");
    site.write("index.html", br#"<a href="assets">dir</a>"#);
    let findings = site.check();
    assert!(findings.failure().is_none(), "{findings:?}");
    assert!(!findings
        .referenced
        .iter()
        .any(|path| path.contains("unused")));
    assert!(findings.referenced.contains("assets"));
}

#[test]
fn the_check_does_not_write() {
    let site = TempSite::new();
    site.write("index.html", br#"<img src="assets/gone.svg" alt="">"#);
    let before = snapshot(site.path());
    let findings = site.check();
    assert!(findings.failure().is_some());
    assert_eq!(snapshot(site.path()), before);
    assert!(!site.path().join("assets/gone.svg").exists());
}

#[test]
fn a_missing_file_is_reported_before_an_outside_reference() {
    let site = TempSite::new();
    site.write(
        "index.html",
        br#"<img src="assets/gone.svg"><a href="../secret.txt">out</a>"#,
    );
    let findings = site.check();
    assert!(!findings.missing.is_empty());
    assert!(!findings.outside.is_empty());
    let message = findings.failure().expect("fails");
    assert!(message.starts_with("Missing site assets:\n"));
    assert!(!message.contains("References that leave site/"));
}

#[test]
fn a_site_without_the_demo_script_fails() {
    let dir = std::env::temp_dir().join(format!("enedi-asset-check-empty-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    fs::write(dir.join("index.html"), b"<img src=\"assets/a.svg\">").unwrap();
    let err = inspect(&dir).expect_err("demo script is required");
    assert!(err.contains("minster.js"), "{err}");
    let _ = fs::remove_dir_all(&dir);
}

#[test]
fn an_attribute_must_be_a_whole_word() {
    let site = TempSite::new();
    site.write(
        "index.html",
        br#"
        <img mysrc="assets/nope.svg" alt="">
        <img _src="assets/also-nope.svg" alt="">
        <IMG SRC="assets/yes.svg" alt="">
        <img data-src="assets/lazy.svg" alt="">
        <video poster="assets/frame.webp"></video>
        "#,
    );
    site.write("assets/yes.svg", b"y");
    site.write("assets/lazy.svg", b"l");
    site.write("assets/frame.webp", b"f");
    let findings = site.check();
    assert!(findings.failure().is_none(), "{findings:?}");
    assert!(findings.referenced.contains("assets/yes.svg"));
    assert!(findings.referenced.contains("assets/lazy.svg"));
    assert!(findings.referenced.contains("assets/frame.webp"));
    assert!(!findings.referenced.iter().any(|path| path.contains("nope")));
}

#[test]
fn a_commented_parent_path_still_counts() {
    let site = TempSite::new();
    site.write("minster.css", "/* url(\"../hidden.svg\") */\n");
    let findings = site.check();
    assert!(
        findings
            .outside
            .iter()
            .any(|line| line.contains("../hidden.svg")),
        "{:?}",
        findings.outside
    );
}

#[test]
fn the_published_site_matches_the_python_checker() {
    let site = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    let site = site.canonicalize().expect("site directory");
    let script = r#"
import check_assets
root = check_assets.SITE
refs = []
for path, _where in check_assets.collect().items():
    if root in path.parents:
        refs.append(str(path.relative_to(root)))
print("\n".join(sorted(refs)))
print("---MISSING---")
print("\n".join(check_assets.missing()))
print("---OUTSIDE---")
print("\n".join(check_assets.outside()))
"#;
    let output = Command::new("python3")
        .arg("-B")
        .arg("-c")
        .arg(script)
        .current_dir(&site)
        .env("PYTHONDONTWRITEBYTECODE", "1")
        .output()
        .expect("python3");
    assert!(
        output.status.success(),
        "python check_assets failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let text = String::from_utf8(output.stdout).unwrap();
    let mut parts = text.split("---MISSING---");
    let refs = parts.next().unwrap().trim();
    let rest = parts.next().expect("missing marker");
    let mut parts = rest.split("---OUTSIDE---");
    let missing = parts.next().unwrap().trim();
    let outside = parts.next().unwrap().trim();
    let py_refs: std::collections::BTreeSet<String> = refs
        .lines()
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect();
    let py_missing: Vec<String> = missing
        .lines()
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect();
    let py_outside: Vec<String> = outside
        .lines()
        .filter(|line| !line.is_empty())
        .map(str::to_string)
        .collect();

    let findings = inspect(&site).expect("published site can be read");
    assert_eq!(findings.referenced, py_refs);
    assert_eq!(findings.missing, py_missing);
    assert_eq!(findings.outside, py_outside);
    assert_eq!(
        findings
            .referenced
            .iter()
            .filter(|path| path.contains("d20/"))
            .count(),
        40
    );
    assert!(findings
        .referenced
        .contains("assets/enedi/audio/abbey-wind.mp3"));
    assert!(findings.referenced.contains("assets/enedi/dice/brawn.svg"));
    assert!(findings.failure().is_none());
}

#[test]
fn the_command_names_a_missing_picture_and_exits_1() {
    let site = TempSite::new();
    fs::remove_file(site.path().join("assets/enedi/dice/brawn.svg")).unwrap();
    let output = Command::new(env!("CARGO_BIN_EXE_check-assets"))
        .arg("--site")
        .arg(site.path())
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(1));
    assert!(output.stdout.is_empty());
    let err = String::from_utf8(output.stderr).unwrap();
    assert_eq!(
        err,
        "Missing site assets:\n  assets/enedi/dice/brawn.svg  (named in minster.js (pool dice))\n"
    );
}

#[test]
fn the_command_is_silent_when_every_named_file_exists() {
    let site = TempSite::new();
    let output = Command::new(env!("CARGO_BIN_EXE_check-assets"))
        .arg("--site")
        .arg(site.path())
        .output()
        .unwrap();
    assert_eq!(
        output.status.code(),
        Some(0),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(output.stdout.is_empty());
    assert!(output.stderr.is_empty());
}

#[test]
fn the_site_build_invokes_the_rust_checker() {
    let site = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    let build = fs::read_to_string(site.join("build_minster.py")).expect("build_minster.py");
    assert!(
        site.join("check_assets.py").is_file(),
        "site/check_assets.py stays; the build switches callers and does not delete the checker"
    );
    assert!(
        !build.contains("import check_assets") && !build.contains("check_assets.missing"),
        "build_minster.py must not call the Python checker"
    );
    for piece in [
        "\"cargo\"",
        "\"--locked\"",
        "\"--offline\"",
        "\"--manifest-path\"",
        "\"asset-check\"",
        "\"Cargo.toml\"",
        "\"--site\"",
    ] {
        assert!(
            build.contains(piece),
            "build_minster.py must invoke check-assets via cargo ({piece} missing)"
        );
    }
}

#[test]
fn an_unknown_argument_is_rejected() {
    let output = Command::new(env!("CARGO_BIN_EXE_check-assets"))
        .arg("--rewrite")
        .output()
        .unwrap();
    assert_eq!(output.status.code(), Some(2));
    assert!(output.stdout.is_empty());
    assert!(String::from_utf8_lossy(&output.stderr).contains("unknown argument"));
}
