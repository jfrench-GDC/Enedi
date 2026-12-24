//! Tripwire for catalogue strings in general-purpose compilation and execution.
//! The behavioural tests also exercise unseen keys through the installed host.
use std::path::Path;

#[test]
fn catalogue_literals_stay_out_of_general_mechanics() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut violations = vec![];
    let mut pending = vec![root.clone()];
    while let Some(path) = pending.pop() {
        if path.is_dir() {
            pending.extend(
                std::fs::read_dir(&path)
                    .unwrap()
                    .map(|entry| entry.unwrap().path()),
            );
            continue;
        }
        if path.extension().is_none_or(|ext| ext != "rs") {
            continue;
        }
        let file = path.strip_prefix(&root).unwrap().to_str().unwrap();
        // Versioned catalogue compatibility is tracked in docs/mechanics-audit.md.
        if file == "catalogues.rs" {
            continue;
        }
        let source = std::fs::read_to_string(&path).unwrap();
        for (index, line) in source.lines().enumerate() {
            if line.trim_start().starts_with("//") {
                continue;
            }
            for literal in line.split('"').skip(1).step_by(2) {
                match (file, literal) {
                    ("executor.rs" | "offers.rs", "storyteller")
                    | ("migration.rs", "stress" | "retrieve_bonus" | "fate_points") => continue,
                    (
                        _,
                        "Brawn" | "Finesse" | "Insight" | "Vision" | "dicebound" | "quorum"
                        | "storyteller" | "fate_points" | "retrieve_bonus" | "fitd" | "fifth"
                        | "fourth" | "coc7" | "gurps" | "d20" | "brp" | "osr" | "icrpg" | "gumshoe"
                        | "amber" | "fate" | "ore" | "tiny" | "year-zero" | "vampire-masquerade"
                        | "world-of-darkness" | "lantern-struggle" | "relay-compact"
                        | "contextbound" | "ember-lite" | "ash-ledger",
                    ) => {
                        violations
                            .push(format!("{file}:{} catalogue literal {literal}", index + 1));
                    }
                    _ => {}
                }
            }
        }
    }
    assert!(violations.is_empty(), "{}", violations.join("\n"));
}
