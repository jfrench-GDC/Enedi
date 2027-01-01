//! Publish the rules-core check as a pull request artifact.
//!
//! The body is the end of the test output from this run. It does not restate
//! counts that the log does not contain.

use std::env;
use std::fs;
use std::path::Path;
use std::process::Command;

const NAME: &str = "Rules core";
const LINES: usize = 30;

fn tail(log: &Path) -> String {
    let text = fs::read(log).unwrap_or_default();
    let text = String::from_utf8_lossy(&text);
    let lines: Vec<&str> = text.lines().collect();
    if lines.is_empty() {
        return "(no output captured)".to_string();
    }
    lines[lines.len().saturating_sub(LINES)..].join("\n")
}

fn body(log: &Path, sha: &str, runner: &str) -> String {
    let short: String = sha.chars().take(12).collect();
    format!(
        "# Rules core\n\nRust rules on `{runner}`, commit `{short}`.\n\n## Tables\n\n```\n{}\n```\n\n\
         The Rules core workflow runs the core tests, with the reference tapes, on Windows. \
         This note is the Linux run.\n",
        tail(log)
    )
}

/// GitHub answers this way while the repository has no pull request artifacts.
fn not_offered(detail: &str) -> bool {
    let detail = detail.to_lowercase();
    ["404", "403", "not found"]
        .iter()
        .any(|part| detail.contains(part))
}

/// `--log FILE --sha COMMIT --pr NUMBER [--runner NAME] [--dry-run]`
pub fn main(args: &[String]) -> Result<i32, String> {
    let value = |name: &str| {
        let at = args.iter().position(|arg| arg == name)?;
        args.get(at + 1).map(String::as_str)
    };
    let need = |name: &str| value(name).ok_or(format!("review-note needs {name}"));
    let (log, sha) = (need("--log")?, need("--sha")?);
    let body = body(
        Path::new(log),
        sha,
        value("--runner").unwrap_or("ubuntu-latest"),
    );
    if args.iter().any(|arg| arg == "--dry-run") {
        print!("{body}");
        return Ok(0);
    }
    let number = need("--pr")?;
    let repo = env::var("GITHUB_REPOSITORY")
        .map_err(|_| "GITHUB_REPOSITORY is required to publish".to_string())?;
    let output = Command::new("gh")
        .args(["api", "--method", "PUT"])
        .arg(format!("repos/{repo}/pulls/{number}/artifacts/{NAME}"))
        .args(["-f", "type=generic"])
        .args(["-f", &format!("commit_oid={sha}")])
        .args(["-f", &format!("body={body}")])
        .output()
        .map_err(|err| format!("gh: {err}"))?;
    if output.status.success() {
        println!("{}", String::from_utf8_lossy(&output.stdout).trim());
        return Ok(0);
    }
    let detail = String::from_utf8_lossy(&output.stderr);
    eprintln!("{}", detail.trim());
    if not_offered(&detail) {
        eprintln!(
            "Pull request artifacts are not available for this token yet. \
             Enable Pull Request Artifacts in GitHub Feature Preview."
        );
        return Ok(0);
    }
    Ok(output.status.code().unwrap_or(1))
}

#[cfg(test)]
mod tests {
    use super::{body, not_offered};
    use crate::tempdir::TempDir;
    use std::fs;

    #[test]
    fn the_note_holds_the_end_of_the_log_and_says_when_there_is_none() {
        let dir = TempDir::new("note").unwrap();
        let log = dir.path().join("log.txt");
        let missing = body(&log, "0123456789abcdef", "here");
        assert!(missing.contains("```\n(no output captured)\n```"));
        assert!(missing.contains("Rust rules on `here`, commit `0123456789ab`."));
        let lines: Vec<String> = (1..=40).map(|line| format!("line {line}")).collect();
        fs::write(&log, lines.join("\n")).unwrap();
        let note = body(&log, "0123", "here");
        assert!(note.contains("```\nline 11\n"));
        assert!(note.contains("line 40\n```"));
        assert!(!note.contains("line 10\n"));
    }

    #[test]
    fn only_a_missing_feature_is_forgiven() {
        assert!(not_offered("gh: Resource not found (HTTP 404)"));
        assert!(!not_offered("gh: Server Error (HTTP 500)"));
    }
}
