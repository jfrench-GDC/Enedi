//! What a change to one definition of a book reaches, breaks and leaves alone.
use enedi_core::rule_index::{impact, propose, How, Impact, Index};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};

/// A small book: one difficulty, a check that reads it, an attack and an item
/// that use the check, a purse, a clock with an alarm, and two places.
fn book() -> Value {
    json!({
        "mechanics": {
            "difficulty": 13,
            "motto": "Mind the step",
            "procedures": {
                "version": 1, "binding_version": 2, "revision": "one",
                "values": [{"id": "difficulty", "label": "Difficulty", "type": "number", "initial": 13}],
                "resources": [
                    {"id": "vigour", "label": "Health", "min": 0, "max": 9, "initial": 9, "owner": "personal"},
                    {"id": "coins", "label": "Coins", "min": 0, "max": 9, "initial": 3, "owner": "personal"},
                    {"id": "dust", "label": "Dust", "min": 0, "max": 9, "initial": 0, "owner": "personal"}
                ],
                "tracks": [{"id": "watch", "label": "Watch", "min": 0, "max": 4, "initial": 0, "owner": "shared"}],
                "conditions": ["dazed"],
                "presents": {"studio_book": {"try": {"chapter": "play", "entry": "trying"}}},
                "procedures": [
                    {"id": "try", "label": "Try", "actor": "self", "player_action": false, "inputs": [],
                     "outputs": [{"name": "success", "type": "boolean"}],
                     "steps": [
                        {"op": "roll", "as": "die", "count": {"lit": 1}, "sides": 20, "mode": "sum",
                         "modifiers": [], "against": {"ref": "value.difficulty"}},
                        {"op": "set", "name": "success", "type": "boolean",
                         "value": {"calc": "gte", "of": [{"read": "die", "reading": "margin"}, {"lit": 0}]}}
                     ]},
                    {"id": "rest", "label": "Rest", "actor": "self", "player_action": true, "inputs": [],
                     "cost": [{"resource": "coins", "amount": 1}],
                     "steps": [{"op": "adjust", "resource": "vigour", "amount": {"lit": 1}}]}
                ],
                "journeys": {
                    "version": 1,
                    "travel": {"start": "gate"},
                    "cards": {"draws": []},
                    "items": [{"id": "hammer", "label": "Hammer"}, {"id": "ribbon", "label": "Ribbon"}],
                    "alarms": [{"id": "late", "label": "Late", "track": "watch", "at": 4,
                        "gives": [{"do": "change", "resource": "vigour", "by": -1}]}],
                    "fight": {
                        "attacks": [{"id": "swing", "label": "Swing", "weapon": "hammer",
                            "check": {"uses": "try"}, "harm": {"resource": "vigour", "amount": 2},
                            "failure": [{"do": "clock", "track": "watch", "by": 1}]}],
                        "foes": [{"id": "rival", "label": "Rival", "health": "vigour", "starts": {"vigour": 3}}],
                        "defeat": {"resource": "vigour"}
                    }
                }
            }
        },
        "kit": {"items": {
            "hammer": {"id": "hammer", "name": "Old hammer"},
            "ribbon": {"id": "ribbon", "name": "Ribbon"}
        }},
        "world": {"places": {
            "gate": {"name": "Gate", "connections": ["yard"]},
            "yard": {"name": "Yard", "connections": []}
        }},
        "layout": {"player": {"left": ["authored_actions"], "off": ["authored_resources"]}}
    })
}

fn found<'a>(impact: &'a Impact, key: &str) -> Option<&'a enedi_core::rule_index::Reached> {
    impact.reaches.iter().find(|row| row.key == key)
}

fn set(book: &Value, pointer: &str, value: Value) -> Impact {
    let after = propose(book, &json!({"set": pointer, "value": value})).unwrap();
    impact(book, &after)
}

#[test]
fn one_difficulty_lists_every_rule_item_and_offer_it_reaches() {
    let book = book();
    let index = Index::of(&book);
    assert_eq!(index.missing(), &[]);
    let change = set(&book, "/mechanics/difficulty", json!(16));
    assert_eq!(change.changed, ["rules.difficulty"]);
    assert_eq!(change.breaks, []);

    // The number, the rule, the attack, then the item and the button.
    let far = |key: &str| {
        let row = found(&change, key).unwrap_or_else(|| panic!("{key}: {change:#?}"));
        assert!(!row.in_play, "{key}");
        assert_eq!(row.direct, row.route.len() == 1, "{key}");
        row.route.len()
    };
    assert_eq!(far("values.difficulty"), 1);
    assert_eq!(far("procedures.try"), 2);
    assert_eq!(far("journeys.attacks.swing"), 3);
    assert_eq!(far("book.play.trying"), 3);
    assert_eq!(far("journeys.items.hammer"), 4);
    assert_eq!(far("offers.attack-swing"), 4);
    assert_eq!(far("controls.player.authored_actions"), 5);

    // The route names the exact field to open at each step.
    let route = &found(&change, "journeys.items.hammer").unwrap().route;
    let fields: Vec<&str> = route.iter().map(|link| link.path.as_str()).collect();
    let doc = "/mechanics/procedures";
    assert_eq!(
        fields[1..],
        [
            format!("{doc}/procedures/0/steps/0/against/ref"),
            format!("{doc}/journeys/fight/attacks/0/check/uses"),
            format!("{doc}/journeys/fight/attacks/0/weapon"),
        ]
    );
    // What only the attack's result changes is told apart.
    for key in [
        "resources.vigour",
        "tracks.watch",
        "journeys.alarms.late",
        "journeys.defeat",
    ] {
        assert!(found(&change, key).is_some_and(|row| row.in_play), "{key}");
    }
    // What has nothing to do with it is not listed.
    for key in [
        "journeys.items.ribbon",
        "resources.coins",
        "offers.rest",
        "world.places.gate",
    ] {
        assert!(found(&change, key).is_none(), "{key}");
    }
}

#[test]
fn a_book_with_other_ids_and_names_answers_the_same() {
    let plain = book();
    let mut text = plain.to_string();
    for (from, to) in [
        ("difficulty", "tide-mark"),
        ("hammer", "ledger"),
        ("swing", "audit"),
        ("try", "weigh"),
        ("vigour", "nerve"),
        ("Difficulty", "Marée"),
        ("value.difficulty", "value.tide-mark"),
        ("Old hammer", "Grand livre"),
    ] {
        text = text.replace(&format!("\"{from}\""), &format!("\"{to}\""));
    }
    let other: Value = serde_json::from_str(&text).unwrap();
    let count = |change: Impact| -> Vec<(String, bool, usize)> {
        let rows = change.reaches.into_iter();
        let mut rows: Vec<_> = rows
            .map(|row| (row.kind, row.in_play, row.route.len()))
            .collect();
        rows.sort();
        rows
    };
    let one = count(set(&plain, "/mechanics/difficulty", json!(2)));
    let two = count(set(&other, "/mechanics/tide-mark", json!(2)));
    assert!(one.len() > 8);
    assert_eq!(one, two);
}

#[test]
fn a_new_name_alone_changes_nothing() {
    let change = set(&book(), "/kit/items/hammer/name", json!("New hammer"));
    // An item's name is what a player reads, so the item differs and no rule does.
    assert!(change.breaks.is_empty());
    let relabelled = set(
        &book(),
        "/mechanics/procedures/procedures/0/label",
        json!("Attempt"),
    );
    assert_eq!(relabelled, Impact::default());
}

#[test]
fn a_removal_names_every_field_that_breaks() {
    let book = book();
    let untouched = book.clone();
    let after = propose(&book, &json!({"remove": "procedures.try"})).unwrap();
    assert_eq!(book, untouched);
    let change = impact(&book, &after);
    assert_eq!(change.removed, ["procedures.try"]);
    let broken: Vec<&str> = change.breaks.iter().map(|row| row.key.as_str()).collect();
    assert!(broken.contains(&"journeys.attacks.swing"), "{change:#?}");
    assert!(broken.contains(&"book.play.trying"), "{change:#?}");
    for row in &change.breaks {
        assert!(after.pointer(&row.path).is_some(), "{row:?}");
        assert!(!row.message.is_empty());
    }
    assert!(found(&change, "offers.attack-swing").is_some());

    // An item is taken from the kit and from play together.
    let after = propose(&book, &json!({"remove": "kit.items.hammer"})).unwrap();
    assert!(!after.to_string().contains("Old hammer"));
    let change = impact(&book, &after);
    assert_eq!(change.removed, ["journeys.items.hammer"]);
    assert_eq!(change.breaks.len(), 1, "{change:#?}");
    assert_eq!(change.breaks[0].key, "journeys.attacks.swing");

    // Nothing needs the ribbon.
    let after = propose(&book, &json!({"remove": "journeys.items.ribbon"})).unwrap();
    assert!(impact(&book, &after).breaks.is_empty());
}

#[test]
fn a_fault_the_book_already_had_is_not_blamed_on_the_change() {
    let broken = propose(&book(), &json!({"remove": "procedures.try"})).unwrap();
    let change = set(&broken, "/mechanics/procedures/resources/1/max", json!(5));
    assert!(change.breaks.is_empty(), "{change:#?}");
    assert!(found(&change, "offers.rest").is_some());
}

#[test]
fn an_edit_that_fits_nothing_is_refused() {
    for edit in [
        json!({}),
        json!({"remove": "procedures.nobody"}),
        json!({"remove": "offers.rest"}),
        json!({"remove": "journeys.cards"}),
        json!({"set": "/mechanics/nowhere/deep", "value": 1}),
        json!({"set": "/mechanics/procedures/resources/9", "value": {}}),
        json!({"set": "/mechanics/difficulty"}),
    ] {
        assert!(propose(&book(), &edit).is_err(), "{edit}");
    }
}

#[test]
fn one_definition_tells_both_sides() {
    let book = book();
    let index = Index::of(&book);
    let keys = |node: &Value| -> Vec<String> {
        let rows = node.as_array().unwrap().iter();
        rows.map(|row| row["key"].as_str().unwrap().to_string())
            .collect()
    };
    let hammer = index.about("kit.items.hammer");
    assert_eq!(hammer["entry"]["key"], "journeys.items.hammer");
    assert_eq!(hammer["entry"]["title"], "Hammer");
    assert_eq!(hammer["entry"]["paths"].as_array().unwrap().len(), 2);
    assert!(keys(&hammer["unlocks"]).contains(&"journeys.attacks.swing".into()));

    let rest = index.about("procedures.rest");
    assert_eq!(keys(&rest["needs"]), ["resources.coins"]);
    assert_eq!(keys(&rest["offers"]), ["offers.rest"]);
    assert!(keys(&rest["changes"]).contains(&"resources.vigour".into()));
    let health = index.about("resources.vigour");
    assert!(keys(&health["used_by"]).contains(&"procedures.rest".into()));
    assert!(
        keys(&index.about("values.difficulty")["indirectly_used_by"])
            .contains(&"offers.attack-swing".into())
    );
    assert_eq!(index.about("procedures.nobody"), Value::Null);

    // Both ways along a road come from the one place that holds it.
    let ways: BTreeSet<&str> = (index.links())
        .filter(|link| link.how == How::Offers && link.from == "world.places.gate")
        .map(|link| link.to.as_str())
        .collect();
    assert_eq!(
        ways,
        BTreeSet::from(["offers.travel-gate-yard", "offers.travel-yard-gate"])
    );
}

#[test]
fn another_source_for_an_input_is_a_change() {
    let inputs = "/mechanics/procedures/procedures/1/inputs";
    let taken = |name: &str| json!([{"name": "many", "type": "number", "source": {"ref": name}}]);
    let one = propose(
        &book(),
        &json!({"set": inputs, "value": taken("resource.coins")}),
    )
    .unwrap();
    let change = set(&one, inputs, taken("resource.dust"));
    assert_eq!(change.changed, ["procedures.rest"]);
    assert!(found(&change, "offers.rest").is_some());
}

#[test]
fn a_bonus_for_every_roll_reaches_what_rolls_and_not_the_other_rules() {
    let attack = "/mechanics/procedures/journeys/fight/attacks/0/bonuses";
    let raised = propose(&book(), &json!({"set": attack, "value": [{"by": 1}]})).unwrap();
    let change = impact(&book(), &raised);
    assert!(found(&change, "procedures.try").is_some(), "{change:#?}");
    assert!(found(&change, "procedures.rest").is_none());

    // An item that raises one rule and allows another is not spread between them.
    let item = "/mechanics/procedures/journeys/items/1";
    let ribbon = json!({"id": "ribbon", "label": "Ribbon", "grants": ["rest"],
        "bonuses": [{"to": "try", "by": 1}]});
    let worn = propose(&book(), &json!({"set": item, "value": ribbon})).unwrap();
    let sides = "/mechanics/procedures/procedures/0/steps/0/sides";
    let change = set(&worn, sides, json!(12));
    assert!(found(&change, "journeys.items.ribbon").is_some());
    assert!(found(&change, "offers.rest").is_none(), "{change:#?}");
}

#[test]
fn a_rule_that_calls_and_changes_what_changed_is_reached_in_full() {
    // Rest calls the changed rule and raises it, and writes health either way.
    let steps = "/mechanics/procedures/procedures/1/steps";
    let both = json!([{"op": "call", "procedure": "try", "inputs": {}},
        {"op": "adjust", "resource": "dust", "amount": {"lit": 1}}]);
    let attack = "/mechanics/procedures/journeys/fight/attacks/0/bonuses";
    let book = propose(&book(), &json!({"set": steps, "value": both})).unwrap();
    let raised = json!([{"to": "try", "by": 1}]);
    let book = propose(&book, &json!({"set": attack, "value": raised})).unwrap();
    let sides = "/mechanics/procedures/procedures/0/steps/0/sides";
    let change = set(&book, sides, json!(12));
    // The attack both raises the rule and runs it, so what it writes differs.
    assert!(found(&change, "tracks.watch").is_some_and(|row| row.in_play));
    assert!(found(&change, "resources.dust").is_some_and(|row| row.in_play));
    // An empty field is the same as none.
    assert_eq!(
        set(
            &book,
            "/mechanics/procedures/procedures/0/cost",
            Value::Null
        ),
        Impact::default()
    );
}

#[test]
fn roads_between_places_with_dashes_keep_their_own_field() {
    let mut book = book();
    book["world"]["places"] = json!({
        "gate": {"name": "Gate", "connections": ["old-yard"]},
        "gate-old": {"name": "Old gate", "connections": ["yard"]},
        "yard": {"name": "Yard"}, "old-yard": {"name": "Old yard"}
    });
    let index = Index::of(&book);
    let from = |key: &str| -> BTreeSet<&str> {
        let links = index
            .links()
            .filter(|link| link.how == How::Offers && link.from == key);
        links.map(|link| link.to.as_str()).collect()
    };
    assert!(from("world.places.gate").contains("offers.travel-old-yard-gate"));
    assert!(!from("world.places.gate").contains("offers.travel-yard-gate-old"));
    assert!(from("world.places.gate-old").contains("offers.travel-yard-gate-old"));
}

#[test]
fn a_number_that_scores_reaches_its_line_and_the_ending_that_needs_it() {
    let mut book = book();
    let grain = json!({"ref": "resource.coins"});
    book["mechanics"]["procedures"]["scoring"] = json!({
        "lines": [{"id": "carts", "label": "Carts", "count": grain}],
        "ties": [{"label": "stores", "count": grain}],
        "endings": [{"id": "full", "label": "The barn is full",
            "needs": [{"count": grain, "is": "at_least", "than": 3}]}],
    });
    let changed = set(&book, "/mechanics/procedures/resources/1/max", json!(12));
    for key in ["score_lines.carts", "ties.0", "endings.full"] {
        assert!(found(&changed, key).is_some(), "{key} is not reached");
    }
}

#[test]
fn what_lasts_reaches_the_next_hand_and_the_next_scenario() {
    let mut book = book();
    let coins = book["mechanics"]["procedures"]["resources"][1]["id"].clone();
    let held = json!({"numbers": [coins]});
    book["mechanics"]["procedures"]["lasting"] = held.clone();
    book["mechanics"]["procedures"]["scoring"] =
        json!({"series": [{"label": "Hand", "goal": 2, "keeps": held}]});
    let changed = set(&book, "/mechanics/procedures/resources/1/max", json!(12));
    for key in ["series.0", "lasting.between"] {
        assert!(found(&changed, key).is_some(), "{key} is not reached");
    }
}

#[test]
fn a_module_reaches_the_modules_and_the_deals_that_name_it() {
    let mut book = book();
    book["mechanics"]["procedures"]["setup"] = json!({
        "groups": [{"id": "story", "label": "Story"}],
        "modules": [{"id": "storm", "label": "Storm", "group": "story"},
            {"id": "boats", "label": "Boats", "needs": ["storm"]}]});
    book["mechanics"]["procedures"]["scoring"] = json!({"lines": [
        {"id": "wind", "label": "Wind", "count": {"ref": "module.storm"}}]});
    let changed = set(
        &book,
        "/mechanics/procedures/setup/modules/0/most",
        json!(3),
    );
    for key in ["modules.boats", "score_lines.wind"] {
        assert!(found(&changed, key).is_some(), "{key} is not reached");
    }
}

#[test]
fn what_nothing_reads_is_listed() {
    let unread = Index::of(&book()).unread();
    let keys: Vec<&str> = unread.iter().map(|row| row.key.as_str()).collect();
    assert_eq!(keys, ["conditions.dazed", "resources.dust", "rules.motto"]);
    assert!(unread.iter().all(|row| !row.changed && !row.shown));
    assert_eq!(unread[1].path, "/mechanics/procedures/resources/2");
}

#[test]
fn a_phase_is_used_by_the_rules_it_allows_and_changed_by_those_that_end_it() {
    let mut book = book();
    let play = &mut book["mechanics"]["procedures"];
    play["turns"] = json!({"phases": [
        {"id": "dawn", "label": "Dawn", "who": "each", "actions": ["rest"],
         "order": {"by": {"ref": "resource.dust"}}},
        {"id": "dusk", "label": "Dusk", "who": "everyone"},
        {"id": "night", "label": "Night", "who": "each", "until": "passed",
         "actions": ["attack-swing"], "after_pass": ["rest"]}
    ]});
    play["procedures"][1]["steps"] = json!([{"op": "turn", "do": "end_phase"}]);
    let index = Index::of(&book);
    assert_eq!(index.missing(), &[]);
    let has = |from: &str, how: How, to: &str| {
        (index.links()).any(|link| link.from == from && link.to == to && link.how == how)
    };
    assert!(has("phases.dawn", How::Reads, "resources.dust"));
    assert!(has("procedures.rest", How::Needs, "phases.dawn"));
    assert!(has("procedures.rest", How::Needs, "phases.dusk"));
    assert!(has("procedures.rest", How::Needs, "phases.night"));
    assert!(has("procedures.rest", How::Changes, "phases.dusk"));
    assert!(has("journeys.attacks.swing", How::Needs, "phases.dusk"));
    assert!(!has("journeys.attacks.swing", How::Needs, "phases.dawn"));

    // The number that decides the order reaches the phase.
    let change = set(&book, "/mechanics/procedures/resources/2/initial", json!(4));
    assert!(found(&change, "phases.dawn").is_some());
    // A rule that is gone leaves the phase that names it with a field to repair.
    let gone = json!({"remove": "procedures.rest"});
    let breaks = impact(&book, &propose(&book, &gone).unwrap()).breaks;
    let named = "/mechanics/procedures/turns/phases/0/actions";
    assert!(
        (breaks.iter()).any(|row| row.key == "phases.dawn" && row.path.starts_with(named)),
        "{breaks:#?}"
    );
}

#[test]
fn a_board_is_linked_to_its_prices_and_to_the_rules_around_it() {
    let mut book = book();
    let play = &mut book["mechanics"]["procedures"];
    play["boards"] = json!([{
        "id": "yard", "name": "The yard",
        "layouts": [{"id": "floor", "step": {"move": 1},
            "shape": {"kind": "squares", "columns": 2, "rows": 1}}],
        "edges": [{"id": "gate", "from": "floor/1,1", "to": "floor/2,1", "price": {"dust": 1}}],
        "pieces": [{"id": "pawn", "start": ["floor/1,1"]}],
        "happens": [{"id": "in", "when": "enters", "procedure": "try"}]
    }]);
    play["procedures"][0]["steps"][0]["against"] =
        json!({"pieces": {"board": "yard", "whose": "anyone"}});
    play["procedures"][1]["steps"] = json!([{"op": "board", "do": "move", "board": "yard",
        "piece": "pawn", "points": {"lit": 1}, "as": "went"}]);
    let index = Index::of(&book);
    assert_eq!(index.missing(), &[]);
    let has = |from: &str, how: How, to: &str| {
        (index.links()).any(|link| link.from == from && link.to == to && link.how == how)
    };
    assert!(has("boards.yard", How::Reads, "resources.dust"));
    assert!(has("boards.yard", How::Calls, "procedures.try"));
    assert!(has("procedures.rest", How::Changes, "boards.yard"));
    assert!(has("procedures.try", How::Reads, "boards.yard"));

    // What a board charges in, and what it sets off, leave it with a field to repair.
    for (gone, field) in [
        ("resources.dust", "/edges/0/price/dust"),
        ("procedures.try", "/happens/0/procedure"),
    ] {
        let change = propose(&book, &json!({"remove": gone})).unwrap();
        let breaks = impact(&book, &change).breaks;
        let named = format!("/mechanics/procedures/boards/0{field}");
        assert!(
            (breaks.iter()).any(|row| row.key == "boards.yard" && row.path == named),
            "{breaks:#?}"
        );
    }
}

fn shipped() -> Vec<(String, Value)> {
    let folder = concat!(env!("CARGO_MANIFEST_DIR"), "/../engine/rulesets");
    let mut out = Vec::new();
    for file in std::fs::read_dir(folder).unwrap() {
        let path = file.unwrap().path();
        if path.extension().is_some_and(|kind| kind == "json") {
            let text = std::fs::read_to_string(&path).unwrap();
            let name = path.file_stem().unwrap().to_string_lossy().into_owned();
            out.push((name, serde_json::from_str(&text).unwrap()));
        }
    }
    out.sort_by(|one, two| one.0.cmp(&two.0));
    assert!(out.len() > 20);
    out
}

/// Every text in a document, with its pointer.
fn texts(node: &Value, path: &str, out: &mut Vec<(String, String)>) {
    match node {
        Value::String(text) => out.push((path.into(), text.clone())),
        Value::Array(list) => {
            for (at, item) in list.iter().enumerate() {
                texts(item, &format!("{path}/{at}"), out);
            }
        }
        Value::Object(map) => {
            for (key, item) in map {
                let key = key.replace('~', "~0").replace('/', "~1");
                texts(item, &format!("{path}/{key}"), out);
            }
        }
        _ => {}
    }
}

/// The index would mislead if it overlooked a field. So every text in a shipped
/// game that names a number, a clock, a pile, a card or a rule has to be a link,
/// or sit in a field that is known to name something else.
#[test]
fn no_shipped_game_has_a_name_the_index_overlooks() {
    // Names of results and choices, words on the page, and words of the engine.
    let other = [
        "id",
        "as",
        "name",
        "label",
        "op",
        "read",
        "reading",
        "type",
        "source",
        "says",
        "prompt",
        "entry",
        "text",
        "title",
        "kind",
        "do",
        "is",
        "ability",
        "output",
        "of",
        "item",
        "actor",
        "owner",
        "attribute",
        "twice",
        "answered",
        "revision",
        "chapter",
        "mode",
        "event",
    ];
    let mut seen = 0;
    let mut overlooked = Vec::new();
    for (game, book) in shipped() {
        let index = Index::of(&book);
        assert_eq!(index.missing(), &[], "{game}");
        let linked: BTreeSet<&str> = index.links().map(|link| link.path.as_str()).collect();
        let mut kinds: BTreeMap<&str, &str> = BTreeMap::new();
        for entry in index.entries() {
            for (list, kind) in [
                ("resources", "resource"),
                ("tracks", "track"),
                ("values", "value"),
                ("zones", "zone"),
                ("cards", "card"),
                ("procedures", "procedure"),
            ] {
                if entry.kind == list {
                    kinds.insert(&entry.id, kind);
                }
            }
        }
        let mut all = Vec::new();
        texts(&book["procedures"], "/procedures", &mut all);
        for (path, text) in all {
            let field = path.rsplit('/').find(|part| part.parse::<usize>().is_err());
            if other.contains(&field.unwrap_or("")) || path.contains("/presents/") {
                continue;
            }
            let name = text.strip_prefix("aim.").unwrap_or(&text);
            // A rule's own notes and inputs are named without a kind.
            if field == Some("ref") && !name.contains('.') || name.starts_with("input.") {
                continue;
            }
            let bare = name.split_once('.').map_or(name, |(_, id)| id);
            if !kinds.contains_key(name) && !kinds.contains_key(bare) {
                continue;
            }
            // A rule that names itself, as one played once a turn does, goes with itself.
            let own = path.strip_prefix("/procedures/procedures/");
            let own = own.and_then(|path| path.split('/').next()?.parse::<usize>().ok());
            if own.is_some_and(|at| book["procedures"]["procedures"][at]["id"] == *text) {
                continue;
            }
            seen += 1;
            if !linked.contains(path.as_str()) {
                overlooked.push(format!("{game}{path} = {text}"));
            }
        }
    }
    assert!(seen > 1000, "{seen}");
    assert!(overlooked.is_empty(), "{overlooked:#?}");
}

/// Taking any one rule, number or clock out of a shipped game either breaks
/// nothing that used it, because nothing did, or says which field to repair.
#[test]
fn every_removal_from_a_shipped_game_is_explained() {
    for (game, book) in shipped().into_iter().step_by(5) {
        let index = Index::of(&book);
        let rows = index
            .entries()
            .filter(|entry| matches!(entry.kind.as_str(), "resources" | "tracks" | "procedures"));
        for entry in rows.step_by(4) {
            let users: BTreeSet<&str> = (index.links())
                .filter(|link| link.to == entry.key)
                .filter(|link| !link.from.starts_with("controls."))
                .map(|link| link.from.as_str())
                .collect();
            let after = propose(&book, &json!({"remove": entry.key})).unwrap();
            let change = impact(&book, &after);
            assert!(change.removed.contains(&entry.key), "{game} {}", entry.key);
            let whole = change.breaks.iter().any(|row| row.key.is_empty());
            let broken: BTreeSet<&str> = change.breaks.iter().map(|row| row.key.as_str()).collect();
            assert!(
                whole || users.is_subset(&broken),
                "{game}: without {} {users:?} should break, and {:#?} do",
                entry.key,
                change.breaks
            );
        }
    }
}
