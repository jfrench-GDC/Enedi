//! The homepage's playable opening, without the page: what the recorded run in
//! `site/minster-data.js` allows, what a press does, and the words for it.
//!
//! Every outcome was settled by the engine when the run was recorded. This code
//! picks a d20 face and replays what the engine found. Drawing is in `minster`.

use serde_json::Value;

/// Journal entries in the order the story opens them.
const ORDER: [&str; 5] = [
    "jamerson-letter",
    "skiffman-first",
    "skiffman-gone",
    "dock-barrel",
    "townsman-first",
];

/// "Into the fog" is the one beat the single wait carries Charles through.
pub const BEATS: [&str; 7] = [
    "The Slipway",
    "The warning",
    "Cast off",
    "Into the fog",
    "Out of the fog",
    "The fight",
    "Resolved",
];

/// The first of these on offer that spends a point is the featured row: what
/// moves the story on comes before the skiffman's knife.
const LEAD: [&str; 9] = [
    "study", "recall", "swing", "block", "dodge", "cover", "fist", "slash", "knife",
];

const WHO: &str = "You are Charles Mayhew, an investigative journalist summoned to Minster-on-Sea by a letter from Inspector Jamerson.";

type Points = [i64; 4];

#[derive(Clone, Debug)]
pub struct Choice {
    pub id: String,
    /// The face each outcome starts on, as "f1p7s10c18". Empty when nothing is rolled.
    pub spec: String,
    pub add: i64,
    pub against: i64,
    /// Outcome, the record it plays and the position it leads to.
    pub outs: Vec<(char, usize, usize)>,
    /// What the engine took here, when it differs from the verb's own price.
    price: Option<Points>,
}

/// The Townsman's staged blow.
#[derive(Clone, Debug, PartialEq)]
pub struct Blow {
    pub d20: i64,
    pub total: i64,
    pub armour: i64,
    pub hits: bool,
    pub row: usize,
    pub face: i64,
}

#[derive(Clone, Debug, Default)]
pub struct Node {
    /// What is left of the pool, and what it was when it was rolled.
    pub left: Points,
    pub rolled: Points,
    skiffman: bool,
    overboard: bool,
    pub foe: Option<i64>,
    pub blow: Option<Blow>,
    countered: bool,
    won: bool,
    pub choices: Vec<Choice>,
}

#[derive(Clone, Debug, Default)]
pub struct Omen {
    pub die: i64,
    pub tier: String,
    pub name: String,
    pub line: String,
}

#[derive(Clone, Debug, Default)]
pub struct Record {
    pub text: String,
    pub body: i64,
    face_points: i64,
    pub sanity: i64,
    pub foe: i64,
    pub journal: Vec<String>,
    pub clock: Vec<String>,
    pub waited: Vec<(i64, Vec<String>)>,
    pub omen: Option<Omen>,
}

#[derive(Clone, Debug, Default)]
pub struct Verb {
    pub title: String,
    engine: String,
    cost: Points,
    ability: String,
    versus: String,
}

#[derive(Clone, Debug)]
pub struct Attack {
    pub from: i64,
    pub to: i64,
    pub name: String,
    pub damage: String,
}

#[derive(Clone, Debug, Default)]
pub struct Foe {
    pub name: String,
    pub tier: String,
    pub hp: i64,
    pub armour: i64,
    pub hit: i64,
    pub resist: Vec<(String, i64)>,
    pub die: String,
    pub attacks: Vec<Attack>,
    pub journal: String,
}

#[derive(Clone, Debug, Default)]
struct Phase {
    name: String,
    blocked: Vec<String>,
}

/// The recorded run.
pub struct Run {
    pub body: i64,
    pub sanity: i64,
    pub foe: Foe,
    pub pool: Vec<String>,
    pub dice_count: i64,
    dice_sides: i64,
    proficiency: Vec<i64>,
    pub objective: String,
    death_line: String,
    death_lost: bool,
    free: Phase,
    stand: Phase,
    brace: Phase,
    lock: Value,
    locked: String,
    spent: String,
    knife_needs: String,
    knife_opens: Vec<String>,
    verbs: Vec<(String, Verb)>,
    nodes: Vec<Node>,
    records: Vec<Record>,
    journal: Value,
    place: String,
}

/// What the middle of the page is showing.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    Place,
    Recap,
    Ask,
    Result,
    Found,
    Turn,
    Brace,
}

impl Mode {
    pub fn name(self) -> &'static str {
        match self {
            Mode::Place => "place",
            Mode::Recap => "recap",
            Mode::Ask => "ask",
            Mode::Result => "result",
            Mode::Found => "found",
            Mode::Turn => "turn",
            Mode::Brace => "brace",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ending {
    Won,
    Dead,
}

impl Ending {
    pub fn name(self) -> &'static str {
        match self {
            Ending::Won => "won",
            Ending::Dead => "dead",
        }
    }
}

/// The last press, with everything the page says about it.
#[derive(Clone, Debug)]
pub struct Last {
    /// Tells one turn from the next, also when both did the same thing.
    pub turn: u32,
    pub choice: Choice,
    pub code: char,
    pub face: i64,
    pub record: Record,
    pub foe_left: i64,
    /// Journal entries this press opened.
    pub fresh: Vec<String>,
    /// The row of the Townsman's table that landed or missed.
    pub attack: Option<usize>,
    /// The blow Charles took as it stood.
    pub taken: Option<Blow>,
    logged: usize,
}

#[derive(Clone, Debug)]
struct State {
    at: usize,
    round: i64,
    body: i64,
    face_points: i64,
    sanity: i64,
    journal: Vec<String>,
    log: Vec<(String, String)>,
    last: Option<Last>,
    studied: &'static str,
    knife: bool,
    ended: Option<Ending>,
    closed: bool,
    view: Mode,
}

/// One visitor's game.
#[derive(Clone, Debug)]
pub struct Game {
    now: State,
    letter: bool,
    asked: bool,
    before: Vec<State>,
    turns: u32,
}

/// A button Charles can press.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub press: Press,
    pub text: String,
    pub class: &'static str,
    pub icon: Option<&'static str>,
    pub note: String,
    pub cost: Points,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Press {
    Verb(String),
    Go(Mode),
    Close,
}

/// The four stages of the engine section.
pub struct Stages {
    pub spoken: String,
    pub resolved: String,
    pub verdict: String,
    pub performed: String,
    pub recorded: String,
}

// ---- words ---------------------------------------------------------------------------

/// The scenario data uses straight apostrophes; the page sets curly ones.
pub fn curly(text: &str) -> String {
    let word = |c: Option<&char>| c.is_some_and(|c| c.is_ascii_alphanumeric() || *c == '_');
    let chars: Vec<char> = text.chars().collect();
    chars
        .iter()
        .enumerate()
        .map(|(i, c)| {
            if *c == '\'' && i > 0 && word(chars.get(i - 1)) && word(chars.get(i + 1)) {
                '’'
            } else {
                *c
            }
        })
        .collect()
}

/// `curly`, with every run of spaces and line ends as one space.
pub fn clip(text: &str) -> String {
    curly(text).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Speech between straight quotes, set with curly ones.
pub fn quoted(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some((before, tail)) = rest.split_once('"') {
        let Some((inside, after)) = tail.split_once('"') else {
            break;
        };
        out.push_str(&format!("{before}“{inside}”"));
        rest = after;
    }
    out + rest
}

/// The letter's lines run on within a paragraph.
pub fn unwrap_lines(text: &str) -> String {
    let chars: Vec<char> = text.chars().collect();
    let solid = |c: Option<&char>| c.is_some_and(|c| !c.is_whitespace());
    chars
        .iter()
        .enumerate()
        .map(|(i, c)| {
            if *c == '\n' && i > 0 && solid(chars.get(i - 1)) && solid(chars.get(i + 1)) {
                ' '
            } else {
                *c
            }
        })
        .collect()
}

pub fn signed(n: i64) -> String {
    if n < 0 {
        format!("−{}", -n)
    } else {
        format!("+{n}")
    }
}

pub fn count_word(n: i64) -> &'static str {
    ["no", "one", "two", "three", "four", "five", "six"]
        .get(n as usize)
        .copied()
        .unwrap_or("many")
}

fn capital(text: &str) -> String {
    let mut chars = text.chars();
    chars
        .next()
        .map(|first| first.to_uppercase().chain(chars).collect())
        .unwrap_or_default()
}

fn plural(n: i64, one: &str, many: &str) -> String {
    format!("{n} {}", if n == 1 { one } else { many })
}

pub fn entry_count(n: usize) -> String {
    plural(n as i64, "entry", "entries")
}

fn span(from: i64, to: i64) -> String {
    if from == to {
        from.to_string()
    } else {
        format!("{from}–{to}")
    }
}

pub fn outcome(code: char) -> &'static str {
    match code {
        'f' => "Failure",
        'p' => "Partial success",
        's' => "Success",
        'c' => "Critical success",
        'h' => "Hit",
        'm' => "Miss",
        _ => "Done",
    }
}

/// "End round" and "Wait a while" both roll the round over; the wait does it once for each empty round.
fn rolls_round(id: &str) -> bool {
    matches!(id, "end" | "wait")
}
/// Reading and asking cost nothing and move no clock.
fn is_free(id: &str) -> bool {
    matches!(id, "letter" | "ask")
}
fn is_counter(id: &str) -> bool {
    matches!(id, "block" | "dodge" | "cover")
}
fn is_knife_route(id: &str) -> bool {
    matches!(id, "knife" | "force")
}
/// The checks away from the fight get a roll beat and a discovery beat.
fn is_investigation(id: &str) -> bool {
    id == "study" || is_knife_route(id)
}
/// A held counter leaves the blow staged; a failed one lands it in the same step.
fn lands(id: &str, code: char) -> bool {
    id == "blow" || (is_counter(id) && code == 'f')
}
fn neutral(id: &str) -> bool {
    rolls_round(id) || id == "blow"
}

/// What a check turned up, as the discovery beat names it.
fn found(id: &str, code: char) -> &'static str {
    match (id, code) {
        ("study", 's' | 'c') => "The Red-Marked Barrel",
        ("study", 'p') => "An impression in the wax",
        ("study", _) => "A smear of red",
        ("knife", 's' | 'c') => "The skiffman’s knife",
        ("knife", 'p') => "He hesitates",
        ("knife", _) => "He keeps his blade",
        ("force", 's' | 'c') => "The knife, taken",
        ("force", _) => "His grip holds",
        _ => outcome(code),
    }
}

// ---- the engine's bands --------------------------------------------------------------

/// Each outcome and the first and last face that gives it.
pub fn bands(spec: &str) -> Vec<(char, i64, i64)> {
    let mut starts: Vec<(char, i64)> = Vec::new();
    for c in spec.chars() {
        if let Some(digit) = c.to_digit(10) {
            if let Some(last) = starts.last_mut() {
                last.1 = last.1 * 10 + i64::from(digit);
            }
        } else {
            starts.push((c, 0));
        }
    }
    (0..starts.len())
        .map(|i| {
            let to = starts.get(i + 1).map_or(20, |next| next.1 - 1);
            (starts[i].0, starts[i].1, to)
        })
        .collect()
}

fn code_of(spec: &str, face: i64) -> char {
    bands(spec)
        .into_iter()
        .rfind(|(_, from, _)| *from <= face)
        .map_or('d', |(code, _, _)| code)
}

/// A face for this choice from `roll` (0 to 1), or 0 when nothing is rolled. With
/// `wanted`, a face that gives that outcome.
pub fn roll_face(choice: &Choice, wanted: Option<char>, roll: f64) -> i64 {
    if choice.spec.is_empty() {
        return 0;
    }
    let (from, to) = wanted
        .and_then(|code| bands(&choice.spec).into_iter().find(|band| band.0 == code))
        .map_or((1, 20), |(_, from, to)| (from, to));
    from + (roll * (to - from + 1) as f64).floor() as i64
}

// ---- reading the recorded run --------------------------------------------------------

fn text(value: &Value, key: &str) -> String {
    value[key].as_str().unwrap_or_default().to_string()
}
fn number(value: &Value, key: &str) -> i64 {
    value[key].as_i64().unwrap_or(0)
}
fn flag(value: &Value, key: &str) -> bool {
    number(value, key) != 0
}
fn list(value: &Value) -> &[Value] {
    value.as_array().map_or(&[], Vec::as_slice)
}
fn strings(value: &Value) -> Vec<String> {
    list(value)
        .iter()
        .filter_map(|row| row.as_str().map(str::to_string))
        .collect()
}
fn points(value: &Value) -> Option<Points> {
    let row = value.as_array()?;
    Some(std::array::from_fn(|i| {
        row.get(i).and_then(Value::as_i64).unwrap_or(0)
    }))
}
fn at(value: &Value, index: usize) -> i64 {
    value[index].as_i64().unwrap_or(0)
}

fn read_choice(row: &Value) -> Choice {
    let word = |value: &Value| value.as_str().unwrap_or_default().to_string();
    Choice {
        id: word(&row[0]),
        spec: word(&row[1]),
        add: at(row, 2),
        against: at(row, 3),
        outs: list(&row[4])
            .iter()
            .filter_map(|out| {
                let code = out[0].as_str()?.chars().next()?;
                Some((code, at(out, 1) as usize, at(out, 2) as usize))
            })
            .collect(),
        price: points(&row[5]),
    }
}

fn read_node(row: &Value) -> Node {
    let blow = &row["s"];
    Node {
        left: points(&row["p"]).unwrap_or_default(),
        rolled: points(&row["o"]).unwrap_or_default(),
        skiffman: flag(row, "c"),
        overboard: flag(row, "v"),
        foe: row["f"].as_i64(),
        blow: blow.is_array().then(|| Blow {
            d20: at(blow, 0),
            total: at(blow, 1),
            armour: at(blow, 2),
            hits: at(blow, 3) != 0,
            row: at(blow, 4) as usize,
            face: at(blow, 5),
        }),
        countered: flag(row, "x"),
        won: row["e"] == "won",
        choices: list(&row["a"]).iter().map(read_choice).collect(),
    }
}

fn read_record(row: &Value) -> Record {
    let omen = &row["om"];
    Record {
        text: text(row, "x"),
        body: number(row, "h"),
        face_points: number(row, "p"),
        sanity: number(row, "s"),
        foe: number(row, "f"),
        journal: strings(&row["j"]),
        clock: strings(&row["cl"]),
        waited: list(&row["w"])
            .iter()
            .map(|round| (at(round, 0), strings(&round[1])))
            .collect(),
        omen: omen.is_object().then(|| Omen {
            die: number(omen, "d"),
            tier: text(omen, "t"),
            name: text(omen, "n"),
            line: text(omen, "l"),
        }),
    }
}

impl Run {
    /// Read the page's `minster` data. `None` when it holds no run.
    pub fn read(data: &Value) -> Option<Run> {
        let run = data.get("run")?;
        let lock = &run["lock"];
        let phase = |name: &str| Phase {
            name: text(&lock[name], "phase"),
            blocked: strings(&lock[name]["blocked"]),
        };
        let foe = &run["foe"];
        let pool = strings(&run["pool"]);
        let nodes: Vec<Node> = list(&run["n"]).iter().map(read_node).collect();
        if nodes.is_empty() {
            return None;
        }
        Some(Run {
            body: number(run, "hp"),
            sanity: number(run, "san"),
            foe: Foe {
                name: text(foe, "name"),
                tier: text(foe, "tier"),
                hp: number(foe, "hp"),
                armour: number(foe, "ac"),
                hit: number(foe, "hit"),
                resist: foe["resist"]
                    .as_object()
                    .into_iter()
                    .flatten()
                    .map(|(kind, amount)| (capital(kind), amount.as_i64().unwrap_or(0)))
                    .collect(),
                die: text(foe, "die"),
                attacks: list(&foe["attacks"])
                    .iter()
                    .map(|attack| Attack {
                        from: at(&attack["range"], 0),
                        to: at(&attack["range"], 1),
                        name: text(attack, "name"),
                        damage: text(attack, "damage"),
                    })
                    .collect(),
                journal: text(foe, "journal"),
            },
            proficiency: pool.iter().map(|name| number(&run["prof"], name)).collect(),
            pool,
            dice_count: number(&run["four"], "count"),
            dice_sides: number(&run["four"], "sides"),
            objective: curly(&text(&run["objective"], "line")),
            death_line: curly(&text(&run["death"], "line")),
            death_lost: run["death"]["status"] == "lost",
            free: phase("free"),
            stand: phase("stand"),
            brace: phase("brace"),
            locked: text(&lock["stand"], "reason"),
            spent: text(lock, "spent"),
            lock: lock.clone(),
            knife_needs: text(&run["knife"], "needs"),
            knife_opens: strings(&run["knife"]["opts"]),
            verbs: run["opt"]
                .as_object()?
                .iter()
                .map(|(id, verb)| {
                    let verb = Verb {
                        title: curly(&text(verb, "t")),
                        engine: text(verb, "v"),
                        cost: points(&verb["c"]).unwrap_or_default(),
                        ability: text(verb, "ab"),
                        versus: text(verb, "vs"),
                    };
                    (id.clone(), verb)
                })
                .collect(),
            nodes,
            records: list(&run["rec"]).iter().map(read_record).collect(),
            journal: data["journal"].clone(),
            place: text(&data["places"]["the-dock"], "name"),
        })
    }

    fn verb(&self, id: &str) -> Option<&Verb> {
        self.verbs
            .iter()
            .find(|(name, _)| name == id)
            .map(|(_, verb)| verb)
    }

    pub fn title(&self, id: &str) -> String {
        self.verb(id)
            .map_or(String::new(), |verb| verb.title.clone())
    }

    pub fn entry(&self, id: &str) -> (String, String) {
        let entry = &self.journal[id];
        (curly(&text(entry, "title")), curly(&text(entry, "text")))
    }

    fn price(&self, choice: &Choice) -> Points {
        choice
            .price
            .or_else(|| self.verb(&choice.id).map(|verb| verb.cost))
            .unwrap_or_default()
    }

    /// "1 Brawn and 2 Vision".
    pub fn names(&self, counts: &Points) -> String {
        counts
            .iter()
            .zip(&self.pool)
            .filter(|(n, _)| **n != 0)
            .map(|(n, name)| format!("{n} {name}"))
            .collect::<Vec<_>>()
            .join(" and ")
    }

    /// What the engine compares a roll with, as the page words it.
    fn versus(&self, id: &str) -> &'static str {
        match self.verb(id).map(|verb| verb.versus.as_str()) {
            Some("armour") => "Armour",
            Some("the blow") => "Enemy roll",
            _ => "Difficulty",
        }
    }
}

// ---- playing -------------------------------------------------------------------------

impl Game {
    pub fn new(run: &Run) -> Game {
        Game {
            now: State {
                at: 0,
                round: 1,
                body: run.body,
                face_points: 0,
                sanity: run.sanity,
                journal: Vec::new(),
                log: Vec::new(),
                last: None,
                studied: "",
                knife: false,
                ended: None,
                closed: false,
                view: Mode::Place,
            },
            letter: false,
            asked: false,
            before: Vec::new(),
            turns: 0,
        }
    }

    pub fn node<'a>(&self, run: &'a Run) -> &'a Node {
        &run.nodes[self.now.at]
    }
    pub fn last(&self) -> Option<&Last> {
        self.now.last.as_ref()
    }
    pub fn round(&self) -> i64 {
        self.now.round
    }
    pub fn body(&self) -> i64 {
        self.now.body.max(0)
    }
    pub fn sanity(&self) -> i64 {
        self.now.sanity
    }
    pub fn ended(&self) -> Option<Ending> {
        self.now.ended
    }
    pub fn closed(&self) -> bool {
        self.now.closed
    }
    pub fn read_letter(&self) -> bool {
        self.letter
    }
    pub fn asked(&self) -> bool {
        self.asked
    }

    fn has_read(&self, id: &str) -> bool {
        match id {
            "letter" => self.letter,
            "ask" => self.asked,
            _ => false,
        }
    }

    pub fn fighting(&self, run: &Run) -> bool {
        self.node(run).foe.is_some() && self.now.ended.is_none()
    }

    fn phase_key(&self, run: &Run) -> &'static str {
        if !self.fighting(run) {
            "free"
        } else if self.node(run).blow.is_some() {
            "brace"
        } else {
            "stand"
        }
    }

    fn phase<'a>(&self, run: &'a Run) -> &'a Phase {
        match self.phase_key(run) {
            "free" => &run.free,
            "brace" => &run.brace,
            _ => &run.stand,
        }
    }

    pub fn phase_name<'a>(&self, run: &'a Run) -> &'a str {
        &self.phase(run).name
    }
    /// The engine's own combat lock for this position, as it was recorded.
    pub fn lock<'a>(&self, run: &'a Run) -> &'a Value {
        &run.lock[self.phase_key(run)]
    }

    /// The engine's combat lock, the knife the skiffman has not brought up yet, and the position itself.
    pub fn allowed(&self, run: &Run, id: &str) -> bool {
        let engine = run.verb(id).map_or("", |verb| verb.engine.as_str());
        let blocked = self.phase(run).blocked.iter().any(|verb| verb == engine);
        let knife_shut = run.knife_opens.iter().any(|open| open == id)
            && !run.knife_needs.is_empty()
            && !self.has_read(&run.knife_needs);
        !blocked && !knife_shut && self.choice(run, id).is_some()
    }

    pub fn choice<'a>(&self, run: &'a Run, id: &str) -> Option<&'a Choice> {
        self.node(run).choices.iter().find(|choice| choice.id == id)
    }

    /// The choice, if Charles may make it now. The state decides, not the buttons.
    pub fn ready<'a>(&self, run: &'a Run, id: &str) -> Option<&'a Choice> {
        if self.now.ended.is_some() || is_free(id) || !self.allowed(run, id) {
            return None;
        }
        self.choice(run, id)
    }

    /// The position a throw that is not a check leads to.
    pub fn next_node<'a>(&self, run: &'a Run, choice: &Choice) -> Option<&'a Node> {
        run.nodes.get(choice.outs.first()?.2)
    }

    /// Read the letter, or question the skiffman.
    pub fn read(&mut self, run: &Run, id: &str) -> bool {
        if self.now.ended.is_some() || self.has_read(id) || !is_free(id) || !self.allowed(run, id) {
            return false;
        }
        let text = if id == "letter" {
            self.letter = true;
            "Charles reads Jamerson’s letter again."
        } else {
            self.asked = true;
            self.now.view = Mode::Ask;
            "Charles questions the skiffman."
        };
        let title = format!("Round {} · {}", self.now.round, run.title(id));
        self.now.log.push((title, text.into()));
        true
    }

    pub fn go(&mut self, view: Mode) -> bool {
        if self.now.ended.is_some() || !matches!(view, Mode::Place | Mode::Found) {
            return false;
        }
        self.now.view = view;
        true
    }

    /// Put the last result away and turn to the epilogue.
    pub fn close(&mut self) -> bool {
        if self.now.ended.is_none() || self.now.closed {
            return false;
        }
        self.now.closed = true;
        true
    }

    /// Settle a choice on the face it rolled (0 when nothing was rolled).
    pub fn finish(&mut self, run: &Run, choice: &Choice, face: i64) {
        let id = choice.id.as_str();
        let code = if choice.spec.is_empty() {
            choice.outs.first().map_or('d', |out| out.0)
        } else {
            code_of(&choice.spec, face)
        };
        let Some((_, record, to)) = choice.outs.iter().find(|out| out.0 == code) else {
            return;
        };
        let record = run.records.get(*record).cloned().unwrap_or_default();
        let staged = self.node(run).blow.clone();
        let have = self.entries(run);
        self.before.push(self.now.clone());
        self.turns += 1;

        let now = &mut self.now;
        now.body += record.body;
        now.face_points += record.face_points;
        now.sanity += record.sanity;
        for entry in &record.journal {
            if !now.journal.contains(entry) {
                now.journal.push(entry.clone());
            }
        }
        let good = matches!(code, 's' | 'c');
        if id == "study" {
            now.studied = match code {
                's' | 'c' => "seen",
                'p' => "partial",
                _ if now.studied.is_empty() => "tried",
                _ => now.studied,
            };
        }
        if is_knife_route(id) && good {
            now.knife = true;
        }
        now.at = *to;
        let from = now.round;
        now.round += match id {
            "wait" => record.waited.len() as i64,
            "end" => 1,
            _ => 0,
        };
        let next = &run.nodes[now.at];

        let title = match id {
            "end" => format!("Round {}", now.round),
            "wait" => format!("Rounds {}–{}", from + 1, now.round),
            _ => format!("Round {} · {}", now.round, run.title(id)),
        };
        let mut said = clip(if record.text.is_empty() {
            record.clock.first().map_or("", String::as_str)
        } else {
            &record.text
        });
        if let Some(omen) = &record.omen {
            said.push_str(&format!(" Omen: {}.", curly(&omen.name)));
        }
        if face > 0 {
            said = format!("{} (d20 {face}). {said}", outcome(code));
        }
        now.log.push((title, said.trim().to_string()));

        now.view = if is_investigation(id) {
            Mode::Result
        } else {
            Mode::Recap
        };
        now.last = Some(Last {
            turn: self.turns,
            choice: choice.clone(),
            code,
            face,
            foe_left: next.foe.unwrap_or(0),
            fresh: record
                .journal
                .iter()
                .filter(|entry| !have.contains(&entry.as_str()))
                .cloned()
                .collect(),
            attack: staged
                .as_ref()
                .filter(|_| lands(id, code))
                .map(|blow| blow.row),
            taken: staged.filter(|_| id == "blow"),
            record,
            logged: now.log.len() - 1,
        });
        if now.body <= 0 {
            now.ended = Some(Ending::Dead);
        } else if next.won {
            now.ended = Some(Ending::Won);
        }
    }

    /// Take the last roll back, to see another of its outcomes. The choice to roll again.
    pub fn undo(&mut self, code: char) -> Option<String> {
        let last = self.now.last.as_ref()?;
        if last.code == code {
            return None;
        }
        let id = last.choice.id.clone();
        self.now = self.before.pop()?;
        Some(id)
    }

    // ---- what the page says ----------------------------------------------------------

    pub fn mode(&self, run: &Run) -> Mode {
        let now = &self.now;
        if now.ended.is_some() {
            return Mode::Recap;
        }
        if now.last.is_some() && matches!(now.view, Mode::Result | Mode::Found) {
            return now.view;
        }
        if now.view == Mode::Ask {
            return Mode::Ask;
        }
        if self.fighting(run) {
            let open = now
                .last
                .as_ref()
                .is_none_or(|last| rolls_round(&last.choice.id));
            return match (open, &self.node(run).blow) {
                (true, Some(_)) => Mode::Brace,
                (true, None) => Mode::Turn,
                _ => Mode::Recap,
            };
        }
        if now.view == Mode::Recap && now.last.is_some() {
            Mode::Recap
        } else {
            Mode::Place
        }
    }

    pub fn beat(&self, run: &Run) -> usize {
        let node = self.node(run);
        if self.now.ended.is_some() {
            6
        } else if node.foe.is_some() {
            if node.blow.is_some() || self.now.round >= 6 {
                5
            } else {
                4
            }
        } else {
            self.now.round.clamp(1, 4) as usize - 1
        }
    }

    /// What Charles is doing right now, from the dock's own clock.
    pub fn task(&self, run: &Run) -> String {
        let node = self.node(run);
        if self.now.ended.is_some() {
            String::new()
        } else if node.foe.is_some() {
            format!("Fight off the {}.", run.foe.name)
        } else if node.skiffman {
            "Investigate the Slipway before the skiffman leaves.".into()
        } else {
            "Investigate the deserted Slipway.".into()
        }
    }

    pub fn kicker(&self, run: &Run) -> String {
        let round = self.now.round;
        if !self.fighting(run) {
            format!("Round {round}")
        } else if self.node(run).blow.is_some() {
            format!("Round {round} · Reaction")
        } else {
            format!("Round {round} · Your turn")
        }
    }

    /// Where things stand.
    fn describe(&self, run: &Run) -> &'static str {
        let node = self.node(run);
        let looked = matches!(self.now.studied, "seen" | "partial");
        match self.now.ended {
            Some(Ending::Won) => "The Red Townsman is down and the fog is thinning.",
            Some(Ending::Dead) => "Charles has fallen on the Slipway.",
            None if node.blow.is_some() => {
                "The Red Townsman has the swing. Charles can still answer it."
            }
            None if node.foe.is_some() => "The Red Townsman stands on the Slipway.",
            None if node.skiffman && looked => "The skiffman waits at the tiller.",
            None if node.skiffman => {
                "The skiffman waits at the tiller. A lantern burns on a wax-sealed barrel."
            }
            None if node.overboard => {
                "The skiffman has gone over the side. The empty skiff knocks against the pilings."
            }
            None => "The skiffman has gone.",
        }
    }

    /// The first scene carries who Charles is, for a visitor who goes straight to the demo.
    fn scene(&self, run: &Run) -> String {
        let opening = self.now.round == 1
            && self.now.last.is_none()
            && !self.letter
            && !self.asked
            && self.node(run).skiffman;
        let here = self.describe(run);
        if opening {
            format!("{WHO} {here}")
        } else {
            here.into()
        }
    }

    /// The heading and the line under it; `None` for one that is not shown. The skiffman's own words are the page's.
    pub fn story(&self, run: &Run, skiffman: &str) -> (Option<String>, Option<String>) {
        let blow = self.node(run).blow.as_ref();
        let mode = self.mode(run);
        let Some(last) = self.last() else {
            return match mode {
                Mode::Ask => (Some("The Skiffman".into()), Some(skiffman.into())),
                Mode::Turn => (None, None),
                _ => (Some(run.place.clone()), Some(self.scene(run))),
            };
        };
        let id = last.choice.id.as_str();
        match mode {
            Mode::Place => (Some(run.place.clone()), Some(self.scene(run))),
            Mode::Ask => (Some("The Skiffman".into()), Some(skiffman.into())),
            Mode::Result => (Some(run.title(id)), None),
            Mode::Turn => (None, None),
            Mode::Brace => (Some(blow_line(blow.is_some_and(|b| b.hits)).into()), None),
            Mode::Found | Mode::Recap => {
                let heading = if mode == Mode::Found {
                    // An entry the check opened names the discovery; a talk is named for what it won.
                    match last.record.journal.first() {
                        Some(entry) if !is_knife_route(id) => run.entry(entry).0,
                        _ => found(id, last.code).into(),
                    }
                } else if id == "end" {
                    BEATS[self.beat(run)].into()
                } else if lands(id, last.code) {
                    if last.record.body != 0 {
                        "The blow lands".into()
                    } else {
                        "The blow misses".into()
                    }
                } else {
                    run.title(id)
                };
                let text = if !last.record.text.is_empty() {
                    Some(curly(&last.record.text))
                } else if id == "end" && !last.record.clock.is_empty() {
                    // The place's own lines already say what changed.
                    None
                } else {
                    Some(self.describe(run).into())
                };
                (Some(heading), text)
            }
        }
    }

    /// The place's own lines for the round that began.
    pub fn clock_line(&self, run: &Run) -> String {
        let Some(last) = self.last() else {
            return String::new();
        };
        let shown = match self.mode(run) {
            Mode::Turn | Mode::Brace => last.choice.id == "end",
            Mode::Found | Mode::Recap => true,
            _ => false,
        };
        if !shown {
            return String::new();
        }
        last.record
            .clock
            .iter()
            .map(|line| clip(line))
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// The wait, told round by round.
    pub fn waited(&self, run: &Run) -> Option<(String, Vec<(i64, String)>)> {
        let last = self.last()?;
        if self.mode(run) != Mode::Turn || last.choice.id != "wait" {
            return None;
        }
        let steps: Vec<(i64, String)> = last
            .record
            .waited
            .iter()
            .map(|(round, lines)| {
                let lines: Vec<String> = lines.iter().map(|line| clip(line)).collect();
                (*round, lines.join(" "))
            })
            .collect();
        (!steps.is_empty()).then(|| (curly(&last.record.text), steps))
    }

    /// What the last press spent and cost.
    pub fn facts(&self, run: &Run) -> Vec<String> {
        let Some(last) = self.told(run) else {
            return Vec::new();
        };
        let (record, mut facts) = (&last.record, Vec::new());
        let paid = run.price(&last.choice);
        if paid.iter().any(|n| *n != 0) {
            facts.push(format!("Spent {}.", run.names(&paid)));
        }
        if record.sanity != 0 {
            facts.push(format!(
                "Sanity {}: {} of {} left.",
                signed(record.sanity),
                self.now.sanity,
                run.sanity
            ));
        }
        if record.body != 0 {
            facts.push(format!(
                "Body −{}: {} of {} left.",
                -record.body,
                self.body(),
                run.body
            ));
        }
        if record.foe != 0 {
            facts.push(format!(
                "Red Townsman −{}: {} of {} left.",
                -record.foe, last.foe_left, run.foe.hp
            ));
        }
        facts
    }

    /// The last press, when the story is about what it did.
    fn told(&self, run: &Run) -> Option<&Last> {
        self.last()
            .filter(|_| matches!(self.mode(run), Mode::Found | Mode::Recap))
    }

    /// The Red Die: every loss of Body or Sanity rolls it.
    pub fn omen(&self, run: &Run) -> Option<&Omen> {
        self.told(run)?.record.omen.as_ref()
    }

    /// Titles of the journal entries this beat opened.
    pub fn journal_note(&self, run: &Run) -> String {
        let ids: Vec<&str> = if self.mode(run) == Mode::Ask {
            vec!["skiffman-first"]
        } else {
            self.told(run)
                .map(|last| last.fresh.iter().map(String::as_str).collect())
                .unwrap_or_default()
        };
        ids.iter()
            .map(|id| run.entry(id).0)
            .collect::<Vec<_>>()
            .join(" · ")
    }

    /// After a reaction the blow is still staged: where it stands.
    pub fn staged_line(&self, run: &Run) -> Option<String> {
        let blow = self.node(run).blow.as_ref()?;
        if self.now.ended.is_some() || self.mode(run) != Mode::Recap {
            return None;
        }
        Some(format!(
            "His d20 is {} against Charles’s armour {}. {}",
            blow.d20,
            blow.armour,
            blow_line(blow.hits)
        ))
    }

    /// Charles's own roll: the sum and what it was read against.
    pub fn my_roll(&self, run: &Run) -> Option<(i64, String, String)> {
        let last = self.last().filter(|last| last.face > 0)?;
        if !matches!(self.mode(run), Mode::Result | Mode::Recap) {
            return None;
        }
        Some((
            last.face,
            sum(last),
            format!(
                "{} {} · {}",
                run.versus(&last.choice.id),
                last.choice.against,
                outcome(last.code)
            ),
        ))
    }

    /// The Townsman's roll, while his blow hangs.
    pub fn his_roll(&self, run: &Run) -> Option<(i64, String, String)> {
        let blow = self.node(run).blow.as_ref()?;
        if self.mode(run) != Mode::Brace {
            return None;
        }
        let attack = run.foe.attacks.get(blow.row)?;
        Some((
            blow.d20,
            format!("Enemy roll {}  vs  Armour {}", blow.total, blow.armour),
            format!(
                "The {} rolled {}: {}, {}",
                run.foe.die, blow.face, attack.name, attack.damage
            ),
        ))
    }

    /// Which of the six pictures is on show, or "card" for the Townsman's card.
    pub fn stage(&self, run: &Run) -> &'static str {
        if self.fighting(run) {
            return "card";
        }
        let mode = self.mode(run);
        match (self.now.ended, mode, self.last()) {
            (Some(Ending::Won), ..) => "empty",
            (Some(Ending::Dead), ..) => "townsman",
            (_, Mode::Ask, _) => "skiffman",
            (_, Mode::Result | Mode::Found, Some(last)) if is_knife_route(&last.choice.id) => {
                "skiffman"
            }
            (_, Mode::Found, _) if self.now.studied == "seen" => "seal",
            (_, Mode::Result | Mode::Found, _) => "barrel",
            _ => "slipway",
        }
    }

    /// The row of the Townsman's table that his blow used, while it is told.
    pub fn picked_attack(&self, run: &Run) -> Option<usize> {
        self.last()
            .filter(|_| self.mode(run) == Mode::Recap)
            .and_then(|last| last.attack)
    }

    /// The check a row will make, before anything is committed.
    fn check_line(&self, run: &Run, choice: &Choice) -> String {
        let id = choice.id.as_str();
        if choice.spec.is_empty() {
            return match id {
                "recall" | "slash" => "No roll.".into(),
                "ready" => "No roll. No cost. Ready from the next round.".into(),
                "blow" => "The swing resolves as it stands.".into(),
                "end" => format!(
                    "Roll {} new dice. {}",
                    count_word(run.dice_count),
                    if self.fighting(run) {
                        "The Townsman may act."
                    } else {
                        "Time passes."
                    }
                ),
                "wait" => {
                    let record = choice.outs.first().and_then(|out| run.records.get(out.1));
                    format!(
                        "{} Unspent dice are lost.",
                        record.map_or("", |record| record.text.as_str())
                    )
                }
                _ => String::new(),
            };
        }
        let add = if choice.add == 0 {
            String::new()
        } else {
            let ability = run.verb(id).map_or("", |verb| verb.ability.as_str());
            format!(" {} {ability}", signed(choice.add))
                .trim_end()
                .to_string()
        };
        format!("d20{add} vs {} {}", run.versus(id), choice.against)
    }

    fn verb_row(&self, run: &Run, choice: &Choice, featured: bool, label: Option<&str>) -> Row {
        let id = choice.id.as_str();
        let text = match (label, id) {
            (Some(label), _) => label.into(),
            (_, "end") => "End round →".into(),
            (_, "wait") => "Wait a while →".into(),
            _ => run.title(id),
        };
        Row {
            press: Press::Verb(id.into()),
            text,
            class: match (featured, is_free(id)) {
                (true, true) => "act feature go",
                (true, false) => "act feature",
                (false, true) => "act go",
                (false, false) => "act",
            },
            icon: match id {
                _ if featured => None,
                "letter" => Some("letter.webp"),
                "ask" | "knife" => Some("speech.webp"),
                _ => None,
            },
            note: self.check_line(run, choice),
            cost: run.price(choice),
        }
    }

    /// What Charles can do now, in the order the page offers it.
    pub fn rows(&self, run: &Run) -> Vec<Row> {
        let onward = |press, text: &str, class| Row {
            press,
            text: text.into(),
            class,
            icon: None,
            note: String::new(),
            cost: [0; 4],
        };
        let node = self.node(run);
        if let Some(ending) = self.now.ended {
            // One way on, to the epilogue.
            if self.now.closed {
                return Vec::new();
            }
            let text = match ending {
                Ending::Won => "The fog clears",
                Ending::Dead => "The lamp goes out",
            };
            return vec![onward(Press::Close, text, "act feature onward")];
        }
        match self.mode(run) {
            Mode::Result => vec![onward(
                Press::Go(Mode::Found),
                "See what Charles finds",
                "act feature onward",
            )],
            Mode::Ask => {
                // The talk's own ways on: what he is guarding, or his knife.
                let mut rows: Vec<Row> = [
                    ("study", "Examine the barrel"),
                    ("knife", "Ask for his knife"),
                    ("force", "Force it from him"),
                ]
                .into_iter()
                .filter(|(id, _)| self.allowed(run, id))
                .filter_map(|(id, label)| Some((self.choice(run, id)?, label)))
                .enumerate()
                .map(|(i, (choice, label))| self.verb_row(run, choice, i == 0, Some(label)))
                .collect();
                let class = if rows.is_empty() {
                    "act back go feature onward"
                } else {
                    "act back go onward"
                };
                rows.push(onward(Press::Go(Mode::Place), "Back to the Slipway", class));
                rows
            }
            _ => {
                let mut mine: Vec<&Choice> = node
                    .choices
                    .iter()
                    .filter(|choice| self.allowed(run, &choice.id) && !self.has_read(&choice.id))
                    .collect();
                let rank = |choice: &Choice| {
                    LEAD.iter()
                        .position(|id| *id == choice.id)
                        .unwrap_or(LEAD.len())
                };
                let find = |test: &dyn Fn(&Choice) -> bool| mine.iter().find(|c| test(c)).copied();
                // One featured bar: the first thing that spends a point or rolls; else the way on.
                let lead = mine
                    .iter()
                    .filter(|c| !neutral(&c.id) && run.price(c).iter().any(|n| *n != 0))
                    .min_by_key(|c| rank(c))
                    .copied()
                    .or_else(|| find(&|c| !neutral(&c.id) && !c.spec.is_empty()))
                    .or_else(|| find(&|c| !is_free(&c.id) && !neutral(&c.id)))
                    .or_else(|| find(&|c| neutral(&c.id)))
                    .map(|choice| choice.id.clone());
                let featured = |choice: &Choice| lead.as_deref() == Some(choice.id.as_str());
                mine.sort_by_key(|choice| (!featured(choice), neutral(&choice.id)));
                mine.into_iter()
                    .map(|choice| self.verb_row(run, choice, featured(choice), None))
                    .collect()
            }
        }
    }

    /// Why the engine shuts some things out now. The group's tooltip and description.
    pub fn shut_out(&self, run: &Run) -> String {
        if !self.fighting(run) {
            return String::new();
        }
        let node = self.node(run);
        let mut why = Vec::new();
        if !self.phase(run).blocked.is_empty() {
            why.push(run.locked.as_str());
        }
        if node.blow.is_some() && node.countered {
            why.push(run.spent.as_str());
        }
        why.join(" ")
    }

    /// How each check on show is decided.
    pub fn thresholds(&self, run: &Run) -> String {
        let shown = self.shown_check(run);
        let table: Vec<&Choice> = match shown {
            Some(last) => vec![&last.choice],
            None => self
                .node(run)
                .choices
                .iter()
                .filter(|c| !c.spec.is_empty() && self.allowed(run, &c.id))
                .collect(),
        };
        let mut parts: Vec<String> = table
            .iter()
            .map(|choice| {
                let line = explain(run, choice);
                if shown.is_some() {
                    line
                } else {
                    format!("{}. {line}", run.title(&choice.id))
                }
            })
            .collect();
        let reads = |kind: &str| table.iter().any(|c| run.versus(&c.id) == kind);
        if reads("Armour") && reads("Difficulty") {
            parts.push(format!(
                "A weapon or a found object is a check against a Difficulty. A bare fist is an attack roll against the {}’s Armour ({}).",
                run.foe.name, run.foe.armour
            ));
        }
        parts.join("\n\n")
    }

    fn shown_check(&self, run: &Run) -> Option<&Last> {
        self.last().filter(|last| {
            !last.choice.spec.is_empty()
                && matches!(self.mode(run), Mode::Result | Mode::Found | Mode::Recap)
        })
    }

    /// The other outcomes the last check could have had, and whether each is the one it had.
    pub fn other_outcomes(&self, run: &Run) -> Vec<(char, bool)> {
        let Some(last) = self.shown_check(run) else {
            return Vec::new();
        };
        if last.choice.outs.len() < 2 {
            return Vec::new();
        }
        last.choice
            .outs
            .iter()
            .map(|out| (out.0, out.0 == last.code))
            .filter(|(code, now)| *code != 'c' || *now)
            .collect()
    }

    /// Every beat but the one on show.
    pub fn earlier(&self) -> Vec<&(String, String)> {
        let shown = self.last().map(|last| last.logged);
        self.now
            .log
            .iter()
            .enumerate()
            .filter(|(i, _)| Some(*i) != shown)
            .map(|(_, beat)| beat)
            .collect()
    }

    /// The journal as it stands, in the story's order.
    pub fn entries(&self, run: &Run) -> Vec<&'static str> {
        ORDER
            .into_iter()
            .filter(|id| {
                self.now.journal.iter().any(|have| have == id)
                    || (*id == "jamerson-letter" && self.letter)
                    || (*id == "skiffman-first" && self.asked)
                    || (*id == "skiffman-gone" && self.asked && !self.node(run).skiffman)
            })
            .collect()
    }

    pub fn carrying(&self) -> &'static str {
        if self.now.knife {
            "Carrying: Jamerson’s Letter, Fisher’s Knife"
        } else {
            "Carrying: Jamerson’s Letter"
        }
    }

    pub fn clue(&self) -> &'static str {
        match self.now.studied {
            "seen" => "A crimson sigil is pressed into the wax.",
            "partial" => "A strange impression marks the wax.",
            _ => "The lid is sealed with wax.",
        }
    }

    /// The visitor's own last turn, for the engine section.
    pub fn stages(&self, run: &Run) -> Option<Stages> {
        let last = self.last()?;
        let (id, record) = (last.choice.id.as_str(), &last.record);
        let verb = run.title(id);
        let mut letters = verb.chars();
        let first = letters.next().map(|c| c.to_ascii_lowercase());
        let (resolved, verdict) = if last.face > 0 {
            (
                format!(
                    "{}, against {} {}. ",
                    sum(last),
                    run.versus(id),
                    last.choice.against
                ),
                format!("{}.", outcome(last.code)),
            )
        } else if let Some(blow) = &last.taken {
            (
                format!(
                    "Enemy roll {}, against Armour {}. ",
                    blow.total, blow.armour
                ),
                if blow.hits { "Hit." } else { "Miss." }.into(),
            )
        } else if rolls_round(id) {
            (
                format!("No d20. {} new dice. ", capital(count_word(run.dice_count))),
                "Unspent dice are lost.".into(),
            )
        } else {
            ("No roll. ".into(), "Resolved by what was spent.".into())
        };
        let performed = if !record.text.is_empty() {
            curly(&record.text)
        } else {
            record
                .clock
                .first()
                .map_or("The scene moves on.".into(), |line| clip(line))
        };
        let mut changes = Vec::new();
        let paid = run.price(&last.choice);
        if paid.iter().any(|n| *n != 0) {
            changes.push(format!("{} spent.", run.names(&paid)));
        }
        if record.sanity != 0 {
            changes.push(format!("Sanity {}.", signed(record.sanity)));
        }
        if record.body != 0 {
            changes.push(format!("Body −{}.", -record.body));
        }
        if record.foe != 0 {
            changes.push(format!("Red Townsman −{}.", -record.foe));
        }
        if let Some(omen) = &record.omen {
            let tier = if omen.tier.is_empty() {
                String::new()
            } else {
                format!(" ({})", omen.tier)
            };
            changes.push(format!("Omen: {}{tier}.", curly(&omen.name)));
        }
        for entry in &last.fresh {
            changes.push(format!("Journal: {}.", run.entry(entry).0));
        }
        if rolls_round(id) {
            changes.push(format!("Round {}.", self.now.round));
        }
        Some(Stages {
            spoken: format!("“I {}{}.”", first.unwrap_or_default(), letters.as_str()),
            resolved,
            verdict,
            performed,
            recorded: if changes.is_empty() {
                "Nothing else changes in the record.".into()
            } else {
                changes.join(" ")
            },
        })
    }

    /// The epilogue's line: what thinned the fog, or how Charles died.
    pub fn end_line(&self, run: &Run) -> String {
        if self.now.ended == Some(Ending::Dead) {
            return match run.death_line.split_once(". ") {
                Some((first, _)) => format!("{first}."),
                None => run.death_line.clone(),
            };
        }
        let lines: Vec<String> = self
            .last()
            .map(|last| last.record.clock.iter().map(|line| clip(line)).collect())
            .unwrap_or_default();
        lines
            .iter()
            .find(|line| line.to_lowercase().contains("fog thins"))
            .or(lines.first())
            .cloned()
            .unwrap_or_default()
    }

    pub fn end_close(&self, run: &Run) -> &'static str {
        match self.now.ended {
            Some(Ending::Dead) if run.death_lost => "The campaign ends here.",
            Some(Ending::Dead) => "",
            _ => "Charles is still standing.",
        }
    }

    /// What a symbol of the pool is, and what it can be spent on now.
    pub fn symbol(&self, run: &Run, symbol: &str) -> (String, String) {
        let Some(at) = run.pool.iter().position(|name| name == symbol) else {
            return ("Blank".into(), "A face with no symbol, so there is nothing to spend from it this round. It is not a failure: it only means fewer options before you advance the round.".into());
        };
        let on: Vec<String> = self
            .node(run)
            .choices
            .iter()
            .filter(|choice| self.allowed(run, &choice.id) && run.price(choice)[at] != 0)
            .map(|choice| run.title(&choice.id))
            .collect();
        let faces = run.proficiency[at];
        let article = if symbol.starts_with(['A', 'E', 'I', 'O', 'U']) {
            "an"
        } else {
            "a"
        };
        let use_now = if on.is_empty() {
            "Nothing on offer needs it right now.".into()
        } else {
            format!("Spend one on: {}.", on.join("; "))
        };
        (
            symbol.into(),
            format!(
                "Charles’s dice show {symbol} on {}, so {article} {symbol} check adds +{faces} to the d20. {use_now}",
                plural(faces, "face", "faces")
            ),
        )
    }

    /// The round's pool, read out: what is left to spend and how many faces are blank.
    pub fn pool_label(&self, run: &Run) -> String {
        let left = run.names(&self.node(run).left);
        format!(
            "This round’s {} d{}: {} to spend, {} blank",
            count_word(run.dice_count),
            run.dice_sides,
            if left.is_empty() {
                "nothing left"
            } else {
                &left
            },
            self.blanks(run)
        )
    }

    pub fn blanks(&self, run: &Run) -> i64 {
        run.dice_count - self.node(run).rolled.iter().sum::<i64>()
    }

    /// The state the page's test handle reports.
    pub fn report(&self) -> Value {
        serde_json::json!({
            "round": self.now.round,
            "hp": self.now.body,
            "ended": self.now.ended.map_or("", Ending::name),
            "closed": self.now.closed,
            "node": self.now.at,
            "reads": { "letter": self.letter, "ask": self.asked },
            "studied": self.now.studied,
            "view": self.now.view.name(),
        })
    }
}

fn blow_line(hits: bool) -> &'static str {
    if hits {
        "The blow will land."
    } else {
        "The blow will miss."
    }
}

fn sum(last: &Last) -> String {
    let (face, add) = (last.face, last.choice.add);
    if add == 0 {
        face.to_string()
    } else {
        format!("{face} + {add} = {}", face + add)
    }
}

fn explain(run: &Run, choice: &Choice) -> String {
    if choice.spec.is_empty() {
        return "Nothing is rolled: the result is set by what Charles spends.".into();
    }
    let add = choice.add;
    let against = format!("{} {}", run.versus(&choice.id), choice.against);
    let parts: Vec<String> = bands(&choice.spec)
        .into_iter()
        .map(|(code, from, to)| {
            let total = if add == 0 {
                String::new()
            } else {
                format!(" (total {})", span(from + add, to + add))
            };
            format!("{}: d20 {}{total}", outcome(code), span(from, to))
        })
        .collect();
    let intro = if add == 0 {
        format!("The d20 carries no bonus and is compared with {against}. ")
    } else {
        let ability = run
            .verb(&choice.id)
            .map(|verb| verb.ability.as_str())
            .filter(|ability| !ability.is_empty())
            .unwrap_or("his dice");
        format!(
            "Charles adds {} ({ability}) to the d20 and compares the total with {against}. ",
            signed(add)
        )
    };
    format!("{intro}{}.", parts.join(". "))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn run() -> Run {
        let page = include_str!("../../site/minster-data.js");
        let (from, to) = (page.find('{').unwrap(), page.rfind('}').unwrap());
        Run::read(&serde_json::from_str(&page[from..=to]).unwrap()).unwrap()
    }

    /// Make a choice and let it come out as `code`.
    fn play(game: &mut Game, run: &Run, id: &str, code: Option<char>) {
        let choice = game.ready(run, id).expect(id).clone();
        let face = roll_face(&choice, code, 0.0);
        game.finish(run, &choice, face);
        if let (Some(code), Some(last)) = (code, game.last()) {
            assert_eq!(last.code, code, "{id}");
        }
    }

    /// Press the first button each turn, with every roll coming out as `luck` says.
    fn to_the_end(run: &Run, luck: f64) -> Game {
        let mut game = Game::new(run);
        for _ in 0..200 {
            let Some(row) = game.rows(run).into_iter().next() else {
                return game;
            };
            match row.press {
                Press::Close => assert!(game.close()),
                Press::Go(view) => assert!(game.go(view)),
                Press::Verb(id) if is_free(&id) => assert!(game.read(run, &id)),
                Press::Verb(id) => {
                    let choice = game.ready(run, &id).expect(&id).clone();
                    let face = roll_face(&choice, None, luck);
                    game.finish(run, &choice, face);
                }
            }
        }
        panic!("the demo never ends");
    }

    #[test]
    fn good_rolls_win_the_demo_and_bad_ones_lose_it() {
        let run = run();
        let won = to_the_end(&run, 0.999);
        assert_eq!(won.ended(), Some(Ending::Won));
        assert!(won.closed() && won.body() > 0);
        let lost = to_the_end(&run, 0.0);
        assert_eq!(lost.ended(), Some(Ending::Dead));
        assert_eq!(lost.body(), 0);
    }

    #[test]
    fn the_knife_comes_up_only_once_the_skiffman_has_been_asked() {
        let run = run();
        let mut game = Game::new(&run);
        assert!(!game.allowed(&run, "knife"));
        assert!(game.read(&run, "ask"));
        assert!(!game.read(&run, "ask"), "he is questioned once");
        assert_eq!(game.mode(&run), Mode::Ask);
        assert!(game.allowed(&run, "knife"));
        let offered = game.rows(&run);
        assert!(offered.iter().any(|row| row.text == "Ask for his knife"));
        assert!(offered.iter().any(|row| row.text == "Back to the Slipway"));
    }

    #[test]
    fn taking_a_roll_back_restores_what_it_changed() {
        let run = run();
        let mut game = Game::new(&run);
        let start = game.report();
        play(&mut game, &run, "study", Some('s'));
        assert_ne!(game.report(), start);
        assert_eq!(game.undo('s'), None, "it already came out that way");
        assert_eq!(game.undo('f').as_deref(), Some("study"));
        assert_eq!(game.report(), start);
    }

    #[test]
    fn a_foe_shuts_out_what_the_engine_shuts_out() {
        let run = run();
        let mut game = Game::new(&run);
        while !game.fighting(&run) {
            assert_eq!(game.shut_out(&run), "");
            let id = if game.ready(&run, "wait").is_some() {
                "wait"
            } else {
                "end"
            };
            play(&mut game, &run, id, None);
        }
        assert!(!game.allowed(&run, "ask"));
        assert!(!game.read(&run, "ask"));
        assert!(!game.shut_out(&run).is_empty());
    }

    #[test]
    fn a_wanted_outcome_gets_a_face_inside_its_band() {
        let run = run();
        let checks = run.nodes.iter().flat_map(|node| &node.choices);
        for choice in checks.filter(|choice| !choice.spec.is_empty()) {
            for (code, from, to) in bands(&choice.spec) {
                assert_eq!(roll_face(choice, Some(code), 0.0), from);
                assert_eq!(roll_face(choice, Some(code), 0.999), to);
                assert_eq!(code_of(&choice.spec, from), code);
                assert_eq!(code_of(&choice.spec, to), code);
            }
        }
    }
}
