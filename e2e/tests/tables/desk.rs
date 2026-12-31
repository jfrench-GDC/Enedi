//! What every desk test does.

use enedi_browser::{pause, until, Kind, Page, Query, Relay, Table};
use serde_json::{json, Value};

pub const JOIN: &str = "/join?k=guest-token";
pub const GM: &str = "/gm?k=host-token";

pub fn page(kind: Kind, table: &Table, height: u32) -> Page {
    Page::open(kind, Relay::table(&table.address), 1280, height)
}

/// Waits until Studio has loaded and drawn itself.
fn ready(page: &Page) {
    until(60, "Studio never loaded", || {
        let ready = "return document.readyState !== 'loading' && !!document.querySelector('script') && !document.querySelector('#status')";
        (page.eval(ready, json!([])) == true).then_some(())
    });
    pause(400);
}

pub fn open(page: &Page, path: &str) {
    page.goto(path);
    ready(page);
    let html = page.eval("return document.documentElement.outerHTML", json!([]));
    let html = html.as_str().unwrap_or("");
    assert!(html.contains("app.js"), "the page did not load Studio");
    assert!(
        !(html.contains("Join the table") && html.contains("Pick an open seat")),
        "the player's page is still the thin join page"
    );
    assert!(
        !page.text().contains("Sign in to play") && !page.has(&Query::words("Sign in to play")),
        "the sign-in overlay covers the desk"
    );
}

pub fn reload(page: &Page) {
    page.reload();
    ready(page);
}

pub fn state(page: &Page) -> Value {
    page.fetch("GET", "/api/state", Value::Null).1
}

pub fn world(page: &Page) -> Value {
    page.fetch("GET", "/api/gm/world", Value::Null).1
}

/// Presses a button that asks the table for something, and expects it to agree.
pub fn agreed(page: &Page, button: &Query, path: &str) {
    let reply = page.press_to_send(button, path);
    assert!(
        reply.ok(),
        "{button:?} was refused with {:?}: {}",
        reply.status,
        reply.reply
    );
}
