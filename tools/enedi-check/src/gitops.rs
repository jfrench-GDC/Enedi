//! Git name-status, push records, and lines a diff introduces.
//!
//! A rename keeps both paths. Callers decide protection from either one.
//! Push records are the four fields Git writes to a pre-push hook.

use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Change {
    pub status: char,
    pub path: String,
    /// Source path of a rename or copy. The destination is `path`.
    pub previous: Option<String>,
}

impl Change {
    pub fn paths(&self) -> Vec<&str> {
        let mut paths = Vec::with_capacity(2);
        if let Some(previous) = &self.previous {
            paths.push(previous.as_str());
        }
        paths.push(self.path.as_str());
        paths
    }
}

pub fn all_paths(changes: &[Change]) -> Vec<String> {
    let mut paths = Vec::new();
    for change in changes {
        for path in change.paths() {
            if !paths.iter().any(|seen| seen == path) {
                paths.push(path.to_string());
            }
        }
    }
    paths
}

/// `git diff --name-status -z`. Renames and copies are status, old path, new path.
pub fn parse_name_status(raw: &[u8]) -> Result<Vec<Change>, String> {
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
            return Err("truncated git name-status".to_string());
        }
        let first = String::from_utf8_lossy(parts[index]).to_string();
        index += 1;
        let status_char = status.chars().next().unwrap_or('M');
        if status_char == 'R' || status_char == 'C' {
            if index >= parts.len() {
                return Err("truncated git rename".to_string());
            }
            let destination = String::from_utf8_lossy(parts[index]).to_string();
            index += 1;
            changes.push(Change {
                status: status_char,
                path: destination,
                previous: Some(first),
            });
        } else {
            changes.push(Change {
                status: status_char,
                path: first,
                previous: None,
            });
        }
    }
    Ok(changes)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RefUpdate {
    pub local_ref: String,
    pub local_sha: String,
    pub remote_ref: String,
    pub remote_sha: String,
}

pub fn is_zero_sha(sha: &str) -> bool {
    !sha.is_empty() && sha.chars().all(|ch| ch == '0')
}

pub fn is_delete(update: &RefUpdate) -> bool {
    is_zero_sha(&update.local_sha)
}

/// The two revisions CI should pass to `diff`.
///
/// A pull request is `origin/<base>` to the pull request head. `github.sha` on
/// that event is the merge commit, so it is not the head. A direct push is the
/// previous tip (`before`) to the pushed commit. A new branch, whose `before`
/// is all zeros, is the default branch to the pushed commit.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CiRange {
    pub base: String,
    pub head: String,
}

pub fn select_ci_range(
    event: &str,
    before: &str,
    base_ref: &str,
    pr_head: &str,
    sha: &str,
    default_branch: &str,
) -> Result<CiRange, String> {
    match event {
        "pull_request" => {
            if base_ref.is_empty() || pr_head.is_empty() {
                return Err(
                    "a pull request is checked from its base ref to its head, not the merge commit"
                        .to_string(),
                );
            }
            Ok(CiRange {
                base: format!("origin/{base_ref}"),
                head: pr_head.to_string(),
            })
        }
        "push" if !before.is_empty() && !is_zero_sha(before) => {
            if sha.is_empty() {
                return Err("a push needs the commit that was pushed".to_string());
            }
            Ok(CiRange {
                base: before.to_string(),
                head: sha.to_string(),
            })
        }
        _ => {
            if default_branch.is_empty() || sha.is_empty() {
                return Err(
                    "the change range needs the default branch and the commit being checked"
                        .to_string(),
                );
            }
            Ok(CiRange {
                base: format!("origin/{default_branch}"),
                head: sha.to_string(),
            })
        }
    }
}

/// Lines Git writes to pre-push: `local-ref local-sha remote-ref remote-sha`.
pub fn parse_push_lines(text: &str) -> Result<Vec<RefUpdate>, String> {
    let mut updates = Vec::new();
    for (index, raw) in text.lines().enumerate() {
        let line = raw.trim_end_matches('\r').trim();
        if line.is_empty() {
            continue;
        }
        let parts: Vec<&str> = line.split(' ').collect();
        if parts.len() != 4 {
            return Err(format!(
                "push line {}: expected local ref, local sha, remote ref, and remote sha",
                index + 1
            ));
        }
        if !is_sha(parts[1]) || !is_sha(parts[3]) {
            return Err(format!(
                "push line {}: commit ids must be 40 or 64 hex characters",
                index + 1
            ));
        }
        updates.push(RefUpdate {
            local_ref: parts[0].to_string(),
            local_sha: parts[1].to_string(),
            remote_ref: parts[2].to_string(),
            remote_sha: parts[3].to_string(),
        });
    }
    Ok(updates)
}

fn is_sha(value: &str) -> bool {
    (value.len() == 40 || value.len() == 64) && value.chars().all(|ch| ch.is_ascii_hexdigit())
}

/// New-file line numbers for each `+++ b/` path. Context lines are not included.
pub fn introduced_lines(diff: &str) -> BTreeMap<String, BTreeSet<usize>> {
    let mut map: BTreeMap<String, BTreeSet<usize>> = BTreeMap::new();
    let mut current = String::new();
    let mut new_line: Option<usize> = None;
    for line in diff.lines() {
        if let Some(path) = line.strip_prefix("+++ b/") {
            current = path.to_string();
            map.entry(current.clone()).or_default();
            new_line = None;
            continue;
        }
        if let Some(rest) = line.strip_prefix("@@") {
            new_line = hunk_new_start(rest);
            continue;
        }
        if current.is_empty() {
            continue;
        }
        if line.starts_with('\\') {
            continue;
        }
        let Some(cursor) = new_line.as_mut() else {
            continue;
        };
        if line.starts_with('+') {
            map.entry(current.clone()).or_default().insert(*cursor);
            *cursor += 1;
        } else if line.starts_with('-') {
            // Removed lines do not advance the new-file cursor.
        } else if line.starts_with(' ') {
            *cursor += 1;
        }
    }
    map
}

fn hunk_new_start(rest: &str) -> Option<usize> {
    let rest = rest.trim_start();
    let plus = rest.find('+')?;
    let after = &rest[plus + 1..];
    let digits: String = after.chars().take_while(|ch| ch.is_ascii_digit()).collect();
    digits.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::{
        all_paths, introduced_lines, is_delete, parse_name_status, parse_push_lines,
        select_ci_range, Change,
    };

    #[test]
    fn a_rename_keeps_the_old_path_and_the_new_path() {
        let mut raw = Vec::new();
        raw.extend_from_slice(b"R100\0docs/acceptance/locks.json\0notes/locks.json\0");
        raw.extend_from_slice(b"M\0core/src/lib.rs\0");
        let changes = parse_name_status(&raw).unwrap();
        assert_eq!(
            changes[0],
            Change {
                status: 'R',
                path: "notes/locks.json".to_string(),
                previous: Some("docs/acceptance/locks.json".to_string()),
            }
        );
        let paths = all_paths(&changes);
        assert!(paths
            .iter()
            .any(|path| path == "docs/acceptance/locks.json"));
        assert!(paths.iter().any(|path| path == "notes/locks.json"));
        assert!(paths.iter().any(|path| path == "core/src/lib.rs"));
    }

    #[test]
    fn a_truncated_rename_is_an_error() {
        let raw = b"R100\0docs/acceptance/locks.json\0".to_vec();
        assert!(parse_name_status(&raw).is_err());
    }

    #[test]
    fn push_lines_keep_every_ref_and_reject_a_short_line() {
        let text = "\
refs/heads/other abcdefabcdefabcdefabcdefabcdefabcdefabcd refs/heads/other 0000000000000000000000000000000000000000
refs/heads/main 0123456789abcdef0123456789abcdef01234567 refs/heads/main 0123456789abcdef0123456789abcdef01234567
";
        let updates = parse_push_lines(text).unwrap();
        assert_eq!(updates.len(), 2);
        assert!(is_delete(&parse_push_lines(
            "refs/heads/old 0000000000000000000000000000000000000000 refs/heads/old abcdefabcdefabcdefabcdefabcdefabcdefabcd\n"
        )
        .unwrap()[0]));
        assert!(parse_push_lines("refs/heads/main HEAD refs/heads/main HEAD\n").is_err());
    }

    #[test]
    fn ci_range_uses_the_pull_request_head_and_the_pushed_commits() {
        let pr = select_ci_range("pull_request", "", "main", "head", "merge", "main").unwrap();
        assert_eq!(pr.base, "origin/main");
        assert_eq!(pr.head, "head");
        let push = select_ci_range("push", "before", "", "", "after", "main").unwrap();
        assert_eq!(push.base, "before");
        assert_eq!(push.head, "after");
        let fresh = select_ci_range(
            "push",
            "0000000000000000000000000000000000000000",
            "",
            "",
            "after",
            "main",
        )
        .unwrap();
        assert_eq!(fresh.base, "origin/main");
        assert_eq!(fresh.head, "after");
        assert!(select_ci_range("pull_request", "", "", "", "merge", "main").is_err());
    }

    #[test]
    fn introduced_lines_ignore_context_and_count_additions() {
        let diff = "\
+++ b/note.txt
@@ -1,2 +1,3 @@
 kept
-old
+new one
+new two
";
        let lines = introduced_lines(diff);
        let set = lines.get("note.txt").unwrap();
        assert!(!set.contains(&1));
        assert!(set.contains(&2));
        assert!(set.contains(&3));
    }
}
