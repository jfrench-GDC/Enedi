//! M20. Talk that the rules limit: a message goes to the seats it is for, may not
//! say certain words, and is paid for only once it is sent.

use enedi_core::native_host::NativeHost;
use serde_json::{json, Value};

use crate::projects::{
    action, adjust, book, branch, calc, lit, published, ref_to, refused_publication, resource,
    Project,
};
use crate::table::*;

/// Three players. Each may send the next one a word, once.
fn seated(book: &Value) -> Project {
    let seats = ["ada", "bo", "cy"].map(|seat| json!({"id": seat, "name": capital(seat), "hp": 9}));
    published(book, Dice::Seed(1), &json!(seats), &Value::Null)
}

fn hinting(question: Value) -> Value {
    hinting_then(question, adjust("hints", -1, json!({})))
}

fn hinting_then(question: Value, then: Value) -> Value {
    let left = calc("gte", json!([ref_to("resource.hints"), lit(1)]), json!({}));
    let question = merged(
        json!({"op": "choice", "as": "hint", "prompt": "Give a hint", "type": "text"}),
        question,
    );
    book(
        "hints",
        json!([action(
            "hint",
            json!([question, then]),
            json!({"available": left})
        )]),
        json!({"resources": [resource("hints", 1, 9, "personal", json!({}))]}),
    )
}

/// Everything that one seat's screen can get from the table.
fn screen(table: &Project, seat: &str) -> String {
    text(table.engine.ask(seat, "/api/state")).to_lowercase()
}

/// The button that sends what Ada wrote.
fn send(table: &Project) -> String {
    let rows = table.view("ada")["actions"].clone();
    let row = rows.rows().iter().find(|row| row["write"].truthy());
    let row = row.unwrap_or_else(|| panic!("nothing to write: {rows}"));
    row["id"].s().to_string()
}

#[test]
fn a_message_reaches_only_who_it_is_for() {
    let tell = json!({"who": "next", "most": 2, "never": ["harbour"]});
    let table = seated(&hinting(json!({"write": 40, "tell": tell})));
    table.play("hint", "ada", json!({}));
    let hints = || table.balance("hints", "ada");
    // A hint that is not allowed changes nothing, and she may try again.
    let why = table.refuse(&send(&table), "ada", json!({"text": "Old HARBOURS"}));
    assert_eq!(why, "You may not say \u{201c}harbour\u{201d}");
    assert_eq!(
        table.refuse(
            &send(&table),
            "ada",
            json!({"command_id": "again", "text": "by the grey water"})
        ),
        "Say it in at most 2 words"
    );
    assert_eq!(hints(), 1);
    table.reload();
    table.play(&send(&table), "ada", json!({"text": "salt water"}));
    assert_eq!(hints(), 0);
    // One hint was all she had.
    table.refuse("hint", "ada", json!({}));
    for reload in [false, true] {
        if reload {
            table.reload();
        }
        assert_eq!(
            table.view("ada")["signals"],
            json!(["You told Bo: salt water"])
        );
        assert_eq!(
            table.view("bo")["signals"],
            json!(["Ada told you: salt water"])
        );
        assert!(table.view("cy")["signals"].is_null());
        let others = screen(&table, "cy");
        assert!(!others.contains("salt water"), "{others}");
        assert!(others.contains("ada sends a message to bo."), "{others}");
        // No seat's transcript repeats it, since everyone reads the same one.
        let said = text(table.engine.ask("bo", "/api/state")["transcript"].clone());
        assert!(!said.contains("salt water"), "{said}");
    }
    table.proof();
}

#[test]
fn a_signal_from_a_list_can_stay_unnoticed() {
    let signs = json!([{"id": "red", "label": "Touch the nose", "value": "red"},
        {"id": "blue", "label": "Cough twice", "value": "blue"}]);
    for seen in [Value::Null, json!("nothing")] {
        let tell = merged(
            json!({"who": "next"}),
            match &seen {
                Value::Null => json!({}),
                seen => json!({ "seen": seen }),
            },
        );
        // The rules act on the signal, and that gives nothing away by itself.
        let red = calc("eq", json!([ref_to("hint"), lit("red")]), json!({}));
        let then = branch(red, json!([adjust("hints", -1, json!({}))]), json!([]));
        let book = hinting_then(json!({"options": signs, "tell": tell}), then);
        let table = seated(&book);
        table.play("hint", "ada", json!({}));
        table.answer("Touch the nose", "ada");
        assert_eq!(
            table.view("bo")["signals"],
            json!(["Ada told you: Touch the nose"])
        );
        let others = screen(&table, "cy");
        assert!(!others.contains("touch the nose"), "{others}");
        assert_eq!(
            others.contains("sends a message"),
            seen.is_null(),
            "{others}"
        );
        table.proof();
    }
}

#[test]
fn a_message_that_cannot_be_private_is_not_published() {
    let faults = |more: Value| text(refused_publication(&hinting(more)));
    let signs = json!([{"id": "red", "label": "Red"}]);
    let many = json!({"options": signs, "ask": {"who": "others"}, "tell": {"who": "next"}});
    assert!(faults(many).contains("comes from one player"));
    let words = json!({"options": signs, "tell": {"who": "next", "most": 1}});
    assert!(faults(words).contains("only a written message"));
    assert!(faults(json!({"write": 9, "tell": {}})).contains("who hears the answer"));
}

/// All that the table's own address gives a player who joins without a screen.
fn joined(table: &Project, seat: &str) -> String {
    let folder = Folder::new();
    let path = folder.path().join("table.sqlite");
    let host = NativeHost::open(path.to_str().unwrap(), "joined", table.engine.campaign()).unwrap();
    host.request(json!({"op": "tokens", "host_token": "host", "guest_token": "guest"}))
        .unwrap();
    let joined = host
        .client_request(
            json!({"op": "join", "connection_id": "phone", "token": "guest",
            "seat": seat, "claim_id": "claim"}),
        )
        .unwrap();
    let seen = host
        .client_request(json!({"op": "project", "connection_id": "phone",
            "connection_token": joined["connection_token"]}))
        .unwrap();
    joined.to_string() + &seen.to_string()
}

#[test]
fn a_rule_that_goes_on_after_a_message_keeps_it_between_the_two() {
    let question = json!({"write": 40, "tell": {"who": "next"}});
    let then = json!({"op": "choice", "as": "fair", "type": "text", "prompt": "Was that fair?",
        "ask": {"who": "previous"}, "options": [{"id": "yes", "label": "Quite fair"}]});
    let table = seated(&hinting_then(question, then));
    table.play("hint", "ada", json!({}));
    table.play(&send(&table), "ada", json!({"text": "salt water"}));
    for seat in ["ada", "bo"] {
        assert!(joined(&table, seat).contains("salt water"), "{seat}");
    }
    let others = joined(&table, "cy");
    assert!(others.contains("Was that fair?"), "{others}");
    assert!(!others.contains("salt water"), "{others}");
}
