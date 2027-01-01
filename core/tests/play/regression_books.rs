//! Three original books for the cross-system cases: dice, a deck, and a joint crossing.
//!
//! Each names its own balances, cards and actions. `PARTS` maps the shared part
//! names a case uses onto one book's words, so a case cannot lean on a spelling.

use serde_json::{json, Value};

use crate::projects::action;
use crate::projects::adjust;
use crate::projects::book;
use crate::projects::branch;
use crate::projects::calc;
use crate::projects::lit;
use crate::projects::ref_to;
use crate::projects::resource;
use crate::projects::roll;
use crate::projects::total;
use crate::table::*;
use crate::written::*;

pub const SECRET: &str = "a-hidden-thing";

pub fn parts_row() -> Value {
    json!({
        "shoals": {
            "work": "sound-depth",
            "reward": "marks",
            "onward": "chart-course",
            "charted": "charts",
            "train": "etch-dice",
            "skill": "eye",
            "points": "etching",
            "gather": "cast-dice",
            "sign": "Tide",
            "spend": "read-swell",
            "harm": "leaks",
            "press": "ride-squall",
            "respond": "bail",
            "guard": "buckets",
            "tool": "storm-lamp",
            "bag": "locker",
            "stand": "mast",
            "place": "hang-lamp",
            "light": "lamplight",
            "watch": "watch-reef",
            "seen": "sightings",
            "wait": "drift",
            "clock": "hours",
            "bell": "low-tide",
            "after": "cross-bar",
            "hurt": "strain-wrist",
            "cure": "bind-wrist",
            "wound": "strained",
            "learn": "question-pilot",
            "clue": "clues",
            "use": "take-passage",
            "used": "passages",
            "helper": "gain-heading",
            "stock": "headings",
            "by_tool": "sight-by-lamp",
            "by_symbol": "throw-bones",
            "by_crew": "haul-together",
            "shared": "rope",
            "omen": "gull"
        },
        "almanac": {
            "work": "survey-hand",
            "reward": "pages",
            "onward": "bind-volume",
            "charted": "volumes",
            "train": "annotate",
            "skill": "wit",
            "points": "margins",
            "gather": "consult-notes",
            "sign": "Ink",
            "spend": "cite-source",
            "harm": "errata",
            "press": "face-critic",
            "respond": "rebut",
            "guard": "notes",
            "tool": "reading-glass",
            "bag": "satchel",
            "stand": "desk",
            "place": "set-glass",
            "light": "clarity",
            "watch": "read-margin",
            "seen": "readings",
            "wait": "copy-out",
            "clock": "candles",
            "bell": "library-shuts",
            "after": "leave-by-night",
            "hurt": "blot-hand",
            "cure": "clean-hand",
            "wound": "blotted",
            "learn": "search-index",
            "clue": "slips",
            "use": "open-vault",
            "used": "vaults",
            "helper": "earn-credit",
            "stock": "credit",
            "by_tool": "study-closely",
            "by_symbol": "cut-the-deck",
            "by_crew": "share-shelf",
            "shared": "shelf",
            "omen": "moth"
        },
        "causeway": {
            "work": "lay-stone",
            "reward": "spans",
            "onward": "walk-over",
            "charted": "crossings",
            "train": "drill-crew",
            "skill": "brawn",
            "points": "drills",
            "gather": "muster",
            "sign": "Heave",
            "spend": "shift-block",
            "harm": "slips",
            "press": "meet-flood",
            "respond": "brace-wall",
            "guard": "props",
            "tool": "signal-fire",
            "bag": "cart",
            "stand": "tower",
            "place": "raise-fire",
            "light": "signal",
            "watch": "answer-signal",
            "seen": "answers",
            "wait": "rest-crew",
            "clock": "watches",
            "bell": "river-rises",
            "after": "ford-river",
            "hurt": "crush-hand",
            "cure": "splint-hand",
            "wound": "crushed",
            "learn": "ask-ferryman",
            "clue": "tales",
            "use": "find-ford",
            "used": "fords",
            "helper": "add-timber",
            "stock": "timber",
            "by_tool": "work-by-fire",
            "by_symbol": "draw-lots",
            "by_crew": "pull-together",
            "shared": "pull",
            "omen": "heron"
        }
    })
}

pub fn scene() -> Value {
    json!({
        "facts": [
            {"id": SECRET, "text": "The old ford lies under the second arch.", "known_by": []}
        ],
        "journal": [
            {
                "id": SECRET,
                "title": "The old ford",
                "text": "The old ford lies under the second arch.",
                "unlock": {"on": "learn", "fact": SECRET}
            }
        ]
    })
}

/// The part each kind of game does its own way: throw, survey a hand, or build together.
fn core_of(name: &str, n: &Value, difficulty: i64) -> Value {
    if name == "shoals" {
        return json!([
            [action(
                n["work"].s(),
                json!([
                    roll("die", 6, 1, json!({"against": lit(json!(difficulty))})),
                    branch(
                        calc("gte", json!([total("die", "margin"), 0]), json!({})),
                        json!([adjust(n["reward"].s(), json!(1), json!({}))]),
                        Value::Null
                    )
                ]),
                json!({})
            )],
            [],
            []
        ]);
    }
    if name == "almanac" {
        let stars = json!({"ref": "zone.hand", "reading": "icons", "at": lit(json!("star"))});
        return json!([
            [
                action("draw-card", json!([
                    {"op": "draw", "from": "stack", "to": "hand", "count": 1}
                ]), json!({})),
                action(n["work"].s(), json!([
                    branch(calc("gte", json!([stars, difficulty]), json!({})), json!([
                        adjust(n["reward"].s(), json!(1), json!({}))
                    ]), Value::Null)
                ]), json!({}))
            ],
            [
                {"id": "stack", "initial": ["comet", "comet", "lull"]},
                {"id": "hand", "initial": []}
            ],
            [
                {"id": "comet", "label": "Comet", "icons": {"star": 2}},
                {"id": "lull", "label": "Lull", "icons": {}}
            ]
        ]);
    }
    json!([
        [action(
            n["work"].s(),
            json!([
                {"op": "advance", "track": "stones", "amount": lit(json!(1))},
                branch(calc("eq", json!([
                    ref_to("track.stones"),
                    difficulty
                ]), json!({})), json!([
                    adjust(n["reward"].s(), json!(1), json!({}))
                ]), Value::Null)
            ]),
            json!({})
        )],
        [],
        []
    ])
}

/// One whole book. Every keyword is a choice its author makes in Studio.
pub fn project(name: &str, choice: Value) -> Value {
    let choice = merged(
        json!({"difficulty": 4, "allowance": 1, "duration": 1, "trained": 2, "helper_gain": 1}),
        &choice,
    );
    let n = parts_row()[name].clone();
    let shared = if name != "shoals" {
        "shared"
    } else {
        "personal"
    };
    let found = core_of(name, &n, choice["difficulty"].n());
    let helper = construct(
        n["helper"].s(),
        "Gain",
        json!([adjust(
            n["stock"].s(),
            json!(choice["helper_gain"].n()),
            json!({})
        )]),
        json!({}),
    );
    let call = json!({"op": "call", "procedure": n["helper"]});
    let face =
        json!({"op": "face", "resource": n["skill"], "die": "knuckle", "attribute": n["sign"]});
    let check = json!([
        roll("die", 6, 1, json!({"against": lit(json!(4))})),
        branch(
            calc("gte", json!([total("die", "margin"), 0]), json!({})),
            json!([adjust(n["seen"].s(), json!(1), json!({}))]),
            Value::Null
        )
    ]);
    let rows = joined(
        &found[0],
        json!([
            action(
                n["onward"].s(),
                json!([adjust(n["charted"].s(), json!(1), json!({}))]),
                json!({
                    "available": calc("gte", json!([
                        ref_to(&format!("{}{}", "resource.", n["reward"].s())),
                        1
                    ]), json!({}))
                })
            ),
            action(
                n["train"].s(),
                list((0..2).map(|index| merged(&face, json!({"index": index})))),
                json!({"cost": [{"resource": n["points"], "amount": 2}]})
            ),
            action(n["gather"].s(), json!([{"op": "pool"}]), json!({})),
            action(
                n["spend"].s(),
                json!([
                    {
                        "op": "strike",
                        "attribute": n["sign"],
                        "damage": 1,
                        "ac": 10,
                        "sides": 20,
                        "cost": 1,
                        "auto_hit": 20,
                        "auto_miss": 1
                    }
                ]),
                json!({})
            ),
            action(
                n["press"].s(),
                json!([
                    adjust(n["harm"].s(), json!(2), json!({})),
                    {
                        "op": "wait",
                        "kind": "reaction",
                        "procedure": n["respond"],
                        "optional": true,
                        "prompt": "Respond?"
                    }
                ]),
                json!({})
            ),
            construct(
                n["respond"].s(),
                "Respond",
                json!([adjust(n["harm"].s(), json!(-2), json!({}))]),
                json!({"cost": [{"resource": n["guard"], "amount": 1}]})
            ),
            action(
                n["place"].s(),
                json!([
                    {"op": "move", "card": n["tool"], "from": n["bag"], "to": n["stand"]},
                    {"op": "advance", "track": n["light"], "amount": lit(json!(1))}
                ]),
                json!({})
            ),
            action(
                n["watch"].s(),
                &check,
                json!({
                    "available": calc("gte", json!([
                        ref_to(&format!("{}{}", "track.", n["light"].s())),
                        1
                    ]), json!({}))
                })
            ),
            action(
                n["wait"].s(),
                json!([
                    {
                        "op": "advance",
                        "track": n["clock"],
                        "amount": lit(json!(choice["duration"].n()))
                    }
                ]),
                json!({})
            ),
            action(
                n["after"].s(),
                json!([adjust(n["charted"].s(), json!(1), json!({}))]),
                json!({
                    "available": calc("gte", json!([
                        ref_to(&format!("{}{}", "track.", n["clock"].s())),
                        2
                    ]), json!({}))
                })
            ),
            action(
                n["hurt"].s(),
                json!([{"op": "condition", "id": n["wound"], "target": "self"}]),
                json!({})
            ),
            action(
                n["cure"].s(),
                json!([{"op": "condition", "id": n["wound"], "target": "self", "remove": true}]),
                json!({})
            ),
            action(
                n["learn"].s(),
                json!([
                    {
                        "op": "emit",
                        "event": "learn",
                        "for": "scenario",
                        "payload": {"fact": SECRET}
                    },
                    adjust(n["clue"].s(), json!(1), json!({}))
                ]),
                json!({})
            ),
            action(
                n["use"].s(),
                json!([adjust(n["used"].s(), json!(1), json!({}))]),
                json!({"available": {"fact": SECRET}})
            ),
            helper,
            action(
                n["by_tool"].s(),
                json!([call]),
                json!({
                    "available": calc("gte", json!([
                        ref_to(&format!("{}{}", "track.", n["light"].s())),
                        1
                    ]), json!({}))
                })
            ),
            action(
                n["by_symbol"].s(),
                json!([
                    roll("lot", 6, 1, json!({"instrument": "lots"})),
                    branch(
                        calc(
                            "gte",
                            json!([
                                {"read": "lot", "reading": "symbols", "at": lit(&n["omen"])},
                                1
                            ]),
                            json!({})
                        ),
                        json!([call]),
                        Value::Null
                    )
                ]),
                json!({})
            ),
            action(
                n["by_crew"].s(),
                json!([
                    {"op": "advance", "track": n["shared"], "amount": lit(json!(1))},
                    branch(calc("eq", json!([
                        ref_to(&format!("{}{}", "track.", n["shared"].s())),
                        2
                    ]), json!({})), json!([call]), Value::Null)
                ]),
                json!({})
            )
        ]),
    );
    let tracks = list(
        [
            n["light"].clone(),
            n["clock"].clone(),
            n["shared"].clone(),
            json!("stones"),
        ]
        .into_iter()
        .map(|ident| {
            json!({
                "id": ident,
                "label": capital(ident.s()),
                "min": 0,
                "max": 9,
                "initial": 0
            })
        }),
    );
    let balances = json!([
        resource(n["reward"].s(), 0, 9, shared, json!({})),
        resource(n["charted"].s(), 0, 9, "personal", json!({})),
        resource(n["skill"].s(), 0, 9, "personal", json!({})),
        resource(
            n["points"].s(),
            choice["trained"].n(),
            9,
            "personal",
            json!({})
        ),
        resource(n["harm"].s(), 0, 9, "personal", json!({})),
        resource(
            n["guard"].s(),
            choice["allowance"].n(),
            9,
            "personal",
            json!({})
        ),
        resource(n["seen"].s(), 0, 9, "personal", json!({})),
        resource(n["clue"].s(), 0, 9, "personal", json!({})),
        resource(n["used"].s(), 0, 9, "personal", json!({})),
        resource(n["stock"].s(), 0, 9, "personal", json!({}))
    ]);
    let parts = json!({
        "resources": list(balances.rows().iter().filter(|row| row["id"] != choice["without_balance"])),
        "tracks": tracks,
        "zones": joined(&found[1], json!([
            {"id": n["bag"], "initial": [n["tool"]]},
            {"id": n["stand"], "initial": []}
        ])),
        "cards": joined(&found[2], json!([{"id": n["tool"], "label": "Tool"}])),
        "dice": [{"id": "knuckle", "cap": 1, "faces": [{}, {}]}],
        "instruments": [
            {
                "id": "lots",
                "label": "Lots",
                "faces": [
                    {"value": {"symbol": n["omen"]}, "weight": 1},
                    {"value": "blank", "weight": 1}
                ]
            }
        ],
        "conditions": [
            {
                "id": n["wound"],
                "label": "Hurt",
                "modifiers": [{"target": n["watch"], "delta": -2}]
            }
        ],
        "events": [{"id": n["bell"], "for": "narrative", "when": {"track": n["clock"], "at": 2}}]
    });
    book(
        name,
        list(
            rows.rows()
                .iter()
                .filter(|row| row["id"] != choice["without_action"]),
        ),
        parts.clone(),
    )
}
