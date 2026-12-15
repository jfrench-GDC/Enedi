//! Isolated, deterministic author tests. This API accepts forced draws and is
//! deliberately separate from the authenticated campaign command interface.
use crate::{compile, model::*};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::BTreeMap;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Case {
    pub seed: u64,
    #[serde(default)]
    pub locations: BTreeMap<String, String>,
    #[serde(default)]
    pub climates: Vec<String>,
    pub commands: Vec<Command>,
}
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    EndTurn,
    Play {
        seat: String,
        action: String,
        #[serde(default)]
        positions: Vec<usize>,
    },
}
#[derive(Clone, Serialize, Default)]
struct State {
    balances: BTreeMap<String, i64>,
    locations: BTreeMap<String, String>,
    clocks: BTreeMap<String, u32>,
    conditions: BTreeMap<String, u32>,
    seed: u64,
}
struct Trial<'a> {
    r: &'a Rules,
    state: State,
    modifiers: Vec<&'a Modifier>,
    positions: std::collections::VecDeque<usize>,
    events: Vec<Value>,
    outputs: BTreeMap<String, bool>,
    captures: BTreeMap<String, Value>,
    budget: usize,
    actor: String,
}
type Result<T> = std::result::Result<T, String>;
macro_rules! find {
    ($rows:expr,$kind:literal,$key:expr) => {
        $rows
            .iter()
            .find(|x| format!("{}.{}.{}", x.owner, $kind, x.id) == *$key)
            .ok_or_else(|| format!("Missing {} {}", $kind, $key))?
    };
}

impl<'a> Trial<'a> {
    fn count(&mut self) -> Result<()> {
        self.budget = self
            .budget
            .checked_sub(1)
            .ok_or("Instruction limit reached")?;
        Ok(())
    }
    fn base(&self, a: &Amount) -> Result<i64> {
        let k = match a {
            Amount::Literal(n) => return Ok(*n),
            Amount::Read(k) => k,
        };
        if let Some(n) = self.state.balances.get(k) {
            return Ok(*n);
        }
        for (kind, rows) in [("field", &self.r.fields), ("value", &self.r.values)] {
            for x in rows {
                if format!("{}.{kind}.{}", x.owner, x.id) == *k {
                    if let TypedValue::Number(n) = x.initial {
                        return Ok(n);
                    }
                }
            }
        }
        Err(format!("Not numeric: {k}"))
    }
    fn amount(&self, a: &Amount) -> Result<i64> {
        let mut n = self.base(a)?;
        if let Amount::Read(k) = a {
            // A modifier reads the unmodified snapshot, never its own output.
            let mut mods = self.modifiers.clone();
            for key in self.state.conditions.keys() {
                mods.extend(&find!(self.r.conditions, "condition", key).modifiers)
            }
            for m in mods.into_iter().filter(|m| m.target == *k) {
                n = n
                    .checked_add(self.base(&m.delta)?)
                    .ok_or("Modifier overflow")?;
            }
        }
        Ok(n)
    }
    fn adjust(&mut self, key: &str, delta: i64) -> Result<()> {
        let before = self.state.balances[key];
        let after = before.checked_add(delta).ok_or("Balance overflow")?;
        let b = if key.split('.').nth(1) == Some("track") {
            find!(self.r.tracks, "track", key)
        } else {
            find!(self.r.resources, "resource", key)
        };
        if !(b.min..=b.max).contains(&after) {
            return Err(format!("Balance outside bounds: {key}"));
        }
        self.state.balances.insert(key.into(), after);
        self.events
            .push(json!({"account":key,"before":before,"after":after}));
        Ok(())
    }
    fn pay(&mut self, costs: &[Cost]) -> Result<()> {
        let mut totals = BTreeMap::new();
        for c in costs {
            let n = self.amount(&c.amount)?;
            if n < 0 {
                return Err("Negative payment".into());
            }
            let v = totals.entry(c.account.as_str()).or_insert(0i64);
            *v = v.checked_add(n).ok_or("Payment overflow")?;
        }
        for (k, n) in totals {
            self.adjust(k, -n)?
        }
        Ok(())
    }
    fn effects(&mut self, es: &[Effect], depth: u32) -> Result<()> {
        for e in es {
            self.count()?;
            match e {
                Effect::Adjust { account, delta } => self.adjust(account, self.amount(delta)?)?,
                Effect::Apply { condition } => {
                    let turns = find!(self.r.conditions, "condition", condition).turns;
                    self.state.conditions.insert(condition.clone(), turns);
                    self.events.push(json!({"applied":condition,"turns":turns}));
                }
                Effect::Call { procedure } => self.procedure(procedure, depth + 1)?,
            }
        }
        Ok(())
    }
    fn roll(&mut self, key: &str) -> Result<FaceValue> {
        let d = find!(self.r.dice, "die", key);
        let forced = self.positions.pop_front();
        let index = if let Some(p) = forced {
            p.checked_sub(1)
                .filter(|i| *i < d.faces.len())
                .ok_or("Invalid face position")?
        } else {
            let total: u64 = d.faces.iter().map(|f| u64::from(f.weight)).sum();
            // SplitMix64 and rejection sampling. Isolated fixture RNG only.
            let mut ticket = loop {
                self.state.seed = self.state.seed.wrapping_add(0x9e3779b97f4a7c15);
                let mut n = self.state.seed;
                n = (n ^ (n >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
                n = (n ^ (n >> 27)).wrapping_mul(0x94d049bb133111eb);
                n ^= n >> 31;
                if n >= total.wrapping_neg() % total {
                    break n % total;
                }
            };
            d.faces
                .iter()
                .position(|face| {
                    if ticket < u64::from(face.weight) {
                        true
                    } else {
                        ticket -= u64::from(face.weight);
                        false
                    }
                })
                .ok_or("Missing face")?
        };
        let v = d.faces[index].value.clone();
        self.events
            .push(json!({"die":key,"position":index+1,"face":v,"forced":forced.is_some()}));
        Ok(v)
    }
    fn procedure(&mut self, id: &str, depth: u32) -> Result<()> {
        if depth > 32 {
            return Err("Call depth exceeded".into());
        }
        let r = self.r;
        let p = find!(r.procedures, "procedure", id);
        if depth > 0 && p.access != Access::Helper {
            return Err("Only helpers may be called in a rehearsal".into());
        }
        if p.automation_level != Automation::Automated {
            return Err("External decision required".into());
        }
        for (i, step) in p.steps.iter().enumerate() {
            self.count()?;
            self.events
                .push(json!({"procedure":id,"step":i,"depth":depth}));
            match step {
                Step::Roll { die } => {
                    self.roll(die)?;
                }
                Step::Check {
                    die,
                    against,
                    capture,
                    output,
                } => {
                    let FaceValue::Number(n) = self.roll(die)? else {
                        return Err("Expected a number".into());
                    };
                    let dc = self.amount(against)?;
                    let margin = n.checked_sub(dc).ok_or("Margin overflow")?;
                    if depth == 0 {
                        self.outputs.insert(output.clone(), margin >= 0);
                        self.captures.insert(
                            capture.clone(),
                            json!({"faces":[n],"readings":{"margin":margin}}),
                        );
                    }
                    self.events.push(json!({"capture":capture,"value":n,"threshold":dc,"margin":margin,"outputs":{(output):margin>=0}}));
                }
                Step::Pay { cost } => self.pay(std::slice::from_ref(cost))?,
                Step::Effect { effect } => self.effects(std::slice::from_ref(effect), depth)?,
                Step::Compare {
                    left,
                    right,
                    pass,
                    fail,
                } => {
                    let (a, b) = (self.amount(left)?, self.amount(right)?);
                    self.events.push(json!({"left":a,"right":b,"pass":a>=b}));
                    self.effects(if a >= b { pass } else { fail }, depth)?;
                }
                Step::Invoke { ability, window } => {
                    if *window != Window::Action {
                        return Err("A reaction or timing window is required".into());
                    }
                    let (key, name) = ability.rsplit_once(".ability.").ok_or("Invalid ability")?;
                    let a = find!(r.templates, "template", key)
                        .abilities
                        .iter()
                        .find(|a| a.id == name)
                        .ok_or("Missing ability")?;
                    self.events.push(json!({"ability":ability}));
                    self.pay(&a.costs)?;
                    self.effects(&a.effects, depth)?;
                }
                Step::Travel { connection } => {
                    let c = find!(r.connections, "connection", connection);
                    if self.state.locations.get(&self.actor) != Some(&c.from) {
                        return Err("Wrong departure place".into());
                    }
                    self.pay(&c.costs)?;
                    self.state
                        .locations
                        .insert(self.actor.clone(), c.to.clone());
                    self.events.push(json!({"from":c.from,"to":c.to}));
                    self.effects(&find!(r.places, "place", &c.to).on_enter, depth)?;
                }
                Step::Tick { clock, amount } => {
                    let c = find!(r.clocks, "clock", clock);
                    let n = u32::try_from(self.amount(amount)?).map_err(|_| "Invalid tick")?;
                    let before = self.state.clocks[clock];
                    let after = before.saturating_add(n).min(c.segments);
                    self.state.clocks.insert(clock.clone(), after);
                    self.events
                        .push(json!({"clock":clock,"before":before,"after":after}));
                    if before < c.segments && after == c.segments {
                        self.effects(&c.complete, depth)?
                    }
                }
                Step::Lookup { table, input } => {
                    let n = self.amount(input)?;
                    let row = find!(r.tables, "table", table)
                        .rows
                        .iter()
                        .find(|b| (b.low..=b.high).contains(&n))
                        .ok_or("Lookup outside domain")?;
                    self.events
                        .push(json!({"table":table,"input":n,"result":row.result}));
                }
            }
        }
        Ok(())
    }
    fn execute(&mut self, cmd: Command) -> Result<()> {
        match cmd {
            Command::EndTurn => {
                self.state.conditions.retain(|k, v| {
                    *v -= 1;
                    if *v == 0 {
                        self.events.push(json!({"expired":k}));
                    }
                    *v != 0
                });
            }
            Command::Play {
                seat,
                action,
                positions,
            } => {
                let a = find!(self.r.actions, "action", &action);
                if a.seat != seat {
                    return Err("Wrong seat".into());
                }
                self.actor = find!(self.r.seats, "seat", &seat).owner.clone();
                self.positions = positions.into();
                self.procedure(&a.procedure, 0)?;
                if !self.positions.is_empty() {
                    return Err("Unused forced position".into());
                }
            }
        }
        Ok(())
    }
}

/// Compile first and execute the resulting typed snapshot. A refused command
/// drops its entire tentative state, including any randomness it consumed.
pub fn rehearse(doc: &Ruleset, case: Case) -> Result<Value> {
    let compiled = compile(doc);
    let plan = compiled
        .plan
        .ok_or_else(|| json!(compiled.diagnostics).to_string())?;
    let r: Rules = serde_json::from_value(plan["rules"].clone()).map_err(|e| e.to_string())?;
    let mut state = State {
        seed: case.seed,
        locations: case.locations,
        ..State::default()
    };
    for (key, place) in &state.locations {
        if !r.owners.iter().any(|o| o.id == *key) {
            return Err("Unknown actor".into());
        }
        let _ = find!(r.places, "place", place);
    }
    for (kind, rows) in [("track", &r.tracks), ("resource", &r.resources)] {
        for b in rows {
            state
                .balances
                .insert(format!("{}.{kind}.{}", b.owner, b.id), b.initial);
        }
    }
    for c in &r.clocks {
        state
            .clocks
            .insert(format!("{}.clock.{}", c.owner, c.id), 0);
    }
    let mut modifiers = vec![];
    let mut climates = std::collections::BTreeSet::new();
    for id in &case.climates {
        if !climates.insert(id) {
            return Err("Duplicate climate".into());
        }
        modifiers.extend(&find!(r.climates, "climate", id).modifiers)
    }
    let mut receipts = vec![];
    for command in case.commands {
        let mut run = Trial {
            r: &r,
            state: state.clone(),
            modifiers: modifiers.clone(),
            positions: Default::default(),
            events: vec![],
            outputs: Default::default(),
            captures: Default::default(),
            budget: 4096,
            actor: String::new(),
        };
        let receipt = match run.execute(command) {
            Ok(()) => {
                state = run.state;
                json!({"accepted":true,"reason":null,"trace":run.events,"state":state,
                       "outputs":run.outputs,"captures":run.captures})
            }
            Err(reason) => json!({"accepted":false,"reason":reason,"trace":[],"state":state,
                                  "attempted_trace":run.events,"outputs":{},"captures":{}}),
        };
        receipts.push(receipt);
    }
    Ok(json!({"plan_digest":compiled.digest,"receipts":receipts}))
}
