//! Compile with rustc --edition=2021 tools/mechanics_audit.rs -o /tmp/enedi-audit
//! Run from repository root. This inventory locates candidates, not confirmed defects.
use std::{collections::BTreeMap, fs, path::Path, process::Command};

fn scope(p: &str) -> &'static str {
    if p.contains("/tests/")
        || p.starts_with("e2e/")
        || p.contains("/test_")
        || p.contains("/fixtures/")
    {
        "test"
    } else if p.starts_with("tools/")
        || p.contains("/tools/")
        || p.starts_with("packaging/")
        || p.starts_with(".github/")
    {
        "tool"
    } else if p.ends_with(".json") || p.ends_with(".yaml") || p.ends_with(".yml") {
        "data"
    } else if p.starts_with("core/") {
        "core"
    } else if p.starts_with("studio/") {
        "studio"
    } else if p.starts_with("web/") {
        "browser"
    } else if p.starts_with("engine/") {
        "host"
    } else {
        "other"
    }
}

fn main() {
    let files = Command::new("git")
        .args([
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ])
        .output()
        .unwrap();
    assert!(files.status.success());
    let mut counts = BTreeMap::new();
    println!("scope\tfile\tnames\tdispatch\tbindings\tpolicy\tfirst_lines");
    for p in std::str::from_utf8(&files.stdout)
        .unwrap()
        .split_terminator('\0')
    {
        if !matches!(
            Path::new(p).extension().and_then(|s| s.to_str()),
            Some(
                "rs" | "py"
                    | "js"
                    | "ts"
                    | "mjs"
                    | "html"
                    | "sql"
                    | "json"
                    | "yaml"
                    | "yml"
                    | "sh"
                    | "toml"
                    | "swift"
                    | "ps1"
                    | "css"
            )
        ) && !p.ends_with("justfile")
        {
            continue;
        }
        let mut hits = [0; 4];
        let mut lines = vec![];
        for (i, line) in fs::read_to_string(p).unwrap().lines().enumerate() {
            let s = line.to_ascii_lowercase();
            let any = |terms: &[&str]| terms.iter().any(|t| s.contains(t));
            let candidates = [
                any(&[
                    "dicebound",
                    "brawn",
                    "finesse",
                    "storyteller",
                    "quorum",
                    "vampire",
                    "gumshoe",
                    "fate_point",
                    "gurps",
                    "year-zero",
                    "year_zero",
                    "fifth",
                    "fitd",
                    "d20",
                    "amber",
                    "coc7",
                    "icrpg",
                    "deathtodice",
                    "lantern-struggle",
                    "fogbound",
                    "ash-ledger",
                    "gutterlight-duel",
                    "saltglass-parlour",
                    "relay-compact",
                    "world-of-darkness",
                    "contextbound",
                    "ember-lite",
                    "osr",
                    "\"brp\"",
                    "\"ore\"",
                    "\"tiny\"",
                    "\"fate\"",
                ]),
                any(&[
                    "family",
                    "ruleset",
                    "profile",
                    "sheet",
                    "instrument",
                    "builtin",
                    "action_id",
                    "proc_id",
                    "runtime_status",
                ]) && any(&[
                    "==",
                    "!=",
                    " in ",
                    "match ",
                    "case ",
                    ".get(",
                    "=>",
                    "startswith",
                    "switch ",
                ]),
                any(&[
                    ".get(",
                    ".setdefault(",
                    "[\"",
                    "['",
                    "unwrap_or",
                    "hasattr",
                    "getattr",
                ]) && any(&[
                    "skill",
                    "stat",
                    "rank",
                    "stress",
                    "health",
                    "wound",
                    "hp",
                    "bonus",
                    "attribute",
                    "ability",
                    "armour",
                    "damage",
                    "resource",
                    "pool",
                    "track",
                ]),
                any(&[
                    "natural",
                    "critical",
                    "botch",
                    "explode",
                    "cancel_ones",
                    "initiative",
                    "armour",
                    "defence",
                    "to_hit",
                    "advantage",
                    "resistance",
                    "death_save",
                    "sanity",
                    "soak",
                    "wound",
                    "fist_hits",
                    "difficulty",
                    "reroll",
                    "take10",
                    "take20",
                    "hunger",
                    "proficiency",
                    "harm",
                    "push_roll",
                    "successes",
                    "max_hp",
                    "attack_roll",
                    "tie_break",
                ]),
            ];
            if candidates.iter().any(|x| *x) && lines.len() < 6 {
                lines.push((i + 1).to_string());
            }
            for (n, b) in hits.iter_mut().zip(candidates) {
                *n += usize::from(b);
            }
        }
        let group = scope(p);
        let stat = counts.entry(group).or_insert((0, 0));
        stat.0 += 1;
        if !lines.is_empty() {
            stat.1 += 1;
        }
        println!(
            "{group}\t{p}\t{}\t{}\t{}\t{}\t{}",
            hits[0],
            hits[1],
            hits[2],
            hits[3],
            if lines.is_empty() {
                "-".to_owned()
            } else {
                lines.join(",")
            }
        );
    }
    eprintln!("Scanned and flagged by scope {counts:?}");
}
