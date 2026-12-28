//! Isolated, deterministic author tests. This API accepts forced draws and is
//! deliberately separate from the authenticated campaign command interface.
use crate::{compile, model::*, offers::Audience, symbol_dice};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(deny_unknown_fields)]
pub struct Blow {
    face: i64,
    ac: i64,
    #[serde(default)]
    to_hit: i64,
    #[serde(default)]
    defence: i64,
    #[serde(default)]
    would_hit: bool,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Case {
    #[serde(default)]
    pub target_view: Value,
    pub seed: u64,
    #[serde(default)]
    pub locations: BTreeMap<String, String>,
    /// Already projected numbers by owner, source and field. Never infer by label.
    #[serde(default)]
    pub sheet_values: SheetValues,
    #[serde(default)]
    pub climates: Vec<String>,
    /// Facts already known when the rehearsal opens. Empty when none are.
    #[serde(default)]
    pub facts: Vec<String>,
    /// Attribute points already in a seat's pool. Empty when none are staged.
    #[serde(default)]
    pub pools: BTreeMap<String, BTreeMap<String, i64>>,
    /// Blows already on the table, keyed by seat then blow. Empty when none are staged.
    #[serde(default)]
    pub blows: BTreeMap<String, BTreeMap<String, Blow>>,
    pub commands: Vec<Command>,
}
#[derive(Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case", deny_unknown_fields)]
pub enum Command {
    EndTurn,
    Answer {
        seat: String,
        ticket: usize,
        option: String,
    },
    Cancel {
        seat: String,
        ticket: usize,
    },
    Play {
        seat: String,
        action: String,
        #[serde(default)]
        positions: Vec<usize>,
        /// The other seat this blow is aimed at. Empty when the action aims at itself.
        #[serde(default)]
        target: String,
    },
}
#[derive(Clone, Serialize, Default)]
struct State {
    #[serde(skip_serializing_if = "BTreeMap::is_empty")]
    other_balances: BTreeMap<String, BTreeMap<String, i64>>,
    balances: BTreeMap<String, i64>,
    locations: BTreeMap<String, String>,
    clocks: BTreeMap<String, u32>,
    conditions: BTreeMap<String, u32>,
    /// Procedures that have finished. An `after` guard reads this set.
    #[serde(default)]
    done: BTreeSet<String>,
    /// Facts known to the rehearsal. A fact guard reads this set.
    #[serde(default)]
    facts: BTreeSet<String>,
    /// Cards in each zone. Absent when the rehearsal placed none.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    zones: BTreeMap<String, Vec<String>>,
    /// Attribute pips on each die. Absent until a face changes.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    faces: BTreeMap<String, Vec<BTreeMap<String, i64>>>,
    /// Attribute points gathered from the faces just shown. Absent until a pool opens.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pools: BTreeMap<String, BTreeMap<String, i64>>,
    /// Flat wounds on the seat that was struck. Absent until a blow lands.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    wounds: BTreeMap<String, i64>,
    /// A blow already on the table. Absent until one is staged.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    blows: BTreeMap<String, BTreeMap<String, Blow>>,
    seed: u64,
}
#[derive(Clone, Serialize, Default)]
struct Scope {
    outputs: BTreeMap<String, bool>,
    /// Numbers named by a sum, an addition, or a margin. A later step reads them.
    numbers: BTreeMap<String, i64>,
    captures: BTreeMap<String, Value>,
}
#[derive(Serialize)]
enum Task<'a> {
    Step(String, usize, u32),
    Effect(&'a Effect, u32),
    /// Check the guard and pay, or wait for a person, before the steps run.
    Open(String),
    /// The procedure's steps and nested calls have finished.
    Finish(String),
}
enum Pending<'a> {
    Choice {
        ticket: usize,
        seat: &'a str,
        prompt: &'a str,
        options: &'a [ChoiceOption],
        depth: u32,
        participants: &'a [String],
        answers: BTreeMap<String, String>,
    },
    Release {
        ticket: usize,
        seat: String,
        prompt: &'static str,
    },
    /// A reaction, or a before/after timing window. The seat plays the ability
    /// or passes. `play` pays. `pass` leaves it unpaid. An unpaid play does
    /// not abort the parent and does not keep the payment.
    Interrupt {
        ticket: usize,
        seat: String,
        ability: String,
        window: Window,
        depth: u32,
        optional: bool,
    },
}
fn window_name(window: Window) -> &'static str {
    match window {
        Window::Before => "before",
        Window::After => "after",
        Window::Action => "action",
        Window::Reaction => "reaction",
    }
}
fn window_prompt(window: Window, optional: bool) -> &'static str {
    match window {
        Window::Before => "Play before this step or pass.",
        Window::After => "Play after this step or pass.",
        Window::Reaction | Window::Action if optional => "Play a reaction or pass.",
        Window::Reaction | Window::Action => "Play a reaction.",
    }
}
impl Pending<'_> {
    fn view(&self) -> Value {
        match self {
            Pending::Choice {
                seat,
                ticket,
                prompt,
                options,
                participants,
                answers,
                ..
            } => {
                let choices: Vec<_> = options
                    .iter()
                    .map(|o| json!({"id":o.id,"label":o.label}))
                    .collect();
                let mut view =
                    json!({"seat":seat,"ticket":ticket,"prompt":prompt,"options":choices});
                if participants.len() >= 2 {
                    view["participants"] = json!(participants);
                    view["answers"] = json!(answers);
                }
                view
            }
            Pending::Release {
                seat,
                ticket,
                prompt,
            } => {
                json!({"seat":seat,"ticket":ticket,"prompt":prompt,"options":[{"id":"proceed","label":"Continue"}]})
            }
            Pending::Interrupt {
                seat,
                ticket,
                ability,
                window,
                optional,
                ..
            } => {
                let options = if *optional {
                    json!([
                        {"id": "play", "label": "Play"},
                        {"id": "pass", "label": "Pass"}
                    ])
                } else {
                    json!([{"id": "play", "label": "Play"}])
                };
                json!({
                    "seat": seat,
                    "ticket": ticket,
                    "prompt": window_prompt(*window, *optional),
                    "window": window_name(*window),
                    "ability": ability,
                    "optional": optional,
                    "options": options
                })
            }
        }
    }
}
type SheetValues = BTreeMap<String, BTreeMap<String, BTreeMap<String, i64>>>;
struct Trial<'a> {
    target_view: &'a Value,
    sheet_values: &'a SheetValues,
    stack: Vec<Task<'a>>,
    waiting: Option<Pending<'a>>,
    r: &'a Rules,
    state: State,
    modifiers: Vec<&'a Modifier>,
    positions: std::collections::VecDeque<usize>,
    events: Vec<Value>,
    /// The root procedure's outputs, including helper captures that the caller keeps.
    outputs: BTreeMap<String, bool>,
    captures: BTreeMap<String, Value>,
    /// One scope per open procedure. A nested check writes here, not into its caller.
    scopes: Vec<Scope>,
    /// Paid after a person releases the procedure, before its steps run.
    owe: Option<String>,
    budget: usize,
    actor: String,
    seat: String,
    aim: String,
    scene_target: bool,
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
    // A matching public prompt alone does not establish that replay restored
    // the same tentative rolls, ordered effects and parent return points.
    // This fingerprint belongs to local author saves only.
    fn checkpoint(&self) -> Result<String> {
        let bytes = serde_json::to_vec(&(
            &self.state,
            &self.stack,
            &self.positions,
            &self.events,
            &self.scopes,
            &self.outputs,
            &self.captures,
            self.owe.clone(),
            self.budget,
            &self.actor,
            &self.modifiers,
            self.waiting.as_ref().and_then(|pending| match pending {
                Pending::Choice { answers, .. } => Some(answers),
                _ => None,
            }),
        ))
        .map_err(|e| e.to_string())?;
        Ok(format!("{:x}", Sha256::digest(bytes)))
    }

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
            Amount::Read { read: k, .. } => k,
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
        if let Amount::Read {
            read,
            reading: Some(reading),
            at,
        } = a
        {
            return self.pile_amount(read, reading, at.as_deref());
        }
        if let Amount::Read { read, .. } = a {
            if let Some(n) = self.named_number(read) {
                return Ok(n);
            }
        }
        let mut n = self.base(a)?;
        if let Amount::Read { read: k, .. } = a {
            // A modifier reads the unmodified snapshot, never its own output.
            let mut mods = self.modifiers.clone();
            for key in self.state.conditions.keys() {
                mods.extend(&find!(self.r.conditions, "condition", key).modifiers)
            }
            for m in mods.into_iter().filter(|m| m.target == *k) {
                n = crate::resolution::checked_add(n, self.base(&m.delta)?)
                    .ok_or("Modifier overflow")?;
            }
        }
        Ok(n)
    }
    fn named_number(&self, name: &str) -> Option<i64> {
        let scope = self.scopes.last()?;
        if let Some(n) = scope.numbers.get(name) {
            return Some(*n);
        }
        scope.outputs.get(name).map(|ok| i64::from(*ok))
    }
    fn icon_name(at: Option<&serde_json::Value>) -> &str {
        at.and_then(|node| {
            node.as_str()
                .or_else(|| node.get("lit").and_then(serde_json::Value::as_str))
        })
        .unwrap_or("")
    }
    fn card_icon(&self, card: &str, icon: &str) -> i64 {
        self.r
            .cards
            .iter()
            .find(|row| row.id == card)
            .and_then(|row| row.icons.get(icon).copied())
            .unwrap_or(0)
    }
    fn zone_cards(&self, key: &str) -> Vec<String> {
        self.state.zones.get(key).cloned().unwrap_or_default()
    }
    fn pile_amount(&self, key: &str, reading: &str, at: Option<&serde_json::Value>) -> Result<i64> {
        let icon = Self::icon_name(at);
        if let Some(zone) = key.strip_prefix("aim.zone.") {
            if reading != "icons" {
                return Err("an opposed pile reading is icons".into());
            }
            if icon.is_empty() {
                return Err("an icon reading needs the icon name".into());
            }
            let pile = format!("{}.zone.{zone}", self.aim);
            return Ok(self
                .zone_cards(&pile)
                .iter()
                .map(|card| self.card_icon(card, icon))
                .sum());
        }
        if key.contains(".zone.") {
            return match reading {
                "count" => Ok(self.zone_cards(key).len() as i64),
                "icons" => {
                    if icon.is_empty() {
                        return Err("an icon reading needs the icon name".into());
                    }
                    Ok(self
                        .zone_cards(key)
                        .iter()
                        .map(|card| self.card_icon(card, icon))
                        .sum())
                }
                _ => Err(format!("unknown reading {reading}")),
            };
        }
        if let Some((_, card)) = key.rsplit_once(".card.") {
            if reading != "icons" {
                return Err(format!("unknown reading {reading}"));
            }
            if icon.is_empty() {
                return Err("an icon reading needs the icon name".into());
            }
            return Ok(self.card_icon(card, icon));
        }
        Err(format!("Not numeric: {key}"))
    }
    fn eval_value(&self, node: &serde_json::Value) -> Result<serde_json::Value> {
        if node.is_boolean() || node.is_number() || node.is_string() {
            return Ok(node.clone());
        }
        let Some(object) = node.as_object() else {
            return Ok(node.clone());
        };
        if let Some(lit) = object.get("lit") {
            return Ok(lit.clone());
        }
        if let Some(refer) = object.get("ref").and_then(serde_json::Value::as_str) {
            if let Some(reading) = object.get("reading").and_then(serde_json::Value::as_str) {
                let key = if refer.starts_with("aim.zone.") {
                    refer.to_string()
                } else if let Some(id) = refer.strip_prefix("zone.") {
                    format!("{}.zone.{id}", self.actor)
                } else if let Some(id) = refer.strip_prefix("card.") {
                    format!("{}.card.{id}", self.actor)
                } else {
                    refer.to_string()
                };
                return Ok(json!(self.pile_amount(&key, reading, object.get("at"))?));
            }
            if let Some(n) = self.named_number(refer) {
                return Ok(json!(n));
            }
            return Ok(json!(self.amount(&Amount::read(refer))?));
        }
        if let Some(roll) = object.get("read").and_then(serde_json::Value::as_str) {
            let reading = object
                .get("reading")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("sum");
            return self
                .scopes
                .last()
                .and_then(|scope| scope.captures.get(roll))
                .and_then(|kept| kept["readings"].get(reading))
                .cloned()
                .ok_or_else(|| format!("{roll} has no {reading} reading"));
        }
        if let Some(op) = object.get("calc").and_then(serde_json::Value::as_str) {
            let args = object
                .get("of")
                .and_then(serde_json::Value::as_array)
                .ok_or("a calculation needs values")?;
            let left = self.eval_number(&args.first().cloned().unwrap_or(json!(0)))?;
            let right = self.eval_number(&args.get(1).cloned().unwrap_or(json!(0)))?;
            return match op {
                "add" => Ok(json!(left + right)),
                "sub" => Ok(json!(left - right)),
                "gt" => Ok(json!(left > right)),
                "gte" => Ok(json!(left >= right)),
                "lt" => Ok(json!(left < right)),
                "lte" => Ok(json!(left <= right)),
                "eq" => Ok(json!(left == right)),
                _ => Err(format!("unsupported calculation {op}")),
            };
        }
        if let Some(rows) = object.get("all").and_then(serde_json::Value::as_array) {
            for row in rows {
                if !self.eval_bool(row)? {
                    return Ok(json!(false));
                }
            }
            return Ok(json!(true));
        }
        Err("unsupported expression".into())
    }
    fn eval_number(&self, node: &serde_json::Value) -> Result<i64> {
        match self.eval_value(node)? {
            serde_json::Value::Number(n) => n.as_i64().ok_or_else(|| "expected a number".into()),
            serde_json::Value::Bool(ok) => Ok(i64::from(ok)),
            _ => Err("expected a number".into()),
        }
    }
    fn eval_bool(&self, node: &serde_json::Value) -> Result<bool> {
        match self.eval_value(node)? {
            serde_json::Value::Bool(ok) => Ok(ok),
            serde_json::Value::Number(n) => Ok(n.as_i64().unwrap_or(0) != 0),
            _ => Err("expected a condition".into()),
        }
    }
    fn adjust(&mut self, key: &str, delta: i64) -> Result<()> {
        let before = self.state.balances[key];
        let after = crate::resolution::checked_add(before, delta).ok_or("Balance overflow")?;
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
    fn effects(&mut self, es: &'a [Effect], depth: u32) {
        self.stack
            .extend(es.iter().rev().map(|e| Task::Effect(e, depth)));
    }
    fn effect(&mut self, e: &'a Effect, depth: u32) -> Result<()> {
        match e {
            Effect::Assign { account, value } => {
                let resource = find!(self.r.resources, "resource", account);
                let after = self.amount(value)?.clamp(resource.min, resource.max);
                let before = self
                    .state
                    .balances
                    .insert(account.clone(), after)
                    .ok_or("Missing resource")?;
                self.events
                    .push(json!({"account":account,"before":before,"after":after}));
            }
            Effect::AdjustOther { account, delta } => {
                crate::offers::require_target(
                    self.target_view,
                    &self.actor,
                    &self.aim,
                    if self.scene_target {
                        Audience::Scene
                    } else {
                        Audience::Party
                    },
                )?;
                let (other_write, owner, min, max, initial, sheet) =
                    if account.split('.').nth(1) == Some("track") {
                        let track = find!(self.r.tracks, "track", account);
                        (
                            track.other_write,
                            track.owner.clone(),
                            track.min,
                            track.max,
                            track.initial,
                            track.sheet.clone(),
                        )
                    } else {
                        let resource = find!(self.r.resources, "resource", account);
                        (
                            resource.other_write,
                            resource.owner.clone(),
                            resource.min,
                            resource.max,
                            resource.initial,
                            resource.sheet.clone(),
                        )
                    };
                if other_write != Some(true) || owner != self.actor {
                    return Err("Other seat change denied".into());
                }
                let balances = self
                    .state
                    .other_balances
                    .entry(self.aim.clone())
                    .or_default();
                let before = balances
                    .get(account)
                    .copied()
                    .or_else(|| {
                        let binding = sheet.as_ref()?;
                        self.sheet_values
                            .get(&self.aim)?
                            .get(&binding.source)?
                            .get(&binding.field)
                            .copied()
                    })
                    .unwrap_or(initial);
                if !(min..=max).contains(&before) {
                    return Err("No available target".into());
                }
                let after = before
                    .checked_add(*delta)
                    .ok_or("Balance overflow")?
                    .clamp(min, max);
                balances.insert(account.clone(), after);
                self.events.push(
                    json!({"target":self.aim,"account":account,"before":before,"after":after}),
                );
            }
            Effect::Adjust { account, delta } => self.adjust(account, self.amount(delta)?)?,
            Effect::Apply { condition } => {
                let turns = find!(self.r.conditions, "condition", condition).turns;
                self.state.conditions.insert(condition.clone(), turns);
                self.events.push(json!({"applied":condition,"turns":turns}));
            }
            Effect::Call { procedure } => self.procedure(procedure, depth + 1)?,
            Effect::Grant { fact } => {
                let _ = find!(self.r.facts, "fact", fact);
                self.state.facts.insert(fact.clone());
                self.events.push(json!({"granted": fact}));
            }
            Effect::Move { card, from, to } => {
                let _ = find!(self.r.zones, "zone", from);
                let _ = find!(self.r.zones, "zone", to);
                let pile = self.state.zones.entry(from.clone()).or_default();
                let index = pile
                    .iter()
                    .position(|item| item == card)
                    .ok_or_else(|| format!("Unavailable card {card}"))?;
                let moved = pile.remove(index);
                self.state.zones.entry(to.clone()).or_default().push(moved);
            }
            Effect::Face {
                die,
                index,
                attribute,
                cap,
                account,
            } => {
                self.prepare_faces(die)?;
                let new_symbol = {
                    let rows = self
                        .state
                        .faces
                        .get_mut(die)
                        .ok_or_else(|| format!("no such die {die}"))?;
                    let face = rows
                        .get_mut(*index as usize)
                        .ok_or_else(|| "no such face".to_string())?;
                    let (raised, new_symbol) =
                        symbol_dice::raise(face.clone(), attribute, i64::from(*cap))?;
                    *face = raised;
                    new_symbol
                };
                if new_symbol {
                    self.adjust(account, 1)?;
                }
            }
            Effect::Pool => {
                let dice: Vec<_> = self
                    .r
                    .dice
                    .iter()
                    .filter(|die| die.owner == self.actor)
                    .map(|die| (format!("{}.die.{}", die.owner, die.id), die.faces.len()))
                    .collect();
                symbol_dice::pool_draw(dice.iter().map(|(_, width)| *width))?;
                let mut gathered = BTreeMap::new();
                for (die, _) in &dice {
                    let face = self.roll_face(die, true)?;
                    symbol_dice::gather(&mut gathered, symbol_dice::typed_pips(&face))?;
                }
                self.state.pools.insert(self.actor.clone(), gathered);
            }
            Effect::React {
                die: selected,
                blow,
                attribute,
                cost,
                defence,
            } => {
                let pending = self
                    .state
                    .blows
                    .get(&self.actor)
                    .and_then(|rows| rows.get(blow));
                if pending.is_none() {
                    return Err(crate::offers::NO_INCOMING_ATTACK.into());
                }
                let have = self
                    .state
                    .pools
                    .get(&self.actor)
                    .and_then(|pool| pool.get(attribute))
                    .copied()
                    .unwrap_or(0);
                let need = i64::from(*cost);
                if have < need {
                    return Err(crate::offers::unaffordable_pool(attribute, need, have));
                }
                let die = self
                    .r
                    .dice
                    .iter()
                    .find(|die| {
                        die.owner == self.actor
                            && selected
                                .as_ref()
                                .is_none_or(|key| *key == format!("{}.die.{}", die.owner, die.id))
                    })
                    .map(|die| format!("{}.die.{}", die.owner, die.id))
                    .ok_or_else(|| "no such die".to_string())?;
                let rolled = self.roll_position(&die)?;
                {
                    let pool = self.state.pools.entry(self.actor.clone()).or_default();
                    let left = pool.get(attribute).copied().unwrap_or(0) - need;
                    if left <= 0 {
                        pool.remove(attribute);
                    } else {
                        pool.insert(attribute.clone(), left);
                    }
                }
                let row = self
                    .state
                    .blows
                    .get_mut(&self.actor)
                    .and_then(|rows| rows.get_mut(blow))
                    .ok_or_else(|| crate::offers::NO_INCOMING_ATTACK.to_string())?;
                if rolled >= row.face {
                    (row.defence, row.would_hit) = crate::resolution::defended(
                        row.face,
                        row.to_hit,
                        row.ac,
                        row.defence,
                        i64::from(*defence),
                    )?;
                }
            }
            Effect::Strike {
                attribute,
                damage,
                ac,
                check,
            } => {
                let rule = check.unwrap_or_else(PaidRoll::legacy_strike);
                let aim = self.aim.clone();
                if aim.is_empty() {
                    return Err("no target".into());
                }
                if aim == self.actor {
                    return Err("Choose another actor".into());
                }
                let have = self
                    .state
                    .pools
                    .get(&self.actor)
                    .and_then(|pool| pool.get(attribute))
                    .copied()
                    .unwrap_or(0);
                let left = rule.balance_after(attribute, have)?;
                let natural = i64::try_from(
                    self.positions
                        .pop_front()
                        .ok_or_else(|| "roll face count".to_string())?,
                )
                .map_err(|_| "roll face count".to_string())?;
                let hit = rule.hits(natural, i64::from(*ac))?;
                let pool = self.state.pools.entry(self.actor.clone()).or_default();
                if left <= 0 {
                    pool.remove(attribute);
                } else {
                    pool.insert(attribute.clone(), left);
                }
                if hit {
                    let wound = self.state.wounds.entry(aim).or_insert(0);
                    *wound = wound
                        .checked_add(i64::from(*damage))
                        .ok_or("Wound overflow")?;
                }
            }
        }
        Ok(())
    }
    fn roll_position(&mut self, key: &str) -> Result<i64> {
        let _face = self.roll(key)?;
        self.events
            .last()
            .and_then(|event| event.get("position"))
            .and_then(|position| position.as_i64())
            .ok_or_else(|| "Missing face".to_string())
    }
    fn prepare_faces(&mut self, die: &str) -> Result<()> {
        if self.state.faces.contains_key(die) {
            return Ok(());
        }
        let declared = find!(self.r.dice, "die", die);
        let faces = declared
            .faces
            .iter()
            .map(|face| symbol_dice::typed_pips(&face.value))
            .collect();
        self.state.faces.insert(die.into(), faces);
        Ok(())
    }
    fn roll(&mut self, key: &str) -> Result<FaceValue> {
        let _die = find!(self.r.dice, "die", key);
        self.roll_face(key, false)
    }

    fn roll_face(&mut self, key: &str, character_face: bool) -> Result<FaceValue> {
        let d = find!(self.r.dice, "die", key);
        let forced = self.positions.pop_front();
        let index = if let Some(p) = forced {
            p.checked_sub(1)
                .filter(|i| *i < d.faces.len())
                .ok_or("Invalid face position")?
        } else {
            let weight = |face: &Face| {
                if character_face {
                    1
                } else {
                    u64::from(face.weight)
                }
            };
            let total: u64 = d.faces.iter().map(weight).sum();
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
                    if ticket < weight(face) {
                        true
                    } else {
                        ticket -= weight(face);
                        false
                    }
                })
                .ok_or("Missing face")?
        };
        let edited = character_face
            .then(|| self.state.faces.get(key)?.get(index))
            .flatten();
        let v = edited.map_or_else(|| d.faces[index].value.clone(), symbol_dice::face_value);
        self.events
            .push(json!({"die":key,"position":index+1,"face":v,"forced":forced.is_some()}));
        Ok(v)
    }
    fn holds(&self, op: Rel, left: i64, right: i64) -> bool {
        crate::resolution::holds(op, left, right)
    }
    fn ensure_guard(&self, guard: &Guard) -> Result<()> {
        let ok = match guard {
            Guard::Compare { op, left, right } => {
                self.holds(*op, self.amount(left)?, self.amount(right)?)
            }
            Guard::Fact { fact } => self.fact_known(fact)?,
            Guard::After { procedure } => self.state.done.contains(procedure),
            Guard::All { of } => {
                for guard in of {
                    self.ensure_guard(guard)?;
                }
                true
            }
        };
        if ok {
            Ok(())
        } else {
            Err("Requirement not met".into())
        }
    }
    /// A character or an object keeps its own facts. Another seat that has heard
    /// the name still cannot use them. A party, a place, or the table can.
    fn fact_known(&self, fact: &str) -> Result<bool> {
        if !self.state.facts.contains(fact) {
            return Ok(false);
        }
        let row = find!(self.r.facts, "fact", fact);
        let scope = self
            .r
            .owners
            .iter()
            .find(|owner| owner.id == row.owner)
            .map(|owner| owner.scope);
        Ok(match scope {
            Some(crate::model::Scope::Character) | Some(crate::model::Scope::Object) => {
                row.owner == self.actor
            }
            _ => true,
        })
    }
    /// Chapter `play` is the player seat. Chapter `gm` is the GM seat.
    /// A procedure with no book link is left as it was.
    fn read_book(&mut self, id: &str) -> Result<()> {
        let Some(link) = self.r.book_links.iter().find(|link| link.procedure == id) else {
            return Ok(());
        };
        let entry = self
            .r
            .book_entries
            .iter()
            .find(|entry| entry.chapter == link.chapter && entry.id == link.entry)
            .ok_or("Missing book entry")?;
        let seat = find!(self.r.seats, "seat", &self.seat);
        let chapter_ok = match seat.role {
            Access::Player => entry.chapter == "play",
            Access::Gm => entry.chapter == "gm",
            Access::Helper => false,
        };
        if !chapter_ok {
            return Err("The book keeps this action for another seat".into());
        }
        self.events
            .push(json!({"book": format!("{}.{}", entry.chapter, entry.id)}));
        Ok(())
    }
    fn authored_field(amount: &Amount) -> Option<&str> {
        let key = amount.read_key()?;
        (key.split('.').nth(1) == Some("field")).then_some(key)
    }
    /// An ability reads a field only when the template's object type carries it.
    fn object_fields(&self, template_key: &str, ability: &Ability) -> Result<()> {
        let template = find!(self.r.templates, "template", template_key);
        let kind = find!(self.r.object_types, "type", &template.object_type);
        let mut fields = Vec::new();
        for cost in &ability.costs {
            if let Some(field) = Self::authored_field(&cost.amount) {
                fields.push(field);
            }
        }
        for effect in &ability.effects {
            if let Effect::Adjust { delta, .. } | Effect::Assign { value: delta, .. } = effect {
                if let Some(field) = Self::authored_field(delta) {
                    fields.push(field);
                }
            }
        }
        for field in fields {
            if !kind.fields.iter().any(|id| id == field) {
                return Err("The object type does not carry that field".into());
            }
        }
        Ok(())
    }
    /// Invoking a template uses a card from a deck. The zone decides who may.
    fn hold_card(&self, template_key: &str) -> Result<()> {
        let mut found = false;
        for deck in &self.r.decks {
            if !deck.cards.iter().any(|card| card == template_key) {
                continue;
            }
            found = true;
            let zone = find!(self.r.zones, "zone", &deck.zone);
            let allowed = match zone.visibility {
                Visibility::Public => true,
                Visibility::Owner => zone.owner == self.actor,
                Visibility::Gm => self.r.seats.iter().any(|seat| {
                    format!("{}.seat.{}", seat.owner, seat.id) == self.seat
                        && seat.role == Access::Gm
                }),
            };
            if allowed && zone.capacity > 0 {
                return Ok(());
            }
        }
        if found {
            Err("The card is not in a zone this seat can use".into())
        } else {
            Err("The card is not in a deck".into())
        }
    }
    /// The seat that may release a held procedure. Adjudicated actions belong to the GM.
    fn release_seat(&self, level: Automation) -> Result<String> {
        if level == Automation::Adjudicated {
            let seat = self
                .r
                .seats
                .iter()
                .find(|seat| seat.role == Access::Gm)
                .ok_or("The GM approves this action")?;
            return Ok(format!("{}.seat.{}", seat.owner, seat.id));
        }
        Ok(self.seat.clone())
    }
    fn admit(&mut self, id: &str) -> Result<()> {
        let guard = find!(self.r.procedures, "procedure", id).available.clone();
        if let Some(guard) = guard {
            self.ensure_guard(&guard)?;
        }
        let faces: Vec<(String, u32, u32)> = find!(self.r.procedures, "procedure", id)
            .steps
            .iter()
            .filter_map(|step| match step {
                Step::Effect {
                    effect:
                        Effect::Face {
                            die, index, cap, ..
                        },
                } => Some((die.clone(), *index, *cap)),
                _ => None,
            })
            .collect();
        for (die, index, cap) in faces {
            self.prepare_faces(&die)?;
            let face = self
                .state
                .faces
                .get(&die)
                .and_then(|rows| rows.get(index as usize))
                .ok_or("no such face")?;
            let sum: i64 = face.values().sum();
            if sum + 1 > i64::from(cap) {
                return Err(format!("a face may hold at most {cap} points"));
            }
        }
        let costs = find!(self.r.procedures, "procedure", id).costs.clone();
        self.pay(&costs)?;
        self.scopes.push(Scope::default());
        Ok(())
    }
    fn finish_scope(&mut self) {
        let Some(done) = self.scopes.pop() else {
            return;
        };
        if self.scopes.is_empty() {
            self.outputs = done.outputs;
            self.captures = done.captures;
            return;
        }
        if let Some(parent) = self.scopes.last_mut() {
            for (name, capture) in done.captures {
                parent.captures.entry(name).or_insert(capture);
            }
        }
        if let Some(root) = self.scopes.first() {
            self.outputs = root.outputs.clone();
            self.captures = root.captures.clone();
        }
    }
    fn procedure(&mut self, id: &'a str, depth: u32) -> Result<()> {
        if depth > 32 {
            return Err("Call depth exceeded".into());
        }
        let p = find!(self.r.procedures, "procedure", id);
        if depth > 0 && p.access != Access::Helper {
            return Err("Only helpers may be called in a rehearsal".into());
        }
        let step_count = p.steps.len();
        // Finish runs last. Open runs first, so a person approves before the cost is paid.
        self.stack.push(Task::Finish(id.to_string()));
        self.stack.extend(
            (0..step_count)
                .rev()
                .map(|i| Task::Step(id.to_string(), i, depth)),
        );
        self.stack.push(Task::Open(id.to_string()));
        Ok(())
    }
    fn advance(&mut self, ticket: usize) -> Result<()> {
        if let Some(id) = self.owe.take() {
            self.admit(&id)?;
        }
        let r = self.r;
        while let Some(task) = self.stack.pop() {
            self.count()?;
            let (id, i, depth) = match task {
                Task::Effect(e, d) => {
                    self.effect(e, d)?;
                    continue;
                }
                Task::Open(id) => {
                    self.read_book(&id)?;
                    let level = find!(r.procedures, "procedure", &id).automation_level;
                    if level != Automation::Automated {
                        let prompt = match level {
                            Automation::Assisted => "Confirm this action before it runs.",
                            Automation::Manual => "This action waits for you before it runs.",
                            Automation::Adjudicated => "Approve this action before it runs.",
                            Automation::Automated => "Wait for a person.",
                        };
                        let seat = self.release_seat(level)?;
                        self.owe = Some(id);
                        self.waiting = Some(Pending::Release {
                            ticket,
                            seat,
                            prompt,
                        });
                        return Ok(());
                    }
                    self.admit(&id)?;
                    continue;
                }
                Task::Finish(id) => {
                    self.finish_scope();
                    self.state.done.insert(id);
                    continue;
                }
                Task::Step(id, i, d) => (id, i, d),
            };
            let step = &find!(r.procedures, "procedure", &id).steps[i];
            self.events
                .push(json!({"procedure":id,"step":i,"depth":depth}));
            match step {
                Step::Choice {
                    seat,
                    prompt,
                    options,
                    participants,
                } => {
                    self.waiting = Some(Pending::Choice {
                        ticket,
                        seat,
                        prompt,
                        options,
                        depth,
                        participants,
                        answers: BTreeMap::new(),
                    });
                    return Ok(());
                }
                Step::Roll { die } => {
                    self.roll(die)?;
                }
                Step::Sum { die, capture } => {
                    let FaceValue::Number(n) = self.roll(die)? else {
                        return Err("Expected a number".into());
                    };
                    let scope = self.scopes.last_mut().ok_or("Missing result")?;
                    scope.numbers.insert(capture.clone(), n);
                    scope.captures.insert(
                        capture.clone(),
                        json!({"faces":[n],"readings":{"sum":n},"mode":"sum"}),
                    );
                    self.events
                        .push(json!({"capture":capture,"sum":n,"faces":[n]}));
                }
                Step::Add {
                    capture,
                    right,
                    output,
                } => {
                    let bonus = self.amount(right)?;
                    let scope = self.scopes.last_mut().ok_or("Missing result")?;
                    let die = scope.numbers.get(capture).copied().ok_or("Missing sum")?;
                    let total =
                        crate::resolution::checked_add(die, bonus).ok_or("Total overflow")?;
                    scope.numbers.insert(output.clone(), total);
                    scope.captures.insert(
                        output.clone(),
                        json!({"die":die,"bonus":bonus,"total":total}),
                    );
                    self.events
                        .push(json!({"output":output,"die":die,"bonus":bonus,"total":total}));
                }
                Step::Margin {
                    left,
                    right,
                    capture,
                } => {
                    let target = self.amount(right)?;
                    let scope = self.scopes.last_mut().ok_or("Missing result")?;
                    let total = scope.numbers.get(left).copied().ok_or("Missing total")?;
                    let margin = crate::resolution::margin(total, target)?;
                    scope.numbers.insert(capture.clone(), margin);
                    scope.captures.insert(
                        capture.clone(),
                        json!({"total":total,"target":target,"margin":margin}),
                    );
                    self.events.push(
                        json!({"capture":capture,"total":total,"target":target,"margin":margin}),
                    );
                }
                Step::Pass { margin, output } => {
                    let scope = self.scopes.last_mut().ok_or("Missing result")?;
                    let margin = scope.numbers.get(margin).copied().ok_or("Missing margin")?;
                    let passed = crate::resolution::succeeds(margin);
                    scope.outputs.insert(output.clone(), passed);
                    self.events
                        .push(json!({"output":output,"margin":margin,"pass":passed}));
                }
                Step::Remember { amount, output } => {
                    let value = self.amount(amount)?;
                    let scope = self.scopes.last_mut().ok_or("Missing result")?;
                    scope.numbers.insert(output.clone(), value);
                    scope.captures.insert(output.clone(), json!(value));
                    self.events.push(json!({"output":output,"value":value}));
                }
                Step::Check {
                    die,
                    again,
                    against,
                    capture,
                    output,
                } => {
                    let mut rolled = Vec::new();
                    let mut n = 0i64;
                    loop {
                        let FaceValue::Number(face) = self.roll(die)? else {
                            return Err("Expected a number".into());
                        };
                        rolled.push(face);
                        n = n.checked_add(face).ok_or("Roll total overflow")?;
                        if again.is_none_or(|threshold| face < threshold) {
                            break;
                        }
                        if rolled.len() > crate::executor::MAX_EXTRA_FACES {
                            return Err("Explosion limit exceeded".into());
                        }
                    }
                    let dc = self.amount(against)?;
                    let margin = crate::resolution::margin(n, dc)?;
                    let scope = self.scopes.last_mut().ok_or("Missing result")?;
                    scope
                        .outputs
                        .insert(output.clone(), crate::resolution::succeeds(margin));
                    scope.captures.insert(
                        capture.clone(),
                        json!({"faces":rolled,"readings":{"margin":margin}}),
                    );
                    let passed = crate::resolution::succeeds(margin);
                    self.events.push(json!({"capture":capture,"value":n,"threshold":dc,"margin":margin,"outputs":{(output):passed}}));
                }
                Step::Pay { cost } => self.pay(std::slice::from_ref(cost))?,
                Step::Effect { effect } => self.effects(std::slice::from_ref(effect), depth),
                Step::Compare {
                    left,
                    right,
                    pass,
                    fail,
                } => {
                    let (a, b) = (self.amount(left)?, self.amount(right)?);
                    self.events.push(json!({"left":a,"right":b,"pass":a>=b}));
                    self.effects(if a >= b { pass } else { fail }, depth);
                }
                Step::When { output, pass, fail } => {
                    let ok = *self
                        .scopes
                        .last()
                        .and_then(|scope| scope.outputs.get(output))
                        .ok_or("Missing result")?;
                    self.events.push(json!({"output":output,"pass":ok}));
                    self.effects(if ok { pass } else { fail }, depth);
                }
                Step::Diff { name, left, right } => {
                    let (a, b) = (self.amount(left)?, self.amount(right)?);
                    let margin = a - b;
                    if let Some(scope) = self.scopes.last_mut() {
                        scope.numbers.insert(name.clone(), margin);
                    }
                    self.captures.insert(name.clone(), json!(margin));
                    self.events.push(json!({"compare":name,"margin":margin}));
                }
                Step::Hold { name, kind, value } => {
                    let held = self.eval_value(&value.0)?;
                    if let Some(scope) = self.scopes.last_mut() {
                        if kind == "boolean" {
                            let ok = held.as_bool().unwrap_or(held.as_i64().unwrap_or(0) != 0);
                            scope.outputs.insert(name.clone(), ok);
                            self.outputs.insert(name.clone(), ok);
                        } else {
                            let n = held
                                .as_i64()
                                .or_else(|| held.as_bool().map(i64::from))
                                .unwrap_or(0);
                            scope.numbers.insert(name.clone(), n);
                        }
                    }
                    self.captures.insert(name.clone(), held);
                    self.events.push(json!({"set":name}));
                }
                Step::WhenCalc { when, pass, fail } => {
                    let ok = self.eval_bool(&when.0)?;
                    self.events.push(json!({"when": when, "pass": ok}));
                    self.effects(if ok { pass } else { fail }, depth);
                }
                Step::Invoke {
                    ability,
                    window,
                    optional,
                } => {
                    // An action pays now. A reaction, and a before or after
                    // timing window, pause until this seat plays or passes.
                    if *window != Window::Action {
                        self.events
                            .push(json!({"window": window_name(*window), "ability": ability}));
                        self.waiting = Some(Pending::Interrupt {
                            ticket,
                            seat: self.seat.clone(),
                            ability: ability.clone(),
                            window: *window,
                            depth,
                            optional: *optional || matches!(window, Window::Before | Window::After),
                        });
                        return Ok(());
                    }
                    let (key, name) = ability.rsplit_once(".ability.").ok_or("Invalid ability")?;
                    let a = find!(r.templates, "template", key)
                        .abilities
                        .iter()
                        .find(|a| a.id == name)
                        .ok_or("Missing ability")?;
                    self.events.push(json!({"ability":ability}));
                    // A document that has decks treats this template as a card.
                    // An empty deck refuses the play. A document with no decks
                    // pays the ability now. A before or after window pays in
                    // play_ability and does not come through this arm.
                    if !self.r.decks.is_empty() {
                        self.hold_card(key)?;
                    }
                    self.object_fields(key, a)?;
                    self.pay(&a.costs)?;
                    self.effects(&a.effects, depth);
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
                    self.effects(&find!(r.places, "place", &c.to).on_enter, depth);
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
                        self.effects(&c.complete, depth)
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
    fn execute(&mut self, cmd: Command, ticket: usize) -> Result<()> {
        match cmd {
            Command::Answer { .. } | Command::Cancel { .. } => {
                return Err("No pending choice".into())
            }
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
                target,
            } => {
                let a = find!(self.r.actions, "action", &action);
                if a.seat != seat {
                    return Err("Wrong seat".into());
                }
                let owner_id = find!(self.r.seats, "seat", &seat).owner.clone();
                let scope = self
                    .r
                    .owners
                    .iter()
                    .find(|owner| owner.id == owner_id)
                    .map(|owner| owner.scope)
                    .ok_or_else(|| "Unknown actor".to_string())?;
                // A character, a party, or the table can take the seat's action.
                // A place or an object cannot.
                if matches!(
                    scope,
                    crate::model::Scope::Object | crate::model::Scope::Location
                ) {
                    return Err("A place or an object does not take a seat's action".into());
                }
                self.actor = owner_id;
                self.seat = seat.clone();
                self.aim = target;
                self.positions = positions.into();
                let procedure = find!(self.r.procedures, "procedure", &a.procedure);
                self.scene_target = procedure.target == Some(ProcedureTarget::OtherActor);
                if self.scene_target {
                    if self.aim.is_empty() {
                        return Err("no target".into());
                    }
                    if self.aim == self.actor {
                        return Err("Choose another actor".into());
                    }
                    crate::offers::require_target(
                        self.target_view,
                        &self.actor,
                        &self.aim,
                        Audience::Scene,
                    )?;
                }
                self.procedure(&a.procedure, 0)?;
            }
        }
        self.advance(ticket)
    }
    /// Pay the ability and queue its effects. A payment that does not fit
    /// is rolled back, and the caller continues the parent with that spend omitted.
    fn play_ability(&mut self, ability: &str, depth: u32) -> Result<()> {
        let r = self.r;
        let (key, name) = ability.rsplit_once(".ability.").ok_or("Invalid ability")?;
        let reaction = find!(r.templates, "template", key)
            .abilities
            .iter()
            .find(|row| row.id == name)
            .ok_or("Missing ability")?;
        let saved = self.state.balances.clone();
        if let Err(reason) = self.pay(&reaction.costs) {
            self.state.balances = saved;
            return Err(reason);
        }
        self.events.push(json!({"ability": ability}));
        self.effects(&reaction.effects, depth);
        Ok(())
    }
    /// The procedure a window names, when that procedure is still on the ruleset.
    fn window_procedure(&self, ability: &str) -> Option<String> {
        let id = ability.rsplit_once(".ability.")?.1;
        self.r
            .procedures
            .iter()
            .find(|row| row.id == id)
            .map(|row| format!("{}.procedure.{}", row.owner, row.id))
    }
    /// Run the named procedure from a window. A payment or guard that does not
    /// fit leaves the parent going, with that play omitted.
    fn play_window(&mut self, ability: &str, depth: u32) -> Result<()> {
        let Some(procedure) = self.window_procedure(ability) else {
            return self.play_ability(ability, depth);
        };
        if depth > 32 {
            return Err("Call depth exceeded".into());
        }
        let saved = self.state.balances.clone();
        if let Err(reason) = self.read_book(&procedure) {
            self.state.balances = saved;
            return Err(reason);
        }
        if let Err(reason) = self.admit(&procedure) {
            self.state.balances = saved;
            return Err(reason);
        }
        let step_count = find!(self.r.procedures, "procedure", &procedure)
            .steps
            .len();
        self.events
            .push(json!({"ability": ability, "procedure": procedure}));
        self.stack.push(Task::Finish(procedure.clone()));
        self.stack.extend(
            (0..step_count)
                .rev()
                .map(|i| Task::Step(procedure.clone(), i, depth + 1)),
        );
        Ok(())
    }
    fn answer(&mut self, cmd: &Command) -> Result<()> {
        // The interaction stays put until this answer is valid or the cancel is accepted.
        if matches!(
            self.waiting.as_ref(),
            Some(Pending::Choice { participants, .. }) if participants.len() >= 2
        ) {
            return self.answer_simultaneous(cmd);
        }
        let (pending_ticket, pending_seat) = {
            let Some(pending) = self.waiting.as_ref() else {
                return Err("No pending choice".into());
            };
            match pending {
                Pending::Choice { ticket, seat, .. } => (*ticket, (*seat).to_string()),
                Pending::Release { ticket, seat, .. } => (*ticket, seat.clone()),
                Pending::Interrupt { ticket, seat, .. } => (*ticket, seat.clone()),
            }
        };
        let (seat, ticket, option) = match cmd {
            Command::Answer {
                seat,
                ticket,
                option,
            } => (seat.as_str(), *ticket, Some(option.as_str())),
            Command::Cancel { seat, ticket } => (seat.as_str(), *ticket, None),
            _ => return Err("Choice pending".into()),
        };
        if ticket != pending_ticket {
            return Err("Stale choice".into());
        }
        if seat != pending_seat {
            return Err("Wrong seat".into());
        }
        let Some(option) = option else {
            self.waiting = None;
            self.owe = None;
            return Ok(());
        };
        let known = match self.waiting.as_ref() {
            Some(Pending::Release { .. }) => option == "proceed",
            Some(Pending::Choice { options, .. }) => options.iter().any(|o| o.id == option),
            Some(Pending::Interrupt { optional, .. }) => {
                option == "play" || (*optional && option == "pass")
            }
            None => false,
        };
        if !known {
            return Err("Unknown option".into());
        }
        let pending = self.waiting.take().expect("pending choice");
        match pending {
            Pending::Release { seat, .. } => {
                self.events
                    .push(json!({"seat":seat,"option":option,"ticket":ticket}));
            }
            Pending::Choice {
                options,
                depth,
                seat,
                ..
            } => {
                let picked = options
                    .iter()
                    .find(|o| o.id == option)
                    .expect("known option");
                self.events
                    .push(json!({"seat":seat,"option":option,"ticket":ticket}));
                self.effects(&picked.effects, depth);
            }
            Pending::Interrupt {
                ability,
                depth,
                seat,
                window,
                ..
            } => {
                self.events
                    .push(json!({"seat":seat,"option":option,"ticket":ticket}));
                if option == "play" {
                    // A window the seat cannot pay does not abort the parent
                    // and does not keep the payment.
                    if let Err(reason) = self.play_window(&ability, depth) {
                        if window == Window::Reaction {
                            self.events.push(json!({"reaction": reason}));
                        } else {
                            self.events
                                .push(json!({"timing": reason, "window": window_name(window)}));
                        }
                    }
                }
            }
        }
        Ok(())
    }
    /// Collect one seat's answer. The procedure continues only after every
    /// named seat has answered. A refusal leaves the collected answers.
    fn answer_simultaneous(&mut self, cmd: &Command) -> Result<()> {
        let (pending_ticket, participants) = {
            let Some(Pending::Choice {
                ticket,
                participants,
                ..
            }) = self.waiting.as_ref()
            else {
                return Err("No pending choice".into());
            };
            (*ticket, participants.to_vec())
        };
        let (seat, ticket, option) = match cmd {
            Command::Answer {
                seat,
                ticket,
                option,
            } => (seat.as_str(), *ticket, Some(option.as_str())),
            Command::Cancel { seat, ticket } => (seat.as_str(), *ticket, None),
            _ => return Err("Choice pending".into()),
        };
        if ticket != pending_ticket {
            return Err("Stale choice".into());
        }
        if !participants.iter().any(|who| who == seat) {
            return Err("Wrong seat".into());
        }
        // Live play refuses a cancel of a simultaneous choice. The pause stays.
        let Some(option) = option else {
            return Err("Unknown option".into());
        };
        let already = matches!(
            self.waiting.as_ref(),
            Some(Pending::Choice { answers, .. }) if answers.contains_key(seat)
        );
        if already {
            return Err("That seat already answered".into());
        }
        let known = matches!(
            self.waiting.as_ref(),
            Some(Pending::Choice { options, .. }) if options.iter().any(|row| row.id == option)
        );
        if !known {
            return Err("Unknown option".into());
        }
        if let Some(Pending::Choice { answers, .. }) = self.waiting.as_mut() {
            answers.insert(seat.to_string(), option.to_string());
        }
        self.events
            .push(json!({"seat": seat, "option": option, "ticket": ticket}));
        let finished = matches!(
            self.waiting.as_ref(),
            Some(Pending::Choice {
                participants,
                answers,
                ..
            }) if answers.len() >= participants.len()
        );
        if finished {
            self.waiting = None;
        }
        Ok(())
    }
}

fn project_sheet_balances(
    rules: &Rules,
    sheet_values: &SheetValues,
    state: &mut State,
    execution_only: bool,
) -> Result<()> {
    for (kind, rows) in [("track", &rules.tracks), ("resource", &rules.resources)] {
        for balance in rows {
            if execution_only && balance.read != Some(ReadWhen::Execution) {
                continue;
            }
            let projected = balance.sheet.as_ref().and_then(|binding| {
                sheet_values
                    .get(&balance.owner)?
                    .get(&binding.source)?
                    .get(&binding.field)
                    .copied()
            });
            if projected.is_none()
                && balance.sheet.is_some()
                && balance.missing == Some(MissingPolicy::Required)
            {
                return Err(format!(
                    "{}.{kind}.{}: the sheet has no required number",
                    balance.owner, balance.id
                ));
            }
            let initial = projected.unwrap_or(balance.initial);
            if !(balance.min..=balance.max).contains(&initial) {
                return Err(format!(
                    "{}.{kind}.{}: sheet value outside bounds",
                    balance.owner, balance.id
                ));
            }
            state
                .balances
                .insert(format!("{}.{kind}.{}", balance.owner, balance.id), initial);
        }
    }
    Ok(())
}

/// Compile first and execute the resulting typed snapshot. A refused command
/// drops its entire tentative state, including any randomness it consumed.
pub fn rehearse(doc: &Ruleset, case: Case) -> Result<Value> {
    let compiled = compile(doc);
    let plan = compiled
        .plan
        .ok_or_else(|| json!(compiled.diagnostics).to_string())?;
    execute_plan(&plan, case, compiled.digest.as_deref())
}

/// Run an already compiled plan. This does not compile, project offers, or
/// append a campaign replay entry.
pub fn execute_plan(plan: &Value, case: Case, digest: Option<&str>) -> Result<Value> {
    let r: Rules = serde_json::from_value(plan["rules"].clone()).map_err(|e| e.to_string())?;
    let mut state = State {
        seed: case.seed,
        locations: case.locations,
        pools: case.pools,
        blows: case.blows,
        ..State::default()
    };
    for (key, place) in &state.locations {
        if !r.owners.iter().any(|o| o.id == *key) {
            return Err("Unknown actor".into());
        }
        let _ = find!(r.places, "place", place);
    }
    for zone in &r.zones {
        if !zone.cards.is_empty() {
            state.zones.insert(
                format!("{}.zone.{}", zone.owner, zone.id),
                zone.cards.clone(),
            );
        }
        for (actor, cards) in &zone.starts {
            state
                .zones
                .insert(format!("{actor}.zone.{}", zone.id), cards.clone());
        }
    }
    project_sheet_balances(&r, &case.sheet_values, &mut state, false)?;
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
    for id in &case.facts {
        if !state.facts.insert(id.clone()) {
            return Err("Duplicate fact".into());
        }
        let _ = find!(r.facts, "fact", id);
    }
    let mut receipts = vec![];
    let mut pending: Option<Trial> = None;
    for (index, command) in case.commands.into_iter().enumerate() {
        let ticket = index + 1;
        let (run, result) = if let Some(mut trial) = pending.take() {
            if let Err(reason) = trial.answer(&command) {
                receipts.push(json!({"accepted":false,"reason":reason,"state":state,"pending":trial.waiting.as_ref().map(Pending::view),"outputs":{},"captures":{},"trace":[]}));
                pending = Some(trial);
                continue;
            }
            let result = if matches!(command, Command::Cancel { .. }) {
                Err("Cancelled".into())
            } else if trial.waiting.is_some() {
                // A simultaneous choice stays open until the last seat answers.
                Ok(())
            } else {
                trial.advance(ticket)
            };
            (trial, result)
        } else {
            let mut trial = Trial {
                target_view: &case.target_view,
                sheet_values: &case.sheet_values,
                stack: vec![],
                waiting: None,
                r: &r,
                state: state.clone(),
                modifiers: modifiers.clone(),
                positions: Default::default(),
                events: vec![],
                outputs: Default::default(),
                captures: Default::default(),
                scopes: vec![],
                owe: None,
                budget: 4096,
                actor: String::new(),
                seat: String::new(),
                aim: String::new(),
                scene_target: false,
            };
            if matches!(command, Command::Play { .. }) {
                project_sheet_balances(&r, &case.sheet_values, &mut trial.state, true)?;
            }
            let result = trial.execute(command, ticket);
            (trial, result)
        };
        let result = result.and_then(|_| {
            if run.waiting.is_none() && !run.positions.is_empty() {
                return Err("Unused forced position".into());
            }
            Ok(())
        });
        if let Some(wait) = run.waiting.as_ref() {
            receipts.push(json!({"accepted":true,"pending":wait.view(),"checkpoint":run.checkpoint()?,"state":state,"outputs":{},"captures":{},"trace":[],"reason":null}));
            pending = Some(run);
            continue;
        }
        let receipt = match result {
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
    Ok(json!({
        "plan_digest": digest.map(Value::from).unwrap_or(Value::Null),
        "receipts": receipts
    }))
}
