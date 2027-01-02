//! M12 part 3. Numbers that are worked out as they are read, what changes them
//! while its source is there, and things that are allowed, forbidden or excepted.

use serde_json::{json, Value};

use crate::projects::{
    action, adjust, book, branch, calc, lit, published, ref_to, refused_publication, resource,
    Project,
};
use crate::table::*;
use crate::written::in_case;

fn change(id: &str, on: &str, does: &str, more: Value) -> Value {
    merged(
        json!({"id": id, "label": capital(id), "on": on, "do": does, "when": ref_to(&format!("condition.{id}"))}),
        more,
    )
}

fn by(amount: i64) -> Value {
    json!({"by": lit(amount)})
}

/// Each source is a condition that one action puts on and another takes off.
fn rules(derived: Value, modifiers: Value, sources: &[&str], acts: Value) -> Value {
    let mut all = acts.rows().to_vec();
    for source in sources {
        let gain = json!([{"op": "condition", "id": source}]);
        let lose = json!([{"op": "condition", "id": source, "remove": true}]);
        all.push(action(&format!("gain-{source}"), gain, json!({})));
        all.push(action(&format!("lose-{source}"), lose, json!({})));
    }
    let conditions = sources.iter();
    let conditions = conditions.map(|id| json!({"id": id, "label": capital(id)}));
    let parts = json!({
        "resources": [
            resource("fame", 0, 99, "personal", json!({"other_write": true})),
            resource("kept", 0, 99, "personal", json!({})),
            resource("skill", 1, 99, "personal", json!({})),
        ],
        "conditions": conditions.collect::<Vec<_>>(),
        "derived": derived, "modifiers": modifiers,
    });
    book("changes", json!(all), parts)
}

fn seated(book: &Value) -> Project {
    let seats = ["ada", "bo", "cy"].map(|seat| json!({"id": seat, "name": capital(seat)}));
    published(book, Dice::Seed(1), &json!(seats), &Value::Null)
}

fn might() -> Value {
    json!([{"id": "might", "label": "Might", "base": lit(3), "shown": true}])
}

/// Write down what the value is now.
fn note() -> Value {
    json!([action(
        "note",
        json!([
            {"op": "set", "name": "was", "type": "number", "value": ref_to("resource.fame")},
            adjust("fame", calc("sub", json!([ref_to("derived.might"), ref_to("was")]), json!({})), json!({})),
        ]),
        json!({})
    )])
}

fn shown(table: &Project, seat: &str) -> Value {
    by_id(&table.view(seat)["derived"], "might").clone()
}

#[test]
fn what_changes_a_number_counts_in_the_authors_order_while_its_source_is_there() {
    let (ring, rage) = (
        change("ring", "might", "add", by(2)),
        change("rage", "might", "multiply", by(2)),
    );
    for (rows, both) in [(json!([ring, rage]), 10), (json!([rage, ring]), 8)] {
        let _case = in_case(json!({ "both": both }));
        let table = seated(&rules(might(), rows, &["ring", "rage"], note()));
        let seat = "ada";
        let reads = |want: i64| {
            assert_eq!(shown(&table, seat)["current"], want);
            table.play("note", seat, json!({}));
            assert_eq!(table.balance("fame", seat), want);
        };
        reads(3);
        table.play("gain-ring", seat, json!({}));
        table.play("gain-rage", seat, json!({}));
        reads(both);
        assert_eq!(shown(&table, "bo")["current"], 3, "Bo has neither");
        table.play("lose-ring", seat, json!({}));
        reads(6);
        assert_eq!(shown(&table, seat)["why"], "3, Rage: 6");
        table.proof();
    }
}

#[test]
fn a_stored_number_stays_as_it_was_when_the_source_goes() {
    let keep = action(
        "swing",
        json!([
            {"op": "set", "name": "then", "type": "number", "value": ref_to("derived.might")},
            {"op": "condition", "id": "ring", "remove": true},
            adjust("kept", ref_to("then"), json!({})),
            adjust("fame", ref_to("derived.might"), json!({})),
        ]),
        json!({}),
    );
    let rows = json!([change("ring", "might", "add", by(2))]);
    let table = seated(&rules(might(), rows, &["ring"], json!([keep])));
    table.play("gain-ring", "ada", json!({}));
    table.play("swing", "ada", json!({}));
    assert_eq!(table.balance("kept", "ada"), 5);
    assert_eq!(table.balance("fame", "ada"), 3);
    table.proof();
}

fn flight(wins: &str) -> Value {
    json!([{"id": "may-fly", "label": "May fly", "type": "boolean", "wins": wins, "shown": true}])
}

fn flying() -> (Value, [&'static str; 4]) {
    let rows = json!([
        change("wings", "may-fly", "allow", json!({})),
        change("spell", "may-fly", "allow", json!({})),
        change("net", "may-fly", "forbid", json!({})),
        {"id": "hush", "label": "Hush", "do": "suppress", "of": ["spell"],
            "when": ref_to("condition.hush")},
    ]);
    (rows, ["wings", "spell", "net", "hush"])
}

#[test]
fn two_sources_allow_the_same_thing_and_the_author_says_which_exception_wins() {
    let fly = json!([action(
        "fly",
        json!([adjust("fame", 1, json!({}))]),
        json!({"available": ref_to("derived.may-fly")})
    )]);
    for (wins, netted) in [("forbid", false), ("allow", true)] {
        let _case = in_case(json!({ "wins": wins }));
        let (rows, sources) = flying();
        let table = seated(&rules(flight(wins), rows, &sources, fly.clone()));
        let go = |name: &str| table.play(name, "ada", json!({}));
        let can = || table.offers("ada").rows().iter().any(|id| id == "fly");
        assert!(!can());
        go("gain-wings");
        go("gain-spell");
        assert!(can());
        // Silence one source, and the other still allows it.
        go("gain-hush");
        assert!(can());
        go("lose-wings");
        assert!(!can());
        table.refuse("fly", "ada", json!({}));
        // The silence ends, and what it silenced is back by itself.
        go("lose-hush");
        assert!(can());
        go("gain-net");
        assert_eq!(can(), netted);
        if netted {
            go("fly");
        } else {
            table.refuse("fly", "ada", json!({}));
        }
        assert_eq!(table.balance("fame", "ada"), i64::from(netted));
        table.proof();
    }
}

#[test]
fn a_rule_reads_the_worked_out_number_of_whoever_is_aimed_at_or_picked() {
    let strike = json!([branch(
        calc("gt", json!([4, ref_to("aim.derived.might")]), json!({})),
        json!([adjust("fame", 1, json!({}))]),
        json!([])
    )]);
    let praise = json!([
        {"op": "gather", "as": "strong", "from": "everyone",
            "where": calc("gte", json!([{"item": "derived.might"}, 5]), json!({}))},
        adjust("fame", 10, json!({"target": {"picked": "strong"}})),
    ]);
    let acts = json!([
        action("strike", strike, json!({})),
        action("praise", praise, json!({})),
    ]);
    let rows = json!([change("ring", "might", "add", by(2))]);
    let table = seated(&rules(might(), rows, &["ring"], acts));
    table.play("gain-ring", "bo", json!({}));
    table.play("strike", "ada", json!({"target": "bo"}));
    assert_eq!(table.balance("fame", "ada"), 0);
    table.play("strike", "ada", json!({"target": "cy"}));
    assert_eq!(table.balance("fame", "ada"), 1);
    table.play("praise", "ada", json!({}));
    let fame = ["ada", "bo", "cy"].map(|seat| table.balance("fame", seat));
    assert_eq!(fame, [json!(1), json!(10), json!(0)]);
    table.proof();
}

#[test]
fn changes_that_cannot_be_settled_are_not_published() {
    let (flights, sources) = flying();
    let mut open = flight("forbid");
    open[0].drop_key("wins");
    let circle = json!([
        {"id": "might", "label": "Might", "base": ref_to("derived.speed")},
        {"id": "speed", "label": "Speed", "base": lit(1)},
    ]);
    let back = json!([{"id": "odd", "on": "speed", "do": "add", "by": ref_to("derived.might")}]);
    let quiet = |id: &str, of: &str| json!({"id": id, "do": "suppress", "of": [of]});
    for (derived, modifiers, why) in [
        (open, flights, "choose which one wins"),
        (circle, back, "worked out from itself"),
        (
            might(),
            json!([quiet("hush", "shout"), quiet("shout", "hush")]),
            "switch each other off",
        ),
        (
            might(),
            json!([change(
                "ring",
                "might",
                "add",
                json!({"by": ref_to("resource.gone")})
            )]),
            "missing reference resource.gone",
        ),
        (
            might(),
            json!([change("ring", "might", "allow", json!({}))]),
            "choose what this does to the value",
        ),
        (
            might(),
            json!([change(
                "ring",
                "might",
                "add",
                json!({"by": lit(1), "when": lit(1)})
            )]),
            "true or false",
        ),
    ] {
        let _case = in_case(json!({ "why": why }));
        let said = text(refused_publication(&rules(
            derived,
            modifiers,
            &sources,
            json!([]),
        )));
        assert!(said.contains(why), "{said}");
    }
}

/// A number only the GM sees does not reach players through one worked out from it.
#[test]
fn a_shown_value_cannot_give_away_what_only_the_gm_sees() {
    let derived = json!([{"id": "might", "label": "Might", "base": lit(1), "shown": true}]);
    let doom = change(
        "doom",
        "might",
        "add",
        json!({"by": ref_to("resource.secret")}),
    );
    let mut book = rules(derived, json!([doom]), &["doom"], json!([]));
    let secret = resource("secret", 4, 9, "personal", json!({"visibility": "gm"}));
    let kept = book["procedures"]["resources"].as_array_mut().unwrap();
    kept.push(secret);
    let said = text(refused_publication(&book));
    assert!(said.contains("only the GM sees"), "{said}");
    book["procedures"]["derived"][0]["shown"] = json!(false);
    let table = seated(&book);
    table.play("gain-doom", "ada", json!({}));
    assert!(table.view("ada")["derived"].is_null());
}
