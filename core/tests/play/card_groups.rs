//! M13. Several cards played at once: climbing plays with passing, and groups that
//! are laid down and added to.

use serde_json::{json, Value};

use crate::projects::{action, adjust, book, published, refused_publication, resource, Project};
use crate::table::*;

fn marked(id: &str, suit: &str, rank: i64) -> Value {
    json!({"id": id, "label": id, "icons": {suit: 1, "rank": rank}})
}

fn pick() -> Value {
    json!({"op": "select", "as": "cards", "prompt": "Which cards?", "from": "zone.hand"})
}

fn zones(starts: Value) -> Value {
    json!([
        {"id": "hand", "owner": "personal", "visibility": "owner", "starts": starts},
        {"id": "middle", "owner": "shared", "visibility": "public"},
        {"id": "won", "owner": "personal", "visibility": "public"},
    ])
}

fn three_seats(book: &Value) -> Project {
    let seats = ["ada", "bo", "cy"].map(|seat| json!({"id": seat, "name": capital(seat), "hp": 9}));
    published(book, Dice::Seed(1), &json!(seats), &Value::Null)
}

fn cards(names: &[&str]) -> Value {
    json!({"picked": names.iter().map(|id| json!({"id": id})).collect::<Vec<_>>()})
}

fn question(table: &Project, seat: &str) -> String {
    let view = table.view(seat);
    let mut rows = view["actions"].rows().iter();
    let row = rows.find(|row| row["pick"].is_object());
    row.unwrap_or_else(|| panic!("{seat} is not asked"))["id"]
        .s()
        .to_string()
}

fn play(table: &Project, seat: &str, names: &[&str]) {
    table.play("put", seat, json!({}));
    table.play(&question(table, seat), seat, cards(names));
}

/// Pairs and single cards, which climb until everybody else has passed.
fn climbing(more: Value) -> Value {
    let mut climb = json!({"id": "round", "label": "Round", "hand": "hand", "table": "middle",
        "taken": "won", "groups": ["one", "pair", "burst"]});
    for (key, value) in more.as_object().into_iter().flatten() {
        climb[key] = value.clone();
    }
    let point = adjust("points", 1, json!({"target": {"asked": "winner"}}));
    let like = |id: &str, count: i64, over: bool| {
        let mut row = json!({"id": id, "label": capital(id), "like": "same", "rank": "rank",
            "least": count, "most": count});
        if over {
            row["over"] = json!(true);
        }
        row
    };
    book(
        "ladder",
        json!([
            action(
                "put",
                json!([pick(), {"op": "climb", "of": "round", "cards": {"picked": "cards"},
                    "as": "winner"}, point]),
                json!({})
            ),
            action(
                "pass",
                json!([{"op": "climb", "of": "round", "pass": true, "as": "winner"}, point]),
                json!({})
            ),
        ]),
        json!({
            "resources": [resource("points", 0, 9, "personal", json!({"other_write": true}))],
            "cards": [marked("sun3", "sun", 3), marked("moon3", "moon", 3), marked("sun8", "sun", 8),
                marked("sun5", "sun", 5), marked("moon5", "moon", 5), marked("star9", "star", 9),
                marked("sun2", "sun", 2), marked("moon2", "moon", 2), marked("star2", "star", 2),
                marked("star4", "star", 4)],
            "zones": zones(json!({"ada": ["sun3", "moon3", "sun8"], "bo": ["sun5", "moon5", "star9"],
                "cy": ["sun2", "moon2", "star2", "star4"]})),
            "groups": [like("one", 1, false), like("pair", 2, false), like("burst", 3, true)],
            "climbs": [climb],
        }),
    )
}

#[test]
fn a_pair_is_beaten_and_passing_clears_the_table() {
    let table = three_seats(&climbing(json!({})));
    let why = table.refuse("pass", "ada", json!({}));
    assert!(why.contains("nothing to pass"), "{why}");
    play(&table, "ada", &["sun3", "moon3"]);

    table.play("put", "bo", json!({}));
    table.reload();
    let ask = question(&table, "bo");
    for (names, why) in [
        (&["star9"][..], "does not beat"),
        (&["sun5", "star9"][..], "cannot be played together"),
        (&["sun3", "moon3"][..], ""),
    ] {
        let wrong = merged(
            cards(names),
            json!({"command_id": format!("wrong-{}", names[0])}),
        );
        let said = table.refuse(&ask, "bo", wrong);
        assert!(said.contains(why), "{said}");
    }
    table.refuse(&ask, "cy", cards(&["sun2", "moon2"]));
    let seen = table.view("cy").to_string();
    assert!(!seen.contains("star9") && !seen.contains("moon5"), "{seen}");
    table.play(&ask, "bo", cards(&["sun5", "moon5"]));

    let middle = by_id(&table.view("cy")["zones"], "middle").clone();
    assert_eq!(middle["says"], "Pair by Bo to beat", "{middle}");
    assert_eq!(middle["cards"][2]["by"], "Bo", "{middle}");

    // Three of a kind goes over any pair, and then the others pass.
    play(&table, "cy", &["sun2", "moon2", "star2"]);
    table.play("pass", "ada", json!({}));
    table.reload();
    assert_eq!(table.balance("points", "cy"), 0);
    let why = table.refuse("pass", "cy", json!({}));
    assert!(why.contains("your own"), "{why}");
    table.play("pass", "bo", json!({}));
    assert_eq!(table.balance("points", "cy"), 1);
    assert_eq!(table.zone("won", "cy").rows().len(), 7);
    assert_eq!(table.zone("middle", "cy"), json!([]));
    // The table is clear, so a low single card leads.
    play(&table, "cy", &["star4"]);
    table.proof();
}

#[test]
fn whoever_passed_can_come_back_unless_the_book_keeps_them_out() {
    for out in [false, true] {
        let table = three_seats(&climbing(json!({"out": out})));
        play(&table, "ada", &["sun3"]);
        table.play("pass", "bo", json!({}));
        play(&table, "cy", &["star4"]);
        table.play("put", "bo", json!({}));
        let ask = question(&table, "bo");
        if out {
            let why = table.refuse(&ask, "bo", cards(&["sun5"]));
            assert!(why.contains("wait"), "{why}");
        } else {
            table.play(&ask, "bo", cards(&["sun5"]));
            assert_eq!(table.zone("middle", "bo").rows().len(), 3);
        }
    }
}

/// Another game: beads strung on shared threads, with a clear bead for any other.
fn threads(own: bool) -> Value {
    let hues = json!(["red", "blue"]);
    let layout = json!({"id": "cloth", "label": "Cloth", "hand": "hand", "table": "middle",
        "groups": ["string", "cluster"], "own": own});
    let onto = json!({"op": "choice", "as": "knot", "prompt": "Add to which?", "type": "card",
        "options": [{"id": "any", "each": "zone.middle"}]});
    let lay = json!({"op": "lay", "of": "cloth", "cards": {"picked": "cards"}});
    book(
        "beads",
        json!([
            action("put", json!([pick(), lay.clone()]), json!({})),
            action(
                "add",
                json!([onto, pick(), merged(lay, json!({"onto": {"ref": "knot"}}))]),
                json!({})
            ),
        ]),
        json!({
            "cards": [marked("red1", "red", 1), marked("red2", "red", 2), marked("red4", "red", 4),
                marked("red5", "red", 5), marked("blue4", "blue", 4), marked("blue5", "blue", 5),
                {"id": "clear", "label": "clear", "icons": {"any": 1}}],
            "zones": zones(json!({"ada": ["red1", "red2", "clear", "blue4"],
                "bo": ["red4", "red5", "blue5"]})),
            "groups": [
                {"id": "string", "like": "run", "rank": "rank", "least": 3, "suits": hues,
                    "suit": "one", "wild": "any"},
                {"id": "cluster", "like": "same", "rank": "rank", "least": 2, "suits": hues,
                    "suit": "differ"}],
            "layouts": [layout],
        }),
    )
}

#[test]
fn a_run_is_laid_down_and_another_player_adds_to_it() {
    let table = three_seats(&threads(false));
    table.play("put", "ada", json!({}));
    let ask = question(&table, "ada");
    let why = table.refuse(&ask, "ada", cards(&["red1", "red2"]));
    assert!(why.contains("cannot be laid down"), "{why}");
    table.play(&ask, "ada", cards(&["red2", "clear", "red1"]));
    let add = |card: &str| {
        table.play("add", "bo", json!({}));
        table.answer("red1", "bo");
        table.reload();
        let ask = question(&table, "bo");
        let why = table.refuse(&ask, "bo", cards(&["blue5"]));
        assert!(why.contains("do not fit"), "{why}");
        table.play(&ask, "bo", cards(&[card]));
    };
    add("red4");
    let ids = |zone: Value| list(zone.rows().iter().map(|card| &card["id"]));
    let middle = table.zone("middle", "bo");
    assert_eq!(
        ids(middle.clone()),
        json!(["red1", "red2", "clear", "red4"])
    );
    assert_eq!(
        (&middle[0]["by"], &middle[3]["by"]),
        (&json!("ada"), &json!("bo"))
    );
    add("red5");
    assert_eq!(table.zone("hand", "bo"), json!(["blue5"]));
    table.proof();
}

#[test]
fn a_book_can_keep_each_group_to_whoever_laid_it() {
    let table = three_seats(&threads(true));
    play(&table, "ada", &["red1", "red2", "clear"]);
    table.play("add", "bo", json!({}));
    table.answer("red1", "bo");
    let why = table.refuse(&question(&table, "bo"), "bo", cards(&["red4"]));
    assert!(why.contains("your own groups"), "{why}");
}

#[test]
fn shapes_that_cannot_be_played_are_not_published() {
    let mut authored = climbing(json!({"groups": ["one", "castle"]}));
    let said = text(refused_publication(&authored));
    assert!(said.contains("shapes that can be played"), "{said}");
    authored = climbing(json!({}));
    authored["procedures"]["groups"][1]["rank"] = json!("height");
    let said = text(refused_publication(&authored));
    assert!(said.contains("ranks them"), "{said}");
    authored = climbing(json!({}));
    authored["procedures"]["procedures"][0]["steps"][1]["cards"] = json!({"picked": "nothing"});
    let said = text(refused_publication(&authored));
    assert!(said.contains("earlier step picked"), "{said}");
}

#[test]
fn the_copy_a_player_picks_is_the_one_that_leaves_the_hand() {
    let mut book = climbing(json!({}));
    let worn = json!({"id": "sun3", "exhausted": true});
    book["procedures"]["zones"][0]["starts"]["ada"] = json!(["sun3", worn]);
    let table = three_seats(&book);
    play(&table, "ada", &["sun3#2"]);
    assert_eq!(table.zone("hand", "ada"), json!(["sun3"]));
}
