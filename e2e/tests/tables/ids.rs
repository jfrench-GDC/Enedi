//! 22. The player's desk, the GM's desk and the browser reuse an id, and the browser keeps every outstanding id.

use crate::desk::{self, GM, JOIN};
use enedi_browser::{scratch, until, Exchange, Kind, Page, Query, Table};
use serde_json::{json, Value};
use std::collections::BTreeSet;

const SCENARIO: &str = "
id: harbour
title: The Harbour
ruleset: harbour-rules
starting_location: quay
locations:
- {id: quay, name: The Quay, description: Wet boards., exits: []}
party: [{id: ada, name: Ada}]
procedures:
- id: mark
  label: Mark
  player_action: true
  steps: [{op: set, name: note, type: boolean, value: {lit: true}}]
- id: gain
  label: Gain
  player_action: true
  steps: [{op: set, name: note, type: boolean, value: {lit: true}}]
- id: vow
  label: Vow
  player_action: true
  automation_level: adjudicated
  steps: [{op: set, name: note, type: boolean, value: {lit: true}}]
";

/// The ids the browser holds for commands it has had no answer to.
fn kept(page: &Page) -> BTreeSet<String> {
    let held = page.eval(
        "return Object.values(JSON.parse(sessionStorage.getItem('dm-pending-command') || '{}'))",
        json!([]),
    );
    let held = held.as_array().cloned().unwrap_or_default();
    held.iter()
        .filter_map(|v| v.as_str().map(String::from))
        .collect()
}

fn command(sent: &Exchange) -> (String, String) {
    let body = sent.json();
    let part = |key: &str| body[key].as_str().map(String::from);
    let name = part("action").or_else(|| part("op")).unwrap_or_default();
    (name, part("command_id").unwrap_or_default())
}

/// Every id that a command has been sent with, oldest first.
fn sent(page: &Page, name: &str) -> Vec<String> {
    page.relay
        .log()
        .iter()
        .filter(|e| e.method == "POST" && ["/api/act", "/api/gm/act"].contains(&e.path.as_str()))
        .map(command)
        .filter(|(command, _)| command == name)
        .map(|(_, id)| id)
        .collect()
}

/// A press that lands while the page redraws is lost, so this presses again until a request goes out.
fn press_until_sent(page: &Page, button: &Query, name: &str) {
    let before = sent(page, name).len();
    for _ in 0..4 {
        page.press(button);
        for _ in 0..60 {
            if sent(page, name).len() > before {
                break;
            }
            enedi_browser::pause(100);
        }
        if sent(page, name).len() > before {
            break;
        }
    }
    assert_eq!(
        sent(page, name).len(),
        before + 1,
        "{button:?} sends {name} once"
    );
}

fn holds(page: &Page, ids: &[&str]) {
    let wanted: BTreeSet<String> = ids.iter().map(|id| id.to_string()).collect();
    until(
        5,
        &format!("the browser does not hold just {wanted:?}"),
        || (kept(page) == wanted).then_some(()),
    );
}

pub fn the_browser_reuses_a_player_id_a_gm_id_and_every_outstanding_id(kind: Kind) {
    let folder = scratch();
    let scenario = folder.write("harbour.yaml", SCENARIO);
    let db = folder.path().join("table.sqlite");
    let args = [
        "--db",
        &db.to_string_lossy(),
        "--campaign",
        "harbour",
        "--scenario",
        &scenario.to_string_lossy(),
    ];
    let table = Table::start(&args, &[("DM_TABLE_MANUAL", "1")]);
    let page = desk::page(kind, &table, 720);

    // The first request of each of these never arrives.
    let mut lost: BTreeSet<&str> = ["mark", "gain", "procedure_answer"].into();
    page.relay.lose(move |request| {
        request.method == "POST"
            && request.path.ends_with("act")
            && lost.remove(command(request).0.as_str())
    });

    page.goto(JOIN);
    desk::agreed(
        &page,
        &Query::role_like("button", "Ada"),
        "/api/seats/claim",
    );
    let (mark, gain) = (Query::button("Mark"), Query::button("Gain"));
    page.wait(20, &mark);

    // Two actions are lost on the way. The browser keeps an id for each.
    press_until_sent(&page, &mark, "mark");
    press_until_sent(&page, &gain, "gain");
    let mark_id = sent(&page, "mark").remove(0);
    let gain_id = sent(&page, "gain").remove(0);
    let unlike: BTreeSet<&str> = [mark_id.as_str(), &gain_id, ""].into();
    assert_eq!(unlike.len(), 3, "each has an id of its own: {unlike:?}");
    holds(&page, &[&mark_id, &gain_id]);

    // Pressed again, Mark goes with the id it had. Gain's id is still kept.
    press_until_sent(&page, &mark, "mark");
    assert_eq!(sent(&page, "mark"), [mark_id.clone(), mark_id.clone()]);
    holds(&page, &[&gain_id]);

    // A vow waits for the GM. The GM's desk in the same browser does the same with its answer.
    let vow = page.press_to_send(&Query::button("Vow"), "/api/act");
    assert_eq!(vow.status, Some(200), "{}", vow.reply);
    page.goto(GM);
    let approve = Query::role_like("button", "Approve");
    page.wait(30, &approve);
    press_until_sent(&page, &approve, "procedure_answer");
    let answer_id = sent(&page, "procedure_answer").remove(0);
    let unlike: BTreeSet<&str> = [mark_id.as_str(), &gain_id, &answer_id, ""].into();
    assert_eq!(unlike.len(), 4, "each has an id of its own: {unlike:?}");
    let held = kept(&page);
    assert!(
        held.contains(&gain_id) && held.contains(&answer_id),
        "{held:?}"
    );
    press_until_sent(&page, &approve, "procedure_answer");
    assert_eq!(
        sent(&page, "procedure_answer"),
        [answer_id.clone(), answer_id.clone()]
    );
    until(5, "the answered id is still held", || {
        (!kept(&page).contains(&answer_id)).then_some(())
    });
    assert!(kept(&page).contains(&gain_id));
    assert_ne!(desk::world(&page), Value::Null);
}
