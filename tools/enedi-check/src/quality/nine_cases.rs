//! Requirement 50's nine cases, run by name against the milestone that is checked out.
//!
//! The tests of `core/tests/play/requirement_50_regression.rs` name the case that they
//! prove. A case that no test ran for is a fault, so none can go missing unseen.

use std::collections::BTreeMap;
use std::path::Path;
use std::process::{Command, Stdio};

use crate::process::without_cargo_env;

const CASES: u32 = 9;

/// How many tests passed and failed for each case, in a test program's output.
fn count(said: &str) -> BTreeMap<u32, (usize, usize)> {
    let mut found: BTreeMap<u32, (usize, usize)> = BTreeMap::new();
    for line in said.lines() {
        let Some((_, rest)) = line.split_once("::requirement_50_cp") else {
            continue;
        };
        let number = rest
            .split('_')
            .next()
            .and_then(|digits| digits.parse().ok());
        let (Some(number), Some((_, end))) = (number, line.rsplit_once(" ... ")) else {
            continue;
        };
        let case = found.entry(number).or_default();
        match end.trim() {
            "ok" => case.0 += 1,
            _ => case.1 += 1,
        }
    }
    found
}

fn verdict(found: &BTreeMap<u32, (usize, usize)>) -> Result<String, String> {
    let mut lines = vec![];
    let mut held = true;
    for case in 1..=CASES {
        let (passed, failed) = found.get(&case).copied().unwrap_or_default();
        let word = if passed > 0 && failed == 0 {
            "passed"
        } else {
            "failed"
        };
        held &= word == "passed";
        lines.push(format!(
            "CP-0{case}\t{word}\t{passed} of {} tests",
            passed + failed
        ));
    }
    let text = lines.join("\n");
    if held {
        Ok(text)
    } else {
        Err(text)
    }
}

pub fn run(root: &Path) -> Result<String, String> {
    let mut command = Command::new("cargo");
    command
        .args(["test", "--locked", "--manifest-path", "core/Cargo.toml"])
        .args(["--test", "play", "requirement_50_"])
        .current_dir(root)
        .stderr(Stdio::inherit());
    without_cargo_env(&mut command);
    let ran = command.output().map_err(|err| err.to_string())?;
    let said = String::from_utf8_lossy(&ran.stdout);
    let found = verdict(&count(&said));
    if ran.status.success() {
        found
    } else {
        // What a failing test said is the useful part.
        Err(format!("{}\n{said}", found.unwrap_or_else(|why| why)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn said(skip: u32, failing: u32) -> String {
        let word = |case| if case == failing { "FAILED" } else { "ok" };
        (1..=CASES)
            .filter(|case| *case != skip)
            .map(|case| {
                format!(
                    "test x::requirement_50_cp0{case}_a_case ... {}\n",
                    word(case)
                )
            })
            .collect()
    }

    #[test]
    fn nine_passing_cases_pass() {
        let text = verdict(&count(&said(0, 0))).unwrap();
        assert_eq!(text.lines().count(), 9);
        assert!(text.contains("CP-09\tpassed\t1 of 1"), "{text}");
    }

    #[test]
    fn a_missing_or_failing_case_fails() {
        let missing = verdict(&count(&said(7, 0))).unwrap_err();
        assert!(missing.contains("CP-07\tfailed\t0 of 0"), "{missing}");
        let failing = verdict(&count(&said(0, 3))).unwrap_err();
        assert!(failing.contains("CP-03\tfailed\t0 of 1"), "{failing}");
    }
}
