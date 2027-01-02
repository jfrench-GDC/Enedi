//! Each authored definition becomes one player procedure. The steps are the
//! ones procedures already have, plus `journey` for state only a journey keeps.
use super::state::{Guard, Scope};
use super::{
    Answer, Check, Cost, Deed, Effect, Fight, Harm, Item, Journeys, Move, Need, Sharper, Who,
};
use serde_json::{json, Value};
use std::collections::BTreeSet;

/// Names the rolls inside one procedure, so two effects never share a capture.
#[derive(Default)]
struct Names(usize);

impl Names {
    fn next(&mut self) -> String {
        self.0 += 1;
        format!("rolled-{}", self.0)
    }
}

fn roll(name: &str, count: i64, sides: i64) -> Value {
    json!({"op": "roll", "as": name, "count": {"lit": count}, "sides": sides, "mode": "sum"})
}

fn same(name: &str, value: &str) -> Value {
    json!({"calc": "eq", "of": [{"ref": name}, {"lit": value}]})
}

fn effects(book: &Journeys, list: &[Effect], names: &mut Names) -> Vec<Value> {
    let mut steps = Vec::new();
    let mut plain: Vec<&Effect> = Vec::new();
    let flush = |plain: &mut Vec<&Effect>, steps: &mut Vec<Value>| {
        if !plain.is_empty() {
            steps.push(json!({"op": "journey", "do": "apply", "effects": plain}));
            plain.clear();
        }
    };
    for effect in list {
        match effect {
            Effect::Change {
                dice: Some(dice), ..
            } => {
                flush(&mut plain, &mut steps);
                let name = names.next();
                steps.push(roll(&name, dice.count, dice.sides));
                steps.push(
                    json!({"op": "journey", "do": "apply", "effects": [effect], "roll": name}),
                );
            }
            Effect::Table { table } => {
                flush(&mut plain, &mut steps);
                let Some(table) = book.table(table) else {
                    continue;
                };
                let name = names.next();
                steps.push(roll(&name, table.dice.count, table.dice.sides));
                steps.push(json!({"op": "journey", "do": "row", "table": table.id, "roll": name}));
            }
            _ => plain.push(effect),
        }
    }
    flush(&mut plain, &mut steps);
    steps
}

fn check_steps(check: &Check) -> Vec<Value> {
    let mut steps =
        vec![json!({"op": "set", "name": "success", "type": "boolean", "value": {"lit": false}})];
    if let Some(uses) = &check.uses {
        let mut call = json!({"op": "call", "procedure": uses, "as": "check"});
        if !check.settled.is_empty() {
            call["settled"] = json!(check.settled);
        }
        steps.push(call);
        return steps;
    }
    let dice = check
        .dice
        .clone()
        .unwrap_or(super::Dice { count: 0, sides: 6 });
    let mut test = roll("check", dice.count, dice.sides);
    test["modifiers"] = check
        .plus
        .iter()
        .map(|id| json!({"label": id, "value": {"ref": format!("resource.{id}")}, "source": id}))
        .collect();
    test["against"] = match &check.opposed {
        Some(id) => {
            json!({"calc": "add", "of": [{"lit": check.against}, {"ref": format!("aim.resource.{id}")}]})
        }
        None => json!({"lit": check.against}),
    };
    steps.push(test);
    steps.push(json!({
        "op": "set", "name": "success", "type": "boolean",
        "value": {"calc": "gte", "of": [{"read": "check", "reading": "margin"}, {"lit": 0}]}
    }));
    steps
}

/// The parts of a deed after its cost. `hit` runs with the success effects.
/// `judged` means an earlier step has already set `success`.
fn body(
    book: &Journeys,
    deed: &Deed,
    judged: bool,
    hit: Vec<Value>,
    names: &mut Names,
) -> Vec<Value> {
    let mut steps = Vec::new();
    if let Some(boost) = &deed.boost {
        steps.push(json!({
            "op": "journey", "do": "boost", "resource": boost.resource,
            "max": boost.max, "adds": boost.adds, "prompt": deed.label
        }));
    }
    if let Some(check) = &deed.check {
        steps.extend(check_steps(check));
    }
    steps.extend(effects(book, &deed.gives, names));
    let mut won = hit;
    won.extend(effects(book, &deed.success, names));
    if !deed.says.trim().is_empty() {
        won.push(json!({"op": "journey", "do": "say", "text": deed.says}));
    }
    if deed.check.is_some() || judged {
        let mut lost: Vec<Value> = Vec::new();
        let back: Vec<&str> = deed
            .cost
            .iter()
            .filter(|cost| cost.refund)
            .map(|cost| cost.resource.as_str())
            .collect();
        if !back.is_empty() {
            lost.push(json!({"op": "journey", "do": "refund", "resources": back}));
        }
        lost.extend(effects(book, &deed.failure, names));
        if !won.is_empty() || !lost.is_empty() {
            steps.push(
                json!({"op": "branch", "when": {"ref": "success"}, "then": won, "else": lost}),
            );
        }
    } else {
        steps.extend(won);
    }
    if !deed.choose.is_empty() {
        let options: Vec<Value> = deed
            .choose
            .iter()
            .map(|pick| json!({"id": pick.id, "label": pick.label}))
            .collect();
        steps.push(json!({"op": "choice", "as": "pick", "type": "text",
                          "prompt": deed.label, "options": options}));
        for pick in &deed.choose {
            steps.push(json!({
                "op": "branch", "when": same("pick", &pick.id),
                "then": effects(book, &pick.gives, names), "else": []
            }));
        }
    }
    steps
}

fn costs(rows: &[Cost]) -> Vec<Value> {
    rows.iter()
        .map(|row| {
            let mut cost = json!({"resource": row.resource, "amount": row.amount});
            if let Some(when) = &row.when {
                cost["when"] = json!({"journey": Guard {
                    needs: vec![when.clone()], ..Guard::default()
                }});
            }
            cost
        })
        .collect()
}

/// Who a derived action may be aimed at.
#[derive(Clone, Copy, PartialEq)]
enum Aim {
    Nobody,
    Foe,
    Seat,
    /// A foe or another player's character.
    Anyone,
}

struct Made<'a> {
    kind: &'a str,
    deed: &'a Deed,
    guard: Guard,
    aim: Aim,
    steps: Vec<Value>,
}

fn row(made: Made) -> Value {
    let Made {
        kind,
        deed,
        mut guard,
        aim,
        mut steps,
    } = made;
    guard.needs.extend(deed.needs.iter().cloned());
    guard.quiet = deed.quiet;
    if deed.limit > 0 {
        guard.scope.limit = Some((deed.id.clone(), deed.limit));
    }
    if deed.limit > 0 || kind == "reward" {
        steps.push(json!({"op": "journey", "do": "count", "deed": deed.id}));
    }
    if steps.is_empty() {
        // The cost alone is a complete action.
        steps.push(json!({"op": "journey", "do": "apply", "effects": []}));
    }
    let mut out = json!({
        "id": format!("{kind}-{}", deed.id),
        "label": deed.label,
        "actor": "self",
        "player_action": true,
        "automation_level": "automated",
        "inputs": [],
        "outputs": if deed.check.is_some() || kind == "commit" {
            json!([{"name": "success", "type": "boolean"}])
        } else {
            json!([])
        },
        "available": {"journey": guard},
        "steps": steps,
        "journey": {"kind": kind, "from": deed.id},
    });
    if !deed.cost.is_empty() {
        out["cost"] = json!(costs(&deed.cost));
    }
    if aim != Aim::Nobody {
        out["target"] = json!("other_actor");
        out["journey"]["aims"] = json!(match aim {
            Aim::Seat => "seat",
            Aim::Anyone => "anyone",
            _ => "foe",
        });
    }
    out
}

fn scoped(scope: Scope) -> Guard {
    Guard {
        scope,
        ..Guard::default()
    }
}

fn harm_steps(harm: &Harm, to: &str, names: &mut Names) -> Vec<Value> {
    if harm.resource.is_empty() {
        return Vec::new();
    }
    let mut steps = Vec::new();
    let mut land = json!({"op": "journey", "do": "harm", "resource": harm.resource,
                          "amount": harm.amount, "to": to});
    if !harm.from.is_empty() {
        land["from"] = json!(harm.from);
    }
    if !harm.twice.is_empty() {
        land["twice"] = json!(harm.twice);
    }
    if !harm.times.is_empty() {
        land["times"] = json!(harm.times);
    }
    if harm.sharper != Sharper::All {
        land["sharper"] = json!(harm.sharper);
        land["highest"] = json!(harm.dice.as_ref().map_or(0, |dice| dice.count * dice.sides));
    }
    if !harm.less.is_empty() {
        land["less"] = json!(harm.less);
    }
    if harm.own {
        let name = names.next();
        let by = if to == "target" { "self" } else { "foe" };
        steps.push(json!({"op": "journey", "do": "dice", "by": by}));
        let mut own = roll(&name, 0, 6);
        own["count"] = json!({"ref": "own-dice"});
        own["sides"] = json!({"ref": "own-sides"});
        steps.push(own);
        land["own"] = json!(name);
    }
    if let Some(dice) = &harm.dice {
        let name = names.next();
        steps.push(roll(&name, dice.count, dice.sides));
        land["roll"] = json!(name);
    }
    steps.push(land);
    steps
}

fn travel(book: &Journeys, out: &mut Vec<Value>) {
    if book.travel.is_none() {
        return;
    }
    for place in &book.places {
        for way in &place.ways {
            let arrive = vec![json!({"op": "journey", "do": "apply",
                                     "effects": [Effect::Go { place: way.to.clone() }]})];
            out.push(row(Made {
                kind: "travel",
                deed: &way.deed,
                guard: scoped(Scope {
                    at: Some(place.id.clone()),
                    walks: !book.conflicts.is_empty(),
                    ..Scope::default()
                }),
                aim: Aim::Nobody,
                steps: body(book, &way.deed, false, arrive, &mut Names::default()),
            }));
        }
    }
}

fn plain(id: &str, label: String) -> Deed {
    Deed {
        id: id.into(),
        label,
        ..Deed::default()
    }
}

fn kit(book: &Journeys, out: &mut Vec<Value>) {
    for item in &book.items {
        if !item.slot.is_empty() {
            out.push(row(Made {
                kind: "equip",
                deed: &plain(&item.id, format!("Equip {}", item.label)),
                guard: Guard {
                    scope: Scope {
                        stowed: Some(item.id.clone()),
                        ..Scope::default()
                    },
                    fits: Some(item.id.clone()),
                    ..Guard::default()
                },
                aim: Aim::Nobody,
                steps: vec![json!({"op": "journey", "do": "equip", "item": item.id})],
            }));
            out.push(row(Made {
                kind: "stow",
                deed: &plain(&item.id, format!("Stow {}", item.label)),
                guard: scoped(Scope {
                    worn: Some(item.id.clone()),
                    ..Scope::default()
                }),
                aim: Aim::Nobody,
                steps: vec![json!({"op": "journey", "do": "stow", "item": item.id})],
            }));
        }
        if item.gift {
            out.push(row(Made {
                kind: "give",
                deed: &plain(&item.id, format!("Give {}", item.label)),
                guard: scoped(Scope {
                    stowed: Some(item.id.clone()),
                    ..Scope::default()
                }),
                aim: Aim::Seat,
                steps: vec![json!({"op": "journey", "do": "give", "item": item.id})],
            }));
        }
        if let Some(used) = &item.used {
            out.push(use_row(book, item, used));
        }
    }
}

fn use_row(book: &Journeys, item: &Item, used: &Deed) -> Value {
    let mut deed = used.clone();
    deed.id = item.id.clone();
    if deed.label.trim().is_empty() {
        deed.label = format!("Use {}", item.label);
    }
    let mut steps = Vec::new();
    if item.charges > 0 {
        steps.push(json!({"op": "journey", "do": "charge", "item": item.id}));
    }
    steps.extend(body(book, &deed, false, Vec::new(), &mut Names::default()));
    row(Made {
        kind: "use",
        deed: &deed,
        guard: scoped(Scope {
            worn: (!item.slot.is_empty()).then(|| item.id.clone()),
            charged: Some(item.id.clone()),
            ..Scope::default()
        }),
        aim: if aims_at_target(&deed) {
            Aim::Anyone
        } else {
            Aim::Nobody
        },
        steps,
    })
}

/// True when a deed does something to, or asks something of, a chosen target.
pub(super) fn aims_at_target(deed: &Deed) -> bool {
    let hits = |list: &[Effect]| {
        list.iter().any(|effect| {
            matches!(
                effect,
                Effect::Change {
                    who: Who::Target,
                    ..
                } | Effect::Status {
                    who: Who::Target,
                    ..
                } | Effect::Injure {
                    who: Who::Target,
                    ..
                } | Effect::Bond {
                    who: Who::Target,
                    ..
                } | Effect::Die { who: Who::Target }
                    | Effect::Gain {
                        who: Who::Target,
                        ..
                    }
                    | Effect::Lose {
                        who: Who::Target,
                        ..
                    }
                    | Effect::Token {
                        who: Who::Target,
                        ..
                    }
            )
        })
    };
    let asks = |need: &Need| {
        matches!(
            need,
            Need::Resource {
                who: Who::Target,
                ..
            } | Need::Status {
                who: Who::Target,
                ..
            }
        )
    };
    let calms = |list: &[Effect]| {
        list.iter()
            .any(|effect| matches!(effect, Effect::Calm { foe } if foe.is_empty()))
    };
    hits(&deed.gives)
        || calms(&deed.gives)
        || calms(&deed.success)
        || hits(&deed.success)
        || hits(&deed.failure)
        || deed.choose.iter().any(|pick| hits(&pick.gives))
        || deed.needs.iter().any(asks)
        || deed
            .check
            .as_ref()
            .is_some_and(|check| check.opposed.is_some())
}

fn foe_check_id(foe: &str, row: &Move) -> String {
    format!("foe-check-{foe}-{}", row.id)
}

/// The roll a foe makes, played with the foe's own numbers. What opposes it is
/// read from the character it strikes and handed in.
fn foe_check(foe: &str, row: &Move) -> Option<Value> {
    let check = row.check.as_ref().filter(|check| check.uses.is_none())?;
    let mut steps = check_steps(&Check {
        opposed: None,
        ..check.clone()
    });
    steps[1]["against"] = json!({"ref": "input.against"});
    Some(json!({
        "id": foe_check_id(foe, row), "label": row.label, "actor": "self",
        "player_action": false, "automation_level": "automated",
        "inputs": [{"name": "against", "type": "number"}],
        "outputs": [{"name": "success", "type": "boolean"}],
        "steps": steps,
    }))
}

fn foe_rolls(foe: &str, row: &Move, check: &Check, then: Vec<Value>) -> Vec<Value> {
    let mut call = json!({"op": "call", "as": "check", "by": "foe"});
    match &check.uses {
        Some(uses) => call["procedure"] = json!(uses),
        None => {
            call["procedure"] = json!(foe_check_id(foe, row));
            call["inputs"] = json!({"against": match &check.opposed {
                Some(id) => json!({"calc": "add", "of": [{"lit": check.against},
                                                         {"ref": format!("resource.{id}")}]}),
                None => json!({"lit": check.against}),
            }});
        }
    }
    vec![
        json!({"op": "set", "name": "success", "type": "boolean", "value": {"lit": false}}),
        call,
        json!({"op": "branch", "when": {"ref": "success"}, "then": then, "else": []}),
    ]
}

fn foe_move(book: &Journeys, foe: &str, row: &Move, names: &mut Names) -> Value {
    let fight = book.fight.as_ref().expect("a move belongs to a fight");
    let answers: Vec<_> = fight
        .defences
        .iter()
        .filter(|d| row.answers.is_empty() || row.answers.contains(&d.deed.id))
        .collect();
    let mut steps = Vec::new();
    if !answers.is_empty() {
        let ids: Vec<&str> = answers.iter().map(|d| d.deed.id.as_str()).collect();
        let mut ask = json!({"op": "journey", "do": "defend", "answers": ids, "prompt": row.label});
        if row.answered {
            ask["must"] = json!(true);
        }
        steps.push(ask);
        for defence in &answers {
            let held = body(book, &defence.deed, false, Vec::new(), names);
            if !held.is_empty() {
                steps.push(
                    json!({"op": "branch", "when": same("guard", &defence.deed.id),
                                  "then": held, "else": []}),
                );
            }
        }
    }
    steps.push(json!({"op": "journey", "do": "shield"}));
    for defence in &answers {
        let Some(harm) = &defence.harm else { continue };
        let back = harm_steps(harm, "target", names);
        steps.push(json!({"op": "branch", "then": back, "else": [], "when":
            {"all": [same("guard", &defence.deed.id), {"ref": "held"}]}}));
    }
    let mut lands = Vec::new();
    if let Some(harm) = &row.harm {
        lands.extend(harm_steps(harm, "self", names));
    }
    lands.extend(effects(book, &row.gives, names));
    steps.push(json!({"op": "branch", "when": {"ref": "avoided"}, "then": [], "else": lands}));
    if let Some(check) = &row.check {
        steps = foe_rolls(foe, row, check, steps);
    }
    json!({"op": "branch", "when": same("move", &format!("{foe}/{}", row.id)),
           "then": steps, "else": []})
}

/// Every move any foe could make. Only the one it has drawn plays.
fn foe_moves(book: &Journeys, fight: &Fight, names: &mut Names) -> Vec<Value> {
    let mut steps = Vec::new();
    for foe in &fight.foes {
        for one in &foe.moves {
            steps.push(foe_move(book, &foe.id, one, names));
        }
    }
    steps
}

fn fight(book: &Journeys, out: &mut Vec<Value>) {
    let Some(fight) = &book.fight else {
        return;
    };
    for attack in &fight.attacks {
        let mut names = Names::default();
        let mut steps = Vec::new();
        if attack.aims {
            steps.push(json!({"op": "journey", "do": "part", "prompt": attack.deed.label}));
        }
        let hit = harm_steps(&attack.harm, "target", &mut names);
        steps.extend(body(book, &attack.deed, false, hit, &mut names));
        // The foe's roll leaves its own result, so the attack's is put back.
        let keep = |name: &str, from: &str| json!({"op": "set", "name": name, "type": "boolean", "value": {"ref": from}});
        let judged = attack.deed.check.is_some();
        let mut back = Vec::new();
        if judged {
            back.push(keep("landed", "success"));
        }
        back.push(json!({"op": "journey", "do": "foe", "answer": true}));
        back.extend(foe_moves(book, fight, &mut names));
        if judged {
            back.push(keep("success", "landed"));
        }
        match attack.answered {
            Answer::Never => {}
            Answer::Hit if judged => steps.push(
                json!({"op": "branch", "when": {"ref": "success"}, "then": back, "else": []}),
            ),
            _ => steps.extend(back),
        }
        out.push(row(Made {
            kind: "attack",
            deed: &attack.deed,
            guard: scoped(Scope {
                worn: (!attack.weapon.is_empty()).then(|| attack.weapon.clone()),
                ..Scope::default()
            }),
            aim: Aim::Foe,
            steps,
        }));
    }
    for foe in &fight.foes {
        out.extend(foe.moves.iter().filter_map(|one| foe_check(&foe.id, one)));
    }
    if !fight.answers() && fight.foes.iter().any(|foe| !foe.moves.is_empty()) {
        let mut steps = vec![json!({"op": "journey", "do": "foe"})];
        steps.extend(foe_moves(book, fight, &mut Names::default()));
        let label = if fight.turn_label.trim().is_empty() {
            "Let a foe act".to_string()
        } else {
            fight.turn_label.clone()
        };
        out.push(row(Made {
            kind: "foe",
            deed: &plain("turn", label),
            guard: scoped(Scope {
                foe: true,
                ..Scope::default()
            }),
            aim: Aim::Nobody,
            steps,
        }));
    }
}

fn cards(book: &Journeys, out: &mut Vec<Value>) {
    let Some(cards) = &book.cards else {
        return;
    };
    for draw in &cards.draws {
        let mut steps =
            vec![json!({"op": "draw", "from": draw.from, "to": draw.to, "count": draw.count})];
        steps.extend(body(
            book,
            &draw.deed,
            false,
            Vec::new(),
            &mut Names::default(),
        ));
        out.push(row(Made {
            kind: "draw",
            deed: &draw.deed,
            guard: Guard {
                space: Some(draw.to.clone()),
                stock: Some(draw.from.clone()),
                ..Guard::default()
            },
            aim: Aim::Nobody,
            steps,
        }));
    }
    for play in &cards.plays {
        let mut steps =
            vec![json!({"op": "move", "card": play.card, "from": play.from, "to": play.to})];
        steps.extend(body(
            book,
            &play.deed,
            false,
            Vec::new(),
            &mut Names::default(),
        ));
        out.push(row(Made {
            kind: "play",
            deed: &play.deed,
            guard: Guard {
                scope: Scope {
                    pile: Some((play.from.clone(), play.card.clone())),
                    ..Scope::default()
                },
                space: Some(play.to.clone()),
                ..Guard::default()
            },
            aim: if aims_at_target(&play.deed) {
                Aim::Anyone
            } else {
                Aim::Nobody
            },
            steps,
        }));
    }
    for market in &cards.markets {
        let mut steps = vec![
            json!({"op": "journey", "do": "buy", "market": market.deed.id, "prompt": market.deed.label}),
        ];
        steps.extend(body(
            book,
            &market.deed,
            false,
            Vec::new(),
            &mut Names::default(),
        ));
        out.push(row(Made {
            kind: "buy",
            deed: &market.deed,
            guard: Guard {
                market: Some(market.deed.id.clone()),
                space: Some(market.to.clone()),
                ..Guard::default()
            },
            aim: Aim::Nobody,
            steps,
        }));
    }
    for commit in &cards.commits {
        let mut steps = vec![
            json!({"op": "journey", "do": "commit", "commit": commit.deed.id, "prompt": commit.deed.label}),
        ];
        steps.extend(body(
            book,
            &commit.deed,
            true,
            Vec::new(),
            &mut Names::default(),
        ));
        out.push(row(Made {
            kind: "commit",
            deed: &commit.deed,
            guard: scoped(Scope {
                pile: Some((commit.from.clone(), String::new())),
                ..Scope::default()
            }),
            aim: if commit.opposes.is_empty() && !aims_at_target(&commit.deed) {
                Aim::Nobody
            } else {
                Aim::Foe
            },
            steps,
        }));
    }
    for pass in &cards.passes {
        let mut steps = vec![
            json!({"op": "journey", "do": "pass", "pass": pass.deed.id, "prompt": pass.deed.label}),
        ];
        steps.extend(body(
            book,
            &pass.deed,
            false,
            Vec::new(),
            &mut Names::default(),
        ));
        out.push(row(Made {
            kind: "pass",
            deed: &pass.deed,
            guard: scoped(Scope {
                pile: Some((pass.from.clone(), String::new())),
                ..Scope::default()
            }),
            aim: Aim::Seat,
            steps,
        }));
    }
}

/// An attempt nobody wrote, and a second action for going by a ruling again.
fn attempts(book: &Journeys, out: &mut Vec<Value>) {
    for attempt in &book.attempts {
        for again in [false, true] {
            if again && !attempt.kept {
                continue;
            }
            let mut names = Names::default();
            let steps = crate::scenes::steps(attempt, again, &check_steps, &mut |list| {
                effects(book, list, &mut names)
            });
            let label = match again {
                true => format!("{}, as ruled before", attempt.label),
                false => attempt.label.clone(),
            };
            let mut deed = plain(&attempt.id, label);
            deed.needs = attempt.needs.clone();
            let mut made = row(Made {
                kind: if again { "again" } else { "attempt" },
                deed: &deed,
                guard: scoped(Scope {
                    at: (!attempt.place.is_empty()).then(|| attempt.place.clone()),
                    ruled: again.then(|| attempt.id.clone()),
                    ..Scope::default()
                }),
                aim: Aim::Nobody,
                steps,
            });
            made["outputs"] = json!([{"name": "success", "type": "boolean"}]);
            out.push(made);
        }
    }
}

/// What a player may add to the story, and a second action for putting
/// something they said another way.
fn scenes(book: &Journeys, out: &mut Vec<Value>) {
    for scene in &book.scenes {
        for again in [false, true] {
            let mut names = Names::default();
            let steps =
                crate::telling::steps(scene, again, &mut |list| effects(book, list, &mut names));
            let label = match again {
                true => format!("{}: put it another way", scene.label),
                false => scene.label.clone(),
            };
            let mut deed = plain(&scene.id, label);
            let mut scope = Scope::default();
            if again {
                scope.spoke = Some(scene.id.clone());
            } else {
                deed.needs = scene.needs.clone();
                deed.cost = scene.cost.clone();
                scope.at = (!scene.place.is_empty()).then(|| scene.place.clone());
                scope.speaks = Some(scene.id.clone());
            }
            let mut made = row(Made {
                kind: if again { "reword" } else { "scene" },
                deed: &deed,
                guard: scoped(scope),
                aim: Aim::Nobody,
                steps,
            });
            made["outputs"] = json!([{"name": "success", "type": "boolean"}]);
            out.push(made);
        }
    }
}

/// Tending an injury, helping the dying, bringing back the dead and going on as
/// somebody else. Only what the author wrote is there to be done.
fn lives(book: &Journeys, out: &mut Vec<Value>) {
    use crate::body::part;
    let mut made = |kind: &'static str, id: &str, deed: &Deed, scope, asks: &str, does: &str| {
        let mut deed = deed.clone();
        deed.id = id.into();
        let hit = vec![part(does, id)];
        let mut steps = vec![part(asks, id)];
        steps.extend(body(book, &deed, false, hit, &mut Names::default()));
        out.push(row(Made {
            kind,
            deed: &deed,
            guard: scoped(scope),
            aim: Aim::Nobody,
            steps,
        }));
    };
    for injury in &book.injuries {
        if let Some(care) = &injury.care {
            let scope = Scope {
                tends: Some(injury.id.clone()),
                ..Scope::default()
            };
            made("care", &injury.id, care, scope, "injury", "mend");
        }
    }
    let Some(rules) = &book.body else { return };
    for (kind, deed, dead) in [
        ("help", &rules.help, false),
        ("revive", &rules.revive, true),
    ] {
        if let Some(deed) = deed {
            let scope = Scope {
                fallen: Some(dead),
                ..Scope::default()
            };
            let asks = if dead { "dead" } else { "dying" };
            made(kind, asks, deed, scope, asks, kind);
        }
    }
    if book.heirs.is_empty() {
        return;
    }
    let mut steps = vec![part("heir", ""), part("name", ""), part("follow", "")];
    let mut names = Names::default();
    for heir in &book.heirs {
        let gives = effects(book, &heir.gives, &mut names);
        if !gives.is_empty() {
            steps.push(json!({"op": "branch", "when": same("heir", &heir.id),
                "then": gives, "else": []}));
        }
    }
    out.push(row(Made {
        kind: "follow",
        deed: &plain("heir", "Go on as somebody else".into()),
        guard: scoped(Scope {
            dead: true,
            ..Scope::default()
        }),
        aim: Aim::Nobody,
        steps,
    }));
}

/// Taking up a career, serving in it and leaving it, what it sells, and what
/// trying enough has taught.
fn careers(book: &Journeys, out: &mut Vec<Value>) {
    use crate::careers::part;
    let mut made = |kind: &'static str, id: &str, deed: &Deed, scope, hit, after: Option<Value>| {
        let mut deed = deed.clone();
        deed.id = id.into();
        let mut steps = body(book, &deed, false, hit, &mut Names::default());
        steps.extend(after);
        out.push(row(Made {
            kind,
            deed: &deed,
            guard: scoped(scope),
            aim: Aim::Nobody,
            steps,
        }));
    };
    for career in &book.careers {
        let id = &career.id;
        let named = |id: &str| Some(id.to_string());
        let usual = plain(id, format!("Become {}", career.label));
        let scope = Scope {
            joins: named(id),
            ..Scope::default()
        };
        let deed = career.joins.as_ref().unwrap_or(&usual);
        made("join", id, deed, scope, vec![part("join", id)], None);
        if let Some(deed) = &career.serves {
            let scope = Scope {
                serves: named(id),
                ..Scope::default()
            };
            let mut term = part("term", id);
            term["checked"] = json!(deed.check.is_some());
            made("serve", id, deed, scope, Vec::new(), Some(term));
        }
        let usual = plain(id, format!("Leave {}", career.label));
        let scope = Scope {
            leaves: named(id),
            ..Scope::default()
        };
        let deed = career.leaves.as_ref().unwrap_or(&usual);
        made("leave", id, deed, scope, vec![part("leave", id)], None);
    }
    for advance in &book.advances {
        let id = &advance.deed.id;
        let scope = Scope {
            advances: Some(id.clone()),
            ..Scope::default()
        };
        let hit = vec![part("take", id)];
        made("advance", id, &advance.deed, scope, hit, None);
    }
    for study in &book.studies {
        let id = &study.deed.id;
        let scope = Scope {
            studies: Some(id.clone()),
            ..Scope::default()
        };
        let hit = vec![part("learn", id)];
        made("study", id, &study.deed, scope, hit, None);
    }
}

/// Learning a power, making it ready, using it and letting it go.
fn powers(book: &Journeys, out: &mut Vec<Value>) {
    use crate::powers::{begun, part, Onto};
    let mut made = |kind: &'static str, id: &str, deed: &Deed, aim, steps| {
        let mut deed = deed.clone();
        deed.id = id.into();
        let scope = Scope {
            power: Some((kind.into(), id.into())),
            ..Scope::default()
        };
        out.push(row(Made {
            kind,
            deed: &deed,
            guard: scoped(scope),
            aim,
            steps,
        }));
    };
    for power in &book.powers {
        let id = &power.deed.id;
        let whole = |deed: &Deed, hit| body(book, deed, false, hit, &mut Names::default());
        if let Some(deed) = &power.learns {
            let steps = whole(deed, vec![part("learn", id)]);
            made("learn", id, deed, Aim::Nobody, steps);
        }
        if let Some(deed) = &power.prepares {
            let steps = whole(deed, vec![part("ready", id)]);
            made("ready", id, deed, Aim::Nobody, steps);
        }
        let held = power.charge > 0 || power.holds.is_some();
        let mut steps = vec![part("whom", id), part("use", id)];
        let hit = if held {
            vec![part("hold", id)]
        } else {
            Vec::new()
        };
        steps.extend(whole(&begun(power), hit));
        steps.push(part("rest", id));
        let aim = match power.onto {
            Onto::Foe => Aim::Foe,
            _ => Aim::Nobody,
        };
        made("power", id, &power.deed, aim, steps);
        if held {
            let deed = plain(id, format!("Let go: {}", power.deed.label));
            let steps = vec![part("which", id), part("drop", id)];
            made("drop", id, &deed, Aim::Nobody, steps);
        }
    }
}

/// Beginning a conflict, coming into one, each move in it and the ways out.
fn conflicts(book: &Journeys, out: &mut Vec<Value>) {
    use crate::conflicts::part;
    for conflict in &book.conflicts {
        let id = &conflict.id;
        let mut made = |kind: &'static str, name: &str, deed: &Deed, steps: Vec<Value>| {
            let mut deed = deed.clone();
            let made = name.to_string();
            deed.id = match name {
                "" => id.clone(),
                name => format!("{id}-{name}"),
            };
            out.push(row(Made {
                kind,
                deed: &deed,
                guard: scoped(Scope {
                    conflict: Some((kind.into(), id.clone(), made)),
                    ..Scope::default()
                }),
                aim: Aim::Nobody,
                steps,
            }));
        };
        let whole = |deed: &Deed, hit| body(book, deed, false, hit, &mut Names::default());
        // Which one this is about is settled before anything happens in it.
        let within = |rest: Vec<Value>| {
            let mut steps = vec![part("now", id)];
            steps.extend(rest);
            steps
        };
        if let Some(deed) = &conflict.begins {
            made("begin", "", deed, whole(deed, vec![part("begin", id)]));
        }
        if let Some(deed) = &conflict.joins {
            let mut steps = vec![part("which", id)];
            steps.extend(whole(deed, vec![part("enter", id)]));
            made("enter", "", deed, steps);
        }
        for one in &conflict.moves {
            let mut steps = whole(&one.deed, Vec::new());
            let mut step = part("move", id);
            step["move"] = json!(one.deed.id);
            steps.push(step);
            made("move", &one.deed.id, &one.deed, within(steps));
        }
        if let Some(deed) = &conflict.leaves {
            made(
                "quit",
                "",
                deed,
                within(whole(deed, vec![part("quit", id)])),
            );
        }
        if let Some(deed) = &conflict.yields {
            made(
                "yield",
                "",
                deed,
                within(whole(deed, vec![part("yield", id)])),
            );
        }
    }
}

/// Beginning a project, working on one and helping with one, and time away.
fn projects(book: &Journeys, out: &mut Vec<Value>) {
    use crate::projects::part;
    let mut made = |kind: &'static str, id: &str, deed: &Deed, steps: Vec<Value>| {
        let mut deed = deed.clone();
        deed.id = id.into();
        out.push(row(Made {
            kind,
            deed: &deed,
            guard: scoped(Scope {
                project: Some((kind.into(), id.into())),
                ..Scope::default()
            }),
            aim: Aim::Nobody,
            steps,
        }));
    };
    let whole = |deed: &Deed, hit| body(book, deed, false, hit, &mut Names::default());
    let timed = |id: &str, mut steps: Vec<Value>| {
        if book.time_away.is_some() {
            steps.insert(0, part("spend", id));
            steps.push(part("over", id));
        }
        steps
    };
    for row in &book.projects {
        let id = &row.id;
        if let Some(deed) = &row.begins {
            made("plan", id, deed, whole(deed, vec![part("plan", id)]));
        }
        let mut steps = whole(&row.work, Vec::new());
        steps.push(part("work", id));
        made("labour", id, &row.work, timed(id, steps));
        if let Some(deed) = &row.helps {
            let mut steps = vec![part("whose", id)];
            steps.extend(whole(deed, vec![part("assist", id)]));
            made("assist", id, deed, timed(id, steps));
        }
        if let Some(deed) = &row.resumes {
            made("resume", id, deed, whole(deed, vec![part("resume", id)]));
        }
    }
    let Some(row) = &book.time_away else { return };
    let time = "time";
    if let Some(deed) = &row.begins {
        made("away", time, deed, whole(deed, vec![part("away", time)]));
    }
    for deed in &row.pastimes {
        made(
            "while",
            &deed.id,
            deed,
            timed(&deed.id, whole(deed, Vec::new())),
        );
    }
    let rest = plain(
        time,
        format!("Nothing more this {}", row.label.to_lowercase()),
    );
    let steps = vec![part("rest", time), part("over", time)];
    made("rest", time, &rest, steps);
    if let Some(deed) = &row.returns {
        made("back", time, deed, whole(deed, vec![part("back", time)]));
    }
}

/// Putting a power together and using it, or working one out to keep.
fn crafts(book: &Journeys, out: &mut Vec<Value>) {
    use crate::crafts::{part, picks};
    use crate::powers::Onto;
    for craft in &book.crafts {
        let id = &craft.deed.id;
        let mut steps = Vec::new();
        if craft.works_out.is_some() {
            steps.push(part("start", id));
        }
        steps.extend(picks(craft));
        steps.extend(["whom", "approve", "terms"].map(|name| part(name, id)));
        let hit = vec![part("work", id)];
        let mut rest = body(book, &craft.deed, false, hit, &mut Names::default());
        for step in rest.iter_mut().filter(|step| step["as"] == "check") {
            let base = step["against"].take();
            step["against"] = json!({"calc": "add", "of": [base, {"ref": "harder"}]});
            if let Some(adds) = step["modifiers"].as_array_mut() {
                adds.push(
                    json!({"label": craft.deed.label, "value": {"ref": "adds"}, "source": id}),
                );
            }
        }
        steps.extend(rest);
        // The price is known once it is put together, so it is paid then.
        let mut deed = craft.deed.clone();
        deed.cost = Vec::new();
        out.push(row(Made {
            kind: "craft",
            deed: &deed,
            guard: Guard::default(),
            aim: match craft.onto {
                Onto::Foe => Aim::Foe,
                _ => Aim::Nobody,
            },
            steps,
        }));
        let Some(deed) = &craft.works_out else {
            continue;
        };
        let mut deed = deed.clone();
        deed.id.clone_from(id);
        let mut steps = picks(craft);
        steps.extend([part("approve", id), part("name", id)]);
        let hit = vec![part("keep", id)];
        steps.extend(body(book, &deed, false, hit, &mut Names::default()));
        out.push(row(Made {
            kind: "work",
            deed: &deed,
            guard: scoped(Scope {
                works: true,
                ..Scope::default()
            }),
            aim: Aim::Nobody,
            steps,
        }));
    }
}

/// Making a bond, using one, and the rolls that call one in.
fn bonds(book: &Journeys, out: &mut Vec<Value>) {
    use crate::bonds::part;
    let words = |bond: &str, asks: &str| {
        let mut step = part("words", bond);
        step["prompt"] = json!(asks);
        step
    };
    let whom = |does: &str, id: &str, label: &str| {
        let mut step = part(does, id);
        step["prompt"] = json!(format!("{label}: with whom?"));
        step
    };
    let mut made = |kind: &'static str, deed: &Deed, scope, steps| {
        out.push(row(Made {
            kind,
            deed,
            guard: scoped(scope),
            aim: Aim::Nobody,
            steps,
        }));
    };
    for bond in &book.bonds {
        let Some(deed) = &bond.made else { continue };
        let mut deed = deed.clone();
        deed.id = bond.id.clone();
        let mut steps = vec![whom("with", &bond.id, &deed.label)];
        if !bond.asks.trim().is_empty() {
            steps.push(words(&bond.id, &bond.asks));
        }
        if bond.agreed {
            steps.push(part("agree", &bond.id));
        }
        let hit = vec![part("make", &bond.id)];
        steps.extend(body(book, &deed, bond.agreed, hit, &mut Names::default()));
        let scope = Scope {
            binds: Some(bond.id.clone()),
            ..Scope::default()
        };
        made("bind", &deed, scope, steps);
    }
    for claim in &book.claims {
        let mut names = Names::default();
        let id = &claim.deed.id;
        let mut steps = vec![whom("whom", id, &claim.deed.label)];
        if !claim.asks.trim().is_empty() {
            steps.push(words(&claim.bond, &claim.asks));
        }
        steps.push(part("spend", id));
        // What follows a roll waits for the answer, and so does the end.
        let mut deed = claim.deed.clone();
        let (success, says) = (
            std::mem::take(&mut deed.success),
            std::mem::take(&mut deed.says),
        );
        let mut then = Vec::new();
        for pick in &claim.answers {
            let gives = effects(book, &pick.gives, &mut names);
            if !gives.is_empty() {
                then.push(json!({"op": "branch", "when": same("reply", &pick.id),
                    "then": gives, "else": []}));
            }
        }
        then.extend(effects(book, &success, &mut names));
        if !says.trim().is_empty() {
            then.push(json!({"op": "journey", "do": "say", "text": says}));
        }
        if claim.ends {
            then.push(part("end", id));
        }
        let hit = match claim.answers.is_empty() {
            true => then,
            false => vec![
                part("reply", id),
                part("settle", id),
                json!({"op": "branch", "when": {"ref": "holds"}, "then": then, "else":
                    [{"op": "journey", "do": "say", "text": "That no longer counts."}]}),
            ],
        };
        steps.extend(body(book, &deed, false, hit, &mut names));
        let scope = Scope {
            claims: Some(id.clone()),
            ..Scope::default()
        };
        made("claim", &claim.deed, scope, steps);
    }
    for due in &book.dues {
        let mut called = part("due", &due.deed.id);
        called["roll"] = json!("called");
        let mut steps = vec![roll("called", 1, due.sides), called];
        let hit = Vec::new();
        steps.extend(body(book, &due.deed, true, hit, &mut Names::default()));
        let scope = Scope {
            owes: Some(due.bond.clone()),
            ..Scope::default()
        };
        made("due", &due.deed, scope, steps);
    }
}

/// Procedures that only someone who was granted them may use.
pub fn granted_procedures(book: &Journeys) -> BTreeSet<String> {
    let mut out: BTreeSet<String> = book
        .items
        .iter()
        .flat_map(|item| item.grants.iter().cloned())
        .collect();
    super::check::each_effect(book, &mut |_, effect| {
        if let Effect::Grant { ability, .. } = effect {
            out.insert(ability.clone());
        }
    });
    out
}

/// What a character must have before a check whose questions are already
/// answered can start: what the check itself asks, and what each settled answer
/// asks. Without this a player short of the answer would be asked for another.
fn settled_needs(procedures: &[Value], steps: &Value) -> Vec<(String, Value)> {
    let mut out = Vec::new();
    for call in steps.as_array().into_iter().flatten() {
        let Some(settled) = call["settled"].as_object().filter(|rows| !rows.is_empty()) else {
            continue;
        };
        let Some(check) = procedures.iter().find(|row| row["id"] == call["procedure"]) else {
            continue;
        };
        if on_the_sheet(&check["available"]) {
            out.push((String::new(), check["available"].clone()));
        }
        for step in check["steps"].as_array().into_iter().flatten() {
            let Some(answer) = step["as"].as_str().and_then(|name| settled.get(name)) else {
                continue;
            };
            let options = step["options"].as_array().into_iter().flatten();
            for row in options.filter(|row| row["id"] == *answer || row["label"] == *answer) {
                if on_the_sheet(&row["when"]) {
                    let label = row["label"].as_str().unwrap_or("").to_string();
                    out.push((label, row["when"].clone()));
                }
            }
        }
    }
    out
}

/// Whether a condition reads nothing but the character's own balances, so it
/// can be told before the check has begun.
fn on_the_sheet(node: &Value) -> bool {
    fn clean(node: &Value) -> bool {
        match node {
            Value::Object(map) => map.iter().all(|(key, value)| match key.as_str() {
                "ref" => value.as_str().is_some_and(|id| id.starts_with("resource.")),
                "read" | "journey" => false,
                _ => clean(value),
            }),
            Value::Array(rows) => rows.iter().all(clean),
            _ => true,
        }
    }
    !node.is_null() && clean(node)
}

/// The document the table runs. A document with no journeys is unchanged, and
/// expanding twice changes nothing more.
pub fn expand(doc: &Value) -> Result<Value, String> {
    let Some(book) = Journeys::of(doc)? else {
        return Ok(doc.clone());
    };
    if doc.get("expanded") == Some(&Value::Bool(true)) {
        return Ok(doc.clone());
    }
    let mut rows = Vec::new();
    travel(&book, &mut rows);
    for topic in &book.topics {
        let mut said = row(Made {
            kind: "talk",
            deed: &topic.deed,
            guard: scoped(Scope {
                person: Some(topic.person.clone()),
                ..Scope::default()
            }),
            aim: Aim::Nobody,
            steps: body(&book, &topic.deed, false, Vec::new(), &mut Names::default()),
        });
        said["journey"]["with"] = json!(topic.person);
        rows.push(said);
    }
    for doing in &book.doings {
        rows.push(row(Made {
            kind: "do",
            deed: &doing.deed,
            guard: scoped(Scope {
                at: (!doing.place.is_empty()).then(|| doing.place.clone()),
                ..Scope::default()
            }),
            aim: Aim::Nobody,
            steps: body(&book, &doing.deed, false, Vec::new(), &mut Names::default()),
        }));
    }
    attempts(&book, &mut rows);
    scenes(&book, &mut rows);
    for reward in &book.rewards {
        rows.push(row(Made {
            kind: "reward",
            deed: reward,
            guard: Guard::default(),
            aim: Aim::Nobody,
            steps: body(&book, reward, false, Vec::new(), &mut Names::default()),
        }));
    }
    lives(&book, &mut rows);
    bonds(&book, &mut rows);
    careers(&book, &mut rows);
    powers(&book, &mut rows);
    conflicts(&book, &mut rows);
    projects(&book, &mut rows);
    crafts(&book, &mut rows);
    kit(&book, &mut rows);
    fight(&book, &mut rows);
    cards(&book, &mut rows);

    let gated = granted_procedures(&book);
    let mut out = doc.clone();
    out["expanded"] = json!(true);
    let mut all = out
        .get("procedures")
        .and_then(Value::as_array)
        .cloned()
        .unwrap_or_default();
    for authored in &mut all {
        let id = authored.get("id").and_then(Value::as_str).unwrap_or("");
        let granted = gated.contains(id).then(|| id.to_string());
        // Somebody dying or dead plays none of the book's own rules either.
        let lives = book.body.is_some() && authored["player_action"] == true;
        if granted.is_none() && !lives {
            continue;
        }
        let gate = json!({"journey": scoped(Scope {
            granted, ..Scope::default()
        })});
        authored["available"] = match authored.get("available").filter(|node| !node.is_null()) {
            Some(own) => json!({"all": [gate, own]}),
            None => gate,
        };
    }
    for made in &mut rows {
        let must = settled_needs(&all, &made["steps"]);
        if must.is_empty() {
            continue;
        }
        let mut whole = vec![made["available"].take()];
        whole.extend(must.iter().map(|(_, when)| when.clone()));
        made["available"] = json!({"all": whole});
        made["must"] = (must.into_iter())
            .map(|(label, when)| json!({"label": label, "when": when}))
            .collect();
    }
    all.extend(rows);
    out["procedures"] = Value::Array(all);
    Ok(out)
}
