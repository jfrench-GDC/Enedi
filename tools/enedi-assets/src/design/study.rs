//! The rule lab's teaching fixture. It reads no engine, user or save data.

use serde::Serialize;

#[derive(Debug, PartialEq, Serialize)]
pub struct Study {
    pub outcome: &'static str,
    pub remaining: i64,
    pub clues: i64,
    pub recall: bool,
    pub sealed: bool,
    pub control: i64,
}

pub const DIFFICULTIES: std::ops::RangeInclusive<i64> = 1..=30;
pub const VISIONS: std::ops::RangeInclusive<i64> = 0..=5;

pub fn study(difficulty: i64, vision: i64) -> Result<Study, String> {
    if !DIFFICULTIES.contains(&difficulty) || !VISIONS.contains(&vision) {
        return Err("Check the input range.".into());
    }
    let paid = vision > 0;
    let margin = 10 + 2 - difficulty;
    let clues = match margin {
        _ if !paid => 0,
        ..=-4 => 0,
        -3..=-1 => 1,
        _ => 2,
    };
    Ok(Study {
        outcome: match margin {
            _ if !paid => "Refused",
            ..=-4 => "Miss",
            -3..=-1 => "Partial",
            _ => "Success",
        },
        remaining: vision - i64::from(paid),
        clues,
        recall: clues > 0,
        sealed: true,
        control: 9,
    })
}

/// Every answer the guide can show, by difficulty and then by Vision, so the page holds no rules of its own.
pub fn table() -> Vec<Vec<Study>> {
    DIFFICULTIES
        .map(|d| VISIONS.filter_map(|v| study(d, v).ok()).collect())
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_outcome_costs_and_reveals_what_the_guide_says() {
        for (difficulty, vision, outcome, remaining, clues, recall) in [
            (12, 2, "Success", 1, 2, true),
            (13, 1, "Partial", 0, 1, true),
            (15, 1, "Partial", 0, 1, true),
            (16, 1, "Miss", 0, 0, false),
            (12, 0, "Refused", 0, 0, false),
        ] {
            assert_eq!(
                study(difficulty, vision),
                Ok(Study {
                    outcome,
                    remaining,
                    clues,
                    recall,
                    sealed: true,
                    control: 9
                }),
                "{outcome} at {difficulty}"
            );
        }
    }

    #[test]
    fn inputs_out_of_range_are_refused() {
        for (d, v) in [(0, 1), (31, 1), (12, -1), (12, 6)] {
            assert!(study(d, v).is_err(), "{d} {v}");
        }
    }

    #[test]
    fn the_guide_holds_every_answer() {
        let all = table();
        assert_eq!(all.len(), 30);
        assert!(all.iter().all(|row| row.len() == 6));
        assert_eq!(all[14][1], study(15, 1).unwrap());
    }
}
