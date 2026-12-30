//! Games played with a pool of dice: the pinned rules are run by the procedure
//! executor, and what it wrote is copied onto the character's sheet.

use serde_json::{json, Map, Value};

use super::procedures::{by_id, inputs, slot};
use super::rolls::whole_or;
use super::table::{refuse, Play, Table};
use super::value::*;

/// Where saves keep the rules of these games.
pub(super) const PIN: &str = "dicebound";
const ATTRIBUTES: &[&str] = &["Brawn", "Finesse", "Vision", "Insight"];
const DIE_NAMES: &[&str] = &[
    "iron", "glass", "bone", "ash", "ember", "slate", "oak", "steel",
];

/// What one command starts from, where that differs from the sheet.
#[derive(Default)]
pub(super) struct Start<'a> {
    pub pool: Option<Value>,
    pub values: Vec<(String, i64)>,
    pub zones: Option<Value>,
    pub mark: &'a str,
}

impl<'a> Start<'a> {
    pub fn with(values: &[(&str, i64)]) -> Self {
        Self {
            values: values
                .iter()
                .map(|(id, value)| ((*id).to_string(), *value))
                .collect(),
            ..Self::default()
        }
    }
}

/// The dice a game gives a character.
pub(super) struct Shape {
    pub dice: i64,
    pub sides: i64,
}

/// How a pinned rule is asked for.
pub(super) struct Ask<'a> {
    pub command: &'a Value,
    pub foe: &'a str,
    /// A round that began while the actor lived still finishes.
    pub seated: bool,
}

impl Default for Ask<'_> {
    fn default() -> Self {
        Self {
            command: &Value::Null,
            foe: "",
            seated: false,
        }
    }
}

impl<'a> Ask<'a> {
    pub fn with(command: &'a Value) -> Self {
        Self {
            command,
            ..Self::default()
        }
    }

    pub fn seated() -> Self {
        Self {
            seated: true,
            ..Self::default()
        }
    }
}

/// A die face as points in each attribute. Anything else is blank.
pub(super) fn face(raw: &Value) -> Value {
    Value::Object(
        fields(raw)
            .into_iter()
            .map(|(name, points)| (name, json!(whole(&points))))
            .collect(),
    )
}

/// How many of the first `unlocked` dice's faces show each attribute.
pub(super) fn shown_on(dice: &[Value], unlocked: i64) -> Value {
    let mut shown = Map::new();
    for raw in dice
        .iter()
        .take(unlocked.max(0) as usize)
        .flat_map(|die| rows(&die["faces"]))
    {
        for (name, points) in fields(&face(raw)) {
            if whole(&points) > 0 {
                let so_far = shown.get(&name).map_or(0, whole);
                shown.insert(name, json!(so_far + 1));
            }
        }
    }
    Value::Object(shown)
}

/// The points in each attribute across a character's dice.
pub(super) fn points(dice: &Value) -> Value {
    let mut out = json!({"Brawn": 0, "Finesse": 0, "Vision": 0, "Insight": 0});
    for raw in rows(dice).iter().flat_map(|die| rows(&die["faces"])) {
        for (name, points) in fields(&face(raw)) {
            out[&name] = json!(whole(&out[&name]) + whole(&points));
        }
    }
    out
}

pub(super) fn number_step(name: &str, value: Value) -> Value {
    json!({"op": "set", "name": name, "type": "number", "value": value})
}

/// One of the pinned rules, to be changed before it is played.
pub(super) fn rule<'a>(book: &'a mut Value, id: &str) -> &'a mut Value {
    let at = rows(&book["procedures"])
        .iter()
        .position(|row| row["id"] == id);
    match at {
        Some(at) => &mut book["procedures"][at],
        None => &mut book["missing_rule"],
    }
}

pub(super) fn set_values(book: &mut Value, values: &[(&str, i64)]) {
    for (id, value) in values {
        let at = rows(&book["values"])
            .iter()
            .position(|row| row["id"] == *id);
        match at {
            Some(at) => book["values"][at]["initial"] = json!(value),
            None => append(
                &mut book["values"],
                json!({"id": id, "label": id, "type": "number", "initial": value}),
            ),
        }
    }
}

/// Costs name attributes, and an author may name one the rules do not list.
pub(super) fn need_balances<'a>(book: &mut Value, names: impl Iterator<Item = &'a String>) {
    for name in names {
        let known = rows(&book["resources"])
            .iter()
            .any(|row| row["id"] == name.as_str());
        if !name.trim().is_empty() && !known {
            append(
                &mut book["resources"],
                json!({"id": name, "label": name, "min": 0, "max": 99, "initial": 0,
                       "owner": "personal"}),
            );
        }
    }
}

pub(super) fn name_cards<'a>(book: &mut Value, ids: impl Iterator<Item = &'a String>) {
    let mut ids: Vec<&String> = ids.collect();
    ids.sort();
    ids.dedup();
    for id in ids {
        if !rows(&book["cards"])
            .iter()
            .any(|row| row["id"] == id.as_str())
        {
            append(&mut book["cards"], json!({"id": id, "label": id}));
        }
    }
}

pub(super) fn append(list: &mut Value, row: Value) {
    match list.as_array_mut() {
        Some(rows) => rows.push(row),
        None => *list = json!([row]),
    }
}

/// An authored cost: how many points of what.
pub(super) fn cost_of(raw: &Value) -> Vec<(String, i64)> {
    fields(raw)
        .into_iter()
        .filter(|(name, _)| !name.trim().is_empty())
        .map(|(name, amount)| (name, whole(&amount)))
        .collect()
}

pub(super) fn cost_shown(cost: &[(String, i64)]) -> Value {
    cost.iter()
        .map(|(name, amount)| (name.clone(), json!(amount)))
        .collect::<Map<_, _>>()
        .into()
}

/// Put a cost on a rule, or take away the one it has.
pub(super) fn charge(rule: &mut Value, cost: &[(String, i64)]) {
    if cost.is_empty() {
        drop_key(rule, "cost");
        return;
    }
    rule["cost"] = cost
        .iter()
        .filter(|(_, amount)| *amount > 0)
        .map(|(name, amount)| json!({"resource": name, "amount": amount}))
        .collect();
}

pub(super) fn short_of(pool: &Value, cost: &[(String, i64)]) -> Vec<String> {
    cost.iter()
        .filter(|(name, need)| whole(&pool[name]) < *need)
        .map(|(name, need)| format!("{name} x{}", need - whole(&pool[name])))
        .collect()
}

pub(super) fn balances_in(pool: &Value, cost: &[(String, i64)]) -> Vec<(String, i64)> {
    cost.iter()
        .map(|(name, _)| (name.clone(), whole(&pool[name])))
        .collect()
}

/// A command's outputs, or nothing when it told none.
pub(super) fn output<'a>(played: &'a Value, name: &str) -> &'a Value {
    &played["outputs"][name]
}

impl Table {
    /// Whether this is the game with a pool of dice. A book of another game can
    /// say `pool` too, and plays by its own family.
    pub fn pooled(&self) -> bool {
        self.campaign["ruleset"] == PIN
    }

    pub(super) fn pool_pin(&self) -> Option<&Value> {
        let pin = &self.campaign["runtime"][PIN];
        (pin["kind"] == "procedures" && pin["document"].is_object()).then_some(pin)
    }

    pub(super) fn pool_book(&self) -> Value {
        self.pool_pin()
            .map(|pin| pin["document"].clone())
            .unwrap_or_default()
    }

    /// Check that these rules are played here, and say so in the save.
    pub(super) fn pin_pool(&mut self) -> Play<()> {
        const PLAYED: &[&str] = &[
            "values",
            "done_procs",
            "zones",
            "cards",
            "dice",
            "pool",
            "blows",
            "wounds",
            "conditions",
            "effects",
        ];
        let state = &self.campaign["procedure_state"];
        let pinned = raw_text(&state["executor"]);
        let pending = &state["pending"];
        let begun = PLAYED.iter().any(|key| truthy(&state[*key]))
            || (truthy(pending) && pending["kind"] != "waiting_roll");
        match pinned.as_str() {
            "rust" => Ok(()),
            "" if !begun => {
                object_at(&mut self.campaign, "procedure_state")["executor"] = json!("rust");
                Ok(())
            }
            "" | "python" => refuse("This campaign is not pinned to the Rust executor"),
            other => refuse(format!("EXECUTOR_INCOMPATIBLE: {other}")),
        }
    }

    // -- the character's dice -----------------------------------------------------------

    pub(super) fn attributes(&self) -> Vec<String> {
        let own: Vec<String> = ids(&self.profile["rules"]["attributes"])
            .into_iter()
            .filter(|name| !name.trim().is_empty())
            .collect();
        if own.is_empty() {
            ATTRIBUTES.iter().map(|name| (*name).to_string()).collect()
        } else {
            own
        }
    }

    /// An attribute as the live book spells it.
    pub(super) fn attribute(&self, name: &str) -> String {
        let name = name.trim();
        let known = self.attributes();
        let titled = capitalised(name);
        if name.is_empty() || has(&known, name) {
            name.into()
        } else if !has(&known, &titled) && titled == "Resolve" && has(&known, "Insight") {
            // Older books called the fourth face Resolve.
            "Insight".into()
        } else {
            titled
        }
    }

    pub(super) fn shape(&self) -> Shape {
        let rules = &self.profile["rules"];
        let number = |key: &str, unset: i64| match &rules[key] {
            Value::Null => unset,
            value => whole(value),
        };
        Shape {
            dice: number("die_count", 4).max(1),
            sides: number("die_sides", 4).max(1),
        }
    }

    /// Dice cut or filled out to so many, with so many sides.
    pub(super) fn conformed(dice: &[Value], count: i64, sides: i64) -> Vec<Value> {
        (0..count as usize)
            .map(|at| {
                let own = dice.get(at).unwrap_or(&Value::Null);
                let mut faces = rows(&own["faces"]).to_vec();
                faces.resize(sides as usize, json!({}));
                let spare = DIE_NAMES.get(at).map_or_else(
                    || {
                        if at < dice.len() {
                            DIE_NAMES[at % DIE_NAMES.len()].to_string()
                        } else {
                            format!("die{}", at + 1)
                        }
                    },
                    |name| (*name).to_string(),
                );
                json!({"id": either(raw_text(&own["id"]), spare), "faces": faces})
            })
            .collect()
    }

    /// The sheet's dice, in the shape the book has now.
    pub(super) fn aligned_dice(&mut self, who: &str) -> Vec<Value> {
        let Shape { dice, sides, .. } = self.shape();
        let data = self.data(who);
        let unlocked = whole_or(&data["dice_unlocked"], dice);
        let held = rows(&data["dice"]).to_vec();
        let count = dice.max(unlocked);
        let fits = held.len() as i64 == count
            && held
                .iter()
                .all(|die| die.is_object() && rows(&die["faces"]).len() as i64 == sides);
        if fits {
            return held;
        }
        let built = Self::conformed(&held, count, sides);
        let data = self.data_mut(who);
        data["dice"] = json!(built);
        data["dice_unlocked"] = json!(count);
        self.count_faces(who);
        // A changed shape has to be chosen again.
        self.data_mut(who)["dice_chosen"] = json!(false);
        self.settle();
        built
    }

    /// Proficiency is how many unlocked faces show each attribute.
    pub(super) fn count_faces(&mut self, who: &str) -> Value {
        let data = self.data(who);
        let dice = rows(&data["dice"]);
        let unlocked = match &data["dice_unlocked"] {
            Value::Null => dice.len() as i64,
            count => whole(count),
        };
        let shown = shown_on(dice, unlocked);
        self.data_mut(who)["proficiency"] = shown.clone();
        shown
    }

    pub(super) fn seated_dice(&mut self, who: &str) -> Vec<Value> {
        let aligned = self.aligned_dice(who);
        let rules = &self.profile["rules"];
        let cap = whole_or(&rules["face_cap"], 1).max(1);
        let count = whole_or(&rules["die_count"], aligned.len() as i64);
        let unlocked = whole_or(&self.data(who)["dice_unlocked"], count).max(0);
        aligned
            .iter()
            .take(unlocked as usize)
            .filter(|die| die.is_object())
            .map(|die| {
                json!({
                    "id": either(raw_text(&die["id"]), "die"), "cap": cap,
                    "faces": rows(&die["faces"]).iter().map(face).collect::<Vec<_>>(),
                })
            })
            .collect()
    }

    // -- omens on the actor ---------------------------------------------------------------

    pub(super) fn omen_penalty(&self, who: &str) -> i64 {
        rows(&self.data(who)["ailments"])
            .iter()
            .filter_map(|card| {
                raw_text(&card["does"])
                    .strip_prefix("d20-")?
                    .parse::<u32>()
                    .ok()
            })
            .map(i64::from)
            .sum()
    }

    pub(super) fn keeps_lowest(&self, who: &str) -> bool {
        rows(&self.data(who)["ailments"])
            .iter()
            .any(|card| card["does"] == "d20-lowest")
    }

    /// An omen may make the actor throw twice and keep the worse die.
    pub(super) fn throw_omen(&self, book: &mut Value, who: &str, id: &str) {
        if !self.keeps_lowest(who) {
            return;
        }
        for step in rule(book, id)["steps"].as_array_mut().into_iter().flatten() {
            if step["op"] == "roll" && step["as"] == "die" {
                step["count"] = json!({"lit": 2});
                step["mode"] = json!("lowest");
            }
            if step["op"] == "set" && step["name"] == "natural" {
                step["value"] = json!({"read": "die", "reading": "lowest"});
            }
        }
    }

    // -- one command ----------------------------------------------------------------------

    /// Put what the sheet says into the rules' own balances.
    pub(super) fn seat(&mut self, who: &str, start: Start) {
        let dice = self.seated_dice(who);
        let data = self.data(who);
        let pool = start.pool.unwrap_or_else(|| json!(fields(&data["pool"])));
        let scene = self.scene(who);
        let proficiency = fields(&data["proficiency"]).values().map(whole).sum();
        let gone = matches!(
            raw_text(&scene["captain"]).as_str(),
            "left" | "escaped" | "overboard"
        );
        let marked =
            |list: &str| i64::from(!start.mark.is_empty() && has(&ids(&scene[list]), start.mark));
        let mut own: Vec<(String, i64)> = vec![
            ("face_points".into(), whole(&data["face_points"])),
            ("proficiency".into(), proficiency),
        ];
        own.extend(
            self.attributes()
                .into_iter()
                .chain(fields(&pool).keys().cloned())
                .map(|name| {
                    let held = whole(&pool[&name]);
                    (name, held)
                }),
        );
        for (name, value) in [
            ("hp", whole(&data["hp"])),
            ("sanity", whole(&data["sanity"])),
            ("dice_unlocked", whole(&data["dice_unlocked"])),
            ("omen", self.omen_penalty(who)),
            ("captain_left", i64::from(gone)),
            ("threat_up", i64::from(truthy(&scene["threat"]))),
            ("sigil", marked("marks_seen")),
            ("recalled", marked("marks_recalled")),
        ] {
            own.push((name.into(), value));
        }
        for name in [
            "due_beat",
            "shown_hurt",
            "climate_shift",
            "attack_row",
            "light_level",
            "status_on",
            "event_on",
            "unlock_on",
            "break_on",
            "effect_on",
        ] {
            own.push((name.into(), 0));
        }
        let round = whole(&scene["clock_round"]);
        own.extend(start.values);
        let state = object_at(&mut self.campaign, "procedure_state");
        object_at(state, "dice")[who] = json!(dice);
        object_at(state, "pool")[who] = pool;
        let values = object_at(state, "values");
        if values.get(slot(who, "scaled_damage")).is_none() {
            values[slot(who, "scaled_damage")] = json!(0);
        }
        for (name, value) in own {
            values[slot(who, &name)] = json!(value);
        }
        values[slot("track", "counted_round")] = json!(round);
        if let Some(zones) = start.zones {
            state["zones"] = zones;
        }
    }

    /// Play one of the pinned rules to its end.
    pub(super) fn play_rule(&mut self, who: &str, id: &str, book: &Value, ask: Ask) -> Play<Value> {
        let Some(row) = rows(&book["procedures"])
            .iter()
            .find(|row| row["id"] == id)
            .cloned()
        else {
            return refuse(format!("This campaign pin has no {id}"));
        };
        let held = match self.balances(book, who) {
            Ok(held) => held,
            Err(reason) => return refuse(reason),
        };
        let state = &self.campaign["procedure_state"];
        let part = |key: &str| match &state[key] {
            Value::Null => json!({}),
            value => value.clone(),
        };
        let cards = match &state["cards"] {
            Value::Null => json!(rows(&book["cards"])),
            cards => cards.clone(),
        };
        let mut zones = part("zones");
        for seat in self.ids_of("pc") {
            for zone in rows(&book["zones"]) {
                let name = raw_text(&zone["id"]);
                let key = format!("{seat}/{name}");
                if zone["owner"] == "personal"
                    && zones.get(&name).is_none()
                    && zones.get(&key).is_none()
                {
                    zones[key] = json!(rows(&zone["initial"]));
                }
            }
        }
        let mut session = self.session(book, &held);
        let mut view = self.seat_view(book, who, &held);
        for key in ["dice", "pool", "blows", "wounds"] {
            let part = part(key);
            if truthy(&part) {
                session[key] = part.clone();
            }
            view[key] = part;
        }
        session["zones"] = zones.clone();
        session["cards"] = cards.clone();
        view["zones"] = zones;
        view["cards"] = cards;
        if let Some(seats) = view["seats"].as_array_mut() {
            // A foe has a seat here only when it is struck.
            seats.retain(|seat| seat["kind"] == "pc");
        }
        view["zone_meta"] = json!(rows(&book["zones"]));
        view["tracks"] = json!(by_id(&book["tracks"]));
        if ask.seated {
            for (key, value) in [("present", true), ("alive", true), ("ended", false)] {
                view[key] = json!(value);
            }
        }
        let mut command = json!({
            "schema": crate::executor::COMMAND_SCHEMA, "type": "play", "procedure": id,
            "actor": who, "inputs": inputs(book, &row, who, &held), "listeners": [],
            "break_after_pay": false,
            "facts": rows(&self.campaign["facts"]).iter().map(|fact| fact["id"].clone())
                .collect::<Vec<_>>(),
        });
        if let Some(foe) = self.by_id(ask.foe) {
            command["target"] = json!(ask.foe);
            command["inputs"] = json!({});
            let here = view["location"].clone();
            append(
                &mut view["seats"],
                json!({
                    "id": foe["id"], "name": foe["name"], "kind": foe["kind"],
                    "alive": Self::alive(foe), "location": here,
                    "hidden": truthy(&foe["data"]["hidden"]),
                }),
            );
        }
        command["view"] = view;
        if truthy(ask.command) {
            command["id"] = json!(raw_text(ask.command));
        }
        session["facts"] = json!(self.knows(who));
        let done = match self.run(&session, &command) {
            Ok(done) => done,
            Err(reason) => return refuse(reason),
        };
        if done["status"] != "completed" {
            return refuse("Action did not resolve");
        }
        self.settle_book(book, &row, who, &done)
    }

    /// Play one of the pinned rules as it is written.
    pub(super) fn play_plain(&mut self, who: &str, id: &str, ask: Ask) -> Play<Value> {
        let book = self.pool_book();
        self.play_rule(who, id, &book, ask)
    }

    // -- reading what it wrote ------------------------------------------------------------

    pub(super) fn balance_of(&self, who: &str, name: &str) -> Option<i64> {
        self.campaign["procedure_state"]["values"][slot(who, name)].as_i64()
    }

    /// The faces of the last dice thrown.
    pub(super) fn last_faces(&self) -> Vec<i64> {
        rows(&self.campaign["roll_log"])
            .last()
            .map(|row| rows(&row["dice"]).iter().map(whole).collect())
            .unwrap_or_default()
    }

    pub(super) fn last_roll(&mut self) -> Option<&mut Value> {
        self.campaign["roll_log"].as_array_mut()?.last_mut()
    }

    pub(super) fn written_pool(&self, who: &str) -> Value {
        json!(fields(&self.campaign["procedure_state"]["pool"][who]))
    }

    /// The number the die showed, and the total the rules made of it.
    pub(super) fn read_check(&self, played: &Value) -> Play<(i64, i64)> {
        let natural = [&played["outputs"]["natural"], &played["roll"]]
            .into_iter()
            .map(whole)
            .find(|face| *face != 0)
            .unwrap_or_else(|| self.last_faces().first().copied().unwrap_or(0));
        match output(played, "total") {
            Value::Null => refuse("the pin did not write the check total"),
            total => Ok((natural, whole(total))),
        }
    }

    /// Copy the balances and dice the rules wrote onto the sheet.
    pub(super) fn copy_to_sheet(&mut self, who: &str, seeded: Option<&Value>) {
        let written = self.written_pool(who);
        let kept = &self.campaign["procedure_state"]["pool"][who];
        let pool = if kept.is_object() && seeded != Some(&written) {
            written
        } else {
            // A cost is paid from the balances, and the pool is left as it was.
            let mut left = Map::new();
            for (name, held) in fields(&written) {
                let now = self.balance_of(who, &name).unwrap_or_else(|| whole(&held));
                if now > 0 {
                    left.insert(name, json!(now));
                }
            }
            Value::Object(left)
        };
        self.data_mut(who)["pool"] = pool;
        let dice = rows(&self.campaign["procedure_state"]["dice"][who]).to_vec();
        if !dice.is_empty() {
            let mut own = self.aligned_dice(who);
            for die in &mut own {
                let id = raw_text(&die["id"]);
                if let Some(now) = dice.iter().rfind(|row| raw_text(&row["id"]) == id) {
                    die["faces"] = rows(&now["faces"]).iter().map(face).collect();
                }
            }
            if !own.is_empty() {
                self.data_mut(who)["dice"] = json!(own);
            }
        }
        let points = self
            .balance_of(who, "face_points")
            .unwrap_or_else(|| whole(&self.data(who)["face_points"]));
        self.data_mut(who)["face_points"] = json!(points);
        for name in ["sanity", "dice_unlocked", "hp"] {
            if let Some(now) = self.balance_of(who, name) {
                self.data_mut(who)[name] = json!(now);
            }
        }
        self.add_unlocked_dice(who, &dice);
    }

    /// A die the rules have just unlocked appears on the sheet.
    fn add_unlocked_dice(&mut self, who: &str, written: &[Value]) {
        let unlocked = whole(&self.data(who)["dice_unlocked"]);
        if unlocked <= 0 {
            return;
        }
        let mut sheet = self.aligned_dice(who);
        for die in rows(&self.pool_book()["dice"]) {
            let id = raw_text(&die["id"]);
            if id.is_empty() || sheet.iter().any(|row| raw_text(&row["id"]) == id) {
                continue;
            }
            if sheet.len() as i64 >= unlocked {
                break;
            }
            let now = written
                .iter()
                .rfind(|row| raw_text(&row["id"]) == id)
                .unwrap_or(die);
            sheet.push(json!({
                "id": id, "faces": rows(&now["faces"]).iter().map(face).collect::<Vec<_>>(),
            }));
        }
        if !sheet.is_empty() {
            self.data_mut(who)["dice"] = json!(sheet);
        }
    }
}
