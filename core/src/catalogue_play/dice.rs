//! The campaign's own dice. The stream is saved with the campaign, and is the
//! one the Python table draws from, so a game goes on with the same dice.

use serde_json::{json, Value};

use super::value::whole;

const SIZE: usize = 624;

/// MT19937, read the way Python's `random.Random` reads it.
#[derive(Clone)]
pub(crate) struct Dice {
    seed: Value,
    words: Vec<u32>,
    at: usize,
    gauss: Value,
    /// Whether anything has been drawn since the save was read.
    pub moved: bool,
}

/// Dice as they fell, and the ones that count.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Thrown {
    pub formula: String,
    pub dice: Vec<i64>,
    pub kept: Vec<i64>,
    pub modifier: i64,
}

impl Thrown {
    pub fn total(&self) -> i64 {
        self.kept.iter().sum::<i64>() + self.modifier
    }

    pub fn shown(&self) -> Value {
        json!({
            "formula": self.formula, "dice": self.dice, "modifier": self.modifier,
            "kept": self.kept, "natural": self.kept.iter().sum::<i64>(), "total": self.total(),
        })
    }
}

impl Dice {
    /// Go on with the saved stream, or start the campaign's seed from its beginning.
    pub fn of(campaign: &Value) -> Self {
        let saved = &campaign["roller_state"];
        let seed = [&saved["seed"], &campaign["seed"]]
            .into_iter()
            .find(|seed| seed.is_i64() || seed.is_u64())
            .cloned()
            .unwrap_or(Value::Null);
        let words: Option<Vec<u32>> = saved["state"].as_array().map(|state| {
            state
                .iter()
                .filter_map(|word| u32::try_from(word.as_u64()?).ok())
                .collect()
        });
        if let Some(mut words) = words.filter(|words| words.len() == SIZE + 1) {
            let at = words.pop().unwrap_or_default() as usize;
            return Self {
                seed,
                words,
                at,
                gauss: saved["gauss"].clone(),
                moved: false,
            };
        }
        let key = match (seed.as_u64(), seed.as_i64()) {
            (Some(seed), _) => halves(seed),
            (None, Some(seed)) => halves(seed.unsigned_abs()),
            (None, None) => {
                let mut bytes = [0u8; 32];
                let _ = getrandom::getrandom(&mut bytes);
                bytes
                    .as_chunks::<4>()
                    .0
                    .iter()
                    .map(|part| u32::from_le_bytes(*part))
                    .collect()
            }
        };
        Self {
            seed,
            words: seeded(&key),
            at: SIZE,
            gauss: Value::Null,
            moved: false,
        }
    }

    pub fn saved(&self) -> Value {
        let mut state = self.words.clone();
        state.push(self.at as u32);
        json!({"seed": self.seed, "version": 3, "state": state, "gauss": self.gauss})
    }

    fn word(&mut self) -> u32 {
        self.moved = true;
        if self.at >= SIZE {
            for i in 0..SIZE {
                let mixed =
                    (self.words[i] & 0x8000_0000) | (self.words[(i + 1) % SIZE] & 0x7fff_ffff);
                self.words[i] = self.words[(i + 397) % SIZE]
                    ^ (mixed >> 1)
                    ^ if mixed & 1 == 1 { 0x9908_b0df } else { 0 };
            }
            self.at = 0;
        }
        let mut word = self.words[self.at];
        self.at += 1;
        word ^= word >> 11;
        word ^= (word << 7) & 0x9d2c_5680;
        word ^= (word << 15) & 0xefc6_0000;
        word ^ (word >> 18)
    }

    fn face(&mut self, sides: u32) -> i64 {
        let bits = 32 - sides.leading_zeros();
        loop {
            let drawn = self.word() >> (32 - bits);
            if drawn < sides {
                return i64::from(drawn) + 1;
            }
        }
    }

    pub fn throw(&mut self, formula: &str) -> Result<Thrown, String> {
        let Formula {
            count,
            sides,
            modifier,
            highest,
            lowest,
        } = read(formula)?;
        let dice: Vec<i64> = (0..count).map(|_| self.face(sides)).collect();
        let mut kept = dice.clone();
        if highest > 0 {
            kept.sort_by(|a, b| b.cmp(a));
            kept.truncate(highest);
        } else if lowest > 0 {
            kept.sort();
            kept.truncate(lowest);
        }
        Ok(Thrown {
            formula: formula.into(),
            dice,
            kept,
            modifier,
        })
    }

    /// The faces a check asked for.
    pub fn draw(&mut self, draws: &Value) -> Vec<i64> {
        let mut faces = Vec::new();
        for draw in draws.as_array().into_iter().flatten() {
            let sides = u32::try_from(whole(&draw[1])).unwrap_or(1).max(1);
            for _ in 0..whole(&draw[0]) {
                faces.push(self.face(sides));
            }
        }
        faces
    }
}

pub(crate) fn is_formula(text: &str) -> bool {
    read(text).is_ok()
}

fn halves(seed: u64) -> Vec<u32> {
    let mut key = vec![seed as u32];
    if seed >> 32 != 0 {
        key.push((seed >> 32) as u32);
    }
    key
}

fn seeded(key: &[u32]) -> Vec<u32> {
    let mut words = vec![19_650_218u32; SIZE];
    for i in 1..SIZE {
        let last = words[i - 1];
        words[i] = 1_812_433_253u32
            .wrapping_mul(last ^ (last >> 30))
            .wrapping_add(i as u32);
    }
    let mut i = 1;
    let step = |i: &mut usize, words: &mut Vec<u32>| {
        *i += 1;
        if *i >= SIZE {
            words[0] = words[SIZE - 1];
            *i = 1;
        }
    };
    for k in 0..SIZE.max(key.len()) {
        let last = words[i - 1];
        let j = k % key.len();
        words[i] = (words[i] ^ (last ^ (last >> 30)).wrapping_mul(1_664_525))
            .wrapping_add(key[j])
            .wrapping_add(j as u32);
        step(&mut i, &mut words);
    }
    for _ in 1..SIZE {
        let last = words[i - 1];
        words[i] =
            (words[i] ^ (last ^ (last >> 30)).wrapping_mul(1_566_083_941)).wrapping_sub(i as u32);
        step(&mut i, &mut words);
    }
    words[0] = 0x8000_0000;
    words
}

struct Formula {
    count: usize,
    sides: u32,
    modifier: i64,
    highest: usize,
    lowest: usize,
}

fn digits(text: &str) -> (&str, &str) {
    text.split_at(
        text.len()
            - text
                .trim_start_matches(|ch: char| ch.is_ascii_digit())
                .len(),
    )
}

/// `d20`, `2d6+3`, `4d6kh3`: how many, how many sides, and what is added or kept.
/// Whether dice are written in a way this table can throw.
pub(crate) fn reads(formula: &str) -> Result<(), String> {
    read(formula).map(|_| ())
}

/// The same dice with this much more added to them.
pub(crate) fn with_bonus(formula: &str, bonus: i64) -> Option<String> {
    let dice = read(formula).ok()?;
    let kept = match (dice.highest, dice.lowest) {
        (0, 0) => String::new(),
        (0, lowest) => format!("kl{lowest}"),
        (highest, _) => format!("kh{highest}"),
    };
    Some(format!(
        "{}d{}{:+}{kept}",
        dice.count,
        dice.sides,
        dice.modifier + bonus
    ))
}

fn read(formula: &str) -> Result<Formula, String> {
    // A table never needs more, and a typing slip must not hold the game up.
    const MOST: usize = 10_000;
    let bad = || format!("Malformed dice formula: {}", super::value::quoted(formula));
    let lower = formula.to_ascii_lowercase();
    let (count, rest) = digits(&lower);
    let (sides, mut rest) = digits(rest.strip_prefix('d').ok_or_else(bad)?);
    let sides: u32 = sides.parse().map_err(|_| bad())?;
    let count: usize = if count.is_empty() {
        1
    } else {
        count.parse().map_err(|_| bad())?
    };
    let mut modifier = 0;
    if let Some(sign) = rest.chars().next().filter(|ch| matches!(ch, '+' | '-')) {
        let (number, left) = digits(&rest[1..]);
        let number: i64 = number.parse().map_err(|_| bad())?;
        modifier = if sign == '-' { -number } else { number };
        rest = left;
    }
    let mut keep = |mark: &str| -> Result<usize, String> {
        let Some(after) = rest.trim_start().strip_prefix(mark) else {
            return Ok(0);
        };
        let (number, left) = digits(after.trim_start());
        rest = left;
        number.parse().map_err(|_| bad())
    };
    let (highest, lowest) = (keep("kh")?, keep("kl")?);
    if !rest.trim().is_empty() {
        return Err(bad());
    }
    if sides < 1 {
        return Err("Dice must have at least 1 side".into());
    }
    if count < 1 {
        return Err("Must roll at least 1 die".into());
    }
    if count > MOST {
        return Err(bad());
    }
    if highest > 0 && lowest > 0 {
        return Err("Specify only one of kh (keep-highest) or kl (keep-lowest)".into());
    }
    for (mark, kept) in [("kh", highest), ("kl", lowest)] {
        if kept > count {
            return Err(format!(
                "{mark} {kept} exceeds the number of dice ({count})"
            ));
        }
    }
    Ok(Formula {
        count,
        sides,
        modifier,
        highest,
        lowest,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_seed_gives_the_faces_the_python_table_gives() {
        for (seed, faces) in [
            (json!(1), [5, 19, 3, 9, 4, 16, 15, 16]),
            (json!(-7), [11, 5, 13, 2, 3, 18, 4, 12]),
            (json!(12_345_678_901_i64), [20, 11, 13, 12, 18, 4, 6, 11]),
        ] {
            let mut dice = Dice::of(&json!({"seed": seed}));
            let drawn: Vec<i64> = (0..8).map(|_| dice.throw("d20").unwrap().total()).collect();
            assert_eq!(drawn, faces, "seed {seed}");
        }
    }

    #[test]
    fn a_saved_stream_goes_on_where_it_stopped() {
        let mut dice = Dice::of(&json!({"seed": 4}));
        dice.throw("700d6").unwrap();
        let mut again = Dice::of(&json!({"seed": 4, "roller_state": dice.saved()}));
        assert_eq!(dice.throw("30d100"), again.throw("30d100"));
        assert_eq!(dice.saved(), again.saved());
    }

    #[test]
    fn formulas_keep_and_add_what_they_say() {
        let mut dice = Dice::of(&json!({"seed": 9}));
        let thrown = dice.throw("4d6-1 kh3").unwrap();
        assert_eq!((thrown.dice.len(), thrown.kept.len()), (4, 3));
        assert_eq!(thrown.total(), thrown.kept.iter().sum::<i64>() - 1);
        for bad in [
            "",
            "d",
            "0d6",
            "2d0",
            "2d6kh3",
            "4d6kh1kl1",
            "1d6+",
            "99999999d6",
        ] {
            assert!(dice.throw(bad).is_err(), "{bad}");
        }
    }
}
