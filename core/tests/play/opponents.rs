//! M17. Opponents take whole turns by rules an author wrote, say why, and play the
//! same game again.

use serde_json::{json, Value};

use crate::projects::{
    action, adjust, book, branch, calc, lit, published, ref_to, refused_publication, resource,
    roll, total, Project,
};
use crate::table::*;

fn three_seats(book: &Value) -> Project {
    let seats = ["ada", "bo", "cy"].map(|seat| json!({"id": seat, "name": capital(seat), "hp": 9}));
    published(book, Dice::Seed(3), &json!(seats), &Value::Null)
}

fn item(field: &str) -> Value {
    json!({"item": field})
}

fn says(table: &Project, seat: &str) -> String {
    text(table.engine.ask(seat, "/api/state"))
}

fn foes(table: &Project) -> Value {
    table.view("ada")["opponents"].or(json!([]))
}

fn names(table: &Project) -> Vec<String> {
    (foes(table).rows().iter())
        .map(|row| row["name"].s().to_string())
        .collect()
}

/// Raiders go for whoever has the least health, and mend themselves when they are low.
/// Whoever they strike may block. The gate has more of them the more play.
fn gate() -> Value {
    let low = calc("lte", json!([ref_to("resource.health"), 2]), json!({}));
    let up = calc("gt", json!([item("resource.health"), 0]), json!({}));
    let at_target = json!({"target": "other"});
    let strike = json!([
        {"op": "choice", "as": "block", "prompt": "Block the blow?", "type": "boolean",
            "ask": {"who": "target"},
            "options": [{"id": "yes", "label": "Block", "value": true},
                {"id": "no", "label": "Take it", "value": false}]},
        roll("blow", 6, 1, json!({})),
        branch(
            ref_to("block"),
            json!([adjust("guard", -1, at_target.clone())]),
            json!([adjust("health", calc("sub", json!([0, total("blow", "sum")]), json!({})), at_target)])
        ),
    ]);
    let loot = json!([adjust("gold", 2, json!({"target": "other"}))]);
    let health = json!({"other_write": true});
    book(
        "gate",
        json!([
            action("stab", json!([adjust("health", -4, json!({"target": "other"}))]), json!({"target": "other_actor"})),
            {"id": "strike", "label": "Strike", "player_action": false, "steps": strike},
            {"id": "mend", "label": "Mend", "player_action": false, "steps": [adjust("health", 3, json!({}))]},
            {"id": "loot", "label": "Loot", "player_action": false, "steps": loot},
        ]),
        json!({
            "resources": [
                resource("health", 9, 12, "personal", health.clone()),
                resource("guard", 2, 5, "personal", health.clone()),
                resource("gold", 0, 20, "personal", json!({"other_write": true, "visibility": "owner"})),
            ],
            "turns": {"phases": [
                {"id": "heroes", "label": "Heroes", "who": "each"},
                {"id": "raid", "label": "Raid", "who": "opponents"},
            ]},
            "opponents": [{
                "id": "raider", "label": "Raider", "shows": ["health"],
                "count": calc("sub", json!([ref_to("seats.in"), 1]), json!({})),
                "starts": {"health": lit(6)},
                "out_at": {"resource": "health", "at": 0}, "falls": "loot",
                "rules": [
                    {"id": "mend", "label": "Mend", "when": low, "does": "mend"},
                    {"id": "strike", "label": "Strike the weakest", "does": "strike",
                        "aims": {"from": "everyone", "where": up, "by": [
                            {"of": item("resource.health"), "order": "lowest"},
                            {"of": item("resource.guard"), "order": "lowest"}]}},
                ],
            }],
        }),
    )
}

#[test]
fn opponents_take_their_turns_say_why_and_replay_the_same() {
    let table = three_seats(&gate());
    assert_eq!(names(&table), ["Raider 1", "Raider 2"]);
    assert_eq!(
        foes(&table)[0]["numbers"][0],
        json!({"label": "Health", "value": 6})
    );

    table.play("stab", "ada", json!({"target": "raider-1"}));
    assert_eq!(foes(&table)[0]["numbers"][0]["value"], 2);
    table.play("end-turn", "ada", json!({}));
    table.play("stab", "bo", json!({"target": "cy"}));
    table.play("end-turn", "bo", json!({}));
    table.play("end-turn", "cy", json!({}));

    // The first mends. The second strikes Cy, who has to answer before anybody goes on.
    assert_eq!(foes(&table)[0]["numbers"][0]["value"], 5);
    let seen = says(&table, "ada");
    assert!(seen.contains("Raider 1: Mend."), "{seen}");
    assert!(
        seen.contains("Raider 2: Strike the weakest, at Cy (lowest Health 5)."),
        "{seen}"
    );
    assert_eq!(table.blocked("stab", "ada"), "Waiting for Cy to answer");
    table.reload();
    let answers = table.answers("cy");
    assert_eq!(table.answers("ada"), json!({}));
    table.refuse(answers["Block"].s(), "bo", json!({}));
    table.refuse("end-turn", "ada", json!({}));
    table.answer("Block", "cy");
    assert_eq!(table.balance("guard", "cy"), 1);
    assert_eq!(table.view("ada")["turn"]["round"], 2);
    assert_eq!(table.view("ada")["turn"]["acting"][0]["name"], "Ada");

    // One falls in Ada's turn, and she takes what it leaves behind.
    table.play("stab", "ada", json!({"target": "raider-2"}));
    table.play("end-turn", "ada", json!({}));
    table.play("stab", "bo", json!({"target": "raider-2"}));
    assert_eq!(names(&table), ["Raider 1"]);
    assert_eq!(table.balance("gold", "bo"), 2);
    table.refuse("stab", "bo", json!({"target": "raider-2"}));
    table.play("end-turn", "bo", json!({}));
    table.play("end-turn", "cy", json!({}));
    table.answer("Take it", "cy");
    let lost = 5 - table.balance("health", "cy").as_i64().unwrap();
    assert!((1..=5).contains(&lost), "{lost}");
    table.proof();
}

/// A number as the table keeps it, whoever may see it.
fn held(table: &Project, name: &str, who: &str) -> i64 {
    let kept = table.engine.campaign()["session"]["values"].clone();
    kept[format!("[\"{who}\", \"{name}\"]")].as_i64().unwrap()
}

/// What was sent, less the book, whose rules everyone may read.
fn without_rules(said: &mut Value) {
    if let Some(all) = said.as_object_mut() {
        all.remove("document");
        all.remove("procedures");
        if all.get("opponents").is_some_and(Value::is_array) {
            all.remove("opponents");
        }
        all.values_mut().for_each(without_rules);
    } else if let Some(rows) = said.as_array_mut() {
        rows.iter_mut().for_each(without_rules);
    }
}

/// Kept numbers, a hidden mood, and an opponent that knows what one player holds.
fn heist() -> Value {
    let take = json!([
        adjust("gold", -1, json!({"target": "other"})),
        adjust("gold", 1, json!({}))
    ]);
    book(
        "heist",
        json!([
            action("dig", json!([adjust("gold", 2, json!({}))]), json!({})),
            action("leave", json!([{"op": "turn", "do": "done"}]), json!({})),
            {"id": "filch", "label": "Filch", "player_action": false, "steps": take},
            {"id": "sulk", "label": "Sulk", "player_action": false,
                "steps": [adjust("mood", 1, json!({}))]},
        ]),
        json!({
            "resources": [
                resource("gold", 1, 20, "personal", json!({"other_write": true, "visibility": "owner"})),
                resource("mood", 7, 9, "personal", json!({"visibility": "gm"})),
                resource("speed", 3, 9, "personal", json!({})),
            ],
            "turns": {"phases": [{"id": "go", "label": "Go", "who": "each", "opponents": true,
                "order": {"by": ref_to("resource.speed")}}]},
            "opponents": [{
                "id": "magpie", "label": "Magpie", "knows": ["resource.gold"],
                "starts": {"speed": lit(5)}, "plays": "all",
                "rules": [
                    {"id": "filch", "label": "Filch", "does": "filch",
                        "aims": {"from": "everyone", "by": [
                            {"of": item("resource.gold"), "order": "highest", "label": "purse"},
                            {"of": item("resource.speed"), "order": "lowest"}]}},
                    {"id": "sulk", "label": "Sulk", "does": "sulk",
                        "when": calc("gte", json!([ref_to("resource.mood"), 7]), json!({}))},
                    {"id": "rest", "label": "Rest", "does": "sulk",
                        "when": calc("lt", json!([ref_to("resource.mood"), 0]), json!({}))},
                ],
            }],
        }),
    )
}

#[test]
fn an_opponent_that_goes_first_waits_for_somebody_to_say_go_on() {
    let table = three_seats(&heist());
    let turn = table.view("ada")["turn"].clone();
    assert_eq!(turn["acting"][0]["name"], "Magpie");
    assert_eq!(table.blocked("dig", "ada"), "It is Magpie's turn");
    let labels = list(
        table.view("bo")["actions"]
            .rows()
            .iter()
            .filter(|row| row["id"] == "end-turn")
            .map(|row| &row["label"]),
    );
    assert_eq!(labels, json!(["Go on"]));
    table.play("end-turn", "bo", json!({}));
    assert_eq!(table.view("ada")["turn"]["acting"][0]["name"], "Ada");
    assert_eq!(table.view("ada")["turn"]["round"], 1);
    // Every rule that fits was played once, and the one that does not was not.
    let magpie = |name: &str| held(&table, name, "magpie-1");
    assert_eq!((magpie("gold"), magpie("mood")), (2, 8));
    table.proof();
}

#[test]
fn what_an_opponent_knows_in_secret_is_told_to_nobody_but_the_gm() {
    let table = three_seats(&heist());
    table.play("end-turn", "bo", json!({}));
    table.play("dig", "ada", json!({}));
    table.play("end-turn", "ada", json!({}));
    table.play("end-turn", "bo", json!({}));
    // The table's own answer to whoever pressed says no more than the screens do.
    for mut said in crate::on_boards::answered(&table, "cy", "leave") {
        without_rules(&mut said);
        let said = said.to_string();
        assert!(said.contains("Magpie: Filch, at Ada."), "{said}");
        assert!(!said.contains("purse"), "{said}");
        assert!(!said.contains("does not hold"), "{said}");
    }
    table.play("leave", "cy", json!({}));
    assert_eq!(held(&table, "gold", "ada"), 1, "Ada had the most");
    for seat in ["ada", "bo", "cy"] {
        let seen = says(&table, seat);
        assert!(seen.contains("Magpie: Filch, at Ada."), "{seen}");
        assert!(!seen.contains("purse"), "{seat} read what was weighed");
        assert!(!seen.contains("condition does not hold"), "{seat}");
    }
}

/// A book with no phases: everyone acts when they like, and one press ends the round.
fn watch() -> Value {
    let hit = json!([adjust("heart", -1, json!({"target": "other"}))]);
    book(
        "watch",
        json!([
            action("rest", json!([{"op": "condition", "id": "calm", "duration": {"rounds": 1}}]), json!({})),
            {"id": "nip", "label": "Nip", "player_action": false, "steps": [
                branch(json!({"ref": "aim.resource.nerve"}), json!([]), hit)]},
        ]),
        json!({
            "resources": [
                resource("heart", 3, 3, "personal", json!({"other_write": true})),
                resource("nerve", 0, 3, "personal", json!({})),
            ],
            "conditions": [{"id": "calm", "label": "Calm"}],
            "opponents": [{
                "id": "gnat", "label": "Gnat", "count": lit(2), "acts": lit(2),
                "rules": [{"id": "nip", "label": "Nip", "does": "nip", "most": 1,
                    "aims": {"from": "everyone", "ties": "chance",
                        "where": json!({"not": item("condition.calm")})}}],
                "otherwise": "idle",
            }],
        }),
    )
}

#[test]
fn opponents_act_before_the_round_is_over_in_a_book_without_turns() {
    let mut authored = watch();
    authored["procedures"]["procedures"]
        .as_array_mut()
        .unwrap()
        .push(
            json!({"id": "idle", "label": "Hum", "player_action": false, "steps": [
            adjust("nerve", 1, json!({}))]}),
        );
    let table = three_seats(&authored);
    for seat in ["ada", "bo", "cy"] {
        table.play("rest", seat, json!({}));
    }
    // All are calm until the round is over, and it is over after the gnats.
    table.play("end-turn", "ada", json!({}));
    let hearts = || ["ada", "bo", "cy"].map(|seat| table.balance("heart", seat).as_i64().unwrap());
    assert_eq!(hearts(), [3, 3, 3]);
    assert_eq!(
        held(&table, "nerve", "gnat-1"),
        1,
        "{}",
        says(&table, "ada")
    );
    assert!(says(&table, "ada").contains("Gnat 1: Hum."));
    // Nobody is calm now. Each nips once, though it could act twice.
    table.play("end-turn", "ada", json!({}));
    assert_eq!(hearts().iter().sum::<i64>(), 7);
    assert!(says(&table, "ada").contains("(by chance)"));
    table.proof();
}

#[test]
fn opponents_that_cannot_play_are_not_published() {
    let plain = refused_publication(&gate());
    assert_eq!(plain, json!([]));
    let broken = |change: &dyn Fn(&mut Value)| {
        let mut authored = gate();
        change(&mut authored["procedures"]);
        text(refused_publication(&authored))
    };
    type Change<'a> = &'a dyn Fn(&mut Value);
    let cases: [(Change, &str); 9] = [
        (
            &|doc| doc["opponents"][0]["rules"][1]["aims"] = Value::Null,
            "say whom this is aimed at",
        ),
        (
            &|doc| doc["opponents"][0]["rules"][0]["does"] = json!("dance"),
            "choose an action for this opponent to take",
        ),
        (
            &|doc| doc["turns"]["phases"][1]["who"] = json!("everyone"),
            "no phase gives the opponents a turn",
        ),
        (
            &|doc| {
                doc["turns"]["phases"].as_array_mut().unwrap().remove(0);
            },
            "a round needs a phase that players always act in",
        ),
        (
            &|doc| doc["procedures"][1]["steps"][0]["ask"] = Value::Null,
            "have the action ask a player",
        ),
        (
            &|doc| doc["opponents"][0]["rules"][1]["aims"]["by"][0]["of"] = item("resource.gold"),
            "say that this opponent knows it first",
        ),
        (
            &|doc| doc["opponents"][0]["shows"] = json!(["gold"]),
            "players cannot see this balance",
        ),
        (
            &|doc| doc["opponents"][0]["count"] = ref_to("resource.nothing"),
            "missing reference",
        ),
        (
            &|doc| doc["opponents"][0]["rules"][0]["when"] = json!({"fact": "map"}),
            "does not know what the players found out",
        ),
    ];
    for (change, why) in cases {
        let said = broken(change);
        assert!(said.contains(why), "{why}: {said}");
    }
}

#[test]
fn opponents_that_never_stop_are_refused_and_nothing_changes() {
    let mut authored = gate();
    // The players are out of the order, and a raider's turn gives it another.
    authored["procedures"]["procedures"][2]["steps"] = json!([{"op": "turn", "do": "again"}]);
    authored["procedures"]["opponents"][0]["rules"][0]["when"] = Value::Null;
    let table = three_seats(&authored);
    table.play("end-turn", "ada", json!({}));
    table.play("end-turn", "bo", json!({}));
    let why = table.refuse("end-turn", "cy", json!({}));
    assert!(why.contains("no player gets a turn"), "{why}");
}

/// Sixty opponents acting three times finish, even though that takes more than
/// two hundred follow passes once turn endings are counted.
#[test]
fn finite_opponent_turns_are_not_refused_as_a_loop() {
    let authored = book(
        "swarm",
        json!([
            action("rest", json!([adjust("nerve", 0, json!({}))]), json!({})),
            {"id": "hum", "label": "Hum", "player_action": false, "steps": [
                adjust("nerve", 1, json!({}))]},
        ]),
        json!({
            "resources": [resource("nerve", 0, 200, "personal", json!({}))],
            "opponents": [{
                "id": "gnat", "label": "Gnat", "count": lit(60), "acts": lit(3),
                "rules": [{"id": "hum", "label": "Hum", "does": "hum"}],
            }],
        }),
    );
    let table = published(&authored, Dice::Seed(1), &Value::Null, &Value::Null);
    table.play("end-turn", "ada", json!({}));
    assert_eq!(held(&table, "nerve", "gnat-1"), 3);
    assert_eq!(held(&table, "nerve", "gnat-60"), 3);
    table.proof();
}
