//! M19. The table goes back to an earlier moment, when everybody agrees.

use serde_json::{json, Value};

use crate::projects::{action, adjust, book, published, refused_publication, resource, Project};
use crate::table::*;

/// An expedition. Somebody digs, rolls for gold, reads a letter or opens a vault.
fn expedition(moments: Value) -> Value {
    let learn = |fact: &str| json!({"op": "emit", "event": "learn", "for": "scenario", "payload": {"fact": fact}});
    let pan = json!([
        {"op": "roll", "as": "pan", "count": {"lit": 1}, "sides": 9, "mode": "sum"},
        adjust("gold", json!({"read": "pan", "reading": "sum"}), json!({})),
    ]);
    book(
        "expedition",
        json!([
            action("dig", json!([adjust("coin", 1, json!({}))]), json!({})),
            action("pan", pan, json!({})),
            action("read", json!([learn("letter")]), json!({})),
            action(
                "camp",
                json!([{"op": "moment", "do": "keep", "label": "By the fire"}]),
                json!({})
            ),
            action("open", json!([{"op": "moment", "do": "close"}]), json!({})),
            action("fail", json!([{"op": "end", "outcome": "lost"}]), json!({})),
        ]),
        json!({
            "resources": [
                resource("coin", 0, 9, "personal", json!({})),
                resource("gold", 0, 99, "personal", json!({})),
            ],
            "turns": {"phases": [{"id": "day", "label": "Day", "who": "each"}]},
            "moments": moments,
        }),
    )
}

fn table(moments: Value) -> Project {
    let letter = json!({"facts": [{"id": "letter", "text": "The letter", "known_by": []}]});
    let table = published(&expedition(moments), Dice::Seed(4), &Value::Null, &letter);
    // Both players are at the table.
    for seat in ["ada", "bo"] {
        table.engine.panel(seat);
    }
    table
}

fn list_for(table: &Project, seat: &str) -> Value {
    table.engine.ask(seat, "/api/state")["rewind"].clone()
}

fn labels(table: &Project) -> Value {
    list(
        list_for(table, "ada")["list"]
            .rows()
            .iter()
            .map(|row| &row["label"]),
    )
}

fn moment(table: &Project, label: &str) -> String {
    let kept = list_for(table, "ada")["list"].clone();
    let row = kept
        .rows()
        .iter()
        .find(|row| row["label"].s().starts_with(label));
    let row = row.unwrap_or_else(|| panic!("no {label} in {kept}"));
    row["id"].s().to_string()
}

fn says(table: &Project, who: &str, does: &str, more: Value) -> Value {
    let path = if who == "gm" {
        "/api/gm/act"
    } else {
        "/api/act"
    };
    let body = merged(json!({"type": "rewind", "op": "rewind", "do": does}), more);
    table.engine.post(who, path, body)
}

fn ask(table: &Project, who: &str, label: &str) -> Value {
    says(table, who, "ask", json!({"moment": moment(table, label)}))
}

fn done(table: &Project, seat: &str, name: &str) {
    table.play(name, seat, json!({}));
    table.play("end-turn", seat, json!({}));
}

#[test]
fn everybody_agrees_to_go_back_and_the_old_play_is_kept() {
    let table = table(json!({"keep": 4}));
    done(&table, "ada", "dig");
    done(&table, "bo", "dig");
    table.play("read", "ada", json!({}));
    assert_eq!(
        labels(&table),
        json!(["The start", "Round 1, Bo's turn", "Round 2, Ada's turn"])
    );
    let before = table.engine.campaign();

    ask(&table, "ada", "Round 1, Bo's turn");
    // The question is still open after a restart, and nothing has changed yet.
    table.engine.reload();
    let open = list_for(&table, "bo")["ask"].clone();
    assert_eq!((&open["by"], &open["mine"]), (&json!("Ada"), &json!(true)));
    assert_eq!(list_for(&table, "ada")["ask"]["waits"], json!(["Bo"]));
    assert_eq!(table.balance("coin", "bo"), 1);
    assert!(denied(|| says(&table, "ada", "agree", json!({}))).contains("already agreed"));
    let agreed = json!({"command_id": "yes-1"});
    says(&table, "bo", "agree", agreed.clone());

    assert_eq!(
        (table.balance("coin", "ada"), table.balance("coin", "bo")),
        (json!(1), json!(0))
    );
    assert!(table.engine.knows("ada", "letter"), "nobody forgets");
    assert!(!table.engine.knows("bo", "letter"));
    assert!(denied(|| table.play("dig", "ada", json!({}))).contains("Bo's turn"));
    // The same answer, sent again, is not a second one.
    let now = table.engine.campaign();
    says(&table, "bo", "agree", agreed);
    assert_eq!(table.engine.campaign(), now);

    // Another way on, and then back to the play that was left behind.
    table.play("end-turn", "bo", json!({}));
    assert_eq!(table.balance("coin", "bo"), 0);
    table.engine.reload();
    ask(&table, "bo", "The play before");
    says(&table, "ada", "agree", json!({}));
    assert_eq!(
        (
            table.balance("coin", "bo"),
            table.engine.knows("ada", "letter")
        ),
        (json!(1), true)
    );
    let after = table.engine.campaign();
    assert_eq!(after["session"]["values"], before["session"]["values"]);
    assert_eq!(after["session"]["seating"], before["session"]["seating"]);
    assert_eq!(
        after["session"]["command_log"],
        before["session"]["command_log"]
    );
    table.engine.replays();
}

#[test]
fn a_no_keeps_the_game_as_it_is() {
    let table = table(json!({"agree": "everyone"}));
    done(&table, "ada", "dig");
    let values = table.state()["values"].clone();
    ask(&table, "bo", "The start");
    assert!(denied(|| ask(&table, "ada", "The start")).contains("already asked"));
    says(&table, "ada", "refuse", json!({}));
    assert!(list_for(&table, "bo")["ask"].is_null());
    assert!(denied(|| says(&table, "ada", "agree", json!({}))).contains("Nobody asks"));
    assert!(
        denied(|| says(&table, "ada", "ask", json!({"moment": "moment-9"}))).contains("no longer")
    );
    assert!(denied(|| says(&table, "ada", "sleep", json!({}))).contains("agree, or refuse"));
    assert_eq!(table.state()["values"], values);

    // The host cannot answer for the players, and can end the question.
    ask(&table, "gm", "The start");
    assert!(denied(|| says(&table, "gm", "agree", json!({}))).contains("Others decide"));
    says(&table, "gm", "refuse", json!({}));
    assert!(list_for(&table, "bo")["ask"].is_null());
}

#[test]
fn a_later_refusal_does_not_keep_or_close_a_moment_again() {
    let table = table(json!({"at": "step"}));
    table.play("camp", "ada", json!({}));
    assert_eq!(labels(&table), json!(["The start", "By the fire"]));
    // The last action's events stay until the next one. A refusal still grows the log.
    table.refuse("dig", "bo", json!({}));
    assert_eq!(labels(&table), json!(["The start", "By the fire"]));

    table.play("open", "ada", json!({}));
    table.play("camp", "ada", json!({}));
    let kept = list_for(&table, "ada")["list"].clone();
    let fire = kept
        .rows()
        .iter()
        .rev()
        .find(|row| row["label"].s().starts_with("By the fire"))
        .unwrap();
    assert_ne!(fire["shut"], json!(true), "{kept}");
    table.refuse("dig", "bo", json!({}));
    let kept = list_for(&table, "ada")["list"].clone();
    let fire = kept
        .rows()
        .iter()
        .rev()
        .find(|row| row["label"].s().starts_with("By the fire"))
        .unwrap();
    assert_ne!(fire["shut"], json!(true), "{kept}");
    says(&table, "ada", "ask", json!({"moment": fire["id"].clone()}));
    assert_eq!(list_for(&table, "ada")["ask"]["by"], json!("Ada"));
}

#[test]
fn nobody_goes_back_past_what_cannot_be_forgotten() {
    let table = table(json!({"at": "step", "secrets": "close"}));
    table.play("camp", "ada", json!({}));
    assert_eq!(labels(&table), json!(["The start", "By the fire"]));
    table.play("dig", "ada", json!({}));
    let fire = moment(&table, "By the fire");
    table.play("open", "ada", json!({}));
    let kept = list_for(&table, "bo")["list"].clone();
    assert!(kept.rows().iter().all(|row| row["shut"] == true), "{kept}");
    let back = || says(&table, "ada", "ask", json!({"moment": fire}));
    assert!(denied(back).contains("nobody can forget"));
    // A secret that is told closes them as well, also while the table is asked.
    table.play("camp", "ada", json!({}));
    let again = list_for(&table, "ada")["list"].rows().last().unwrap()["id"].clone();
    says(&table, "ada", "ask", json!({"moment": again}));
    table.play("read", "ada", json!({}));
    assert!(list_for(&table, "ada")["ask"].is_null());
    assert!(denied(|| says(&table, "ada", "ask", json!({"moment": again}))).contains("forget"));
    assert_eq!(table.balance("coin", "ada"), 1);
}

#[test]
fn the_host_alone_can_decide_and_the_dice_fall_as_the_book_says() {
    for (dice, same) in [("same", true), ("new", false)] {
        let table = table(json!({"agree": "host", "dice": dice}));
        table.play("dig", "ada", json!({}));
        let mut found = Vec::new();
        for turn in 0..3 {
            let name = ["pan", "pan", "pan"][turn];
            table.play(name, "ada", json!({}));
            found.push(table.balance("gold", "ada"));
            table.play("fail", "ada", json!({}));
            // Also once the game is lost.
            ask(&table, "ada", "The start");
            assert!(denied(|| says(&table, "bo", "agree", json!({}))).contains("Others decide"));
            says(&table, "gm", "agree", json!({}));
            assert_eq!(table.balance("gold", "ada"), 0);
            assert_eq!(table.engine.campaign()["status"], "active");
        }
        let level = found.iter().all(|gold| *gold == found[0]);
        assert_eq!(level, same, "{dice}: {found:?}");
        table.engine.replays();
    }
}

#[test]
fn only_so_many_moments_are_kept_and_no_desk_is_sent_one() {
    let table = table(json!({"keep": 2, "at": "round"}));
    for _ in 0..3 {
        done(&table, "ada", "dig");
        done(&table, "bo", "dig");
    }
    assert_eq!(labels(&table), json!(["Round 3", "Round 4"]));
    for who in ["ada", "bo", "gm"] {
        let sent = table.engine.ask(who, "/api/state").to_string();
        assert!(
            !sent.contains("\"moments\"") && !sent.contains("memories"),
            "{who}"
        );
    }
}

#[test]
fn going_back_has_to_make_sense_in_the_book() {
    for (moments, says) in [
        (json!({"at": "noon"}), "choose one of"),
        (json!({"keep": 0}), "from 1 to 10"),
        (json!({"when": "turn"}), "no such field"),
        (Value::Null, "does not go back"),
    ] {
        let said = refused_publication(&expedition(moments.clone())).to_string();
        assert!(said.contains(says), "{moments}: {said}");
    }
}
