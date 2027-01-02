//! axe-core on the pages that people use: a player's desk, the GM's desk and Studio. Build
//! both sides first: `(cd core && cargo build --bin enedi_host)` and `bash studio/web/build.sh`.
//!
//! Studio draws on a canvas and mirrors its controls into the page for a screen reader, so
//! these rules read the mirror. Colours are on the canvas, where `cargo enedi contrast`
//! checks the design's pairs instead.

use enedi_browser::{root, scratch, Kind, Page, Query, Relay, Table};
use serde_json::{json, Value};

const HARBOUR: &str = "id: harbour
title: The Harbour
ruleset: harbour-rules
starting_location: quay
locations: [{id: quay, name: The Quay, description: Wet boards.}]
objectives: [{name: Wait for the tide}]
party: [{id: ada, name: Ada}]
procedures:
- id: wait
  label: Wait
  player_action: true
  steps: [{op: emit, event: waited, for: scenario, payload: {}}]
";

/// Known and still to be fixed: Studio's page stops a phone from zooming. Take a rule out of
/// here with the change that mends it.
const KNOWN: [&str; 1] = ["meta-viewport"];

/// The rules that the open page breaks, with the first few places that break each.
fn broken(page: &Page) -> Vec<String> {
    let axe = std::fs::read_to_string(root().join("e2e/vendor/axe.min.js")).expect("axe");
    let found = page.eval_later(
        "(0, eval)(args[0]); return await window.axe.run(document, { runOnly: args[1] });",
        json!([axe, ["wcag2a", "wcag2aa", "wcag21a", "wcag21aa"]]),
    );
    let passed = found["passes"].as_array().map_or(0, Vec::len);
    assert!(passed > 0, "axe read nothing on this page");
    let places = |rule: &Value| {
        let nodes = rule["nodes"].as_array().into_iter().flatten().take(4);
        let html: Vec<_> = nodes.map(|node| node["html"].to_string()).collect();
        format!("{}: {}", rule["id"], html.join(" "))
    };
    let broken = found["violations"].as_array().expect("a list");
    for rule in KNOWN {
        let still = broken.iter().any(|found| found["id"] == rule);
        assert!(still, "{rule} is mended, so take it out of KNOWN");
    }
    let new = broken
        .iter()
        .filter(|rule| !KNOWN.iter().any(|known| rule["id"] == *known));
    new.map(places).collect()
}

/// One browser is enough: every browser gets the same mirror from Studio.
#[test]
fn the_desks_and_studio_follow_the_accessibility_rules() {
    let folder = scratch();
    let scenario = folder.write("harbour.yaml", HARBOUR);
    let db = folder.path().join("table.sqlite");
    let table = Table::start(
        &[
            "--db",
            &db.to_string_lossy(),
            "--campaign",
            "harbour",
            "--scenario",
            &scenario.to_string_lossy(),
            "--reset",
        ],
        &[("DM_CONTENT", &folder.path().to_string_lossy())],
    );
    let mut faults = Vec::new();
    for (name, path, width, height) in [
        ("the player's desk", "/play?k=guest-token", 1280, 900),
        (
            "the player's desk on a phone",
            "/play?k=guest-token",
            390,
            844,
        ),
        ("the GM's desk", "/gm?k=host-token", 1280, 900),
        ("Studio", "/?k=host-token", 1280, 900),
    ] {
        let page = Page::open(Kind::Chromium, Relay::table(&table.address), width, height);
        page.goto(path);
        page.wait(45, &Query::role_like("button", "."));
        faults.extend(
            broken(&page)
                .into_iter()
                .map(|why| format!("{name}: {why}")),
        );
    }
    assert!(faults.is_empty(), "{}", faults.join("\n"));
}
