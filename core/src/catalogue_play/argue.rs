//! A player's own words as a debate move. A line plays a move only when the
//! move is what it opens with, and the rest of it is about the debate.

use serde_json::{json, Value};

use super::table::Table;
use super::value::*;

/// Words a move can open with, and what has to follow them. What follows stays
/// in the line.
type Opening = (&'static str, &'static [&'static str]);

/// Other ways to open with a shipped move.
const OPENINGS: &[(&str, &[Opening])] = &[
    (
        "propose",
        &[
            ("propose", &[]),
            ("put this on the frame", &[]),
            ("put that on the frame", &[]),
            ("put a warrant on the frame", &[]),
        ],
    ),
    ("seal", &[("seal", &[])]),
    ("pass", &[("pass", &[]), ("hold", &[]), ("skip", &[])]),
    (
        "retrieve",
        &[
            ("retrieve", &[]),
            ("scavenge", &[]),
            (
                "pull",
                &[" from the cache", " from cache", " the cache", " cache"],
            ),
            ("search", &[" the scrap", " the cache", " scrap", " cache"]),
        ],
    ),
    (
        "challenge",
        &[
            ("challenge", &[]),
            ("contest", &[]),
            ("strike", &[" the warrant", " warrant"]),
        ],
    ),
    (
        "cite",
        &[("cite", &[]), ("ground", &[" it", " this", " that"])],
    ),
    (
        "revise",
        &[("revise", &[]), ("amend", &[]), ("rewrite", &[])],
    ),
];
const EVIDENCE: &[&str] = &[
    "cache", "scrap", "ledger", "fact", "facts", "evidence", "archive", "record", "records", "log",
    "logs",
];

/// Case aside, so that places in the line stay where they were.
fn low(line: &str) -> String {
    line.to_ascii_lowercase()
}

fn in_word(ch: char) -> bool {
    ch.is_alphanumeric() || ch == '_'
}

/// Whether nothing at the start of `rest` makes the word before it longer.
fn ends(rest: &str, hyphens: bool) -> bool {
    !rest.starts_with(|ch| in_word(ch) || (hyphens && ch == '-'))
}

/// The line after `word`, when it starts with it.
fn after<'a>(line: &'a str, word: &str) -> Option<&'a str> {
    let head = line.get(..word.len())?;
    head.eq_ignore_ascii_case(word).then(|| &line[word.len()..])
}

/// The line after `word` as a whole word.
fn after_word<'a>(line: &'a str, word: &str) -> Option<&'a str> {
    after(line, word).filter(|rest| ends(rest, false))
}

fn after_space(line: &str) -> Option<&str> {
    line.starts_with(char::is_whitespace)
        .then(|| line.trim_start())
}

/// The first of `words` that the line starts with, and a space.
fn after_any<'a>(line: &'a str, words: &[&str]) -> Option<&'a str> {
    words
        .iter()
        .find_map(|word| after(line, word).and_then(after_space))
}

/// The line without "I'll", "we want to" or "let me" in front.
fn without_lead(line: &str) -> &str {
    let willing = [
        "'ll",
        "\u{2019}ll",
        "'d like to",
        "\u{2019}d like to",
        " will",
        " want to",
        " wanna",
        " would like to",
        "",
    ];
    let own = ["i", "we"].iter().find_map(|who| {
        let rest = after(line, who)?;
        after_any(rest, &willing)
    });
    own.or_else(|| after_any(line, &["let me", "let's", "let\u{2019}s", "lets"]))
        .unwrap_or(line)
}

/// The listed ids that the line names, in the order it names them.
fn named(line: &str, ids: &[String]) -> Vec<String> {
    let line = low(line);
    let mut found: Vec<(usize, &String)> = ids
        .iter()
        .filter_map(|id| {
            let word = low(id);
            let at = line.match_indices(&word).find(|(at, _)| {
                let before = line[..*at].chars().next_back();
                !before.is_some_and(|ch| in_word(ch) || ch == '-')
                    && ends(&line[at + word.len()..], true)
            })?;
            Some((at.0, id))
        })
        .collect();
    found.sort();
    found.into_iter().map(|(_, id)| id.clone()).collect()
}

/// What a new warrant claims, without the words that ask for one.
fn claim(line: &str, kind: &str) -> String {
    let own = after(line, "i").and_then(after_space).unwrap_or(line);
    let asked = [kind, "propose", "commit", "warrant"]
        .iter()
        .find_map(|verb| after(own, verb))
        .map(|rest| {
            let rest = after_space(rest)
                .and_then(|rest| after(rest, "a"))
                .and_then(after_space)
                .and_then(|rest| after(rest, "warrant"))
                .unwrap_or(rest);
            let cited = after_space(rest)
                .and_then(|rest| after(rest, "citing"))
                .and_then(|rest| {
                    let end = rest.find(['.', ':', ',']).unwrap_or(rest.len());
                    (end > 0).then(|| &rest[end..])
                });
            cited
                .unwrap_or(rest)
                .trim_start_matches(|ch: char| ch.is_whitespace() || ch == ':' || ch == '-')
        });
    let mut said = asked.unwrap_or(line).trim();
    let last = said.rfind('\n').map_or(0, |at| at + 1);
    let lowered = low(said);
    let citing = lowered[last..].match_indices("citing").find(|(at, word)| {
        let at = last + at;
        !lowered[..at].chars().next_back().is_some_and(in_word)
            && ends(&lowered[at + word.len()..], false)
    });
    if let Some((at, _)) = citing {
        said = &said[..last + at];
    }
    let said = said.trim_matches([' ', ':', ',', '-']);
    let stub = [
        "on the frame",
        "on the frame with cites from the ledger",
        "with cites from the ledger",
        "citing the ledger",
    ];
    if stub.contains(&low(said).as_str()) {
        return String::new();
    }
    said.chars().take(500).collect()
}

/// The new claim in "revise warrant w_1: Carrier holds", without its address.
fn revised(rest: &str, warrant: &str) -> String {
    let addressed = after_any(rest, &["the", "a", "my", "our", "this", "that"]).unwrap_or(rest);
    let said = after_word(addressed, "warrant").unwrap_or(rest).trim();
    let said = after(said, warrant)
        .filter(|rest| ends(rest, true))
        .unwrap_or(said)
        .trim();
    let said = match after_word(said, "citing") {
        Some(rest) => &rest[rest.find(':').unwrap_or(rest.len())..],
        None => said,
    };
    let said = said.trim_start();
    let said = after_word(said, "on the frame")
        .unwrap_or(said)
        .trim_start();
    let said = ["to say", "to read", "to"]
        .iter()
        .find_map(|word| after_word(said, word))
        .unwrap_or(said);
    said.trim_start_matches(|ch: char| {
        ch.is_whitespace() || matches!(ch, ':' | ',' | '\u{2013}' | '\u{2014}' | '-')
    })
    .trim()
    .to_string()
}

/// What a line plays, or how far it got.
pub(super) enum Said {
    Move(Value),
    /// It asks for a warrant and does not say which.
    Unfinished(Value),
}

impl Table {
    fn debate_ids(&self, list: &str) -> Vec<String> {
        rows(&self.debate_state()[list])
            .iter()
            .map(|row| raw_text(&row["id"]))
            .filter(|id| !id.is_empty())
            .collect()
    }

    /// The move a line opens with: its name, what it does, and the words after.
    fn opening_move<'a>(&self, line: &'a str) -> Option<(String, String, &'a str)> {
        let line = without_lead(line);
        self.debate_moves().into_iter().find_map(|(kind, op)| {
            let shipped = OPENINGS.iter().find(|(name, _)| *name == kind);
            let ways = shipped.map_or(&[] as &[(&str, &[&str])], |(_, ways)| *ways);
            let rest = after(line, &kind)
                .filter(|rest| ends(rest, true))
                .or_else(|| {
                    ways.iter().find_map(|(verb, next)| {
                        let rest = after(line, verb).filter(|rest| ends(rest, true))?;
                        let follows = next.is_empty()
                            || next.iter().any(|word| after_word(rest, word).is_some());
                        follows.then_some(rest)
                    })
                })?;
            Some((kind, op, rest.trim()))
        })
    }

    /// Whether the words after the verb are about the debate at all.
    fn argues(&self, op: &str, rest: &str, line: &str) -> bool {
        let lowered = low(rest);
        let asks = rest.ends_with('?');
        let plain = lowered.trim_end_matches([' ', '.', '!']);
        match op {
            "wait" => {
                let turn = ["for ", "on "]
                    .iter()
                    .find_map(|word| plain.strip_prefix(word))
                    .unwrap_or(plain);
                let turn = ["this ", "my ", "the ", "a "]
                    .iter()
                    .find_map(|word| turn.strip_prefix(word));
                let turns = [
                    "turn", "round", "tick", "pulse", "beat", "go", "move", "action",
                ];
                !asks
                    && (matches!(plain, "" | "here" | "for now" | "now")
                        || turn.is_some_and(|turn| turns.contains(&turn)))
            }
            "seal_frame" => {
                let frame = plain.strip_suffix(" now").unwrap_or(plain);
                let frames = [
                    "",
                    "the frame",
                    "this frame",
                    "our frame",
                    "frame",
                    "it",
                    "this",
                    "that",
                ];
                !asks && frames.contains(&frame)
            }
            "reveal_fact" => {
                !asks
                    && (matches!(plain, "" | "now")
                        || (!plain.contains('\n')
                            && EVIDENCE.iter().any(|word| names_word(plain, word))))
            }
            "insert_warrant" => {
                ["warrant", "citing", "gap"]
                    .iter()
                    .any(|word| names_word(&lowered, word))
                    || rest.starts_with(':')
                    || names_word(&low(line), "on the frame")
                    || !named(rest, &self.debate_ids("ledger")).is_empty()
            }
            "add_cites" => !named(rest, &self.debate_ids("ledger")).is_empty(),
            _ => {
                names_word(&lowered, "warrant")
                    || !named(rest, &self.debate_ids("frame")).is_empty()
            }
        }
    }

    /// The move that a typed line plays, if it plays one.
    pub(super) fn argued_in(&self, line: &str, actor: &str) -> Option<Said> {
        let line = line.trim();
        let commands = line.lines().any(|row| row.trim_start().starts_with('@'));
        if self.debate().is_none() || line.is_empty() || commands {
            return None;
        }
        let (kind, op, rest) = self.opening_move(line)?;
        if !self.argues(&op, rest, line) {
            return None;
        }
        let mut spec = json!({"type": kind, "actor": actor});
        let (warrants, ledger) = (self.debate_ids("frame"), self.debate_ids("ledger"));
        let meant = named(line, &warrants).into_iter().next();
        match op.as_str() {
            "open_challenge" => {
                let only = warrants.first().filter(|_| warrants.len() == 1).cloned();
                spec["warrant"] = json!(meant.or(only)?);
            }
            "add_cites" => {
                let cites = named(line, &ledger);
                spec["warrant"] = json!(meant.or(warrants.last().cloned())?);
                if cites.is_empty() {
                    return None;
                }
                spec["cites"] = json!(cites);
            }
            "amend_warrant" => {
                let warrant = meant.or(warrants.last().cloned())?;
                let said = revised(rest, &warrant);
                spec["warrant"] = json!(warrant);
                if said.is_empty() {
                    return None;
                }
                if low(&said).trim_end_matches(['.', '!']) == "strike" {
                    spec["strike"] = json!(true);
                    return Some(Said::Move(spec));
                }
                spec["text"] = json!(said);
                let address = rest
                    .split_once(':')
                    .map(|(address, _)| address)
                    .filter(|address| names_word(&low(address), "citing"));
                let cites = named(address.unwrap_or_default(), &ledger);
                if !cites.is_empty() {
                    spec["cites"] = json!(cites);
                }
            }
            "insert_warrant" => {
                let said = claim(line, &kind);
                spec["text"] = json!(said);
                if said.is_empty() {
                    return Some(Said::Unfinished(spec));
                }
                let cites = named(line, &ledger);
                spec["gap"] = json!(cites.is_empty() && names_word(&low(line), "gap"));
                spec["cites"] = json!(cites);
            }
            _ => {}
        }
        Some(Said::Move(spec))
    }
}

/// A GM's typed move. A warrant takes its cites, or `gap`, and then its text.
/// The others name a warrant first.
pub(super) fn command(kind: &str, op: &str, rest: &str) -> Value {
    let mut spec = json!({"type": kind});
    let rest = rest.trim();
    if rest.is_empty() {
        return spec;
    }
    let (subject, detail) = rest
        .split_once(char::is_whitespace)
        .map_or((rest, ""), |(subject, detail)| (subject, detail.trim()));
    match op {
        "insert_warrant" => {
            spec["text"] = json!(detail);
            if low(subject) == "gap" {
                spec["gap"] = json!(true);
            } else {
                spec["cites"] = json!(subject);
            }
        }
        "open_challenge" => spec["warrant"] = json!(subject),
        "add_cites" => {
            spec["warrant"] = json!(subject);
            spec["cites"] = json!(detail);
        }
        "amend_warrant" => {
            spec["warrant"] = json!(subject);
            if detail == "--strike" {
                spec["strike"] = json!(true);
            } else {
                spec["text"] = json!(detail);
            }
        }
        _ => {}
    }
    spec
}
