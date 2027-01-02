//! M14 part A. Seats choose in secret, and a rule opens what they chose.

use serde_json::{json, Value};

use crate::projects::{
    action, adjust, book, branch, calc, lit, published, ref_to, refused_publication, resource,
    Project,
};
use crate::table::*;
use crate::written::in_case;

const FOUR: [&str; 4] = ["ada", "bo", "cy", "di"];

fn seated(book: &Value) -> Project {
    let seats = FOUR.map(|seat| json!({"id": seat, "name": capital(seat), "hp": 10}));
    published(book, Dice::Seed(1), &json!(seats), &Value::Null)
}

fn sealed(name: &str, who: &str, rules: Value, options: Value) -> Value {
    let mut step = json!({"op": "choice", "as": name, "prompt": "Choose in secret",
        "type": "text", "ask": {"who": who}, "sealed": rules});
    if options.truthy() {
        step["options"] = options;
    }
    step
}

fn each(question: &str, more: Value, steps: Value) -> Value {
    merged(
        json!({"op": "each_answer", "asked": question, "as": "answer", "steps": steps}),
        more,
    )
}

fn coins() -> Value {
    json!({"resources": [
        resource("coin", 7, 20, "personal", json!({})),
        resource("lot", 0, 9, "personal", json!({})),
        resource("speed", 0, 9, "personal", json!({})),
        resource("space", 1, 1, "shared", json!({})),
    ]})
}

/// Everything the table sends one seat.
fn sent(table: &Project, seat: &str) -> String {
    text(table.engine.ask(seat, "/api/state")) + &text(table.view(seat))
}

/// The campaign as one seat may see it, with every sealed part taken out.
fn desk(table: &Project, seat: &str) -> Value {
    let mut campaign = table.engine.campaign();
    enedi_core::commitments::hide(&mut campaign, seat);
    campaign
}

fn is(name: &str, value: impl serde::Serialize) -> Value {
    calc("eq", json!([ref_to(name), lit(value)]), json!({}))
}

/// Everyone bids in secret. The highest pays and takes the lot, unless it is tied.
fn bids() -> Value {
    let most = json!({"from": lit(0), "to": ref_to("resource.coin")});
    let mut ask = sealed(
        "bid",
        "others",
        json!({"amount": most, "keep": true}),
        json!(null),
    );
    ask["type"] = json!("number");
    let wins = json!([branch(
        json!({"all": [is("answer.place", 1), is("answer.tied", 1)]}),
        json!([
            adjust(
                "coin",
                calc("sub", json!([0, ref_to("answer")]), json!({})),
                json!({})
            ),
            adjust("lot", 1, json!({})),
        ]),
        json!([])
    )]);
    book(
        "sale",
        json!([
            action("auction", json!([ask]), json!({})),
            action(
                "open-bids",
                json!([each("bid", json!({"order": "answer"}), wins)]),
                json!({})
            ),
        ]),
        coins(),
    )
}

fn bid(table: &Project, seat: &str, number: &str) {
    let row = table.view(seat)["actions"][0].clone();
    assert_eq!(row["number"], json!({"from": 0, "to": 7}), "{row}");
    table.play(row["id"].s(), seat, json!({"text": number}));
}

#[test]
fn sealed_bids_give_one_result_whatever_order_they_come_in() {
    let mut ends = Vec::new();
    for order in [["bo", "cy", "di"], ["di", "cy", "bo"]] {
        let _case = in_case(json!({"order": order}));
        let table = seated(&bids());
        assert_eq!(table.blocked("open-bids", "ada"), "Nothing is sealed yet");
        table.play("auction", "ada", json!({}));
        for seat in order {
            let number = match seat {
                "bo" => "5",
                "cy" => "7",
                _ => "3",
            };
            let row = table.view(seat)["actions"][0].clone();
            table.refuse(row["id"].s(), seat, json!({"text": "8"}));
            table.refuse(row["id"].s(), seat, json!({"text": "lots"}));
            bid(&table, seat, number);
            table.reload();
        }
        // The action is over, and the bids are still nobody's business.
        assert!(!table.state()["pause"].truthy());
        for seat in FOUR {
            let seen = table.view(seat);
            assert!(!text(&seen).contains("\"7\""), "{seat}: {seen}");
        }
        table.play("open-bids", "ada", json!({}));
        let heard = sent(&table, "bo");
        assert!(heard.contains("Cy: 7."), "{heard}");
        let left =
            FOUR.map(|seat| json!([table.balance("coin", seat), table.balance("lot", seat)]));
        assert_eq!(json!(left), json!([[7, 0], [7, 0], [0, 1], [7, 0]]));
        assert_eq!(table.blocked("open-bids", "ada"), "Nothing is sealed yet");
        table.proof();
        ends.push(json!(left));
    }
    assert_eq!(ends[0], ends[1]);
}

#[test]
fn a_tie_goes_to_whoever_the_author_says() {
    let table = seated(&bids());
    table.play("auction", "ada", json!({}));
    for (seat, number) in [("bo", "5"), ("cy", "5"), ("di", "0")] {
        bid(&table, seat, number);
    }
    table.play("open-bids", "ada", json!({}));
    for seat in FOUR {
        assert_eq!(table.balance("lot", seat), 0, "a tied lot is not sold");
        assert_eq!(table.balance("coin", seat), 7);
    }
    table.proof();
}

fn moves() -> Value {
    json!([{"id": "north", "label": "Go north"}, {"id": "south", "label": "Go south"},
        {"id": "wait", "label": "Stand still"}])
}

/// Each seat puts two moves in order. One space holds one piece, and the
/// fastest gets there first.
fn plans(tells: &str) -> Value {
    let rules = json!({"tells": tells, "change": true, "picks": 2, "least": 1, "repeat": true});
    let moved = json!([branch(
        json!({"all": [is("answer", "north"),
            calc("gte", json!([ref_to("resource.space"), 1]), json!({}))]}),
        json!([adjust("space", -1, json!({})), adjust("lot", 1, json!({}))]),
        json!([])
    )]);
    let fast = json!({"order": {"by": ref_to("resource.speed")}, "rounds": true});
    book(
        "race",
        json!([
            action("hurry", json!([adjust("speed", 1, json!({}))]), json!({})),
            action(
                "plan",
                json!([
                    sealed("order", "everyone", rules, moves()),
                    each("order", fast, moved)
                ]),
                json!({})
            ),
        ]),
        coins(),
    )
}

#[test]
fn two_pieces_want_one_space_and_the_author_decides_who_gets_it() {
    for order in [["ada", "bo", "cy", "di"], ["di", "cy", "bo", "ada"]] {
        let _case = in_case(json!({"order": order}));
        let table = seated(&plans("who"));
        table.play("hurry", "cy", json!({}));
        table.play("plan", "ada", json!({}));
        for seat in order {
            table.answer("Go north", seat);
            table.reload();
            table.answer(if seat == "cy" { "Go north" } else { "Go south" }, seat);
            let both = if seat == "cy" {
                "Lock in Go north, Go north"
            } else {
                "Lock in Go north, Go south"
            };
            table.answer(both, seat);
        }
        for seat in FOUR {
            let got = i64::from(seat == "cy");
            assert_eq!(table.balance("lot", seat), got, "{seat}");
        }
        table.proof();
    }
}

#[test]
fn a_seat_changes_its_mind_until_it_locks_in() {
    let table = seated(&plans("who"));
    table.play("plan", "ada", json!({}));
    table.refuse("plan", "bo", json!({}));
    let first = table.answers("bo");
    assert_eq!(keys(&first), json!(["Go north", "Go south", "Stand still"]));
    table.answer("Go south", "bo");
    assert!(table.answers("bo").has("Take back Go south"));
    // The screen this press was on is out of date.
    table.refuse(first["Go north"].s(), "bo", json!({}));
    table.answer("Take back Go south", "bo");
    table.answer("Stand still", "bo");
    table.answer("Lock in Stand still", "bo");
    assert_eq!(table.answers("bo"), json!({}));
    table.refuse(first["Go north"].s(), "bo", json!({}));
    // Another seat's answers are its own.
    table.refuse(first["Go north"].s(), "nobody", json!({}));
    for seat in ["ada", "cy", "di"] {
        table.answer("Go south", seat);
        table.answer("Lock in Go south", seat);
    }
    assert!(!table.state()["pause"].truthy());
    table.proof();
}

#[test]
fn nobody_sees_an_answer_or_even_that_it_is_in() {
    for tells in ["who", "nothing"] {
        let _case = in_case(json!({"tells": tells}));
        let table = seated(&plans(tells));
        table.play("plan", "ada", json!({}));
        let before = FOUR.map(|seat| table.view(seat));
        table.answer("Stand still", "cy");
        table.answer("Lock in Stand still", "cy");
        for (seat, before) in FOUR.iter().zip(before).filter(|(seat, _)| **seat != "cy") {
            assert_eq!(
                table.view(seat),
                before,
                "{seat}'s screen gave something away"
            );
        }
        let seen = desk(&table, "bo");
        let pause = &seen["pending"]["session"]["pause"];
        let who = if tells == "who" {
            json!({"cy": true})
        } else {
            json!({})
        };
        assert_eq!(pause["answers"], who, "{pause}");
        assert_eq!(pause["sealed"]["picked"], json!({}));
        assert_eq!(keys(&pause["sealed"]["open"]), json!(["bo"]));
    }
}

/// A plan made now and followed one step at a time, each on their own turn.
fn orders() -> Value {
    let rules = json!({"picks": 2, "keep": true});
    let next = json!({"op": "unseal", "asked": "route", "whose": "self", "next": true,
        "as": "step"});
    book(
        "march",
        json!([
            action(
                "plan",
                json!([sealed("route", "everyone", rules, moves())]),
                json!({})
            ),
            action(
                "go",
                json!([
                    next,
                    branch(
                        is("step", "north"),
                        json!([adjust("lot", 1, json!({}))]),
                        json!([])
                    )
                ]),
                json!({})
            ),
        ]),
        coins(),
    )
}

#[test]
fn a_plan_is_opened_one_step_at_a_time() {
    let table = seated(&orders());
    table.play("plan", "ada", json!({}));
    for seat in FOUR {
        table.answer("Stand still", seat);
        table.answer("Go north", seat);
    }
    table.reload();
    table.play("go", "bo", json!({}));
    assert_eq!(table.balance("lot", "bo"), 0);
    let kept = |seat: &str| desk(&table, seat)["session"]["sealed"].clone();
    let own = kept("cy")["route"]["rows"].clone();
    assert_eq!(own.len(), 1);
    assert_eq!(own[0]["seat"], "cy");
    let rest = kept("bo")["route"]["rows"].clone();
    assert_eq!(rest[0]["picks"][0]["id"], "north");
    assert!(sent(&table, "ada").contains("Bo: Stand still."));
    assert!(!sent(&table, "ada").contains("Go north"));
    table.play("go", "bo", json!({}));
    assert_eq!(table.balance("lot", "bo"), 1);
    assert_eq!(table.blocked("go", "bo"), "You have nothing sealed");
    assert_eq!(table.blocked("go", "cy"), "");
    table.proof();
}

#[test]
fn a_seat_with_nothing_to_choose_sits_out() {
    let rich = calc("gte", json!([ref_to("resource.speed"), 1]), json!({}));
    let options = json!([{"id": "run", "label": "Run", "when": rich}]);
    let authored = |ask: Value| {
        let mut step = sealed("dash", "everyone", json!({}), options.clone());
        step["ask"] = ask;
        let won = json!([adjust("lot", 1, json!({}))]);
        book(
            "dash",
            json!([
                action("hurry", json!([adjust("speed", 1, json!({}))]), json!({})),
                action(
                    "race",
                    json!([step, each("dash", json!({}), won)]),
                    json!({})
                ),
            ]),
            coins(),
        )
    };
    let table = seated(&authored(json!({"who": "everyone"})));
    table.play("race", "ada", json!({}));
    assert!(!table.state()["pause"].truthy(), "nobody can run");
    table.play("hurry", "di", json!({}));
    table.play("race", "ada", json!({}));
    assert_eq!(table.answers("bo"), json!({}));
    table.answer("Run", "di");
    assert_eq!(table.balance("lot", "di"), 1);
    assert_eq!(table.balance("lot", "bo"), 0);
    table.proof();
    // The answer that stands is offered, so nobody can tell it was forced.
    let table = seated(&authored(json!({"who": "everyone", "none": "run"})));
    table.play("race", "ada", json!({}));
    for seat in FOUR {
        table.answer("Run", seat);
    }
    table.proof();
}

#[test]
fn a_question_inside_goes_to_the_seat_the_steps_run_for() {
    let keep = json!({"op": "choice", "as": "sure", "prompt": "Are you sure?", "type": "boolean",
        "options": [{"id": "yes", "label": "Yes", "value": true},
            {"id": "no", "label": "No", "value": false}]});
    let won = json!([
        keep,
        branch(
            ref_to("sure"),
            json!([adjust("lot", 1, json!({}))]),
            json!([])
        )
    ]);
    let authored = book(
        "doubt",
        json!([action(
            "ask",
            json!([
                sealed("way", "others", json!({"keep": true}), moves()),
                each("way", json!({}), won),
                adjust("speed", 1, json!({})),
            ]),
            json!({})
        )]),
        coins(),
    );
    let table = seated(&authored);
    table.play("ask", "ada", json!({}));
    for seat in ["di", "cy", "bo"] {
        table.answer("Go north", seat);
    }
    for (seat, said) in [("bo", "Yes"), ("cy", "No"), ("di", "Yes")] {
        table.reload();
        for other in FOUR.iter().filter(|other| **other != seat) {
            assert_eq!(table.answers(other), json!({}), "{other}");
        }
        // What the rest chose stays shut while this one answers.
        let seen = text(desk(&table, "ada"));
        assert!(!seen.contains("\"run\""), "{seen}");
        table.answer(said, seat);
    }
    assert_eq!(table.balance("lot", "bo"), 1);
    assert_eq!(table.balance("lot", "cy"), 0);
    assert_eq!(
        table.balance("speed", "ada"),
        1,
        "the action is still Ada's"
    );
    let told = table.engine.ask("ada", "/api/state")["transcript"].clone();
    for name in ["Bo", "Cy", "Di"] {
        let line = format!("{name}: Go north.");
        let lines = told.as_array().into_iter().flatten();
        let heard = lines.filter(|row| row["text"] == line.as_str()).count();
        assert_eq!(heard, 1, "{line} {told}");
    }
    table.proof();
}

#[test]
fn a_question_for_everyone_can_come_inside_another_seats_steps() {
    let inner = sealed("turn", "everyone", json!({}), moves());
    let authored = book(
        "nest",
        json!([action(
            "ask",
            json!([
                sealed("way", "next", json!({"keep": true}), moves()),
                each("way", json!({}), json!([inner])),
                adjust("speed", 1, json!({})),
            ]),
            json!({})
        )]),
        coins(),
    );
    let table = seated(&authored);
    table.play("ask", "ada", json!({}));
    table.answer("Go north", "bo");
    for seat in ["di", "ada", "cy", "bo"] {
        table.reload();
        table.answer("Go south", seat);
    }
    assert_eq!(table.balance("speed", "ada"), 1);
    table.proof();
}

#[test]
fn what_players_write_is_sealed_too() {
    let mut ask = sealed("clue", "others", json!({"keep": true}), json!(null));
    ask["write"] = json!(20);
    let authored = book(
        "clues",
        json!([
            action("write-clues", json!([ask]), json!({})),
            action(
                "read",
                json!([{"op": "unseal", "asked": "clue"}]),
                json!({})
            ),
        ]),
        coins(),
    );
    let table = seated(&authored);
    table.play("write-clues", "ada", json!({}));
    for (seat, words) in [("bo", "a red door"), ("cy", "cold iron"), ("di", "salt")] {
        let row = table.view(seat)["actions"][0].clone();
        table.play(row["id"].s(), seat, json!({ "text": words }));
    }
    for seat in ["ada", "cy", "di"] {
        assert!(!sent(&table, seat).contains("a red door"), "{seat}");
        assert!(!text(desk(&table, seat)).contains("a red door"));
    }
    table.play("read", "ada", json!({}));
    assert!(sent(&table, "ada").contains("Bo: a red door. Cy: cold iron. Di: salt."));
    table.proof();
}

#[test]
fn a_sealed_question_that_cannot_work_is_not_published() {
    let said = |steps: Value| {
        let one = json!([action("try", steps, json!({}))]);
        text(refused_publication(&book("broken", one, coins())))
    };
    let none = said(json!([sealed(
        "way",
        "others",
        json!({"picks": 40}),
        moves()
    )]));
    assert!(none.contains("from 1 to 12"), "{none}");
    let nobody = said(json!([each(
        "way",
        json!({}),
        json!([adjust("lot", 1, json!({}))])
    )]));
    assert!(nobody.contains("other seats answer"), "{nobody}");
    let loose = said(json!([
        sealed("way", "others", json!({}), moves()),
        {"op": "unseal", "asked": "way"}
    ]));
    assert!(loose.contains("kept sealed"), "{loose}");
    let early = said(json!([
        sealed("way", "others", json!({"keep": true}), moves()),
        adjust("lot", json!({"asked": "way"}), json!({}))
    ]));
    assert!(early.contains("an earlier step asked"), "{early}");
    let ranked = said(json!([
        sealed("way", "others", json!({}), moves()),
        each(
            "way",
            json!({"order": "answer"}),
            json!([adjust("lot", 1, json!({}))])
        )
    ]));
    assert!(ranked.contains("have a highest answer"), "{ranked}");
    let words = json!({"amount": {"from": lit("a"), "to": lit(3)}});
    let wrong = said(json!([sealed("way", "others", words, json!(null))]));
    assert!(wrong.contains("give a number"), "{wrong}");
}
