//! Copies the games and rulebooks that ship with the app, as packaging/content-allowlist.txt names them.

use std::fs;
use std::path::{Path, PathBuf};

const SKIP: [&str; 3] = [".bak", ".lock", ".tmp"];

/// `*` stands for any run of characters, folder marks included, and `?` for one.
fn matches(pattern: &[u8], name: &[u8]) -> bool {
    match pattern.split_first() {
        None => name.is_empty(),
        Some((b'*', rest)) => (0..=name.len()).any(|i| matches(rest, &name[i..])),
        Some((b'?', rest)) => !name.is_empty() && matches(rest, &name[1..]),
        Some((c, rest)) => name.first() == Some(c) && matches(rest, &name[1..]),
    }
}

fn walk(folder: &Path, found: &mut Vec<PathBuf>) -> Result<(), String> {
    let list = fs::read_dir(folder).map_err(|e| format!("{}: {e}", folder.display()))?;
    for entry in list {
        let path = entry.map_err(|e| e.to_string())?.path();
        if path.is_dir() {
            walk(&path, found)?;
        } else {
            found.push(path);
        }
    }
    Ok(())
}

fn copy(from: &Path, to: &Path) -> std::io::Result<()> {
    if let Some(folder) = to.parent() {
        fs::create_dir_all(folder)?;
    }
    fs::copy(from, to)?;
    let modified = fs::metadata(from)?.modified()?;
    fs::File::options()
        .write(true)
        .open(to)?
        .set_modified(modified)
}

/// Returns how many files were copied.
pub fn pack(source: &Path, dest: &Path, allowlist: &Path) -> Result<usize, String> {
    let list =
        fs::read_to_string(allowlist).map_err(|e| format!("{}: {e}", allowlist.display()))?;
    let patterns: Vec<&str> = list
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .collect();
    let missing: Vec<&&str> = patterns
        .iter()
        .filter(|p| !p.contains('*') && !source.join(p).exists())
        .collect();
    if !missing.is_empty() {
        return Err(format!(
            "allowlist names files that do not exist: {missing:?}"
        ));
    }
    let mut copied = 0;
    for top in ["scenarios", "rulesets"] {
        let folder = dest.join(top);
        fs::create_dir_all(&folder).map_err(|e| format!("{}: {e}", folder.display()))?;
        let mut files = Vec::new();
        walk(&source.join(top), &mut files)?;
        files.sort();
        for path in files {
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            if name.starts_with('.') || SKIP.iter().any(|s| name.ends_with(s)) {
                continue;
            }
            let relative = path.strip_prefix(source).map_err(|e| e.to_string())?;
            let shown = relative.to_string_lossy().replace('\\', "/");
            if patterns
                .iter()
                .any(|p| matches(p.as_bytes(), shown.as_bytes()))
            {
                copy(&path, &dest.join(relative)).map_err(|e| format!("{shown}: {e}"))?;
                copied += 1;
            }
        }
    }
    Ok(copied)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scratch::Scratch;

    fn source() -> Scratch {
        let tmp = Scratch::new();
        for name in [
            "from/scenarios/a.yaml",
            "from/scenarios/a.art/deep/one.png",
            "from/scenarios/a.art/one.png.bak",
            "from/scenarios/a.art/.hidden",
            "from/scenarios/private.yaml",
            "from/rulesets/r.json",
        ] {
            tmp.write(name, name);
        }
        tmp
    }

    #[test]
    fn only_listed_files_are_packed() {
        let tmp = source();
        tmp.write(
            "list",
            "# games\nscenarios/a.yaml\nscenarios/a.art/**\n\nrulesets/*.json\n",
        );
        let (from, to) = (tmp.path().join("from"), tmp.path().join("to"));
        assert_eq!(pack(&from, &to, &tmp.path().join("list")), Ok(3));
        assert!(to.join("scenarios/a.yaml").is_file());
        assert!(to.join("scenarios/a.art/deep/one.png").is_file());
        assert!(to.join("rulesets/r.json").is_file());
        for name in ["private.yaml", "a.art/one.png.bak", "a.art/.hidden"] {
            assert!(!to.join("scenarios").join(name).exists(), "{name}");
        }
    }

    #[test]
    fn a_listed_file_that_is_missing_stops_the_package() {
        let tmp = source();
        tmp.write("list", "scenarios/gone.yaml\n");
        let error = pack(
            &tmp.path().join("from"),
            &tmp.path().join("to"),
            &tmp.path().join("list"),
        );
        assert!(error.unwrap_err().contains("scenarios/gone.yaml"));
    }

    #[test]
    fn the_shipped_list_names_only_files_that_exist() {
        let tmp = Scratch::new();
        let root = crate::root();
        let copied = pack(
            &root.join("engine"),
            &tmp.path().join("to"),
            &root.join("packaging/content-allowlist.txt"),
        );
        assert!(copied.unwrap() > 0);
    }
}
