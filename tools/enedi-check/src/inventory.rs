//! Every tracked file that is not Rust, and why it is still here.
//!
//! `docs/non-rust-files.toml` lists each script, workflow, page and other file
//! that can run, one path a line. Plain data is allowed by its file ending. A
//! file that can run and is not listed fails, and so does a line whose file is
//! gone, so the list only shrinks as M7 takes the scripts out.

use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

use serde::Deserialize;
use serde_json::{json, Value};

/// Programs that would run first-party code outside Rust.
const PYTHON: &[&str] = &["python", "python3", "pip", "pip3", "pytest", "py"];
const NODE: &[&str] = &["node", "npm", "npx", "deno", "bun", "tsx"];
const OTHER: &[&str] = &["ruby", "perl", "php", "lua", "osascript"];

/// Files that run whatever their first line says.
const RUNNABLE: &[&str] = &[
    "py", "pyw", "ipynb", "js", "mjs", "cjs", "jsx", "ts", "tsx", "mts", "cts", "sh", "bash",
    "zsh", "bat", "cmd", "ps1", "rb", "pl", "php", "lua", "yml", "wasm", "exe", "dll", "so",
    "dylib", "jar", "whl", "pyc",
];

/// Read for the programs they start. `package.json` names its scripts, and a
/// setting in TOML can hold a command.
const NAMED: &[&str] = &["justfile", "Makefile", "package.json"];

/// These name the interpreters in order to find, trap or refuse them, and start none.
const NAMES_ONLY: &[&str] = &[
    "core/examples/installed_app.rs",
    "core/tests/installed_app.rs",
    "core/tests/play/trap.rs",
    "docs/non-rust-files.toml",
    "tools/enedi-check/src/bare.rs",
    "tools/enedi-check/src/inventory.rs",
];

/// What the approved exception in docs/plan.md covers: the functions that Neon hosts on
/// Node, and the checks that start them. Widening it needs the owner's approval.
const EXCEPTED: &[&str] = &[
    ".github/workflows/quality.yml",
    "core/src/bin/check_shop.rs",
    "core/tests/check_shop.rs",
    "platform/functions/",
    "tools/check-shop.sh",
];

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub ledger: String,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ledger {
    data: BTreeMap<String, String>,
    group: Vec<Group>,
}

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
struct Group {
    name: String,
    /// The milestone that takes these files out, `stays`, or `excepted` for those
    /// that stay and need Node under the approved exception.
    leaves: String,
    why: String,
    owner: String,
    #[serde(default)]
    runs: Vec<String>,
    files: Vec<String>,
}

/// One tracked file, as Git holds it.
pub struct Tracked {
    pub path: String,
    pub executable: bool,
    /// Empty for a file whose ending says that it is a picture, a sound or a font.
    pub text: String,
}

pub fn parse(text: &str) -> Result<Ledger, String> {
    let ledger: Ledger = toml::from_str(text).map_err(|err| err.to_string())?;
    for group in &ledger.group {
        if group.why.trim().is_empty() || group.owner.trim().is_empty() {
            return Err(format!("{} needs a reason and an owner", group.name));
        }
        if group.leaves == "excepted" {
            let covered = |path: &String| {
                EXCEPTED
                    .iter()
                    .any(|at| path == at || at.ends_with('/') && path.starts_with(at))
            };
            if let Some(path) = group.files.iter().find(|path| !covered(path)) {
                return Err(format!("the approved exception does not cover {path}"));
            }
            if group.runs != ["node"] {
                return Err(format!(
                    "the approved exception lets {} start only node",
                    group.name
                ));
            }
        }
        if group.leaves == "stays" && !group.runs.is_empty() {
            return Err(format!(
                "{} stays, so it may not start {}",
                group.name,
                group.runs.join(" or ")
            ));
        }
    }
    Ok(ledger)
}

fn name_of(path: &str) -> &str {
    path.rsplit('/').next().unwrap_or(path)
}

/// The file's ending, or its whole name when it has none.
fn ending(path: &str) -> &str {
    let name = name_of(path);
    match name.rsplit_once('.') {
        Some((_, end)) => end,
        None => name,
    }
}

fn can_run(file: &Tracked) -> bool {
    file.executable
        || file.text.starts_with("#!")
        || RUNNABLE.contains(&ending(&file.path))
        || NAMED.contains(&name_of(&file.path))
        || matches!(ending(&file.path), "html" | "in" | "svg") && file.text.contains("<script")
}

/// `python`, `node` or another interpreter that this file is written for or starts.
fn runs(file: &Tracked) -> BTreeSet<String> {
    let mut found = BTreeSet::new();
    if NAMES_ONLY.contains(&file.path.as_str()) {
        return found;
    }
    let mut add = |program: &str| {
        for (family, names) in [("python", PYTHON), ("node", NODE)] {
            if names.contains(&program) {
                found.insert(family.to_string());
            }
        }
        if OTHER.contains(&program) {
            found.insert(program.to_string());
        }
    };
    let end = ending(&file.path);
    match end {
        "py" | "pyw" | "ipynb" | "whl" | "pyc" => add("python"),
        "mjs" | "cjs" | "ts" | "mts" | "cts" | "tsx" | "jsx" => add("node"),
        "js" if file.path.ends_with(".test.js") => add("node"),
        "rb" => add("ruby"),
        "pl" => add("perl"),
        "rs" => started_by_rust(&file.text)
            .iter()
            .for_each(|name| add(name)),
        "toml" => started_by_setting(&file.text)
            .iter()
            .for_each(|name| add(name)),
        "yml" | "sh" | "bash" | "zsh" => started_by_shell(&file.text)
            .iter()
            .for_each(|name| add(name)),
        _ if NAMED.contains(&name_of(&file.path)) || file.text.starts_with("#!") => {
            started_by_shell(&file.text)
                .iter()
                .for_each(|name| add(name))
        }
        _ => {}
    }
    found
}

/// Whole words outside comments. A word after a slash is the end of a path, so
/// `/usr/bin/python3` counts and `node-version` does not.
fn started_by_shell(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    for (index, line) in text.lines().enumerate() {
        let line = line.trim();
        if line.starts_with('#') && !(index == 0 && line.starts_with("#!")) {
            continue;
        }
        if line.contains("actions/setup-python") {
            found.push("python".to_string());
        }
        if line.contains("actions/setup-node") {
            found.push("node".to_string());
        }
        for word in line.split(|ch: char| !(ch.is_ascii_alphanumeric() || "-_./@".contains(ch))) {
            let last = word.rsplit('/').next().unwrap_or(word);
            if [PYTHON, NODE, OTHER].concat().contains(&last) {
                found.push(last.to_string());
            }
        }
    }
    found
}

/// Commands kept as a list in a settings file.
fn started_by_setting(text: &str) -> Vec<String> {
    let lines = text.lines().map(str::trim);
    lines
        .filter(|line| !line.starts_with('#'))
        .flat_map(quoted_programs)
        .collect()
}

/// `Command::new("node")`, a list that begins with a program, and any path to one.
/// The word "python" alone is also the name of an old executor in a save.
fn started_by_rust(text: &str) -> Vec<String> {
    let lines = text.lines().map(str::trim);
    lines
        .filter(|line| !line.starts_with("//"))
        .flat_map(|line| {
            let mut found = quoted_programs(line);
            found.retain(|name| {
                name == "python3"
                    || line.contains(&format!("::new(\"{name}\")"))
                    || line.contains(&format!("[\"{name}\", "))
            });
            found
        })
        .collect()
}

fn quoted_programs(line: &str) -> Vec<String> {
    let known = [PYTHON, NODE, OTHER].concat();
    let inside = line.split('"').skip(1).step_by(2);
    inside
        .map(|word| word.rsplit('/').next().unwrap_or(word))
        .filter(|word| known.contains(word))
        .map(str::to_string)
        .collect()
}

/// Everything wrong with the list, against the files that Git holds.
pub fn faults(ledger: &Ledger, files: &[Tracked]) -> Vec<String> {
    let mut hits = Vec::new();
    let mut listed: BTreeMap<&str, &Group> = BTreeMap::new();
    for group in &ledger.group {
        for path in &group.files {
            if listed.insert(path, group).is_some() {
                hits.push(format!("{path} is listed twice"));
            }
        }
    }
    let held: BTreeMap<&str, &Tracked> = files.iter().map(|f| (f.path.as_str(), f)).collect();
    for path in listed.keys() {
        if !held.contains_key(path) {
            hits.push(format!("{path} is listed and is not in the repository"));
        }
    }
    for file in files {
        let starts = runs(file);
        let Some(group) = listed.get(file.path.as_str()) else {
            if ending(&file.path) == "rs" || ending(&file.path) == "toml" {
                if !starts.is_empty() {
                    hits.push(format!(
                        "{} starts {} and is not listed",
                        file.path,
                        words(&starts)
                    ));
                }
            } else if can_run(file) {
                hits.push(format!("{} can run and is not listed", file.path));
            } else if !ledger.data.contains_key(ending(&file.path)) {
                hits.push(format!("{} is of a kind that is not listed", file.path));
            }
            continue;
        };
        let more: BTreeSet<String> = starts
            .into_iter()
            .filter(|name| !group.runs.contains(name))
            .collect();
        if !more.is_empty() {
            hits.push(format!(
                "{} starts {}, which {} does not allow",
                file.path,
                words(&more),
                group.name
            ));
        }
    }
    for group in &ledger.group {
        for program in &group.runs {
            let used = group.files.iter().any(|path| {
                held.get(path.as_str())
                    .is_some_and(|file| runs(file).contains(program))
            });
            if !used {
                hits.push(format!(
                    "{} says {program}, and none of its files uses it",
                    group.name
                ));
            }
        }
    }
    hits
}

fn words(names: &BTreeSet<String>) -> String {
    names.iter().cloned().collect::<Vec<_>>().join(" and ")
}

/// What still has to leave before the port is complete.
pub fn unfinished(ledger: &Ledger) -> Vec<String> {
    let left = ledger
        .group
        .iter()
        .filter(|group| !matches!(group.leaves.as_str(), "stays" | "excepted"));
    left.map(|group| {
        format!(
            "{}: {} files leave in {}",
            group.name,
            group.files.len(),
            group.leaves
        )
    })
    .collect()
}

/// The inventory of one commit, for the release record.
pub fn report(ledger: &Ledger, files: &[Tracked], revision: &str) -> Value {
    let held: BTreeMap<&str, &Tracked> = files.iter().map(|f| (f.path.as_str(), f)).collect();
    let mut endings: BTreeMap<&str, usize> = BTreeMap::new();
    let listed: BTreeSet<&str> = ledger
        .group
        .iter()
        .flat_map(|group| group.files.iter().map(String::as_str))
        .collect();
    for file in files {
        if !listed.contains(file.path.as_str()) {
            *endings.entry(ending(&file.path)).or_default() += 1;
        }
    }
    let groups: Vec<Value> = ledger
        .group
        .iter()
        .map(|group| {
            let rows: Vec<Value> = group
                .files
                .iter()
                .filter_map(|path| held.get(path.as_str()))
                .map(|file| json!({"path": file.path, "runs": runs(file)}))
                .collect();
            json!({
                "name": group.name, "leaves": group.leaves, "why": group.why,
                "owner": group.owner, "files": rows,
            })
        })
        .collect();
    json!({
        "commit": revision,
        "rust_files": endings.remove("rs").unwrap_or(0),
        "data_files": endings,
        "groups": groups,
        "complete": unfinished(ledger).is_empty(),
        "left_to_port": unfinished(ledger),
    })
}

/// Read the files of a revision, or of the index when `revision` is empty.
pub fn tracked(root: &Path, revision: &str) -> Result<Vec<Tracked>, String> {
    let listed = if revision.is_empty() {
        crate::git_bytes(root, &["ls-files", "-s", "-z"])?
    } else {
        crate::git_bytes(root, &["ls-tree", "-r", "-z", revision])?
    };
    let mut rows = Vec::new();
    for row in String::from_utf8_lossy(&listed).split('\0') {
        let Some((facts, path)) = row.split_once('\t') else {
            continue;
        };
        let facts: Vec<&str> = facts.split(' ').collect();
        // The index gives mode, id and stage. A tree gives mode, kind and id.
        let id = if revision.is_empty() {
            facts[1]
        } else {
            facts[2]
        };
        rows.push((path.to_string(), facts[0] == "100755", id.to_string()));
    }
    let texts = blobs(root, rows.iter().map(|(path, _, id)| (path, id)))?;
    let files = rows.into_iter().map(|(path, executable, _)| Tracked {
        text: texts.get(&path).cloned().unwrap_or_default(),
        path,
        executable,
    });
    Ok(files.collect())
}

/// Endings whose bytes are not worth reading.
const MEDIA: &[&str] = &[
    "png", "jpg", "webp", "img", "mp3", "mp4", "ogg", "ttf", "xz", "zip", "json", "yaml",
];

fn blobs<'a>(
    root: &Path,
    rows: impl Iterator<Item = (&'a String, &'a String)>,
) -> Result<BTreeMap<String, String>, String> {
    let wanted: Vec<_> = rows
        .filter(|(path, _)| !MEDIA.contains(&ending(path)) || NAMED.contains(&name_of(path)))
        .collect();
    let mut child = Command::new("git")
        .args(["cat-file", "--batch"])
        .current_dir(root)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|err| format!("git cat-file: {err}"))?;
    let mut ask = child.stdin.take().ok_or("git cat-file has no input")?;
    let ids: String = wanted.iter().map(|(_, id)| format!("{id}\n")).collect();
    let asking = std::thread::spawn(move || ask.write_all(ids.as_bytes()));
    let output = child.wait_with_output().map_err(|err| err.to_string())?;
    asking
        .join()
        .map_err(|_| "git cat-file stopped".to_string())?
        .map_err(|err| format!("git cat-file: {err}"))?;
    let mut rest = output.stdout.as_slice();
    let mut texts = BTreeMap::new();
    for (path, _) in wanted {
        let end = rest.iter().position(|byte| *byte == b'\n');
        let end = end.ok_or_else(|| format!("git gave no contents for {path}"))?;
        let head = String::from_utf8_lossy(&rest[..end]).into_owned();
        let size: usize = head
            .rsplit(' ')
            .next()
            .and_then(|size| size.parse().ok())
            .ok_or_else(|| format!("git answered {head} for {path}"))?;
        let body = rest
            .get(end + 1..end + 1 + size)
            .ok_or_else(|| format!("git cut {path} short"))?;
        texts.insert(path.clone(), String::from_utf8_lossy(body).into_owned());
        rest = rest.get(end + 2 + size..).unwrap_or_default();
    }
    Ok(texts)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEDGER: &str = r#"
[data]
md = "Words"
json = "Data"
[[group]]
name = "Old tools"
leaves = "M7"
why = "Not ported yet"
owner = "tools"
runs = ["python"]
files = ["tools/old.py"]
[[group]]
name = "Launchers"
leaves = "stays"
why = "Git starts it"
owner = "tools"
files = ["run.sh"]
"#;

    fn file(path: &str, text: &str) -> Tracked {
        Tracked {
            path: path.into(),
            executable: false,
            text: text.into(),
        }
    }

    fn with(extra: Vec<Tracked>) -> Vec<String> {
        let mut files = vec![
            file("tools/old.py", "import os"),
            file("run.sh", "#!/bin/sh\n# not python\ncargo run\n"),
            file("README.md", "Run python3 tools/old.py"),
            file("core/src/a.rs", "let pin = \"python\";"),
        ];
        files.retain(|held| extra.iter().all(|new| new.path != held.path));
        files.extend(extra);
        faults(&parse(LEDGER).unwrap(), &files)
    }

    #[test]
    fn a_list_that_matches_the_repository_passes() {
        assert_eq!(with(vec![]), Vec::<String>::new());
    }

    #[test]
    fn a_new_file_that_can_run_fails() {
        for (path, text) in [
            ("tools/new.py", ""),
            ("engine/tests/test_new.py", ""),
            ("e2e/new.spec.ts", ""),
            ("site/new.js", ""),
            (".github/workflows/new.yml", ""),
            ("tools/new", "#!/usr/bin/env python3"),
            ("site/new.html", "<script>go()</script>"),
            ("site/new.svg", "<svg><script>go()</script></svg>"),
            ("lib/new.so", ""),
            ("x/package.json", "{}"),
        ] {
            let hits = with(vec![file(path, text)]);
            assert_eq!(hits.len(), 1, "{path}: {hits:?}");
            assert!(hits[0].contains(path), "{hits:?}");
        }
        let mut marked = file("tools/plain", "");
        marked.executable = true;
        assert_eq!(with(vec![marked]).len(), 1);
        assert_eq!(with(vec![file("a.odd", "")]).len(), 1);
    }

    #[test]
    fn a_listed_file_may_not_start_more_than_its_group_says() {
        for line in [
            "python3 - <<'PY'",
            "exec /usr/bin/python3 x",
            "x=$(node -e 1)",
            "npx playwright test",
        ] {
            let hits = with(vec![file("run.sh", line)]);
            assert_eq!(hits.len(), 1, "{line}: {hits:?}");
        }
        for line in ["echo node-version", "# python", "cargo run --bin nodes"] {
            assert!(with(vec![file("run.sh", line)]).is_empty(), "{line}");
        }
    }

    #[test]
    fn rust_and_settings_may_not_start_an_interpreter_unlisted() {
        for text in [
            "Command::new(\"node\")",
            "let args = [\"python\", \"-m\"];",
            "\"/opt/homebrew/bin/python3\",",
        ] {
            assert_eq!(with(vec![file("core/src/b.rs", text)]).len(), 1, "{text}");
        }
        assert!(with(vec![file("core/src/b.rs", "kind == \"node\"")]).is_empty());
        let setting = file("quality.toml", "command = [\"python\", \"-m\"]");
        assert_eq!(with(vec![setting]).len(), 1);
    }

    #[test]
    fn a_line_for_a_file_that_left_fails() {
        let files = [file("run.sh", "#!/bin/sh")];
        let hits = faults(&parse(LEDGER).unwrap(), &files);
        assert!(hits
            .iter()
            .any(|hit| hit.contains("tools/old.py is listed")));
        assert!(hits.iter().any(|hit| hit.contains("none of its files")));
    }

    #[test]
    fn what_stays_may_not_need_an_interpreter() {
        let wrong = LEDGER.replace("leaves = \"M7\"", "leaves = \"stays\"");
        assert!(parse(&wrong).unwrap_err().contains("may not start python"));
        assert_eq!(unfinished(&parse(LEDGER).unwrap()).len(), 1);
    }

    #[test]
    fn the_exception_covers_the_hosted_functions_and_node_alone() {
        let ledger = |path: &str, program: &str| {
            LEDGER
                .replace("leaves = \"M7\"", "leaves = \"excepted\"")
                .replace("tools/old.py", path)
                .replace("\"python\"", &format!("\"{program}\""))
        };
        let hosted = parse(&ledger("platform/functions/shop/index.mjs", "node")).unwrap();
        assert!(unfinished(&hosted).is_empty());
        for path in [
            "tools/new.mjs",
            "platform/functions.mjs",
            "tools/check-shop.sh.mjs",
        ] {
            let refused = parse(&ledger(path, "node")).unwrap_err();
            assert!(refused.contains("does not cover"), "{refused}");
        }
        let refused = parse(&ledger("platform/functions/shop/a.py", "python")).unwrap_err();
        assert!(refused.contains("only node"), "{refused}");
    }
}
