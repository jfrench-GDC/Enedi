//! Votes: what the answers to a question add up to, and whether that decides it.
//!
//! A `tally` step counts the answers several seats gave. It reads a set that is
//! still sealed as well, and then the table hears the totals and not who voted
//! for what.

use serde_json::{json, Value};

/// How many of the votes cast carry the vote.
pub const NEEDS: [&str; 4] = ["most", "half", "two_thirds", "all"];
/// What happens when answers share the highest total.
pub const TIES: [&str; 2] = ["self", "first"];
/// What a tally leaves under its name, and the kind of value each is.
pub const PARTS: [(&str, &str); 4] = [
    ("passed", "boolean"),
    ("tied", "boolean"),
    ("enough", "boolean"),
    ("votes", "number"),
];

/// How a vote came out.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Count {
    /// Each answer and its total, in the order the author lists them.
    pub totals: Vec<(Value, i64)>,
    pub winner: Option<Value>,
    pub tied: bool,
    pub quorum: bool,
    pub votes: i64,
}

/// Count the votes. `options` is every answer there is, `cast` who gave which and
/// with how much weight, and `chair` the seat whose own vote can break a tie.
pub fn count(
    step: &Value,
    options: &[Value],
    cast: &[(String, Value, i64)],
    quorum: i64,
    chair: &str,
) -> Count {
    let mut totals: Vec<(Value, i64)> = options.iter().map(|id| (id.clone(), 0)).collect();
    for (_, id, weight) in cast {
        match totals.iter_mut().find(|(option, _)| option == id) {
            Some((_, total)) => *total += weight.max(&0),
            None => totals.push((id.clone(), *weight.max(&0))),
        }
    }
    let counts = |id: &Value| step["abstain"].is_null() || *id != step["abstain"];
    let real: Vec<&(Value, i64)> = totals.iter().filter(|(id, _)| counts(id)).collect();
    let all: i64 = real.iter().map(|(_, total)| total).sum();
    let best = real.iter().map(|(_, total)| *total).max().unwrap_or(0);
    let top: Vec<&Value> = real
        .iter()
        .filter(|(_, total)| *total == best && best > 0)
        .map(|(id, _)| id)
        .collect();
    let enough = match step["needs"].as_str().unwrap_or(NEEDS[0]) {
        "half" => best * 2 > all,
        "two_thirds" => best * 3 >= all * 2,
        "all" => best == all,
        _ => true,
    };
    let quorum = all >= quorum;
    let tied = top.len() > 1;
    let broken = match step["tie"].as_str() {
        _ if !tied => top.first().copied(),
        Some("first") => top.first().copied(),
        Some("self") => {
            let own = cast.iter().filter(|(seat, _, _)| seat == chair);
            let mut own = own.map(|(_, id, _)| id);
            own.find(|id| top.contains(id))
        }
        _ => None,
    };
    // A tie cannot be more than half, so breaking it is what decides.
    let enough = enough || (tied && step["needs"] == "half" && best * 2 == all);
    Count {
        winner: broken.filter(|_| quorum && enough).cloned(),
        votes: best,
        totals,
        tied,
        quorum,
    }
}

/// What the table hears of a count: each answer's words and its total.
pub fn event(procedure: Value, rows: &[(String, i64)]) -> Value {
    let rows: Vec<Value> = rows
        .iter()
        .map(|(label, total)| json!({"label": label, "total": total}))
        .collect();
    json!({"id": "tallied", "for": "table", "procedure": procedure, "payload": {"rows": rows}})
}

/// The line of transcript for a `tallied` event.
pub fn told(event: &Value) -> String {
    let rows = event["payload"]["rows"].as_array().into_iter().flatten();
    let said =
        rows.filter_map(|row| Some(format!("{}: {}.", row["label"].as_str()?, row["total"])));
    said.collect::<Vec<_>>().join(" ")
}

/// What is wrong with a tally, and where. `asked` is the question it counts.
pub fn faults(step: &Value, asked: Option<&Value>, readable: bool) -> Vec<(String, &'static str)> {
    let mut out = vec![];
    let mut fault = |field: &str, text: &'static str| out.push((field.to_string(), text));
    if step["as"].as_str().is_none_or(str::is_empty) {
        fault("as", "name the result so later steps can read it");
    }
    if !readable {
        fault("asked", "choose a question that other seats answer");
    }
    for (key, known, text) in [
        ("needs", &NEEDS[..], "choose how many votes decide it"),
        ("tie", &TIES[..], "choose what breaks a tie"),
    ] {
        let given = &step[key];
        if !given.is_null() && given.as_str().is_none_or(|name| !known.contains(&name)) {
            fault(key, text);
        }
    }
    let abstain = &step["abstain"];
    let options = asked.and_then(|asked| asked["options"].as_array());
    let listed = options.is_some_and(|rows| rows.iter().any(|row| row["id"] == *abstain));
    if !abstain.is_null() && !listed {
        fault("abstain", "choose one of the question's answers");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vote(step: Value, cast: &str, quorum: i64) -> (String, bool, bool) {
        let options = ["yes", "no", "skip"].map(Value::from);
        let cast: Vec<_> = cast
            .split_whitespace()
            .map(|row| {
                let parts: Vec<&str> = row.split(':').collect();
                (parts[0].into(), json!(parts[1]), parts[2].parse().unwrap())
            })
            .collect();
        let found = count(&step, &options, &cast, quorum, "a");
        let won = found.winner.as_ref().and_then(Value::as_str).unwrap_or("-");
        (won.into(), found.tied, found.quorum)
    }

    #[test]
    fn weights_and_needs_decide_a_vote() {
        let most = json!({});
        assert_eq!(vote(most.clone(), "a:yes:1 b:no:2", 0).0, "no");
        assert_eq!(vote(most, "a:yes:1 b:no:1", 0), ("-".into(), true, true));
        let half = json!({"needs": "half"});
        assert_eq!(vote(half.clone(), "a:yes:2 b:no:1 c:skip:1", 0).0, "-");
        assert_eq!(vote(half, "a:yes:3 b:no:1 c:skip:1", 0).0, "yes");
        let third = json!({"needs": "two_thirds"});
        assert_eq!(vote(third.clone(), "a:yes:2 b:no:1", 0).0, "yes");
        assert_eq!(vote(third, "a:yes:3 b:no:2", 0).0, "-");
        assert_eq!(vote(json!({"needs": "all"}), "a:yes:1 b:no:1", 0).0, "-");
    }

    #[test]
    fn a_tie_is_not_the_same_as_too_few_votes() {
        let step = json!({"abstain": "skip"});
        let few = vote(step.clone(), "a:yes:1 b:skip:1 c:skip:1", 2);
        assert_eq!(few, ("-".into(), false, false));
        let tied = vote(step, "a:yes:1 b:no:1 c:skip:1", 2);
        assert_eq!(tied, ("-".into(), true, true));
        let chair = json!({"tie": "self", "needs": "half"});
        assert_eq!(vote(chair.clone(), "a:no:1 b:yes:1", 0).0, "no");
        assert_eq!(vote(chair, "b:yes:1 c:no:1", 0).0, "-");
        assert_eq!(vote(json!({"tie": "first"}), "a:no:1 b:yes:1", 0).0, "yes");
    }

    #[test]
    fn nobody_voting_decides_nothing() {
        assert_eq!(
            vote(json!({"needs": "all"}), "", 0),
            ("-".into(), false, true)
        );
    }
}
