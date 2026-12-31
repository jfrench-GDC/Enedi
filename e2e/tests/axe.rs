//! The accessibility checker itself: it must refuse a control with no name and accept one that has a name.

use enedi_browser::{in_every_browser, root, scratch, Kind, Page, Relay};
use serde_json::{json, Value};

in_every_browser!(
    a_control_with_no_name_is_reported,
    a_named_control_is_accepted
);

/// The rules this page breaks, of those with these tags. With no tags, every rule is checked.
fn broken(kind: Kind, body: &str, tags: Value) -> Vec<Value> {
    let folder = scratch();
    let page = format!("<!DOCTYPE html><html lang='en'><head><title>A page</title></head><body>{body}</body></html>");
    folder.write("index.html", &page);
    let page = Page::open(kind, Relay::folder(folder.path()), 1280, 720);
    page.goto("/");
    let axe = std::fs::read_to_string(root().join("e2e/vendor/axe.min.js")).expect("axe");
    let found = page.eval_later(
        "(0, eval)(args[0]); return await window.axe.run(document, args[1] ? { runOnly: args[1] } : {});",
        json!([axe, tags]),
    );
    found["violations"].as_array().expect("a list").clone()
}

fn a_control_with_no_name_is_reported(kind: Kind) {
    let found = broken(kind, "<button></button>", Value::Null);
    assert!(found.iter().any(|v| v["id"] == "button-name"), "{found:?}");
}

fn a_named_control_is_accepted(kind: Kind) {
    let found = broken(kind, "<button>Save</button>", json!(["wcag2a", "wcag2aa"]));
    assert_eq!(found, Vec::<Value>::new());
}
