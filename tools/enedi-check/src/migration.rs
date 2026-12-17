//! New Python implementation files, and dependencies the ledger calls removed.

pub fn is_new_python_implementation(path: &str, roots: &[String], exempt_roots: &[String]) -> bool {
    if !path.ends_with(".py") {
        return false;
    }
    if exempt_roots.iter().any(|root| path.starts_with(root)) {
        return false;
    }
    if !roots.iter().any(|root| path.starts_with(root)) {
        return false;
    }
    let name = path.rsplit(['/', '\\']).next().unwrap_or(path);
    if name.starts_with("test_") || name.ends_with("_test.py") {
        return false;
    }
    !path.split(['/', '\\']).any(|part| part == "tests")
}

pub fn new_python_without_ownership(
    added: &[String],
    roots: &[String],
    exempt_roots: &[String],
    ownership_line_added: bool,
    reason_ok: bool,
) -> Vec<String> {
    if reason_ok {
        return Vec::new();
    }
    added
        .iter()
        .filter(|path| is_new_python_implementation(path, roots, exempt_roots))
        .filter(|_| !ownership_line_added)
        .map(|path| {
            format!(
                "{path} is new Python implementation; stage a line in docs/ownership.md or set ENEDI_CHANGE_MIGRATION to a sentence"
            )
        })
        .collect()
}

/// Backtick names on lines that say a dependency was removed.
/// The current ledger does not use that wording; an empty list means this scan found nothing to enforce.
pub fn removed_dependency_names(ownership: &str) -> Vec<String> {
    let mut names = Vec::new();
    for line in ownership.lines() {
        if !line.to_ascii_lowercase().contains("removed") {
            continue;
        }
        for name in backtick_names(line) {
            if !names.contains(&name) {
                names.push(name);
            }
        }
    }
    names
}

fn backtick_names(line: &str) -> Vec<String> {
    let mut names = Vec::new();
    let mut rest = line;
    while let Some(start) = rest.find('`') {
        rest = &rest[start + 1..];
        if let Some(end) = rest.find('`') {
            let name = &rest[..end];
            if is_package_name(name) {
                names.push(name.to_string());
            }
            rest = &rest[end + 1..];
        } else {
            break;
        }
    }
    names
}

fn is_package_name(name: &str) -> bool {
    let mut chars = name.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if !first.is_ascii_lowercase() {
        return false;
    }
    chars.all(|ch| ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '-' || ch == '_')
}

pub fn reintroduced_dependencies(removed: &[String], diff: &str) -> Vec<String> {
    if removed.is_empty() {
        return Vec::new();
    }
    let mut hits = Vec::new();
    let mut path = String::new();
    for line in diff.lines() {
        if let Some(next) = line.strip_prefix("+++ b/") {
            path = next.to_string();
            continue;
        }
        if !is_dependency_file(&path) {
            continue;
        }
        let Some(body) = line.strip_prefix('+') else {
            continue;
        };
        if body.starts_with("+++") {
            continue;
        }
        for name in removed {
            if introduces_name(body, name) {
                let message = format!("{path} reintroduces removed dependency {name}");
                if !hits.contains(&message) {
                    hits.push(message);
                }
            }
        }
    }
    hits
}

fn is_dependency_file(path: &str) -> bool {
    path.ends_with("Cargo.toml")
        || path.ends_with("requirements.txt")
        || path.ends_with("pyproject.toml")
        || path.ends_with("package.json")
}

fn introduces_name(line: &str, name: &str) -> bool {
    let trimmed = line.trim();
    if trimmed.starts_with('#') || trimmed.starts_with("//") {
        return false;
    }
    if let Some((key, _)) = trimmed.split_once('=') {
        return key.trim().trim_matches('"').trim_matches('\'') == name;
    }
    trimmed
        .split(|ch: char| !ch.is_ascii_alphanumeric() && ch != '-' && ch != '_')
        .any(|word| word == name)
        && (trimmed.contains("==") || trimmed.contains(">="))
}

#[cfg(test)]
mod tests {
    use super::{
        is_new_python_implementation, new_python_without_ownership, reintroduced_dependencies,
        removed_dependency_names,
    };
    use std::env::temp_dir;
    use std::fs;
    use std::time::{SystemTime, UNIX_EPOCH};

    fn roots() -> Vec<String> {
        vec!["engine/dmcore/".to_string(), "studio/".to_string()]
    }

    fn exempt() -> Vec<String> {
        vec!["engine/tests/".to_string(), "tools/".to_string()]
    }

    #[test]
    fn new_engine_python_without_ownership_is_flagged() {
        let added = vec!["engine/dmcore/fresh.py".to_string()];
        let hits = new_python_without_ownership(&added, &roots(), &exempt(), false, false);
        assert_eq!(hits.len(), 1);
        assert!(hits[0].contains("docs/ownership.md"));
        assert!(new_python_without_ownership(&added, &roots(), &exempt(), true, false).is_empty());
        assert!(new_python_without_ownership(&added, &roots(), &exempt(), false, true).is_empty());
        assert!(!is_new_python_implementation(
            "engine/tests/test_fresh.py",
            &roots(),
            &exempt()
        ));
        assert!(!is_new_python_implementation(
            "engine/dmcore/test_fresh.py",
            &roots(),
            &exempt()
        ));
        assert!(!is_new_python_implementation(
            "tools/quality/fresh.py",
            &roots(),
            &exempt()
        ));
        let wider = vec![
            "engine/".to_string(),
            "studio/".to_string(),
            "site/".to_string(),
            "packaging/".to_string(),
        ];
        let wider_exempt = vec![
            "engine/tests/".to_string(),
            "tools/".to_string(),
            "e2e/".to_string(),
        ];
        assert!(is_new_python_implementation(
            "engine/scripts/fresh.py",
            &wider,
            &wider_exempt
        ));
        assert!(is_new_python_implementation(
            "site/fresh.py",
            &wider,
            &wider_exempt
        ));
        assert!(!is_new_python_implementation(
            "engine/tests/fresh.py",
            &wider,
            &wider_exempt
        ));
        assert!(!is_new_python_implementation(
            "e2e/fresh.py",
            &wider,
            &wider_exempt
        ));
    }

    #[test]
    fn removed_name_in_a_temp_ledger_is_rejected_when_readded() {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos();
        let dir = temp_dir().join(format!("enedi-migration-{stamp}"));
        fs::create_dir_all(&dir).unwrap();
        let ledger = "The host removed `requests` after the port.\n";
        fs::write(dir.join("ownership.md"), ledger).unwrap();
        let read = fs::read_to_string(dir.join("ownership.md")).unwrap();
        let names = removed_dependency_names(&read);
        assert_eq!(names, vec!["requests".to_string()]);
        let diff = "\
+++ b/engine/requirements.txt
@@ -1,0 +1,1 @@
+requests==2.32.0
";
        let hits = reintroduced_dependencies(&names, diff);
        assert_eq!(hits.len(), 1);
        let _ = fs::remove_dir_all(&dir);
    }
}
