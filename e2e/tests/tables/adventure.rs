//! A player, a second page and a GM play a shipped adventure by its own rulebook, and it is all there after a restart.
//! A blow must wound the foe.

use crate::desk::{self, state, world, GM, JOIN};
use enedi_browser::{pause, root, scratch, until, Kind, Page, Query, Table};
use serde_json::{json, Value};

const SECRET: &str = "the tide covers a locked chest";

/// What the GM's desk knows of the foe. The players never see its hit points.
fn wounds(gm: &Page) -> Option<i64> {
    let world = world(gm);
    let foes = world["enemies"].as_array()?;
    foes.iter().find(|f| f["name"] == "Red Townsman")?["hp"].as_i64()
}

fn holds_the_board(state: &Value) -> bool {
    ["hands", "inventory"]
        .iter()
        .filter_map(|place| state["pc"][place].as_array())
        .flatten()
        .any(|thing| thing == "nail-board" || thing["id"] == "nail-board")
}

/// The first of these that can be pressed. All are greyed out while the page waits for its last press to be answered.
fn lit(page: &Page, buttons: &[Query]) -> Option<Query> {
    for _ in 0..150 {
        for button in buttons {
            for nth in 0..page.count(button) {
                let one = button.clone().nth(nth);
                if page.enabled(&one) {
                    return Some(one);
                }
            }
        }
        pause(100);
    }
    None
}

fn has_fact(gm: &Page) -> bool {
    let world = world(gm);
    let facts = world["facts"].as_array().cloned().unwrap_or_default();
    facts.iter().any(|f| f["text"] == SECRET)
}

/// Neither page of the players shows the secret or was sent it, and the second page may not read the GM's world.
fn is_kept_from(player: &Page, guest: &Page) {
    for (name, page) in [("the player", player), ("the second page", guest)] {
        assert!(
            !state(page).to_string().contains(SECRET),
            "{name} was sent the GM's secret"
        );
        assert!(
            !page.text().contains(SECRET),
            "{name} shows the GM's secret"
        );
    }
    assert_eq!(guest.fetch("GET", "/api/gm/world", Value::Null).0, 403);
}

pub fn a_shipped_adventure_is_kept_through_a_restart(kind: Kind) {
    let folder = scratch();
    let db = folder.path().join("table.sqlite");
    let scenario = root().join("engine/scenarios/nightmare_dicebound.yaml");
    let engine = root().join("engine");
    let args = [
        "--db",
        &db.to_string_lossy(),
        "--campaign",
        "minster-requiem",
        "--scenario",
        &scenario.to_string_lossy(),
    ];
    let engine = engine.to_string_lossy();
    let settings = [
        ("ENEDI_CATALOG_SEED", "23"),
        ("DM_ENGINE_DIR", engine.as_ref()),
    ];
    let mut table = Table::start(&[&args[..], &["--reset"]].concat(), &settings);
    // Tall enough that no button is scrolled off the page.
    let player = desk::page(kind, &table, 2600);
    let guest = desk::page(kind, &table, 2600);
    let gm = desk::page(kind, &table, 2600);

    desk::open(&player, JOIN);
    let play = Query::button("Play as Charles Mayhew");
    let written = Query::button("Charles Mayhew As written, with the scenario's sheet");
    player.press_for(&play, &written);
    player.press(&written);
    let roll = Query::button("Roll the round");
    player.press_for(&play, &roll);
    desk::agreed(&player, &Query::button("The Nail Board"), "/api/take");
    assert!(holds_the_board(&state(&player)), "the board was not taken");
    for place in ["the-causeway", "the-town-square"] {
        desk::agreed(
            &player,
            &Query::button("Unexplored Go and see"),
            "/api/move",
        );
        assert_eq!(state(&player)["location"]["id"], place);
    }

    desk::open(&gm, GM);
    let before = wounds(&gm).expect("the Red Townsman stands in the square");
    let mut now = before;
    let moves = [
        Query::button("Red Townsman · enemy"),
        roll,
        Query::button("Let the enemy act"),
        Query::button("Take it"),
        Query::button("End turn"),
    ];
    for _ in 0..40 {
        if now < before {
            break;
        }
        let next = lit(&player, &moves).unwrap_or_else(|| {
            panic!(
                "nothing to press in the fight: {:?}",
                player.names("button")
            )
        });
        desk::agreed(&player, &next, "/api/act");
        // The press that asked for a roll also throws it, so the state settles with no second press.
        until(15, "the roll waited for a second press", || {
            let state = state(&player);
            matches!(&state["roll_continue"], Value::Null | Value::Bool(false)).then_some(())
        });
        now = wounds(&gm).unwrap_or(0);
    }
    assert!(
        now < before,
        "no blow wounded the Red Townsman: {before} before, {now} after"
    );

    // A second page finds the seat taken, and cannot take it.
    desk::open(&guest, JOIN);
    let seen = state(&guest);
    assert_ne!(seen["seat"], "pc", "the second page took the seat");
    let seats = seen["seats"].as_array().cloned().unwrap_or_default();
    assert!(
        !seats.iter().any(|s| s["id"] == "pc" && s["open"] == true),
        "the seat is still open: {seats:?}"
    );
    let (status, claim) = guest.fetch("POST", "/api/seats/claim", json!({ "seat": "pc" }));
    assert!(
        status != 200 || claim["seat"] != "pc",
        "the second page claimed the seat"
    );

    let fact = Query::field("Fact");
    // The page swaps in a text field when the box takes the focus.
    player_types_in(&gm, &fact, SECRET);
    desk::agreed(&gm, &Query::button("Keep secret"), "/api/gm/act");
    assert!(has_fact(&gm), "the GM's desk missed the secret");
    is_kept_from(&player, &guest);

    table.stop();
    table = Table::start(&args, &settings);
    for page in [&player, &guest, &gm] {
        page.relay.moved(&table.address);
        desk::reload(page);
    }
    let kept = state(&player);
    assert_eq!(kept["seat"], "pc", "the player lost the seat");
    assert!(holds_the_board(&kept), "the board did not last");
    assert_eq!(
        wounds(&gm).unwrap_or(0),
        now,
        "the foe's wounds did not last"
    );
    let text = player.text();
    assert!(
        text.contains("Release my seat") && !text.contains("Choose a seat."),
        "the seat is off the desk: {text}"
    );
    is_kept_from(&player, &guest);
    assert!(has_fact(&gm), "the GM's secret did not last");
}

fn player_types_in(page: &Page, field: &Query, words: &str) {
    page.press(field);
    pause(300);
    page.type_text(words);
    until(
        15,
        &format!("{field:?} does not hold what was typed"),
        || (page.value(field).as_deref() == Some(words)).then_some(()),
    );
}
