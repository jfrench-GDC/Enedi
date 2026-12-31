//! The table of an original book that the clause tests of requirements 14, 16, 17, 19 and 20 share.

use serde_json::{json, Value};

use crate::journeys::journey_book;
use crate::table::*;
use crate::written::*;

pub fn change(resource: &str, by: i64, more: Value) -> Value {
    merged(
        json!({"do": "change", "resource": resource, "by": by}),
        more,
    )
}

/// Publish a book of these journeys and seat Ada and Bo at it. `more` may name the
/// `journeys`, `scene`, `world`, `kit`, `name`, `seed` and `profile`; the rest are
/// sections of the document.
pub fn table(shelf: &Shelf, journeys: Value, dice: Dice, mut more: Value) -> Table {
    let mut take = |name: &str, usual: Value| more.drop_key(name).or(usual);
    let journeys = journeys.or(take("journeys", json!({})));
    let name = take("name", json!("book"));
    let seed = take("seed", json!(7)).n();
    let scene = take("scene", json!({}));
    let parts = json!({"world": take("world", json!({})), "kit": take("kit", json!({}))});
    let parts = merged(parts, take("profile", json!({})));
    let ruleset = publish(shelf, name.s(), &journey_book(&journeys, more), parts);
    at_quay_seeded(shelf, &ruleset, scene, dice, seed)
}

/// Play an action that rolls, and say whether it came off.
pub fn won(table: &Table, actor: &str, action: &str) -> bool {
    table.play(actor, action, &[])["outcome"]["id"] == "success"
}

/// What someone carries, each by its label and whether it is worn.
pub fn carried(table: &Table, actor: &str) -> Value {
    let items = table.panel(actor)["journey"]["items"].or(json!([]));
    list(
        items
            .rows()
            .iter()
            .map(|row| json!([row["label"], row.on("worn")])),
    )
}

/// Both seats see the same after a reload.
pub fn reloaded(table: &Table) {
    let shown = ["ada", "bo"].map(|actor| table.panel(actor));
    table.reload();
    assert_eq!(["ada", "bo"].map(|actor| table.panel(actor)), shown);
}
