//! Two players and a GM share a table through a failed save and a restart. Each keeps their seat and sees only what is
//! theirs, a pending decision is still pending, and a command sent again is not done twice.

use crate::desk::{self, world, GM, JOIN};
use enedi_browser::{keys, pause, scratch, until, Kind, Page, Query, Table};
use serde_json::{json, Value};
use std::collections::HashMap;

const SECRET: &str = "the-bell-is-under-the-dock";
const LIT: &str = "the lantern is lit";
const PROMPT: &str = "Approve this action before it runs.";

fn seed() -> Value {
    json!({
        "id": "dock",
        "title": "Dock",
        "status": "active",
        "current_location": "dock",
        "secret": SECRET,
        "facts": [
            { "id": "open-fact", "text": LIT, "known_by": ["ada"] },
            { "id": "hidden-fact", "text": "the bell is under the dock", "kind": "gm_secret" },
        ],
        "seats": ["ada", "bram"],
        "turn_order": ["ada", "bram"],
        "document": { "procedures": [
            {
                "id": "mark", "label": "Mark", "player_action": true,
                "steps": [{ "op": "set", "name": "note", "type": "boolean", "value": { "lit": true } }],
            },
            {
                "id": "ask", "label": "Ask", "player_action": true,
                "steps": [{
                    "op": "choice", "as": "n", "type": "number", "participant": "gm", "prompt": PROMPT,
                    "external": {
                        "domain": { "type": "integer", "min": 1, "max": 100 },
                        "audience": "gm", "timeout": "hold", "continuation": "resume",
                    },
                }],
            },
        ] },
    })
}

fn seated(page: &Page, seat: &str) {
    let text = page.text();
    assert!(
        !text.contains("Choose a seat.") && !text.contains(&format!("Play as {seat}")),
        "{seat} is still choosing a seat"
    );
}

/// The name of the control that Tab has reached.
fn reached(page: &Page) -> String {
    let name = page.eval(
        "const id = document.activeElement.getAttribute('aria-activedescendant');
         return document.getElementById(id ?? '')?.getAttribute('aria-label') ?? ''",
        json!([]),
    );
    name.as_str().unwrap_or("").to_string()
}

fn claim_with_the_keyboard(page: &Page, seat: &str) {
    page.eval(
        "document.querySelector('canvas[data-rune-canvas]').focus()",
        json!([]),
    );
    let button = format!("Play as {seat}");
    let mut passed = Vec::new();
    while reached(page) != button {
        assert!(passed.len() < 12, "Tab never reached {button}: {passed:?}");
        passed.push(reached(page));
        page.type_text(&keys::TAB.to_string());
        pause(150);
    }
    page.type_text(" ");
    page.wait(15, &Query::button("Mark"));
    seated(page, seat);
}

fn light([r, g, b, _]: [u8; 4]) -> f64 {
    let part = |v: u8| {
        let v = f64::from(v) / 255.0;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * part(r) + 0.7152 * part(g) + 0.0722 * part(b)
}

/// The words of a button must stand out from it by 4.5 to 1, measured on the screen.
fn is_readable(page: &Page, button: &Query) {
    let [x, y, w, h] = page.place(button).expect("the button");
    let (width, height, pixels) = page.screenshot();
    let shown = page
        .eval("return innerWidth", json!([]))
        .as_f64()
        .unwrap_or(1.0);
    let scale = f64::from(width) / shown;
    let at = |v: f64| (v * scale).round() as u32;
    let mut inside = Vec::new();
    for row in at(y)..at(y + h).min(height) {
        for column in at(x)..at(x + w).min(width) {
            inside.push(pixels[(row * width + column) as usize]);
        }
    }
    let mut counts: HashMap<[u8; 4], usize> = HashMap::new();
    for pixel in &inside {
        *counts.entry(*pixel).or_default() += 1;
    }
    let ground = counts
        .into_iter()
        .max_by_key(|(_, n)| *n)
        .expect("a button on the screen")
        .0;
    let brightest = inside.iter().map(|p| light(*p)).fold(0.0, f64::max);
    let ratio = (brightest + 0.05) / (light(ground) + 0.05);
    assert!(
        ratio >= 4.5,
        "{button:?} has a contrast of only {ratio:.2} to 1"
    );
}

fn say(page: &Page, line: &str) {
    let field = Query::field("Talk, look, act…");
    page.wait(10, &field);
    let [x, y, w, h] = page.place(&field).expect("the line");
    page.click_at(x + (w / 2.0).max(8.0), y + (h / 2.0).max(8.0));
    pause(200);
    page.type_text(line);
    desk::agreed(page, &Query::button("Send"), "/api/turn");
}

fn wait_for_prompt(gm: &Page, there: bool) {
    until(
        15,
        &format!("the GM's decision should be there: {there}"),
        || (world(gm)["procedure_prompt"].is_null() != there).then_some(()),
    );
}

/// The ids that Mark was sent with, oldest first.
fn marks(page: &Page) -> Vec<Value> {
    let sent = page.relay.sent("/api/act");
    let bodies = sent.iter().map(|e| e.json());
    bodies
        .filter(|b| b["action"] == "mark")
        .map(|b| b["command_id"].clone())
        .collect()
}

pub fn two_players_and_a_gm_keep_their_table_through_a_failed_save_and_a_restart(kind: Kind) {
    let folder = scratch();
    let seed = folder.write("seed.json", &seed().to_string());
    let (seed, db) = (
        seed.to_string_lossy().into_owned(),
        folder.path().join("table.sqlite"),
    );
    let args = [
        "--db",
        &db.to_string_lossy(),
        "--campaign",
        "dock",
        "--seed",
        &seed,
    ];
    let settings = [("ENEDI_HOST_TEST_HOOKS", "1")];
    let mut table = Table::start(&[&args[..], &["--reset"]].concat(), &settings);
    let ada = desk::page(kind, &table, 1200);
    let bram = desk::page(kind, &table, 1200);
    let gm = desk::page(kind, &table, 1200);
    let mark = Query::button("Mark");

    desk::open(&ada, JOIN);
    is_readable(&ada, &Query::button("Play as ada"));
    claim_with_the_keyboard(&ada, "ada");
    desk::open(&bram, JOIN);
    bram.press_for(&Query::button("Play as bram"), &mark);
    seated(&bram, "bram");
    desk::open(&gm, GM);

    // Each player sees only what is theirs, on the page and in what the page is sent.
    let see = |ada: &Page, bram: &Page| {
        let (adas, brams) = (desk::state(ada).to_string(), desk::state(bram).to_string());
        assert!(adas.contains(LIT), "ada has lost her fact: {adas}");
        assert!(!brams.contains(LIT), "bram was sent ada's fact");
        assert!(!bram.text().contains(LIT), "bram sees ada's fact");
        for (name, words) in [("ada", ada.text() + &adas), ("bram", bram.text() + &brams)] {
            assert!(!words.contains(SECRET), "{name} has the secret");
            assert!(
                !words.contains("the bell is under the dock"),
                "{name} has the hidden fact"
            );
        }
    };
    see(&ada, &bram);

    let line = "Ada lights the lantern.";
    say(&ada, line);
    let transcript = desk::state(&ada)["transcript"].to_string();
    assert!(
        transcript.contains(line),
        "not in the transcript: {transcript}"
    );
    desk::agreed(&ada, &mark, "/api/act");
    assert_eq!(marks(&ada).len(), 1);
    assert!(marks(&ada)[0].is_string(), "Mark was sent with no id");

    // A save that fails leaves nothing behind.
    desk::agreed(
        &gm,
        &Query::button("Fail the next save"),
        "/api/gm/fail-save",
    );
    let ask = Query::button("Ask");
    let refused = bram.press_to_send(&ask, "/api/act");
    assert!(
        refused.status != Some(200) || !refused.answer()["error"].is_null(),
        "the failed save still did it: {}",
        refused.reply
    );
    pause(400);
    assert!(
        world(&gm)["procedure_prompt"].is_null(),
        "the failed save left a decision"
    );
    assert!(
        !gm.text().contains(PROMPT),
        "the failed save left a decision on the desk"
    );

    // Asked again, it waits for the GM, and still does after a restart.
    let asked = bram.press_to_send(&ask, "/api/act");
    assert_eq!(asked.status, Some(200), "{}", asked.reply);
    wait_for_prompt(&gm, true);
    let prompt = Query::words(PROMPT);
    gm.wait(15, &prompt);

    table.stop();
    table = Table::start(&args, &settings);
    for page in [&ada, &bram, &gm] {
        page.relay.moved(&table.address);
        desk::reload(page);
    }
    for (page, name) in [(&ada, "ada"), (&bram, "bram")] {
        let text = page.text();
        assert!(
            text.contains("Release my seat"),
            "{name} lost the seat: {text}"
        );
        assert!(
            !text.contains("Choose a seat."),
            "{name} lost the seat: {text}"
        );
        assert_eq!(desk::state(page)["seat"], name);
    }
    ada.wait(15, &mark);
    ada.press_for(&Query::role_like("button", "LOG"), &Query::words(line));
    ada.press(&Query::role_like("button", "NARRATIVE"));
    gm.wait(15, &prompt);
    see(&ada, &bram);
    assert_eq!(desk::state(&ada)["turn_order"], json!(["ada", "bram"]));

    // The GM decides, and the table goes on.
    desk::agreed(&gm, &Query::button("Resolve with 4"), "/api/gm/act");
    wait_for_prompt(&gm, false);
    until(15, "ada's desk still waits", || {
        (!ada.text().contains("Waiting for the acting player")).then_some(())
    });
    desk::agreed(&ada, &mark, "/api/act");
    let ids = marks(&ada);
    assert_eq!(ids.len(), 2);
    assert_eq!(ids[0], ids[1], "Mark was sent again with a new id");
}
