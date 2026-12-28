use crate::model::*;
use serde::Serialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};

#[derive(Debug, Serialize)]
pub struct Diagnostic {
    pub path: String,
    pub code: &'static str,
    pub message: String,
}
#[derive(Debug, Serialize, Default)]
pub struct Report {
    pub diagnostics: Vec<Diagnostic>,
    pub index: BTreeMap<String, String>,
    pub readers: BTreeMap<String, BTreeSet<String>>,
    pub affected: BTreeMap<String, BTreeSet<String>>,
    pub actions: BTreeMap<String, Vec<String>>,
    pub digest: Option<String>,
    pub plan: Option<Value>,
    /// Procedure document the installed host can publish. Absent when a step
    /// cannot be played there. It is not part of the ruleset digest.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub host: Option<Value>,
}
#[derive(Default)]
struct Checks {
    other_writes: BTreeSet<String>,
    report: Report,
    kinds: BTreeMap<String, &'static str>,
    numeric: BTreeSet<String>,
}
fn atom(id: &str) -> bool {
    !id.is_empty()
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}
fn scope_name(scope: Scope) -> &'static str {
    match scope {
        Scope::Character => "character",
        Scope::Party => "party",
        Scope::Object => "object",
        Scope::Location => "location",
        Scope::Global => "global",
    }
}
fn visibility_name(visibility: Visibility) -> &'static str {
    match visibility {
        Visibility::Owner => "owner",
        Visibility::Gm => "gm",
        Visibility::Public => "public",
    }
}
impl Checks {
    fn error(&mut self, path: &str, code: &'static str, message: impl Into<String>) {
        self.report.diagnostics.push(Diagnostic {
            path: path.into(),
            code,
            message: message.into(),
        })
    }
    fn register(&mut self, key: String, kind: &'static str, path: String) {
        if self.kinds.insert(key.clone(), kind).is_some() {
            self.error(&path, "DUPLICATE_ID", &key);
        }
        self.report.index.insert(key, path);
    }
    fn link(&mut self, src: &str, path: &str, key: &str, accepted: &[&str]) {
        if !self.kinds.get(key).is_some_and(|k| accepted.contains(k)) {
            self.error(
                path,
                "INVALID_REFERENCE",
                format!("{key} must refer to {}", accepted.join(" or ")),
            );
        } else {
            self.report
                .readers
                .entry(key.into())
                .or_default()
                .insert(src.into());
        }
    }
    fn amount(&mut self, src: &str, path: &str, a: &Amount) {
        let Some(raw) = a.read_key() else {
            return;
        };
        let opposed = raw
            .strip_prefix("aim.zone.")
            .map(|id| format!("actor.zone.{id}"));
        let k = opposed.as_deref().unwrap_or(raw);
        let accepted = &["value", "field", "resource", "track", "zone", "card"];
        if !self.kinds.contains_key(k) {
            self.link(src, path, k, accepted);
            return;
        }
        if !self.numeric.contains(k) {
            self.error(path, "NON_NUMERIC", k);
            return;
        }
        self.link(src, path, k, accepted);
    }
    fn guard(&mut self, src: &str, path: &str, guard: &Guard) {
        match guard {
            Guard::Compare { left, right, .. } => {
                self.amount(src, &format!("{path}/left"), left);
                self.amount(src, &format!("{path}/right"), right);
            }
            Guard::Fact { fact } => self.link(src, &format!("{path}/fact"), fact, &["fact"]),
            Guard::After { procedure } => {
                self.link(src, &format!("{path}/procedure"), procedure, &["procedure"])
            }
            Guard::All { of } => {
                for (index, guard) in of.iter().enumerate() {
                    self.guard(src, &format!("{path}/of/{index}"), guard);
                }
            }
        }
    }
    fn cost(&mut self, src: &str, path: &str, c: &Cost) {
        self.link(
            src,
            &format!("{path}/account"),
            &c.account,
            &["track", "resource"],
        );
        self.amount(src, &format!("{path}/amount"), &c.amount);
        if matches!(c.amount, Amount::Literal(n) if n < 0) {
            self.error(path, "NEGATIVE_COST", "Cost must be non-negative")
        }
    }
    fn effect(&mut self, src: &str, path: &str, e: &Effect) {
        match e {
            Effect::Assign { account, value } => {
                self.link(src, &format!("{path}/account"), account, &["resource"]);
                self.amount(src, &format!("{path}/value"), value);
            }
            Effect::AdjustOther { account, .. } => {
                self.link(
                    src,
                    &format!("{path}/account"),
                    account,
                    &["resource", "track"],
                );
                if !self.other_writes.contains(account)
                    || src.split('.').next() != account.split('.').next()
                {
                    self.error(
                        &format!("{path}/account"),
                        "OTHER_WRITE_DENIED",
                        "Enable other-seat changes on a personal resource or track",
                    );
                }
            }
            Effect::Adjust { account, delta } => {
                self.link(
                    src,
                    &format!("{path}/account"),
                    account,
                    &["track", "resource"],
                );
                self.amount(src, &format!("{path}/delta"), delta);
            }
            Effect::Call { procedure } => {
                self.link(src, &format!("{path}/procedure"), procedure, &["procedure"])
            }
            Effect::Apply { condition } => {
                self.link(src, &format!("{path}/condition"), condition, &["condition"])
            }
            Effect::Grant { fact } => self.link(src, &format!("{path}/fact"), fact, &["fact"]),
            Effect::Move { from, to, .. } => {
                self.link(src, &format!("{path}/from"), from, &["zone"]);
                self.link(src, &format!("{path}/to"), to, &["zone"]);
            }
            Effect::Face { die, account, .. } => {
                self.link(src, &format!("{path}/die"), die, &["die"]);
                self.link(src, &format!("{path}/account"), account, &["resource"]);
            }
            Effect::Pool => {}
            Effect::React {
                die,
                cost,
                defence,
                attribute,
                blow,
            } => {
                if let Some(die) = die {
                    self.link(src, &format!("{path}/die"), die, &["die"]);
                    if src.split('.').next() != die.split('.').next() {
                        self.error(
                            &format!("{path}/die"),
                            "INVALID_REFERENCE",
                            "Use a die owned by this actor",
                        );
                    }
                }
                if *cost == 0
                    || *defence == 0
                    || !crate::migration::atom(attribute)
                    || !crate::migration::atom(blow)
                {
                    self.error(path, "INVALID_REACTION", "Select a pool attribute and incoming action with a positive cost and defence");
                }
            }
            Effect::Strike {
                attribute,
                ac,
                damage,
                check,
            } => {
                if !crate::migration::atom(attribute) || *ac == 0 || *damage == 0 {
                    self.error(
                        path,
                        "INVALID_STRIKE",
                        "Select a pool attribute, positive difficulty and damage",
                    );
                }
                if let Some(rule) = check {
                    if let Err(reason) = rule.validate() {
                        self.error(&format!("{path}/check"), "INVALID_ROLL", reason);
                    }
                }
            }
        }
    }
    fn effects(&mut self, src: &str, path: &str, es: &[Effect]) {
        for (i, e) in es.iter().enumerate() {
            self.effect(src, &format!("{path}/{i}"), e)
        }
    }
    fn modifiers(&mut self, key: &str, path: &str, mods: &[Modifier]) {
        for (j, m) in mods.iter().enumerate() {
            let at = format!("{path}/modifiers/{j}");
            self.amount(
                key,
                &format!("{at}/target"),
                &Amount::read(m.target.clone()),
            );
            self.amount(key, &format!("{at}/delta"), &m.delta);
        }
    }
    fn value(&mut self, src: &str, path: &str, v: &TypedValue) {
        match v {
            TypedValue::Instrument(k) => self.link(src, path, k, &["die"]),
            TypedValue::Lookup(k) => self.link(src, path, k, &["table"]),
            _ => {}
        }
    }
}

/// Qualified names are owner.kind.local_id. The owner and template keys of
/// abilities are preserved even when several objects expose the same verb.
pub fn compile(doc: &Ruleset) -> Report {
    let mut c = Checks::default();
    let r = &doc.rules;
    let mut owners = BTreeSet::new();
    for (i, o) in r.owners.iter().enumerate() {
        let path = format!("/rules/owners/{i}");
        if !atom(&o.id) || !owners.insert(&o.id) {
            c.error(&format!("{path}/id"), "INVALID_OWNER", &o.id);
            continue;
        }
        // Scope is part of the saved owner. The index key reads it.
        c.register(
            format!("{}.owner.{}", o.id, scope_name(o.scope)),
            "owner",
            path,
        );
    }
    let mut windows = BTreeMap::new();
    macro_rules! register {
        ($($rows:ident => $kind:literal),* $(,)?) => {
            $(for (i, x) in r.$rows.iter().enumerate() {
                let path = format!("/rules/{}/{i}", stringify!($rows));
                if !owners.contains(&x.owner) {
                    c.error(&format!("{path}/owner"), "UNKNOWN_OWNER", &x.owner);
                }
                if !atom(&x.id) {
                    c.error(&format!("{path}/id"), "INVALID_ID", &x.id);
                }
                c.register(format!("{}.{}.{}", x.owner, $kind, x.id), $kind, path);
            })*
        };
    }
    register!(
        fields => "field",
        facts => "fact",
        values => "value",
        tracks => "track",
        resources => "resource",
        dice => "die",
        zones => "zone",
        cards => "card",
        decks => "deck",
        object_types => "type",
        templates => "template",
        places => "place",
        connections => "connection",
        climates => "climate",
        conditions => "condition",
        clocks => "clock",
        tables => "table",
        procedures => "procedure",
        actions => "action",
        seats => "seat",
    );
    macro_rules! each {
        ($rows:ident,$kind:literal,|$x:ident,$key:ident,$path:ident| $body:block) => {
            for (i, $x) in r.$rows.iter().enumerate() {
                let $key = &format!("{}.{}.{}", $x.owner, $kind, $x.id);
                let $path = &format!("/rules/{}/{i}", stringify!($rows));
                $body
            }
        };
    }
    for (rows, kind) in [(&r.fields, "field"), (&r.values, "value")] {
        for x in rows {
            let key = format!("{}.{kind}.{}", x.owner, x.id);
            if matches!(x.initial, TypedValue::Number(_)) {
                c.numeric.insert(key.clone());
            }
            c.value(
                &key,
                &format!("{}/initial", c.report.index[&key]),
                &x.initial,
            );
        }
    }
    for x in &r.values {
        if x.owner == "actor" {
            let key = format!("actor.card.{}", x.id);
            if !c.kinds.contains_key(&key) {
                c.numeric.insert(key.clone());
                c.register(key, "card", format!("/rules/values/{}", x.id));
            }
        }
    }
    for (i, x) in r.cards.iter().enumerate() {
        let key = format!("{}.card.{}", x.owner, x.id);
        c.numeric.insert(key);
        for icon in x.icons.keys() {
            if !atom(icon) {
                c.error(
                    &format!("/rules/cards/{i}/icons"),
                    "INVALID_BINDING",
                    "Choose a short icon name",
                );
            }
        }
    }
    for (rows, kind) in [(&r.tracks, "track"), (&r.resources, "resource")] {
        for x in rows {
            let key = format!("{}.{kind}.{}", x.owner, x.id);
            let character = r
                .owners
                .iter()
                .any(|o| o.id == x.owner && o.scope == Scope::Character);
            if x.per_character.is_some() && (kind != "track" || !character) {
                c.error(
                    &format!("{}/per_character", c.report.index[&key]),
                    "INVALID_BINDING",
                    "Only a character-owned track can be stored per character",
                );
            }
            if let Some(allowed) = x.other_write {
                let personal = character && (kind == "resource" || x.per_character == Some(true));
                if allowed && !personal {
                    c.error(
                        &format!("{}/other_write", c.report.index[&key]),
                        "INVALID_BINDING",
                        "Only a personal resource or track can allow other-seat changes",
                    );
                } else if allowed {
                    c.other_writes.insert(key.clone());
                }
            }
            if x.sheet.as_ref().is_some_and(|binding| {
                kind != "resource"
                    || binding.source.trim().is_empty()
                    || binding.field.trim().is_empty()
            }) {
                c.error(
                    &format!("{}/sheet", c.report.index[&key]),
                    "INVALID_BINDING",
                    "Select a numeric source and field on a resource",
                );
            }
            if x.sheet.is_some()
                && !r
                    .owners
                    .iter()
                    .any(|owner| owner.id == x.owner && owner.scope == Scope::Character)
            {
                c.error(
                    &format!("{}/sheet", c.report.index[&key]),
                    "INVALID_BINDING",
                    "A sheet binding belongs to each character",
                );
            }
            if (x.missing.is_some() || x.read.is_some()) && x.sheet.is_none() {
                c.error(
                    &format!("{}/sheet", c.report.index[&key]),
                    "INVALID_BINDING",
                    "Choose a sheet source before setting how it is read",
                );
            }
            if !(x.min..=x.max).contains(&x.initial) {
                c.error(
                    &format!("{}/initial", c.report.index[&key]),
                    "OUT_OF_RANGE",
                    "Initial balance is outside its bounds",
                )
            }
            c.numeric.insert(key);
        }
    }
    each!(dice, "die", |x, key, path| {
        if x.faces.is_empty() || x.faces.iter().any(|f| f.weight == 0) {
            c.error(&format!("{path}/faces"), "INVALID_FACES", key)
        }
        for (index, face) in x.faces.iter().enumerate() {
            if let FaceValue::Pips(pips) = &face.value {
                if pips.is_empty()
                    || pips
                        .iter()
                        .any(|(symbol, &count)| !atom(symbol) || count <= 0)
                    || crate::symbol_dice::checked_total(pips).is_err()
                {
                    c.error(
                        &format!("{path}/faces/{index}/value/pips"),
                        "INVALID_PIPS",
                        "Use a blank face or give each named symbol a positive pip count",
                    );
                }
            }
        }
    });
    each!(object_types, "type", |x, key, path| {
        for (i, id) in x.fields.iter().enumerate() {
            c.link(key, &format!("{path}/fields/{i}"), id, &["field"])
        }
    });
    each!(templates, "template", |x, key, path| {
        c.link(
            key,
            &format!("{path}/object_type"),
            &x.object_type,
            &["type"],
        );
        for (j, a) in x.abilities.iter().enumerate() {
            let p = format!("{path}/abilities/{j}");
            let id = format!("{key}.ability.{}", a.id);
            if !atom(&a.id) {
                c.error(&p, "INVALID_ID", &a.id)
            }
            c.register(id.clone(), "ability", p.clone());
            windows.insert(id.clone(), a.window);
            for (k, cost) in a.costs.iter().enumerate() {
                c.cost(&id, &format!("{p}/costs/{k}"), cost)
            }
            c.effects(&id, &format!("{p}/effects"), &a.effects);
        }
    });
    let mut usage: BTreeMap<&str, usize> = BTreeMap::new();
    each!(decks, "deck", |x, key, path| {
        c.link(key, &format!("{path}/zone"), &x.zone, &["zone"]);
        *usage.entry(&x.zone).or_default() += x.cards.len();
        for (j, card) in x.cards.iter().enumerate() {
            c.link(key, &format!("{path}/cards/{j}"), card, &["template"])
        }
    });
    each!(zones, "zone", |x, key, path| {
        c.numeric.insert(key.to_string());
        if !x.opposed_icons.is_empty()
            && (x.visibility != Visibility::Owner
                || !r
                    .owners
                    .iter()
                    .any(|o| o.id == x.owner && o.scope == Scope::Character)
                || x.opposed_icons.iter().any(|icon| !atom(icon))
                || x.opposed_icons.iter().collect::<BTreeSet<_>>().len() != x.opposed_icons.len())
        {
            c.error(
                &format!("{path}/opposed_icons"),
                "INVALID_BINDING",
                "Choose distinct icons on an owner-visible personal pile",
            );
        }
        c.register(
            format!("{key}.visibility.{}", visibility_name(x.visibility)),
            "visibility",
            format!("{path}/visibility"),
        );
        if usage.get(key.as_str()).copied().unwrap_or(0) > x.capacity as usize {
            c.error(path, "ZONE_FULL", key)
        }
        for (actor, cards) in &x.starts {
            if !atom(actor) || cards.iter().any(|card| !atom(card)) {
                c.error(
                    &format!("{path}/starts"),
                    "INVALID_BINDING",
                    "Choose starting cards for each actor on this pile",
                );
            }
        }
    });
    each!(places, "place", |x, key, path| {
        c.effects(key, &format!("{path}/on_enter"), &x.on_enter)
    });
    each!(connections, "connection", |x, key, path| {
        c.link(key, &format!("{path}/from"), &x.from, &["place"]);
        c.link(key, &format!("{path}/to"), &x.to, &["place"]);
        for (i, cost) in x.costs.iter().enumerate() {
            c.cost(key, &format!("{path}/costs/{i}"), cost)
        }
    });
    each!(climates, "climate", |x, key, path| {
        c.modifiers(key, path, &x.modifiers)
    });
    each!(conditions, "condition", |x, key, path| {
        c.modifiers(key, path, &x.modifiers);
        if x.turns == 0 {
            c.error(path, "ZERO_DURATION", key)
        }
    });
    each!(clocks, "clock", |x, key, path| {
        if x.segments == 0 {
            c.error(path, "EMPTY_CLOCK", key)
        }
        c.effects(key, &format!("{path}/complete"), &x.complete);
    });
    each!(tables, "table", |x, key, path| {
        let mut next = i128::from(x.min);
        for (j, b) in x.rows.iter().enumerate() {
            let p = format!("{path}/rows/{j}");
            if i128::from(b.low) != next || b.low > b.high {
                c.error(&p, "INVALID_BAND", "Expected contiguous, ordered bands")
            }
            c.value(key, &format!("{p}/result"), &b.result);
            next = i128::from(b.high) + 1;
        }
        if x.min > x.max || next != i128::from(x.max) + 1 {
            c.error(path, "TABLE_DOMAIN", key)
        }
    });
    each!(procedures, "procedure", |x, key, path| {
        if x.steps.is_empty() {
            c.error(path, "EMPTY_PROCEDURE", key)
        }
        if x.target.is_some() && x.access != Access::Player {
            c.error(
                &format!("{path}/target"),
                "INVALID_BINDING",
                "Only a player action selects a scene target",
            );
        }
        for (k, cost) in x.costs.iter().enumerate() {
            c.cost(key, &format!("{path}/costs/{k}"), cost);
        }
        if let Some(guard) = &x.available {
            c.guard(key, &format!("{path}/available"), guard);
        }
        let mut names = BTreeSet::new();
        let mut sums = BTreeSet::new();
        let mut totals = BTreeSet::new();
        let mut margins = BTreeSet::new();
        for (j, s) in x.steps.iter().enumerate() {
            let p = format!("{path}/steps/{j}");
            match s {
                Step::Choice {
                    seat,
                    prompt,
                    options,
                    participants,
                } => {
                    c.link(key, &format!("{p}/seat"), seat, &["seat"]);
                    if !participants.is_empty() {
                        if participants.len() < 2 {
                            c.error(
                                &format!("{p}/participants"),
                                "MISSING_PARTICIPANT",
                                "a simultaneous choice names at least two seats",
                            );
                        }
                        if !participants.iter().any(|who| who == seat) {
                            c.error(
                                &format!("{p}/seat"),
                                "INVALID_SEAT",
                                "the opening seat is one of the participants",
                            );
                        }
                        let mut seen = BTreeSet::new();
                        for (i, who) in participants.iter().enumerate() {
                            c.link(key, &format!("{p}/participants/{i}"), who, &["seat"]);
                            if !seen.insert(who) {
                                c.error(
                                    &format!("{p}/participants/{i}"),
                                    "DUPLICATE_PARTICIPANT",
                                    who,
                                );
                            }
                        }
                        for (i, option) in options.iter().enumerate() {
                            if !option.effects.is_empty() {
                                c.error(
                                    &format!("{p}/options/{i}/effects"),
                                    "SIMULTANEOUS_EFFECT",
                                    "a simultaneous choice continues after every seat answers",
                                );
                            }
                        }
                    }
                    if prompt.trim().is_empty() {
                        c.error(&format!("{p}/prompt"), "EMPTY_PROMPT", key);
                    }
                    if options.len() < 2 {
                        c.error(&format!("{p}/options"), "MISSING_ALTERNATIVE", key);
                    }
                    let mut ids = BTreeSet::new();
                    for (i, option) in options.iter().enumerate() {
                        let path = format!("{p}/options/{i}");
                        if !atom(&option.id) || !ids.insert(&option.id) {
                            c.error(&format!("{path}/id"), "INVALID_OPTION", &option.id);
                        }
                        if option.label.trim().is_empty() {
                            c.error(&format!("{path}/label"), "EMPTY_LABEL", key);
                        }
                        c.effects(key, &format!("{path}/effects"), &option.effects);
                    }
                }
                Step::Check {
                    die,
                    again,
                    against,
                    capture,
                    output,
                } => {
                    c.link(key, &format!("{p}/die"), die, &["die"]);
                    if r.dice.iter().any(|d| {
                        format!("{}.die.{}", d.owner, d.id) == *die
                            && d.faces
                                .iter()
                                .any(|f| !matches!(f.value, FaceValue::Number(_)))
                    }) {
                        c.error(&format!("{p}/die"), "NON_NUMERIC_DIE", die);
                    }
                    if let Some(at) = again {
                        if let Some(d) = r
                            .dice
                            .iter()
                            .find(|d| format!("{}.die.{}", d.owner, d.id) == *die)
                        {
                            let stops = d
                                .faces
                                .iter()
                                .any(|f| matches!(f.value, FaceValue::Number(n) if n < *at));
                            let grows = d
                                .faces
                                .iter()
                                .any(|f| matches!(f.value, FaceValue::Number(n) if n >= *at));
                            if !stops || !grows || *at == 0 {
                                c.error(
                                    &format!("{p}/again"),
                                    "INVALID_EXPANSION",
                                    "Choose a reachable threshold with a stopping face",
                                );
                            }
                        }
                    }
                    c.amount(key, &format!("{p}/against"), against);
                    for (field, name) in [("capture", capture), ("output", output)] {
                        if !atom(name) || !names.insert(name) {
                            c.error(&format!("{p}/{field}"), "INVALID_RESULT", name)
                        }
                    }
                }
                Step::Pay { cost } => c.cost(key, &format!("{p}/cost"), cost),
                Step::Effect { effect } => c.effect(key, &format!("{p}/effect"), effect),
                Step::Roll { die } => c.link(key, &format!("{p}/die"), die, &["die"]),
                Step::Sum { die, capture } => {
                    c.link(key, &format!("{p}/die"), die, &["die"]);
                    if r.dice.iter().any(|d| {
                        format!("{}.die.{}", d.owner, d.id) == *die
                            && d.faces
                                .iter()
                                .any(|f| !matches!(f.value, FaceValue::Number(_)))
                    }) {
                        c.error(&format!("{p}/die"), "NON_NUMERIC_DIE", die);
                    }
                    if !atom(capture) || !names.insert(capture) {
                        c.error(&format!("{p}/capture"), "INVALID_RESULT", capture);
                    }
                    sums.insert(capture.as_str());
                }
                Step::Add {
                    capture,
                    right,
                    output,
                } => {
                    if !sums.contains(capture.as_str()) {
                        c.error(&format!("{p}/capture"), "MISSING_RESULT", capture);
                    }
                    c.amount(key, &format!("{p}/right"), right);
                    if !atom(output) || !names.insert(output) {
                        c.error(&format!("{p}/output"), "INVALID_RESULT", output);
                    }
                    totals.insert(output.as_str());
                }
                Step::Margin {
                    left,
                    right,
                    capture,
                } => {
                    // A natural sum is the total. A sheet bonus writes a total first.
                    if !totals.contains(left.as_str()) && !sums.contains(left.as_str()) {
                        c.error(&format!("{p}/left"), "MISSING_RESULT", left);
                    }
                    c.amount(key, &format!("{p}/right"), right);
                    if !atom(capture) || !names.insert(capture) {
                        c.error(&format!("{p}/capture"), "INVALID_RESULT", capture);
                    }
                    margins.insert(capture.as_str());
                }
                Step::Pass { margin, output } => {
                    if !margins.contains(margin.as_str()) {
                        c.error(&format!("{p}/margin"), "MISSING_RESULT", margin);
                    }
                    if !atom(output) || !names.insert(output) {
                        c.error(&format!("{p}/output"), "INVALID_RESULT", output);
                    }
                }
                Step::Remember { amount, output } => {
                    c.amount(key, &format!("{p}/amount"), amount);
                    if !atom(output) || !names.insert(output) {
                        c.error(&format!("{p}/output"), "INVALID_RESULT", output);
                    }
                }
                Step::Travel { connection } => {
                    c.link(key, &format!("{p}/connection"), connection, &["connection"])
                }
                Step::Invoke {
                    ability, window, ..
                } => {
                    c.link(key, &format!("{p}/ability"), ability, &["ability"]);
                    if windows.get(ability) != Some(window) {
                        c.error(&format!("{p}/window"), "WINDOW_MISMATCH", ability)
                    }
                }
                Step::Tick { clock, amount } => {
                    c.link(key, &format!("{p}/clock"), clock, &["clock"]);
                    c.amount(key, &format!("{p}/amount"), amount)
                }
                Step::Lookup { table, input } => {
                    c.link(key, &format!("{p}/table"), table, &["table"]);
                    c.amount(key, &format!("{p}/input"), input)
                }
                Step::Compare {
                    left,
                    right,
                    pass,
                    fail,
                } => {
                    c.amount(key, &format!("{p}/left"), left);
                    c.amount(key, &format!("{p}/right"), right);
                    c.effects(key, &format!("{p}/pass"), pass);
                    c.effects(key, &format!("{p}/fail"), fail);
                }
                Step::When { output, pass, fail } => {
                    let ready = x.steps[..j].iter().any(|earlier| match earlier {
                        Step::Check { output: name, .. } | Step::Pass { output: name, .. } => {
                            name == output
                        }
                        Step::Hold { name, kind, .. } => name == output && kind == "boolean",
                        _ => false,
                    });
                    if !ready {
                        c.error(&format!("{p}/output"), "MISSING_RESULT", output);
                    }
                    c.effects(key, &format!("{p}/pass"), pass);
                    c.effects(key, &format!("{p}/fail"), fail);
                }
                Step::Diff { name, left, right } => {
                    if !atom(name) {
                        c.error(&format!("{p}/name"), "INVALID_RESULT", name);
                    }
                    c.amount(key, &format!("{p}/left"), left);
                    c.amount(key, &format!("{p}/right"), right);
                }
                Step::Hold { name, kind, .. } => {
                    if !atom(name) || (kind != "number" && kind != "boolean") {
                        c.error(&format!("{p}/name"), "INVALID_RESULT", name);
                    }
                }
                Step::WhenCalc { pass, fail, .. } => {
                    c.effects(key, &format!("{p}/pass"), pass);
                    c.effects(key, &format!("{p}/fail"), fail);
                }
            }
        }
    });
    let seats: BTreeMap<_, _> = r
        .seats
        .iter()
        .map(|x| (format!("{}.seat.{}", x.owner, x.id), x.role))
        .collect();
    let access: BTreeMap<_, _> = r
        .procedures
        .iter()
        .map(|x| (format!("{}.procedure.{}", x.owner, x.id), x.access))
        .collect();
    each!(seats, "seat", |x, key, path| {
        if x.role == Access::Helper {
            c.error(path, "INVALID_SEAT", key)
        }
    });
    each!(actions, "action", |x, key, path| {
        c.link(key, &format!("{path}/seat"), &x.seat, &["seat"]);
        c.link(
            key,
            &format!("{path}/procedure"),
            &x.procedure,
            &["procedure"],
        );
        if seats.get(&x.seat) != access.get(&x.procedure)
            || access.get(&x.procedure) == Some(&Access::Helper)
        {
            c.error(path, "ENTRY_FORBIDDEN", key);
        } else {
            c.report
                .actions
                .entry(x.seat.clone())
                .or_default()
                .push(key.clone());
        }
    });
    for (i, panel) in doc.presentation.panels.iter().enumerate() {
        let path = format!("/presentation/panels/{i}");
        if !seats.contains_key(&panel.seat) {
            c.error(&path, "UNKNOWN_SEAT", &panel.seat)
        }
        for (j, k) in panel.bindings.iter().enumerate() {
            if !c.kinds.contains_key(k)
                || c.kinds.get(k) == Some(&"action")
                    && !c
                        .report
                        .actions
                        .get(&panel.seat)
                        .is_some_and(|a| a.contains(k))
            {
                c.error(&format!("{path}/bindings/{j}"), "INVALID_BINDING", k)
            }
        }
    }
    for (i, entry) in r.book_entries.iter().enumerate() {
        let path = format!("/rules/book_entries/{i}");
        if !atom(&entry.chapter) || !atom(&entry.id) {
            c.error(
                &format!("{path}/id"),
                "INVALID_ID",
                format!("{}.{}", entry.chapter, entry.id),
            );
            continue;
        }
        c.register(
            format!("book.{}.{}", entry.chapter, entry.id),
            "entry",
            path,
        );
    }
    for (i, link) in r.book_links.iter().enumerate() {
        let path = format!("/rules/book_links/{i}");
        // Reference checks alone leave no index entry when the link is valid.
        c.register(
            format!(
                "link.{i}.{}.{}.{}",
                link.procedure, link.chapter, link.entry
            ),
            "link",
            path.clone(),
        );
        // The procedure reads the entry. Its own reference is checked separately.
        // A book with no procedures keeps its links as definitions. A book that
        // has procedures still has to name one of them.
        if !r.procedures.is_empty() && c.kinds.get(&link.procedure) != Some(&"procedure") {
            c.error(
                &format!("{path}/procedure"),
                "INVALID_REFERENCE",
                format!("{} must refer to procedure", link.procedure),
            );
        }
        c.link(
            &link.procedure,
            &format!("{path}/entry"),
            &format!("book.{}.{}", link.chapter, link.entry),
            &["entry"],
        );
    }
    // Direct readers retain the first edge for the inspector. The closure also
    // includes consumers reached through a helper, clock, place or ability.
    let modes: BTreeMap<_, _> = r
        .procedures
        .iter()
        .map(|p| {
            (
                format!("{}.procedure.{}", p.owner, p.id),
                p.automation_level,
            )
        })
        .collect();
    for (id, path) in &c.report.index {
        let mut pending = vec![id];
        let mut reached = BTreeSet::new();
        while let Some(next) = pending.pop() {
            if let Some(users) = c.report.readers.get(next) {
                for user in users {
                    if reached.insert(user.clone()) {
                        pending.push(user)
                    }
                }
            }
        }
        if reached.contains(id) && modes.contains_key(id) {
            c.report.diagnostics.push(Diagnostic {
                code: "UNBOUNDED_CALL",
                path: path.clone(),
                message: format!("Recursive procedure {id}"),
            });
        }
        if modes.get(id).is_some_and(|m| *m != Automation::Automated) {
            for caller in &reached {
                if modes.get(caller) == Some(&Automation::Automated) {
                    c.report.diagnostics.push(Diagnostic {
                        code: "EXTERNAL_DECISION",
                        path: format!("{}/automation_level", c.report.index[caller]),
                        message: format!("Automated procedure reaches {id}"),
                    });
                }
            }
        }
        if !reached.is_empty() {
            c.report.affected.insert(id.clone(), reached);
        }
    }
    if c.report.diagnostics.is_empty() {
        let mut plan = json!({"format":doc.format,"rules":doc.rules});
        plan.sort_all_objects();
        c.report.digest = Some(format!(
            "{:x}",
            Sha256::digest(serde_json::to_vec(&plan).unwrap())
        ));
        c.report.plan = Some(plan);
        if let Some(host) = crate::document::lower_host(doc) {
            c.report.host = Some(host);
        }
    } else {
        c.report.actions.clear()
    }
    c.report
}
