//! Shared pots: putting in more or less than others, dropping out, and who may
//! win which part.
//!
//! A `stake` step goes round the seats its `ask` names. Each matches the highest
//! amount, puts in more, or drops out. A seat with too little puts in what it has
//! and can still win, but only from the others as much as it gave itself. What is
//! put in goes into one of the book's pots (see [`crate::payments`]), so a later
//! `stake` can add to it, until a `share_out` step pays it. What a seat has left is
//! known only to that seat.

use std::collections::BTreeMap;

use serde_json::{json, Map, Value};

/// The answers a round leaves behind, and the ones a payment does.
pub const IN: &str = "in";
pub const OUT: &str = "out";
pub const WON: &str = "won";
/// What later steps can read about a round of stakes, beside the pot's size.
pub const LEFT: &str = "left";

const STALE: &str = "That decision is no longer open";

fn names(node: &Value) -> impl Iterator<Item = &str> {
    node.as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
}

fn int(node: &Value) -> i64 {
    node.as_i64().unwrap_or(0)
}

/// What a seat brings to a round: what it has, what it has to put in first, and the
/// most it may put in during the round.
pub struct Seat {
    pub name: String,
    pub has: i64,
    pub first: i64,
    pub most: i64,
}

/// A new round. `pot` is what the table kept of the rounds before it, and `raise` the
/// smallest amount to put in on top of the highest.
pub fn opened(step: &Value, pot: &Pot, line: &[Seat], raise: i64) -> Value {
    let mut out: Vec<&str> = pot.out.iter().map(String::as_str).collect();
    let (mut has, mut put) = (Map::new(), Map::new());
    for seat in line {
        // Whoever has nothing and is in no earlier round has no part in this.
        if seat.has <= 0 && !pot.paid.contains_key(&seat.name) && !out.contains(&&*seat.name) {
            out.push(&seat.name);
        }
        let reach = seat.has.min(seat.most).max(0);
        let first = if out.contains(&&*seat.name) {
            0
        } else {
            seat.first.clamp(0, reach)
        };
        has.insert(seat.name.clone(), json!(reach));
        put.insert(seat.name.clone(), json!(first));
    }
    let level = put.values().map(int).max().unwrap_or(0);
    let seats: Vec<&str> = line.iter().map(|seat| seat.name.as_str()).collect();
    let mut round = json!({
        "line": seats, "has": has, "put": put, "out": out, "saw": {}, "at": line.len().saturating_sub(1),
        "level": level, "full": level, "raise": raise.max(1),
        "grows": step["grows"] == true, "moves": 0, "over": line.is_empty(),
    });
    advance(&mut round);
    round
}

fn plays(round: &Value, seat: &str) -> bool {
    !names(&round["out"]).any(|out| out == seat)
}

/// What a seat can put in during the whole round.
fn reach(round: &Value, seat: &str) -> i64 {
    int(&round["has"][seat])
}

/// Whether this seat can still put something in.
fn able(round: &Value, seat: &str) -> bool {
    plays(round, seat) && !names(&round["empty"]).any(|name| name == seat)
}

/// Go to the next seat with something to decide, or end.
fn advance(round: &mut Value) {
    let line: Vec<String> = names(&round["line"]).map(str::to_string).collect();
    let empty = |seat: &&String| int(&round["put"][*seat]) >= reach(round, seat);
    let empty: Vec<&String> = line.iter().filter(empty).collect();
    round["empty"] = json!(empty);
    let from = int(&round["at"]) as usize;
    let level = int(&round["level"]);
    let next = (1..=line.len())
        .map(|step| (from + step) % line.len())
        .find(|at| {
            let seat = &line[*at];
            let short = int(&round["put"][seat]) < level;
            let others = line.iter().any(|other| other != seat && able(round, other));
            let fresh = round["saw"][seat].is_null() && others;
            able(round, seat) && (short || fresh)
        });
    let still = line.iter().filter(|seat| plays(round, seat)).count();
    match next.filter(|_| still > 1) {
        Some(at) => {
            let others = line.iter().enumerate();
            let met = others.filter(|(other, _)| *other != at);
            let met = met.into_iter().any(|(_, other)| able(round, other));
            round["met"] = json!(met);
            round["at"] = json!(at);
        }
        None => round["over"] = json!(true),
    }
}

/// The seat whose decision it is.
pub fn speaker(round: &Value) -> Option<&str> {
    let open = round["over"] != true;
    open.then(|| round["line"][int(&round["at"]) as usize].as_str())
        .flatten()
}

/// The lowest and highest amount this seat may bring its stake to. A stake that
/// was too small to be a full raise does not let those who had answered the last
/// full one raise again.
fn raises(round: &Value, seat: &str) -> Option<(i64, i64)> {
    let (level, most) = (int(&round["level"]), reach(round, seat));
    let saw = round["saw"][seat].as_i64();
    let free = saw.is_none_or(|saw| saw < int(&round["full"]));
    (free && round["met"] == true && most > level)
        .then(|| (level.saturating_add(int(&round["raise"])).min(most), most))
}

/// What the seat in front may press.
pub fn offers(pause: &Value, seat: &str, decision: &str) -> Vec<Value> {
    let round = &pause["stakes"];
    if speaker(round) != Some(seat) {
        return vec![];
    }
    let id = |press: &str| format!("answer-{decision}-s{}-{press}", int(&round["moves"]));
    let (level, put) = (int(&round["level"]), int(&round["put"][seat]));
    let most = reach(round, seat);
    let owes = level - put;
    let mut found = vec![];
    if owes == 0 {
        found.push(json!({"id": id("match"), "label": "Put in no more"}));
    } else if most < level {
        let rest = most - put;
        found.push(json!({"id": id("match"), "label": format!("Put in your last {rest}")}));
    } else {
        found.push(json!({"id": id("match"), "label": format!("Match it for {owes}")}));
    }
    if let Some((from, to)) = raises(round, seat) {
        let label = format!("Raise your stake to ({from} to {to}). The highest is {level}");
        found.push(json!({"id": id("write"), "label": label,
            "write": from.to_string().len().max(to.to_string().len()),
            "number": {"from": from, "to": to}}));
    }
    if owes > 0 {
        found.push(json!({"id": id("fold"), "label": "Drop out"}));
    }
    found
}

/// Take one decision. Gives back the round as it then stands, and what the table
/// hears.
pub fn take(round: &Value, seat: &str, choice: &Value) -> Result<(Value, String), String> {
    if speaker(round) != Some(seat) {
        return Err("Wrong seat".into());
    }
    let late = |at: i64| at != int(&round["moves"]);
    if choice["at"].as_i64().is_some_and(late) {
        return Err(STALE.into());
    }
    let (level, put) = (int(&round["level"]), int(&round["put"][seat]));
    let mut next = round.clone();
    next["moves"] = json!(int(&round["moves"]) + 1);
    let said = match choice["do"].as_str().or(choice["option"].as_str()) {
        Some("fold") if put < level => {
            if let Some(out) = next["out"].as_array_mut() {
                out.push(json!(seat));
            }
            "Drop out".to_string()
        }
        Some("match") => {
            let to = level.min(reach(round, seat)).max(put);
            next["put"][seat] = json!(to);
            match to - put {
                0 => "Put in no more".to_string(),
                more => format!("Put in {more}"),
            }
        }
        None => {
            let to = match choice["text"].as_str() {
                Some(words) => words.trim().parse::<i64>().ok(),
                None => choice["option"].as_i64().or(choice["value"].as_i64()),
            };
            let (from, most) = raises(round, seat).ok_or("You cannot raise it now")?;
            let to = to
                .filter(|to| (from..=most).contains(to))
                .ok_or_else(|| format!("Choose a number from {from} to {most}"))?;
            next["put"][seat] = json!(to);
            next["level"] = json!(to);
            let more = to - level;
            if more >= int(&round["raise"]) {
                next["full"] = json!(to);
                if round["grows"] == true {
                    next["raise"] = json!(more);
                }
            }
            format!("Raise to {to}")
        }
        _ => return Err("Unknown option".into()),
    };
    next["saw"][seat] = next["full"].clone();
    advance(&mut next);
    Ok((next, said))
}

/// What a stand-in does when an author tries a rule with nobody at the table.
pub fn stand_in(seat: &str) -> Value {
    json!({"do": "match", "actor": seat})
}

/// Take out what the other seats have left, and who has nothing left.
pub fn hide(pause: &mut Value, seat: &str) {
    let in_front = speaker(&pause["stakes"]) == Some(seat);
    let has = pause.pointer_mut("/stakes/has");
    if let Some(has) = has.and_then(Value::as_object_mut) {
        has.retain(|name, _| name == seat);
    }
    let round = pause.get_mut("stakes").and_then(Value::as_object_mut);
    if let Some(round) = round {
        round.remove("empty");
        // Only whoever may raise now needs to know if anyone can still answer it.
        if !in_front {
            round.remove("met");
        }
    }
}

/// What each seat has in a pot, who dropped out, and what was left in it before.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Pot {
    pub paid: BTreeMap<String, i64>,
    pub out: Vec<String>,
    pub extra: i64,
}

impl Pot {
    pub fn size(&self) -> i64 {
        self.paid.values().sum::<i64>() + self.extra
    }

    fn stays(&self, seat: &str) -> bool {
        !self.out.iter().any(|out| out == seat)
    }
}

/// Where a book's values keep that a seat dropped out of a pot.
pub fn out_of(pot: &str, seat: &str) -> Vec<Value> {
    vec![json!("pot-out"), json!(pot), json!(seat)]
}

/// One part of a pot, and who can win it.
#[derive(Clone, Debug, PartialEq)]
pub struct Part {
    pub amount: i64,
    pub seats: Vec<String>,
}

/// Cut a pot into parts by how much each seat put in. Gives back what nobody
/// matched as well, for the seat that put it in. `line` is the seats in the order
/// they sit.
pub fn parts(pot: &Pot, line: &[String]) -> (Vec<Part>, Option<(String, i64)>) {
    let mut paid = pot.paid.clone();
    let stays = |seat: &str| pot.stays(seat);
    let mut back = None;
    let mut high: Vec<(String, i64)> = paid.clone().into_iter().collect();
    high.sort_by_key(|(_, paid)| -paid);
    if let Some((seat, most)) = high.first().cloned().filter(|(seat, _)| stays(seat)) {
        let next = high.get(1).map_or(0, |(_, paid)| *paid);
        // With nobody else in it the whole pot is simply won.
        if next > 0 && most > next {
            paid.insert(seat.clone(), next);
            back = Some((seat, most - next));
        }
    }
    let mut ends: Vec<i64> = paid
        .iter()
        .filter(|(seat, paid)| stays(seat) && **paid > 0)
        .map(|(_, paid)| *paid)
        .collect();
    ends.sort_unstable();
    ends.dedup();
    let mut found: Vec<Part> = vec![];
    let mut from = 0;
    for (at, end) in ends.iter().enumerate() {
        // Whoever dropped out may have put in more than anyone who stayed.
        let to = if at + 1 == ends.len() { i64::MAX } else { *end };
        let mut amount: i64 = paid
            .values()
            .map(|paid| (*paid).min(to) - (*paid).min(from))
            .sum();
        if at == 0 {
            amount += pot.extra;
        }
        let can = |seat: &&String| stays(seat) && paid.get(seat.as_str()).is_some_and(|n| n >= end);
        found.push(Part {
            amount,
            seats: line.iter().filter(can).cloned().collect(),
        });
        from = *end;
    }
    (found, back)
}

/// Who gets how much of these parts. The best score of those who can win a part
/// takes it. Equal ones share it, and what does not divide goes one by one to the
/// first of them in `line`, or stays in the pot.
pub fn shares(
    parts: &[Part],
    scores: &BTreeMap<String, i64>,
    low: bool,
    keep: bool,
) -> (BTreeMap<String, i64>, i64) {
    let mut gets = BTreeMap::new();
    let mut stays = 0;
    for part in parts {
        let score = |seat: &String| {
            let score = scores.get(seat).copied().unwrap_or(0);
            if low {
                score.saturating_neg()
            } else {
                score
            }
        };
        let best = part.seats.iter().map(score).max();
        let won: Vec<&String> = (part.seats.iter())
            .filter(|seat| Some(score(seat)) == best)
            .collect();
        if won.is_empty() {
            stays += part.amount;
            continue;
        }
        let (each, odd) = (
            part.amount / won.len() as i64,
            part.amount % won.len() as i64,
        );
        for (at, seat) in won.into_iter().enumerate() {
            let more = i64::from(!keep && (at as i64) < odd);
            *gets.entry(seat.clone()).or_insert(0) += each + more;
        }
        if keep {
            stays += odd;
        }
    }
    gets.retain(|_, amount| *amount > 0);
    (gets, stays)
}

/// What the table hears when a pot is paid.
pub fn told(event: &Value, name: impl Fn(&str) -> String) -> Option<String> {
    let all = &event["payload"];
    let line = |key: &str, does: &str| -> Vec<String> {
        let rows = all[key].as_array().into_iter().flatten();
        rows.filter_map(|row| {
            let who = name(row["seat"].as_str()?);
            Some(format!("{who} {does} {}.", int(&row["amount"])))
        })
        .collect()
    };
    let mut said = line("back", "takes back");
    said.extend(line("won", "wins"));
    (!said.is_empty()).then(|| said.join(" "))
}

/// The numbers of a round an author can give.
pub const NUMBERS: [&str; 4] = ["first", "raise", "most", "by"];

/// What is wrong with a round of stakes or with a step that pays a pot, and where.
/// `known` says whether the book has this pot.
pub fn faults(
    step: &Value,
    known: bool,
    resources: impl Fn(&str) -> bool,
) -> Vec<(String, &'static str)> {
    let mut out: Vec<(String, &'static str)> = vec![];
    let mut fault = |field: &str, text: &'static str| out.push((field.to_string(), text));
    if !known {
        fault("pot", "choose a pot this book has");
    }
    if !step["resource"].as_str().is_some_and(resources) {
        fault("resource", "choose a value each player has");
    }
    let flags: &[&str] = match step["op"] == "stake" {
        true => &["grows"],
        false => &["low", "keep"],
    };
    for key in flags {
        if !step[*key].is_null() && !step[*key].is_boolean() {
            fault(key, "this is on or off");
        }
    }
    if step["op"] != "stake" {
        if step["by"].is_null() {
            fault("by", "say which number decides who wins");
        }
        return out;
    }
    if step["as"].as_str().is_none_or(str::is_empty) {
        fault("as", "name this so later steps can read it");
    }
    if !step["ask"].is_object() {
        fault("ask", "choose who takes part");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn round(has: &[i64], first: &[i64], raise: i64) -> Value {
        capped(has, first, [i64::MAX; 3], raise)
    }

    fn capped(has: &[i64], first: &[i64], most: [i64; 3], raise: i64) -> Value {
        let line: Vec<Seat> = (has.iter().zip(first))
            .zip(["a", "b", "c"].into_iter().zip(most))
            .map(|((has, first), (name, most))| Seat {
                name: name.into(),
                has: *has,
                first: *first,
                most,
            })
            .collect();
        opened(&json!({}), &Pot::default(), &line, raise)
    }

    /// Play presses like `am`, `b5` and `cf`, and say what everyone has put in.
    fn run(mut round: Value, presses: &str) -> String {
        for press in presses.split_whitespace() {
            let (seat, does) = press.split_at(1);
            let choice = match does {
                "m" => json!({"do": "match"}),
                "f" => json!({"do": "fold"}),
                to => json!({"text": to}),
            };
            match take(&round, seat, &choice) {
                Ok((next, _)) => round = next,
                Err(why) => return format!("{press}: {why}"),
            }
        }
        match speaker(&round) {
            Some(seat) => format!("{seat} next"),
            None => round["put"].to_string(),
        }
    }

    #[test]
    fn a_round_ends_once_everyone_has_answered_the_highest() {
        let open = || round(&[9, 9, 9], &[0, 0, 0], 2);
        assert_eq!(run(open(), "am bm cm"), r#"{"a":0,"b":0,"c":0}"#);
        assert_eq!(run(open(), "am b2 cm"), "a next");
        assert_eq!(run(open(), "am b2 cm am"), r#"{"a":2,"b":2,"c":2}"#);
        assert_eq!(run(open(), "a2 b4 cf am"), r#"{"a":4,"b":4,"c":0}"#);
        assert_eq!(run(open(), "a2 b3"), "b3: Choose a number from 4 to 9");
        assert_eq!(run(open(), "a2 bf cf"), r#"{"a":2,"b":0,"c":0}"#);
        // Whoever put in the first two still gets to raise.
        let forced = round(&[9, 9, 9], &[1, 2, 0], 2);
        assert_eq!(run(forced, "am"), "b next");
    }

    #[test]
    fn a_seat_is_not_told_who_has_nothing_left() {
        let round = round(&[9, 2, 9], &[0, 2, 0], 1);
        assert_eq!(round["empty"], json!(["b"]));
        let mut pause = json!({"stakes": round});
        let front = speaker(&pause["stakes"]).unwrap().to_string();
        let before = offers(&pause, &front, "d");
        assert!(before.iter().any(|row| row["number"].is_object()));
        hide(&mut pause, &front);
        assert!(pause["stakes"]["empty"].is_null(), "{pause}");
        assert_eq!(pause["stakes"]["has"], json!({front.as_str(): 9}));
        assert_eq!(offers(&pause, &front, "d"), before, "the same presses");
        hide(&mut pause, "b");
        assert!(pause["stakes"]["met"].is_null(), "{pause}");
    }

    #[test]
    fn nobody_puts_in_more_than_they_may() {
        // What has to be put in first does not go over it either.
        let same = || capped(&[9, 9, 9], &[0, 4, 0], [3; 3], 1);
        assert_eq!(same()["put"], json!({"a": 0, "b": 3, "c": 0}));
        assert_eq!(run(same(), "am cm"), r#"{"a":3,"b":3,"c":3}"#);
        let own = || capped(&[9, 9, 9], &[0, 0, 0], [6, 2, 9], 1);
        assert_eq!(run(own(), "a7"), "a7: Choose a number from 1 to 6");
        assert_eq!(run(own(), "a5 bm cm"), r#"{"a":5,"b":2,"c":5}"#);
    }

    #[test]
    fn a_short_raise_lets_nobody_raise_twice() {
        let open = || round(&[20, 20, 7], &[0, 0, 0], 5);
        assert_eq!(run(open(), "a5 bm c7"), "a next");
        assert_eq!(run(open(), "a5 bm c7 a20"), "a20: You cannot raise it now");
        assert_eq!(run(open(), "a5 bm c7 am bm"), r#"{"a":7,"b":7,"c":7}"#);
    }

    fn pot(paid: [i64; 3], out: &[&str]) -> Pot {
        let paid = line().into_iter().zip(paid).filter(|(_, paid)| *paid > 0);
        Pot {
            paid: paid.collect(),
            out: out.iter().map(|seat| seat.to_string()).collect(),
            extra: 0,
        }
    }

    fn line() -> Vec<String> {
        ["a", "b", "c"].map(String::from).to_vec()
    }

    type Cut = (Vec<(i64, String)>, Option<(String, i64)>);

    fn cut(pot: &Pot) -> Cut {
        let (parts, back) = parts(pot, &line());
        let parts = parts.into_iter();
        (
            parts
                .map(|part| (part.amount, part.seats.join("")))
                .collect(),
            back,
        )
    }

    #[test]
    fn each_part_is_won_by_those_who_paid_for_it() {
        let two = vec![(6, "abc".to_string()), (6, "bc".to_string())];
        assert_eq!(cut(&pot([2, 5, 5], &[])), (two.clone(), None));
        assert_eq!(
            cut(&pot([2, 5, 7], &[])),
            (two.clone(), Some(("c".into(), 2)))
        );
        // Whoever drops out leaves what they put in.
        let (left, _) = cut(&pot([2, 5, 5], &["b"]));
        assert_eq!(left, [(6, "ac".to_string()), (6, "c".to_string())]);
        let (left, back) = cut(&pot([2, 5, 0], &["b"]));
        assert_eq!((left, back), (vec![(7, "a".to_string())], None));
    }

    #[test]
    fn equal_winners_share_and_nothing_is_lost() {
        let (parts, _) = parts(&pot([2, 5, 5], &[]), &line());
        let score = |rows: [i64; 3]| line().into_iter().zip(rows).collect::<BTreeMap<_, _>>();
        let paid = |rows, low, keep| {
            let (gets, stays) = shares(&parts, &score(rows), low, keep);
            assert_eq!(gets.values().sum::<i64>() + stays, 12);
            (json!(gets), stays)
        };
        assert_eq!(paid([9, 1, 2], false, false), (json!({"a": 6, "c": 6}), 0));
        assert_eq!(
            paid([1, 1, 1], false, false).0,
            json!({"a": 2, "b": 5, "c": 5})
        );
        let odd = [Part {
            amount: 7,
            seats: line(),
        }];
        let (gets, _) = shares(&odd, &score([1, 1, 0]), false, false);
        assert_eq!(json!(gets), json!({"a": 4, "b": 3}));
        let (gets, stays) = shares(&odd, &score([1, 1, 0]), false, true);
        assert_eq!((json!(gets), stays), (json!({"a": 3, "b": 3}), 1));
    }
}
