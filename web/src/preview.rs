//! What the homepage's authoring preview says: the skiffman's replies, the
//! kiosk door's check, the recorded playtest and the words for each table.

pub struct Reply {
    pub id: &'static str,
    /// What the check costs. `None` when it costs nothing.
    cost: Option<&'static str>,
    gate: Option<&'static str>,
    holds: &'static str,
    /// `None` when there is no check, and `holds` always happens.
    fails: Option<&'static str>,
}

pub const REPLIES: [Reply; 4] = [
    Reply {
        id: "wait",
        cost: None,
        gate: None,
        holds: "He keeps a hand on the tiller. “A while longer. Not the night.”",
        fails: Some("He will not meet your eye. “I will not stay past what I said. Get back in the skiff, or I leave without you.”"),
    },
    Reply {
        id: "knife",
        cost: Some("1 Insight"),
        gate: Some("Only after he brings the knife up, which he does when Charles questions him"),
        holds: "You speak to the fear in him, and it is enough. His hand leaves the blade. He turns it and sets the handle in your palm. “Bring it back if the fog lets you.”",
        fails: Some("His hand stays on the blade. “This is the only thing I trust in this fog. Find your own.” That is his refusal."),
    },
    Reply {
        id: "force",
        cost: Some("1 Brawn"),
        gate: Some("Only after he has refused the ask. If Charles never asks, he is never refused"),
        holds: "You take the knife off his belt. The skiff kicks as he goes over the side, and the red water closes over him. The handle is in your hand. Something in you slips. (Sanity −1.)",
        fails: Some("You wrench at the blade and he holds it, knuckles white on the handle. The knife stays on his belt. You may try again."),
    },
    Reply {
        id: "stay",
        cost: None,
        gate: None,
        holds: "You tell him to go. He does not argue. When the skiff is gone the dock is quieter — and then it is not.",
        fails: None,
    },
];

impl Reply {
    /// Each outcome as its kind, its label and its line.
    pub fn branches(&self) -> Vec<(&'static str, String, &'static str)> {
        let Some(fails) = self.fails else {
            return vec![("ok", "No check. Always".into(), self.holds)];
        };
        let cost = self
            .cost
            .map_or(String::new(), |cost| format!(" · costs {cost}"));
        let mut out = Vec::new();
        if let Some(gate) = self.gate {
            out.push(("no", "Locked until".into(), gate));
        }
        out.push((
            "ok",
            format!("If the check succeeds · difficulty 12{cost}"),
            self.holds,
        ));
        out.push(("no", "If it fails".into(), fails));
        out
    }
}

/// The kiosk door's check, with the numbers a visitor can change.
#[derive(Clone, Copy, Debug)]
pub struct Door {
    pub difficulty: i64,
    pub near_miss: i64,
    pub cost: i64,
    pub bonus: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Odds {
    Fail,
    Partial,
    Success,
    Critical,
}

impl Odds {
    pub fn class(self) -> &'static str {
        match self {
            Odds::Fail => "fail",
            Odds::Partial => "partial",
            Odds::Success => "success",
            Odds::Critical => "crit",
        }
    }
}

impl Default for Door {
    fn default() -> Self {
        Door {
            difficulty: 12,
            near_miss: 2,
            cost: 2,
            bonus: 0,
        }
    }
}

impl Door {
    /// Change one number by a step, inside what the page allows.
    pub fn step(&mut self, field: &str, by: i64) {
        let (value, low, high) = match field {
            "dc" => (&mut self.difficulty, 5, 20),
            "partial" => (&mut self.near_miss, 0, 5),
            "cost" => (&mut self.cost, 0, 4),
            "bonus" => (&mut self.bonus, 0, 5),
            _ => return,
        };
        *value = (*value + by).clamp(low, high);
    }

    /// The engine's own check: a d20 and the bonus against the difficulty, with a near-miss band below it.
    pub fn read(&self, natural: i64) -> Odds {
        let total = natural + self.bonus;
        if natural == 20 || total >= 20 {
            Odds::Critical
        } else if total >= self.difficulty {
            Odds::Success
        } else if total >= self.difficulty - self.near_miss {
            Odds::Partial
        } else {
            Odds::Fail
        }
    }

    fn faces(&self, wanted: &[Odds]) -> Vec<i64> {
        (1..=20)
            .filter(|face| wanted.contains(&self.read(*face)))
            .collect()
    }

    pub fn percent(&self, wanted: &[Odds]) -> usize {
        self.faces(wanted).len() * 5
    }

    pub fn sentence(&self) -> String {
        let cost = if self.cost == 0 {
            "nothing".into()
        } else {
            format!("{} Brawn", self.cost)
        };
        let bonus = if self.bonus == 0 {
            String::new()
        } else {
            format!(" +{}", self.bonus)
        };
        let span = |wanted: &[Odds]| match self.faces(wanted).as_slice() {
            [] => "never".into(),
            [only] => only.to_string(),
            [first, .., last] => format!("{first}–{last}"),
        };
        format!(
            "Spend {cost} and roll a d20{bonus}. Charles needs {} to force the door. Success on {}, a near miss on {}, a fail on {}.",
            self.difficulty,
            span(&[Odds::Success, Odds::Critical]),
            span(&[Odds::Partial]),
            span(&[Odds::Fail])
        )
    }

    /// Each outcome as its class, its name with the odds, and what happens.
    pub fn outcomes(&self) -> [(&'static str, String, &'static str); 3] {
        let row = |kind, name, wanted: &[Odds], line| {
            (kind, format!("{name} {}%", self.percent(wanted)), line)
        };
        [
            row(
                "success",
                "Success",
                &[Odds::Success, Odds::Critical],
                "The kiosk door splinters inward. You step into the dark.",
            ),
            row(
                "partial",
                "Near miss",
                &[Odds::Partial],
                "You crash through the kiosk door — splinters and a hard jar of pain. (1 damage)",
            ),
            row(
                "fail",
                "Fail",
                &[Odds::Fail],
                "You bounce off the kiosk door. The frame holds — your shoulder does not. (1 damage)",
            ),
        ]
    }
}

/// The recorded playtest: what the test player tried, how it went and what the engine said.
pub const STEPS: [(&str, &str, &str); 6] = [
    ("Read Jamerson’s letter", "ok", "Accepted"),
    ("Question the skiffman", "ok", "Accepted"),
    (
        "Examine the seal",
        "pass",
        "16 + 2 = 18 against 12 · Success · 1 Vision",
    ),
    (
        "Ready the fisher’s knife",
        "block",
        "Refused by the engine: “You do not have ‘knife’ in hand”",
    ),
    (
        "Ask the skiffman for his knife",
        "miss",
        "4 + 2 = 6 against 12 · Failure",
    ),
    (
        "Recall where he has seen the mark",
        "ok",
        "Accepted · 1 Insight",
    ),
];

pub fn scorecard(shown: usize) -> [(&'static str, String); 4] {
    let count = |kind: &str| {
        STEPS[..shown]
            .iter()
            .filter(|(_, was, _)| *was == kind)
            .count()
    };
    let passed = count("pass");
    [
        ("Actions tried", shown.to_string()),
        ("Blocked by the engine", count("block").to_string()),
        (
            "Checks passed",
            format!("{passed} of {}", passed + count("miss")),
        ),
        (
            "Places reached",
            if shown > 0 { "1 of 5" } else { "0" }.into(),
        ),
    ]
}

pub fn seat_line(company: &str, guide: &str) -> &'static str {
    match (company, guide) {
        ("solo", "ai") => "You play. An AI Game Master narrates what the engine resolved. It cannot change a roll.",
        ("group", "ai") => "A group at the table. An AI Game Master narrates. Each player sees only their own character.",
        ("solo", "human") => "You run the adventure yourself. Enedi rolls the dice, applies the rules and keeps the campaign.",
        ("group", "human") => "You are the GM. Players join on their phones. Your desk keeps what they are not meant to know.",
        ("group", _) => "You are the GM. Players join on their phones. A model proposes narration, and you decide what is said.",
        _ => "You keep the story. A model proposes narration and dialogue, and you decide what becomes part of the world. The engine still applies the rules.",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_door_reads_like_the_engine() {
        let mut door = Door::default();
        assert_eq!(door.sentence(), "Spend 2 Brawn and roll a d20. Charles needs 12 to force the door. Success on 12–20, a near miss on 10–11, a fail on 1–9.");
        assert_eq!(door.percent(&[Odds::Success, Odds::Critical]), 45);
        door.step("bonus", 1);
        door.step("partial", -5);
        assert_eq!(door.read(19), Odds::Critical);
        assert!(door.sentence().contains("a near miss on never"));
        door.step("dc", 40);
        assert_eq!(door.difficulty, 20);
    }

    #[test]
    fn the_scorecard_counts_only_what_has_run() {
        assert_eq!(scorecard(0)[2].1, "0 of 0");
        assert_eq!(scorecard(3)[2].1, "1 of 1");
        assert_eq!(scorecard(6)[1].1, "1");
        assert_eq!(scorecard(6)[2].1, "1 of 2");
    }

    #[test]
    fn a_reply_shows_its_gate_and_its_price() {
        let tags =
            |i: usize| -> Vec<String> { REPLIES[i].branches().into_iter().map(|b| b.1).collect() };
        assert_eq!(tags(0).len(), 2);
        assert_eq!(tags(1)[0], "Locked until");
        assert_eq!(
            tags(1)[1],
            "If the check succeeds · difficulty 12 · costs 1 Insight"
        );
        assert_eq!(tags(3), ["No check. Always"]);
    }
}
