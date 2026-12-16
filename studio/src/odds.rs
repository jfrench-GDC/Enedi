//! What the engine values mean at the table: the chance of each result, worked out from the
//! values themselves, and a sample roll. A designer can see the effect of a change before
//! anything is published.

use serde_json::Value;

use crate::kit_controls::parse_dice;
use crate::model::Book;

pub struct Block {
    pub title: String,
    pub lines: Vec<String>,
}

fn int(book: &Book, key: &str) -> Option<i64> {
    book.mechanics.get(key).and_then(Value::as_i64)
}

fn has(book: &Book, key: &str) -> bool {
    book.mechanics.contains_key(key)
}

fn die_of(book: &Book, key: &str, fallback: (i64, i64, i64)) -> (i64, i64, i64) {
    book.mechanics
        .get(key)
        .and_then(Value::as_str)
        .and_then(parse_dice)
        .unwrap_or(fallback)
}

/// Chance of each total of `count` dice of `sides` faces; index is `total - count`.
fn totals(count: i64, sides: i64) -> Vec<f64> {
    let sides = sides.clamp(2, 1000) as usize;
    let mut dist = vec![1.0];
    for _ in 0..count.clamp(1, 12) {
        let mut next = vec![0.0; dist.len() + sides - 1];
        for (at, p) in dist.iter().enumerate() {
            for face in 0..sides {
                next[at + face] += p / sides as f64;
            }
        }
        dist = next;
    }
    dist
}

/// Chance that `count`d`sides` plus `bonus` reaches `target`.
pub fn at_least(count: i64, sides: i64, bonus: i64, target: i64) -> f64 {
    let dist = totals(count, sides);
    let low = count.clamp(1, 12);
    dist.iter()
        .enumerate()
        .filter(|(at, _)| low + *at as i64 + bonus >= target)
        .map(|(_, p)| p)
        .sum()
}

/// Chance that `count`d`sides` comes to `target` or less.
pub fn at_most(count: i64, sides: i64, target: i64) -> f64 {
    let dist = totals(count, sides);
    let low = count.clamp(1, 12);
    dist.iter()
        .enumerate()
        .filter(|(at, _)| low + *at as i64 <= target)
        .map(|(_, p)| p)
        .sum()
}

/// The action study's check. Insight and fog stay put. The target is the edit.
/// A reroll is a second figure, so it cannot be mistaken for the first roll.
#[derive(Clone, Debug, PartialEq)]
pub struct CheckStudy {
    pub ability: i64,
    pub penalty: i64,
    pub target: i64,
    pub sides: i64,
    pub dirty: bool,
    pub book_open: bool,
    undo: Vec<CheckSnap>,
    redo: Vec<CheckSnap>,
}

#[derive(Clone, Debug, PartialEq)]
struct CheckSnap {
    target: i64,
    dirty: bool,
    studio_dirty: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct CheckReading {
    pub need: i64,
    pub faces: i64,
    pub percent: i64,
    pub explanation: String,
    pub trace: String,
    pub book: String,
}

impl Default for CheckStudy {
    fn default() -> Self {
        Self {
            ability: 3,
            penalty: 2,
            target: 14,
            sides: 20,
            dirty: false,
            book_open: false,
            undo: Vec::new(),
            redo: Vec::new(),
        }
    }
}

impl CheckStudy {
    pub fn untouched(&self) -> bool {
        !self.dirty && self.undo.is_empty()
    }

    pub fn reading(&self) -> CheckReading {
        let net = self.ability - self.penalty;
        let need = self.target - net;
        let faces = if need <= 1 {
            self.sides
        } else if need > self.sides {
            0
        } else {
            self.sides - need + 1
        };
        let percent = if self.sides == 0 {
            0
        } else {
            faces * 100 / self.sides
        };
        CheckReading {
            need,
            faces,
            percent,
            explanation: format!(
                "Needs {need} or better. {faces} of {} faces. {percent}%.",
                self.sides
            ),
            trace: format!(
                "d{} + Insight {} − fog {} against {}.",
                self.sides, self.ability, self.penalty, self.target
            ),
            book: format!(
                "A check against {} succeeds on {need} or better ({percent}%).",
                self.target
            ),
        }
    }

    /// One more roll if the first fails. Kept off the first-roll percentage.
    pub fn reroll_percent(&self) -> i64 {
        if self.sides <= 0 {
            return 0;
        }
        let p = self.reading().faces as f64 / self.sides as f64;
        let either = 1.0 - (1.0 - p).powi(2);
        (either * 100.0).round() as i64
    }

    pub fn reroll_line(&self) -> String {
        format!(
            "Reroll, apart from the first roll: {}%.",
            self.reroll_percent()
        )
    }

    /// Remember the page's dirty flag with the target, then mark the study edited.
    pub fn edit(&mut self, target: i64, studio_dirty: bool) -> bool {
        if target == self.target {
            return studio_dirty;
        }
        self.undo.push(CheckSnap {
            target: self.target,
            dirty: self.dirty,
            studio_dirty,
        });
        self.redo.clear();
        self.target = target;
        self.dirty = true;
        true
    }

    /// Restore the target, the explanation that comes from it, and both dirty flags.
    pub fn undo(&mut self) -> Option<bool> {
        let prev = self.undo.pop()?;
        self.redo.push(CheckSnap {
            target: self.target,
            dirty: self.dirty,
            studio_dirty: self.dirty,
        });
        self.target = prev.target;
        self.dirty = prev.dirty;
        Some(prev.studio_dirty)
    }

    pub fn redo(&mut self) -> Option<bool> {
        let next = self.redo.pop()?;
        self.undo.push(CheckSnap {
            target: self.target,
            dirty: self.dirty,
            studio_dirty: !next.studio_dirty,
        });
        self.target = next.target;
        self.dirty = next.dirty;
        Some(true)
    }
}

fn pct(p: f64) -> String {
    let n = (p * 100.0).round() as i64;
    if p > 0.0 && n == 0 {
        "<1%".into()
    } else {
        format!("{n}%")
    }
}

fn signed(n: i64) -> String {
    if n >= 0 {
        format!("+{n}")
    } else {
        n.to_string()
    }
}

pub fn blocks(book: &Book) -> Vec<Block> {
    let mut out = Vec::new();
    if let Some(block) = storyteller_block(book) {
        out.push(block);
        return out;
    }

    if has(book, "prof_cap") && has(book, "die_count") {
        // Dice pool: a d20 check, plus proficiency from the pool.
        let cap = int(book, "prof_cap").unwrap_or(3).clamp(0, 12);
        let sides = int(book, "die_sides").unwrap_or(4);
        let dice = int(book, "die_count").unwrap_or(4);
        let mut lines = vec![format!(
            "A character carries {dice} dice of {sides} faces. Proficiency is capped at +{cap}."
        )];
        for bonus in 0..=cap {
            let chances: Vec<String> = [8, 12, 16]
                .iter()
                .map(|dc| format!("DC {dc} {}", pct(at_least(1, 20, bonus, *dc))))
                .collect();
            lines.push(format!("Proficiency {bonus}: {}", chances.join(" · ")));
        }
        out.push(Block {
            title: "A d20 check by proficiency".into(),
            lines,
        });
    } else if has(book, "dc_easy") && has(book, "dc_medium") && has(book, "dc_hard") {
        let (count, sides, add) = die_of(book, "die", (1, 20, 0));
        let dcs = [
            ("Easy", int(book, "dc_easy").unwrap_or(10)),
            ("Medium", int(book, "dc_medium").unwrap_or(15)),
            ("Hard", int(book, "dc_hard").unwrap_or(20)),
        ];
        let mut lines = Vec::new();
        for bonus in [0, 2, 4, 6] {
            let chances: Vec<String> = dcs
                .iter()
                .map(|(name, dc)| {
                    format!("{name} {}", pct(at_least(count, sides, bonus + add, *dc)))
                })
                .collect();
            lines.push(format!(
                "Ability {}: {}",
                signed(bonus),
                chances.join(" · ")
            ));
        }
        out.push(Block {
            title: "Chance to meet the number".into(),
            lines,
        });
    }

    if has(book, "hard_divisor") && has(book, "extreme_divisor") {
        let hard = int(book, "hard_divisor").unwrap_or(2).max(1);
        let extreme = int(book, "extreme_divisor").unwrap_or(5).max(1);
        let lines = [25, 50, 75]
            .iter()
            .map(|rating| {
                format!(
                    "Rating {rating}: success {}% · hard {}% · extreme {}%",
                    rating,
                    rating / hard,
                    rating / extreme,
                )
            })
            .collect();
        out.push(Block {
            title: "Roll d100 at or under the rating".into(),
            lines,
        });
    }

    if has(book, "chance_die") {
        let (count, sides, _) = die_of(book, "chance_die", (1, 6, 0));
        let target = int(book, "chance_success").unwrap_or(1);
        out.push(Block {
            title: "Chance roll".into(),
            lines: vec![format!(
                "{count}d{sides} succeeds on {target} or lower: {}",
                pct(at_most(count, sides, target))
            )],
        });
    }

    if has(book, "target_default") && has(book, "easy_mod") {
        let (count, sides, _) = die_of(book, "die", (1, 20, 0));
        let target = int(book, "target_default").unwrap_or(12);
        let easy = target + int(book, "easy_mod").unwrap_or(0);
        let hard = target + int(book, "hard_mod").unwrap_or(0);
        let lines = [0, 3, 6]
            .iter()
            .map(|bonus| {
                format!(
                    "Ability {}: easy {} · normal {} · hard {}",
                    signed(*bonus),
                    pct(at_least(count, sides, *bonus, easy)),
                    pct(at_least(count, sides, *bonus, target)),
                    pct(at_least(count, sides, *bonus, hard)),
                )
            })
            .collect();
        out.push(Block {
            title: "Chance to meet the target".into(),
            lines,
        });
    }

    if has(book, "dice") && !has(book, "success_on") && !has(book, "pool_cap") {
        let (count, sides, _) = die_of(book, "die", (3, 6, 0));
        let lines = [8, 10, 12, 14, 16]
            .iter()
            .map(|skill| format!("Skill {skill}: {}", pct(at_most(count, sides, *skill))))
            .collect();
        out.push(Block {
            title: format!("Roll {count}d{sides} at or under the skill"),
            lines,
        });
    }

    if has(book, "success_on") {
        let dice = int(book, "dice").unwrap_or(2).clamp(1, 12);
        let on = int(book, "success_on").unwrap_or(5).clamp(1, 6);
        let p = (7 - on) as f64 / 6.0;
        let none = (1.0 - p).powi(dice as i32);
        let one = dice as f64 * p * (1.0 - p).powi(dice as i32 - 1);
        out.push(Block {
            title: format!("{dice}d6, success on {on}+"),
            lines: vec![format!(
                "At least one success {} · at least two {}",
                pct(1.0 - none),
                pct((1.0 - none - one).max(0.0)),
            )],
        });
    }

    if has(book, "stress_max") {
        let lines = (1..=4)
            .map(|n: i32| {
                let six = 1.0 - (5.0f64 / 6.0).powi(n);
                let four_five = (5.0f64 / 6.0).powi(n) - 0.5f64.powi(n);
                let low = 0.5f64.powi(n);
                let crit = if n >= 2 {
                    1.0 - (5.0f64 / 6.0).powi(n) - n as f64 / 6.0 * (5.0f64 / 6.0).powi(n - 1)
                } else {
                    0.0
                };
                format!(
                    "{n} {}: full {} · partial {} · bad {}{}",
                    if n == 1 { "die" } else { "dice" },
                    pct(six),
                    pct(four_five),
                    pct(low),
                    if n >= 2 {
                        format!(" · critical {}", pct(crit))
                    } else {
                        String::new()
                    },
                )
            })
            .collect();
        out.push(Block {
            title: "Keep the highest die".into(),
            lines,
        });
    }

    if has(book, "default_difficulty") && has(book, "die") {
        let (count, sides, _) = die_of(book, "die", (1, 6, 0));
        let diff = int(book, "default_difficulty").unwrap_or(4);
        out.push(Block {
            title: "General test".into(),
            lines: vec![format!(
                "{count}d{sides} against difficulty {diff}: {}",
                pct(at_least(count, sides, 0, diff))
            )],
        });
    }

    if out.is_empty() {
        if let Some((count, sides, add)) = book
            .mechanics
            .get("die")
            .and_then(Value::as_str)
            .and_then(parse_dice)
        {
            let low = count + add;
            let high = count * sides + add;
            out.push(Block {
                title: format!("{count}d{sides}"),
                lines: vec![format!(
                    "Lowest {low} · average {:.1} · highest {high}",
                    count as f64 * (sides as f64 + 1.0) / 2.0 + add as f64
                )],
            });
        }
    }
    out
}

/// The die a sample roll uses, as `(count, sides)`.
fn sample_die(book: &Book) -> Option<(i64, i64, &'static str)> {
    if has(book, "prof_cap") && has(book, "die_count") {
        return Some((1, 20, "the check die"));
    }
    if has(book, "hard_divisor") {
        return Some((1, 100, "percentile"));
    }
    if has(book, "success_on") {
        return Some((int(book, "dice").unwrap_or(2).clamp(1, 12), 6, "the pool"));
    }
    if has(book, "stress_max") {
        return Some((2, 6, "action dice"));
    }
    let (count, sides, _) = book
        .mechanics
        .get("die")
        .and_then(Value::as_str)
        .and_then(parse_dice)?;
    Some((count, sides, "the check"))
}

fn next(state: &mut u64) -> u64 {
    // xorshift64: plenty for a sample roll, and it needs no extra dependency.
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    *state
}

/// Roll the ruleset's main die once and say what came up.
pub fn sample(book: &Book, seed: u64) -> Option<String> {
    if has(book, "difficulty") && has(book, "marginal_at") {
        return Some(storyteller_sample(book, seed));
    }
    let (count, sides, what) = sample_die(book)?;
    let mut state = seed | 1;
    for _ in 0..4 {
        next(&mut state);
    }
    let rolls: Vec<i64> = (0..count)
        .map(|_| (next(&mut state) % sides.max(1) as u64) as i64 + 1)
        .collect();
    let total: i64 = rolls.iter().sum();
    let shown = rolls
        .iter()
        .map(i64::to_string)
        .collect::<Vec<_>>()
        .join(" + ");
    let mut line = format!("Rolled {count}d{sides} for {what}: {shown}");
    if count > 1 {
        line.push_str(&format!(" = {total}"));
    }
    if let (Some(medium), 1) = (int(book, "dc_medium"), count) {
        line.push_str(&format!(
            " · {} the medium DC {medium}",
            if total >= medium { "meets" } else { "misses" }
        ));
    }
    if let (Some(on), true) = (int(book, "success_on"), has(book, "success_on")) {
        let hits = rolls.iter().filter(|face| **face >= on).count();
        line.push_str(&format!(
            " · {hits} success{}",
            if hits == 1 { "" } else { "es" }
        ));
    }
    if has(book, "stress_max") {
        let best = rolls.iter().max().copied().unwrap_or(0);
        line.push_str(match best {
            6 if rolls.iter().filter(|f| **f == 6).count() >= 2 => " · critical",
            6 => " · full success",
            4 | 5 => " · partial",
            _ => " · bad outcome",
        });
    }
    Some(line)
}

fn storyteller_knobs(book: &Book) -> Option<(i64, bool, bool, i64, i64, i64)> {
    if !(has(book, "difficulty") && has(book, "marginal_at")) {
        return None;
    }
    let diff = int(book, "difficulty").unwrap_or(6).clamp(2, 10);
    let again = int(book, "again").unwrap_or(0);
    let cancel = book
        .mechanics
        .get("ones_cancel")
        .and_then(Value::as_bool)
        .unwrap_or(again < 2);
    let botch = book
        .mechanics
        .get("botch")
        .and_then(Value::as_bool)
        .unwrap_or(cancel && again < 2);
    let marginal = int(book, "marginal_at").unwrap_or(1).max(1);
    let complete = int(book, "complete_at").unwrap_or(3).max(marginal);
    let exceptional = int(book, "exceptional_at").unwrap_or(5).max(complete);
    Some((diff, cancel, botch, marginal, complete, exceptional))
}

/// Exact chance of each band for a non-exploding d10 pool.
fn pool_bands(
    n: i64,
    diff: i64,
    cancel: bool,
    botch_on: bool,
    marginal: i64,
    complete: i64,
    exceptional: i64,
) -> (f64, f64, f64, f64, f64) {
    let n = n.clamp(0, 12) as usize;
    let p_hit = ((11 - diff).max(0) as f64) / 10.0;
    let p_one = if cancel { 0.1 } else { 0.0 };
    let p_blank = (1.0 - p_hit - p_one).max(0.0);
    let mut fail = 0.0;
    let mut marginal_p = 0.0;
    let mut complete_p = 0.0;
    let mut exceptional_p = 0.0;
    let mut botch = 0.0;
    // hits + ones + blanks = n
    for hits in 0..=n {
        for ones in 0..=(n - hits) {
            let blanks = n - hits - ones;
            let ways = multinomial(n, hits, ones, blanks);
            let p = ways
                * p_hit.powi(hits as i32)
                * p_one.powi(ones as i32)
                * p_blank.powi(blanks as i32);
            let net = if cancel {
                hits as i64 - ones as i64
            } else {
                hits as i64
            };
            let net = net.max(0);
            let is_botch = botch_on && net == 0 && ones > 0;
            if is_botch {
                botch += p;
            } else if net >= exceptional {
                exceptional_p += p;
            } else if net >= complete {
                complete_p += p;
            } else if net >= marginal {
                marginal_p += p;
            } else {
                fail += p;
            }
        }
    }
    (fail, marginal_p, complete_p, exceptional_p, botch)
}

fn multinomial(n: usize, a: usize, b: usize, c: usize) -> f64 {
    fact(n) / (fact(a) * fact(b) * fact(c))
}

fn fact(n: usize) -> f64 {
    (1..=n).map(|k| k as f64).product()
}

fn storyteller_block(book: &Book) -> Option<Block> {
    let (diff, cancel, botch, marginal, complete, exceptional) = storyteller_knobs(book)?;
    let again = int(book, "again").unwrap_or(0);
    let lines = [3, 5, 7]
        .iter()
        .map(|n| {
            let (fail, marginal_p, complete_p, exceptional_p, botch_p) =
                pool_bands(*n, diff, cancel, botch, marginal, complete, exceptional);
            format!(
                "{n} dice: fail {} · marginal {} · complete {} · exceptional {} · botch {}",
                pct(fail),
                pct(marginal_p),
                pct(complete_p),
                pct(exceptional_p),
                pct(botch_p),
            )
        })
        .collect();
    let explode = if again >= 2 {
        format!(" Tens of {again}+ roll again; the chances below are before those extra dice.")
    } else {
        String::new()
    };
    Some(Block {
        title: format!("d10 pool, difficulty {diff}.{explode}"),
        lines,
    })
}

fn storyteller_sample(book: &Book, seed: u64) -> String {
    let (diff, cancel, botch, marginal, complete, exceptional) =
        storyteller_knobs(book).unwrap_or((6, true, true, 1, 3, 5));
    let mut state = seed | 1;
    for _ in 0..4 {
        next(&mut state);
    }
    let rolls: Vec<i64> = (0..5).map(|_| (next(&mut state) % 10) as i64 + 1).collect();
    let hits = rolls.iter().filter(|face| **face >= diff).count() as i64;
    let ones = rolls.iter().filter(|face| **face == 1).count() as i64;
    let net = if cancel { (hits - ones).max(0) } else { hits };
    let band = if botch && net == 0 && ones > 0 {
        "botch"
    } else if net >= exceptional {
        "exceptional"
    } else if net >= complete {
        "complete"
    } else if net >= marginal {
        "marginal"
    } else {
        "fail"
    };
    let shown = rolls
        .iter()
        .map(i64::to_string)
        .collect::<Vec<_>>()
        .join(", ");
    format!("Rolled 5d10: {shown} · {net} successes · {band}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_check_moves_from_forty_percent_to_thirty_five_and_undoes_together() {
        let mut study = CheckStudy::default();
        let first = study.reading();
        assert_eq!((first.need, first.faces, first.percent), (13, 8, 40));
        assert!(first.explanation.contains("40%"));
        assert!(!first.explanation.contains(&study.reroll_line()));
        assert_ne!(study.reroll_percent(), 40);
        assert!(study.edit(15, false));
        let raised = study.reading();
        assert_eq!((raised.need, raised.faces, raised.percent), (14, 7, 35));
        assert!(raised.book.contains("35%"));
        assert!(study.dirty);
        assert_ne!(study.reroll_percent(), 35);
        study.book_open = true;
        study.book_open = false;
        let studio_dirty = study.undo().expect("the target change can be undone");
        assert!(!studio_dirty);
        assert!(!study.dirty);
        let restored = study.reading();
        assert_eq!(restored.percent, 40);
        assert_eq!(restored.need, 13);
        assert!(restored.trace.contains("against 14"));
        assert!(study.redo().is_some());
        assert_eq!(study.reading().percent, 35);
    }

    #[test]
    fn dice_odds_are_exact() {
        assert!((at_least(1, 20, 0, 11) - 0.5).abs() < 1e-9);
        assert!((at_least(1, 20, 5, 20) - 0.30).abs() < 1e-9);
        assert!((at_most(3, 6, 10) - 0.5).abs() < 1e-9);
        assert!((at_least(2, 6, 0, 2) - 1.0).abs() < 1e-9);
    }

    #[test]
    fn storyteller_pool_covers_every_outcome() {
        let (fail, marginal, complete, exceptional, botch) = pool_bands(1, 6, true, true, 1, 3, 5);
        let sum = fail + marginal + complete + exceptional + botch;
        assert!((sum - 1.0).abs() < 1e-9);
        // One die, difficulty 6: 1 is a botch, 2–5 fail, 6–10 marginal.
        assert!((botch - 0.1).abs() < 1e-9);
        assert!((marginal - 0.5).abs() < 1e-9);
        assert!((fail - 0.4).abs() < 1e-9);
    }
}
