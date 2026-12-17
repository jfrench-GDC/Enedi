//! Acceptance paths and the sentence required to change a protected fixture.

/// A reason is a short sentence: two words and at least 12 characters.
pub fn reason_is_sentence(reason: &str) -> bool {
    let trimmed = reason.trim();
    let words = trimmed.split_whitespace().count();
    words >= 2 && trimmed.chars().count() >= 12
}

pub fn is_protected(path: &str, protected: &[String]) -> bool {
    protected.iter().any(|item| {
        if item.ends_with('/') {
            path.starts_with(item.as_str())
        } else {
            path == item
        }
    })
}

pub fn protected_paths<'a>(paths: &'a [String], protected: &[String]) -> Vec<&'a str> {
    paths
        .iter()
        .filter(|path| is_protected(path, protected))
        .map(String::as_str)
        .collect()
}

/// Empty when nothing protected changed, or when `reason` is a sentence.
pub fn protected_without_reason(
    paths: &[String],
    protected: &[String],
    reason: Option<&str>,
) -> Vec<String> {
    let hits = protected_paths(paths, protected);
    if hits.is_empty() {
        return Vec::new();
    }
    if reason_is_sentence(reason.unwrap_or("")) {
        return Vec::new();
    }
    hits.into_iter()
        .map(|path| {
            format!(
                "{path} is a protected fixture or acceptance file; set ENEDI_CHANGE_REASON to a sentence (two words, at least 12 characters)"
            )
        })
        .collect()
}

pub fn touches_acceptance(paths: &[String], directory: &str) -> bool {
    let prefix = if directory.ends_with('/') {
        directory.to_string()
    } else {
        format!("{directory}/")
    };
    paths
        .iter()
        .any(|path| path == directory.trim_end_matches('/') || path.starts_with(&prefix))
}

const SENTENCE_TRAILERS: &[&str] = &[
    "acceptance-change:",
    "compatibility-change:",
    "fixture-update:",
    "testing-change:",
    "migration-change:",
    "design-change:",
];

/// Sentences copied from the commit that is being checked. Each field is set
/// only by its own trailer. An empty field means that category is not excused.
#[derive(Debug, Default, PartialEq, Eq)]
pub struct ExceptionEvidence {
    pub protected: Option<String>,
    pub testing: Option<String>,
    pub migration: Option<String>,
    pub design: Option<String>,
}

pub fn exception_evidence(message: &str) -> ExceptionEvidence {
    let mut evidence = ExceptionEvidence::default();
    for line in message.lines() {
        let trimmed = line.trim();
        let lower = trimmed.to_ascii_lowercase();
        for tag in [
            "fixture-update:",
            "testing-change:",
            "migration-change:",
            "design-change:",
        ] {
            let Some(rest) = lower.strip_prefix(tag) else {
                continue;
            };
            let reason = trimmed[trimmed.len() - rest.len()..].trim();
            if !reason_is_sentence(reason) {
                continue;
            }
            let sentence = reason.to_string();
            match tag {
                "fixture-update:" => evidence.protected = Some(sentence),
                "testing-change:" => evidence.testing = Some(sentence),
                "migration-change:" => evidence.migration = Some(sentence),
                "design-change:" => evidence.design = Some(sentence),
                _ => {}
            }
        }
    }
    evidence
}

/// Commit-message problems. `None` means the message is acceptable.
/// Known trailers need a sentence after the tag. Generic one-word and stock
/// phrases are rejected. `Acceptance-Change:` does not excuse a fixture.
pub fn commit_message_error(
    message: &str,
    generic_words: &[String],
    generic_phrases: &[String],
) -> Option<String> {
    let trimmed = message.trim();
    if trimmed.is_empty() {
        return Some("commit message is empty".to_string());
    }
    let substantive = strip_trailers(trimmed);
    let normalized = normalize_message(&substantive);
    let words: Vec<&str> = normalized.split_whitespace().collect();
    if words.is_empty() {
        return Some("commit message has no explanation".to_string());
    }
    if words.len() == 1 {
        return Some(format!(
            "commit message is only {:?}; say why in a sentence",
            words[0]
        ));
    }
    if generic_words
        .iter()
        .any(|word| normalized == word.to_ascii_lowercase())
    {
        return Some(format!("commit message is only {normalized:?}"));
    }
    if generic_phrases
        .iter()
        .any(|phrase| normalized == phrase.to_ascii_lowercase())
    {
        return Some(format!(
            "commit message is only {normalized:?}; add a sentence that says why"
        ));
    }
    trailer_error(trimmed)
}

fn strip_trailers(message: &str) -> String {
    let mut kept = Vec::new();
    for line in message.lines() {
        let trimmed = line.trim();
        if is_known_trailer(trimmed) || trimmed.to_ascii_lowercase().starts_with("co-authored-by:")
        {
            continue;
        }
        kept.push(line);
    }
    kept.join("\n")
}

fn is_known_trailer(line: &str) -> bool {
    let lower = line.to_ascii_lowercase();
    lower.starts_with("signed-off-by:")
        || SENTENCE_TRAILERS.iter().any(|tag| lower.starts_with(tag))
}

fn normalize_message(message: &str) -> String {
    let flat = message.trim().trim_end_matches('.').trim();
    flat.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
}

fn trailer_error(message: &str) -> Option<String> {
    for line in message.lines() {
        let trimmed = line.trim();
        let lower = trimmed.to_ascii_lowercase();
        for tag in SENTENCE_TRAILERS {
            if let Some(rest) = lower.strip_prefix(tag) {
                let reason = trimmed[trimmed.len() - rest.len()..].trim();
                if !reason_is_sentence(reason) {
                    return Some(format!(
                        "{tag} needs a sentence after the tag (two words, at least 12 characters)"
                    ));
                }
            }
        }
    }
    None
}

/// A note when the message talks about acceptance but names no requirement id.
/// This does not fail the hook.
pub fn requirement_id_note(message: &str) -> Option<String> {
    let lower = message.to_ascii_lowercase();
    let mentions = lower.contains("acceptance-change:") || lower.contains("docs/acceptance");
    if !mentions {
        return None;
    }
    if has_requirement_id(message) {
        return None;
    }
    Some(
        "acceptance is mentioned without a requirement id such as P1A-12, R2, or 01; add one when you have it"
            .to_string(),
    )
}

fn has_requirement_id(message: &str) -> bool {
    message
        .split(|ch: char| !ch.is_ascii_alphanumeric() && ch != '-')
        .any(is_requirement_token)
}

fn is_requirement_token(token: &str) -> bool {
    if token.len() == 2 && token.chars().all(|ch| ch.is_ascii_digit()) {
        return true;
    }
    let mut chars = token.chars();
    let Some(first) = chars.next() else {
        return false;
    };
    if matches!(first, 'R' | 'r') {
        let rest: String = chars.collect();
        return !rest.is_empty() && rest.chars().all(|ch| ch.is_ascii_digit());
    }
    if !matches!(first, 'P' | 'p') {
        return false;
    }
    let rest: String = chars.collect();
    let Some((left, right)) = rest.split_once('-') else {
        return false;
    };
    !left.is_empty()
        && !right.is_empty()
        && left.chars().all(|ch| ch.is_ascii_alphanumeric())
        && right.chars().all(|ch| ch.is_ascii_alphanumeric())
        && left.chars().any(|ch| ch.is_ascii_digit())
}

#[cfg(test)]
mod tests {
    use super::{
        commit_message_error, exception_evidence, protected_without_reason, reason_is_sentence,
        requirement_id_note,
    };

    fn words() -> Vec<String> {
        ["wip", "fix", "update", "changes", "commit", "tmp"]
            .into_iter()
            .map(str::to_string)
            .collect()
    }

    fn phrases() -> Vec<String> {
        ["fix tests", "update code", "address review"]
            .into_iter()
            .map(str::to_string)
            .collect()
    }

    #[test]
    fn generic_commit_message_fails() {
        let error = commit_message_error("fix", &words(), &phrases());
        assert!(error.is_some());
        assert!(commit_message_error("Fix tests", &words(), &phrases()).is_some());
        assert!(commit_message_error("Update code.", &words(), &phrases()).is_some());
        assert!(commit_message_error("Address review", &words(), &phrases()).is_some());
        assert!(commit_message_error("wip", &words(), &phrases()).is_some());
        assert!(commit_message_error("", &words(), &phrases()).is_some());
    }

    #[test]
    fn sentence_commit_message_passes() {
        let message =
            "Name the tests that already assert the open clauses, and leave the ones that do not.";
        assert!(commit_message_error(message, &words(), &phrases()).is_none());
        let with_body = "Ship the hook so a conflict marker cannot be committed.\n\nThe checker reads the index, not the whole tree.\n";
        assert!(commit_message_error(with_body, &words(), &phrases()).is_none());
        let coauthored = "Play the editor's Search book through install, Rust, and reload.\n\nCo-authored-by: Example <dev@example.com>\n";
        assert!(commit_message_error(coauthored, &words(), &phrases()).is_none());
    }

    #[test]
    fn exception_trailers_are_scoped_and_acceptance_is_not_an_exemption() {
        let message = "\
Record the fixture and the test change.

Acceptance-Change: the wording change has an approval.
Testing-Change: the assertion moved to the Rust test.
";
        let evidence = exception_evidence(message);
        assert!(evidence.protected.is_none());
        assert!(evidence.testing.is_some());
        assert!(evidence.migration.is_none());
        assert!(evidence.design.is_none());
        let fixture = "\
Update the tape.

Fixture-Update: the tape records one more refusal.
";
        assert!(exception_evidence(fixture).protected.is_some());
        assert!(exception_evidence(fixture).testing.is_none());
        assert!(commit_message_error(
            "Update the tape.\n\nTesting-Change: yes\n",
            &words(),
            &phrases()
        )
        .is_some());
    }

    #[test]
    fn trailer_needs_a_sentence() {
        assert!(commit_message_error(
            "Record the acceptance wording change.\n\nAcceptance-Change: yes\n",
            &words(),
            &phrases()
        )
        .is_some());
        assert!(commit_message_error(
            "Record the acceptance wording change.\n\nAcceptance-Change: the evidence test was renamed with approval.\n",
            &words(),
            &phrases()
        )
        .is_none());
    }

    #[test]
    fn acceptance_files_without_a_reason_are_flagged() {
        let paths = vec!["docs/acceptance/requirements.yaml".to_string()];
        let protected = vec![
            "docs/acceptance/requirements.yaml".to_string(),
            "docs/acceptance/locks.json".to_string(),
            "engine/tests/golden/".to_string(),
        ];
        let hits = protected_without_reason(&paths, &protected, None);
        assert_eq!(hits.len(), 1);
        assert!(hits[0].contains("ENEDI_CHANGE_REASON"));
        let allowed = protected_without_reason(
            &paths,
            &protected,
            Some("The acceptance line gained a regression test."),
        );
        assert!(allowed.is_empty());
        assert!(!reason_is_sentence("too short"));
        assert!(reason_is_sentence("The lock moved."));
    }

    #[test]
    fn requirement_id_is_encouraged_not_required() {
        let note =
            requirement_id_note("Acceptance-Change: the evidence file moved to the new test.");
        assert!(note.is_some());
        assert!(requirement_id_note(
            "Acceptance-Change: P1A-12 still needs the save and reload case."
        )
        .is_none());
    }
}
