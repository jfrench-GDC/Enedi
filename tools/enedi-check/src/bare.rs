//! Takes Python and Node off a GitHub machine, so that a job shows what Enedi needs.
//!
//!   cargo enedi bare take    after a job's setup, before the work
//!   cargo enedi bare check   at the end
//!
//! `take` deletes every copy on the PATH and in the folders where GitHub's machines
//! keep them. On Linux and macOS it then puts a trap first on the PATH for each name.
//! `check` fails when a trap went off or when a copy still answers.

use std::collections::BTreeSet;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Names of the interpreters and of the tools that come with them.
const NAMES: &[&str] = &[
    "python", "pythonw", "pypy", "pip", "pipx", "node", "nodejs", "npm", "npx", "corepack", "yarn",
    "pnpm", "deno", "bun",
];
/// What the traps are called.
const TRAPS: &[&str] = &["python", "python3", "pip", "pip3", "node", "npm", "npx"];
/// Where a machine keeps whole copies, beside the links on its PATH.
const COPIES: &[&str] = &[
    "/Library/Frameworks/Python.framework",
    "/Library/Developer/CommandLineTools/usr/bin",
    "/Library/Developer/CommandLineTools/Library/Frameworks",
    "/opt/homebrew/Cellar",
    "/usr/local/Cellar",
    "/opt/pipx",
];

pub fn main(args: &[String]) -> Result<i32, String> {
    // It deletes programs, so it never runs on anyone's own computer.
    if std::env::var("GITHUB_ACTIONS").as_deref() != Ok("true") {
        return Err("bare deletes Python and Node, and runs only on GitHub's machines".into());
    }
    let temp = std::env::var_os("RUNNER_TEMP").ok_or("RUNNER_TEMP is not set")?;
    let home = PathBuf::from(temp).join("bare");
    match args {
        [word] if word == "take" => take(&home),
        [word] if word == "check" => check(&home),
        _ => Err("bare needs take or check".into()),
    }
}

/// Whether a file or folder is one of them: `python3.13.exe` is, `nodes` is not.
fn is_one(name: &str) -> bool {
    let name = name.to_ascii_lowercase();
    let ended = [".exe", ".cmd", ".ps1", ".bat"];
    let bare = ended.iter().find_map(|end| name.strip_suffix(end));
    let bare = bare.unwrap_or(&name);
    let bare = bare.split('@').next().unwrap_or(bare);
    let word = bare.trim_end_matches(|c: char| c.is_ascii_digit() || c == '.');
    NAMES.contains(&word)
}

/// What to delete: programs in the folders of the PATH, and whole copies.
fn found(path: &[PathBuf], copies: &[PathBuf]) -> BTreeSet<PathBuf> {
    let mut all = BTreeSet::new();
    for folder in path.iter().chain(copies) {
        for entry in std::fs::read_dir(folder).into_iter().flatten().flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let whole = copies.contains(folder);
            let framework = name.starts_with("Python") && name.ends_with(".framework");
            if is_one(&name) && (whole || !entry.path().is_dir()) || whole && framework {
                all.insert(entry.path());
            }
        }
    }
    all
}

fn on_path() -> Vec<PathBuf> {
    let path = std::env::var_os("PATH").unwrap_or_default();
    std::env::split_paths(&path).collect()
}

fn copies() -> Vec<PathBuf> {
    let mut all: Vec<PathBuf> = COPIES.iter().map(PathBuf::from).collect();
    for name in ["RUNNER_TOOL_CACHE", "AGENT_TOOLSDIRECTORY"] {
        all.extend(std::env::var_os(name).map(PathBuf::from));
    }
    for entry in std::fs::read_dir("/Applications")
        .into_iter()
        .flatten()
        .flatten()
    {
        if entry.file_name().to_string_lossy().starts_with("Xcode") {
            let inside = entry.path().join("Contents/Developer");
            all.extend([inside.join("usr/bin"), inside.join("Library/Frameworks")]);
        }
    }
    all
}

fn delete(path: &Path) -> Result<(), String> {
    let is_folder = std::fs::symlink_metadata(path).is_ok_and(|at| at.is_dir());
    let done = if is_folder {
        std::fs::remove_dir_all(path)
    } else {
        std::fs::remove_file(path)
    };
    match done {
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(()),
        Err(_) if cfg!(unix) => {
            let run = Command::new("sudo").args(["rm", "-rf"]).arg(path).output();
            let run = run.map_err(|err| format!("sudo: {err}"))?;
            if run.status.success() {
                return Ok(());
            }
            Err(String::from_utf8_lossy(&run.stderr).trim().to_string())
        }
        other => other.map_err(|err| err.to_string()),
    }
}

/// Whether this program still runs. macOS keeps an empty `python3` in /usr/bin that
/// nobody can delete. It looks for a copy in Xcode and then on the PATH, so it is asked
/// with the traps off the PATH, or the question itself would set one off.
fn answers(program: &Path) -> bool {
    let path = on_path()
        .into_iter()
        .filter(|at| !at.ends_with("bare/traps"));
    let run = Command::new(program)
        .arg("--version")
        .env("PATH", std::env::join_paths(path).unwrap_or_default())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
    run.is_ok_and(|status| status.success())
}

fn take(home: &Path) -> Result<i32, String> {
    for path in found(&on_path(), &copies()) {
        match delete(&path) {
            Ok(()) => println!("deleted {}", path.display()),
            Err(why) => println!("kept {}: {why}", path.display()),
        }
    }
    let _ = std::fs::remove_dir_all(home);
    std::fs::create_dir_all(home).map_err(|err| err.to_string())?;
    if cfg!(unix) {
        let bin = lay_traps(home)?;
        let list = std::env::var_os("GITHUB_PATH").ok_or("GITHUB_PATH is not set")?;
        let mut list = std::fs::OpenOptions::new()
            .append(true)
            .create(true)
            .open(list)
            .map_err(|err| err.to_string())?;
        writeln!(list, "{}", bin.display()).map_err(|err| err.to_string())?;
    }
    check(home)
}

/// Programs that write down who started them and then fail.
fn lay_traps(home: &Path) -> Result<PathBuf, String> {
    let bin = home.join("traps");
    std::fs::create_dir_all(&bin).map_err(|err| err.to_string())?;
    let marks = home.join("started");
    for name in TRAPS {
        let text = format!(
            "#!/bin/sh\necho \"{name} $* (from $(ps -o args= -p $PPID))\" >> '{}'\nexit 127\n",
            marks.display()
        );
        let path = bin.join(name);
        std::fs::write(&path, text).map_err(|err| err.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let open = std::fs::Permissions::from_mode(0o755);
            std::fs::set_permissions(&path, open).map_err(|err| err.to_string())?;
        }
    }
    // A trap that cannot go off would say nothing.
    if answers(&bin.join(TRAPS[0])) || std::fs::remove_file(&marks).is_err() {
        return Err("the traps do not work".into());
    }
    Ok(bin)
}

fn faults(home: &Path, path: &[PathBuf], copies: &[PathBuf]) -> Vec<String> {
    let traps = home.join("traps");
    let path: Vec<PathBuf> = path.iter().filter(|at| **at != traps).cloned().collect();
    let left = found(&path, copies).into_iter();
    let mut all: Vec<String> = left
        .filter(|at| at.is_dir() || answers(at))
        .map(|at| format!("{} is still here", at.display()))
        .collect();
    let started = std::fs::read_to_string(home.join("started")).unwrap_or_default();
    all.extend(
        started
            .lines()
            .map(|line| format!("something started {line}")),
    );
    all
}

fn check(home: &Path) -> Result<i32, String> {
    if !home.is_dir() {
        return Err("bare take has not run in this job".into());
    }
    let faults = faults(home, &on_path(), &copies());
    for fault in &faults {
        println!("{fault}");
    }
    if faults.is_empty() {
        // Windows has no traps. A step there that needed one would have failed instead.
        let started = if cfg!(unix) {
            ", and nothing tried to start one"
        } else {
            ""
        };
        println!("no Python and no Node on this machine{started}");
    }
    Ok(i32::from(!faults.is_empty()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn versions_and_endings_are_known_and_other_words_are_not() {
        for name in [
            "python",
            "Python",
            "python3.13",
            "pip3",
            "node",
            "node.exe",
            "npx.cmd",
            "python@3.14",
            "PyPy",
        ] {
            assert!(is_one(name), "{name}");
        }
        for name in [
            "nodes",
            "pythonic",
            "python3-config",
            "cargo",
            "pipewire",
            "llvm@20",
        ] {
            assert!(!is_one(name), "{name}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn a_copy_that_stays_and_a_program_that_is_started_are_both_told() {
        let root = crate::tempdir::unique_dir("bare").unwrap();
        let (bin, cache) = (root.join("bin"), root.join("cache"));
        std::fs::create_dir_all(cache.join("Python/3.13/bin")).unwrap();
        std::fs::create_dir_all(cache.join("CodeQL")).unwrap();
        std::fs::create_dir_all(&bin).unwrap();
        std::os::unix::fs::symlink("/bin/true", bin.join("python3")).unwrap();
        std::os::unix::fs::symlink("/bin/false", bin.join("node")).unwrap();
        std::os::unix::fs::symlink("/bin/true", bin.join("cargo")).unwrap();
        let (path, copies) = (vec![bin.clone()], vec![cache.clone()]);
        let told = faults(&root, &path, &copies);
        assert_eq!(told.len(), 2, "{told:?}");
        assert!(told.iter().all(|line| line.ends_with("is still here")));
        for at in found(&path, &copies) {
            delete(&at).unwrap();
        }
        assert!(bin.join("cargo").exists() && cache.join("CodeQL").exists());
        assert!(faults(&root, &path, &copies).is_empty());

        let traps = lay_traps(&root).unwrap();
        let path = vec![traps.clone(), bin];
        assert!(faults(&root, &path, &copies).is_empty());
        let called = Command::new(traps.join("node")).arg("tool.js").status();
        assert!(!called.unwrap().success());
        let told = faults(&root, &path, &copies);
        assert!(
            told.len() == 1 && told[0].contains("started node tool.js"),
            "{told:?}"
        );
        std::fs::remove_dir_all(&root).unwrap();
    }
}
