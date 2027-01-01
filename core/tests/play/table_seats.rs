//! Seats, invites and roles at the table host, as browsers meet them.

use serde_json::{json, Value};

use crate::program::{Desk, Table, GUEST, HOST, WRITTEN};
use crate::table::{list, merged, Read as _};

const GM_ONLY: &str = "Open the GM desk (/gm) to change this party table.";

fn table() -> Table {
    Table::written(WRITTEN, &[])
}

fn mark(desk: &Desk, command: &str, more: Value) -> (u16, Value) {
    let body = json!({"type": "play", "procedure": "mark", "command_id": command});
    desk.post("/api/act", merged(body, more))
}

fn claim(desk: &Desk, seat: &str) -> (u16, Value) {
    desk.post("/api/seats/claim", json!({"seat": seat}))
}

fn release(desk: &Desk, seat: &str) -> (u16, Value) {
    desk.post("/api/seats/release", json!({"seat": seat}))
}

fn each(rows: &Value, part: &str) -> Value {
    list(rows.rows().iter().map(|row| &row[part]))
}

#[test]
fn the_party_fills_the_seats_and_one_browser_holds_each() {
    let table = table();
    let (first, second) = (table.player(), table.player());
    let seats = first.get("/api/seats").1["seats"].clone();
    assert_eq!(each(&seats, "id"), json!(["alpha", "beta", "gamma"]));
    assert_eq!(each(&seats, "open"), json!([true, true, true]));
    let (status, claimed) = claim(&first, "alpha");
    assert_eq!((status, claimed["pc"]["id"].s()), (200, "alpha"));
    assert!(claimed.on("seated"));
    for resume in [json!({}), json!({"resume": true})] {
        let asked = merged(json!({"seat": "alpha"}), resume);
        let (status, refused) = second.post("/api/seats/claim", asked);
        assert_eq!(
            (status, refused["error"].s()),
            (400, "that seat is already claimed")
        );
    }
    assert_eq!(claim(&second, "beta").1["pc"]["id"], "beta");
    // The browser that holds a seat may ask for it again.
    assert_eq!(claim(&first, "alpha").0, 200);
    let seats = second.get("/api/seats").1["seats"].clone();
    assert_eq!(each(&seats, "open"), json!([false, false, true]));
}

#[test]
fn a_player_without_a_seat_sees_the_lobby_and_cannot_act() {
    let table = table();
    let player = table.player();
    let lobby = player.state();
    assert!(!lobby.on("seated"));
    assert!(!lobby.has("party_sheets"));
    assert_eq!(lobby["pc"]["id"], "");
    for row in lobby["party"].rows() {
        for key in row.pairs().keys() {
            assert!(
                ["id", "name", "open", "filled", "label"].contains(&key.as_str()),
                "{key}"
            );
        }
    }
    let (status, refused) = mark(&player, "one", json!({}));
    let why = "this connection may only act as the seat it claimed";
    assert_eq!((status, refused["error"].s()), (400, why));
}

#[test]
fn an_action_belongs_to_the_seat_and_not_to_the_name_in_it() {
    let table = table();
    let player = table.seat("alpha");
    table.seat("beta");
    assert_eq!(mark(&player, "one", json!({"actor": "beta"})).0, 400);
    assert_eq!(mark(&player, "two", json!({})).0, 200);
    // What only a GM may do is refused as an action.
    let hurt = json!({"type": "damage", "target": "beta", "amount": 1});
    assert_eq!(player.post("/api/act", hurt).0, 400);
}

/// The GM's desk is asked what waits for the GM, also where a player sat before.
#[test]
fn one_browser_can_open_the_gms_desk_after_a_players() {
    let player_action = "  player_action: true\n";
    assert!(WRITTEN.contains(player_action));
    let vow = format!("{player_action}  automation_level: adjudicated\n");
    let table = Table::written(&WRITTEN.replace(player_action, &vow), &[]);
    let browser = table.seat("alpha");
    assert_eq!(mark(&browser, "one", json!({})).0, 200);
    assert_eq!(
        browser
            .raw("GET", &format!("/gm?k={HOST}"), &[], b"")
            .status,
        200
    );
    let asked = browser.get("/api/gm/world").1["procedure_prompt"].clone();
    assert_eq!(
        json!([asked["actor"], asked["allowed"]]),
        json!(["alpha", ["Approve"]])
    );
    let answer = json!({
        "op": "procedure_answer", "decision": asked["decision"], "value": "Approve", "command_id": "yes",
    });
    assert_eq!(browser.post("/api/gm/act", answer).0, 200);
    // And the player's link in the same browser is the player's desk again.
    assert_eq!(
        browser
            .raw("GET", &format!("/join?k={GUEST}"), &[], b"")
            .status,
        200
    );
    assert_eq!(browser.state()["seat"], "alpha");
    assert_eq!(browser.get("/api/gm/world").0, 403);
}

#[test]
fn what_a_player_types_stays_words() {
    let table = table();
    let (gm, player) = (table.gm(), table.seat("alpha"));
    let before = gm.state()["party_sheets"].clone();
    assert_eq!(
        player
            .post("/api/turn", json!({"text": "@damage beta 1"}))
            .0,
        200
    );
    let said = gm
        .post(
            "/api/turn",
            json!({"text": "The room darkens.", "as": "gm"}),
        )
        .1;
    let said = &said["transcript"];
    assert_eq!(each(said, "role"), json!(["player", "gm"]));
    assert_eq!(
        each(said, "text"),
        json!(["@damage beta 1", "The room darkens."])
    );
    assert_eq!(gm.state()["party_sheets"], before);
}

#[test]
fn only_the_gm_or_its_own_player_frees_a_seat() {
    let table = table();
    let (gm, player, other) = (table.gm(), table.seat("gamma"), table.seat("beta"));
    assert_eq!(release(&other, "gamma").0, 403);
    let (status, freed) = release(&gm, "gamma");
    assert_eq!(status, 200, "{freed}");
    assert!(freed["seats"][2].on("open"));
    assert!(!player.state().on("seated"));
    assert_eq!(release(&other, "beta").0, 200);
    assert!(!other.state().on("seated"));
}

#[test]
fn a_change_reaches_the_other_desks() {
    let table = table();
    let (gm, player, other) = (table.gm(), table.seat("alpha"), table.seat("beta"));
    assert_eq!(player.post("/api/turn", json!({"text": "I knock."})).0, 200);
    for desk in [gm, other] {
        let state = desk.state();
        assert_eq!(
            state["transcript"].rows().last().expect("a line")["text"],
            "I knock."
        );
    }
}

#[test]
fn a_guest_reaches_nothing_that_belongs_to_the_gm() {
    let table = table();
    // A cookie may ask for the GM's page. The token decides the role.
    let asked = format!("dm_token={GUEST}; dm_gm=1");
    for guest in [table.player(), table.seat("alpha")] {
        for path in [
            "/gm",
            "/edit",
            "/app",
            "/rules",
            "/studio",
            "/api/scenario",
            "/api/library",
            "/api/gm/world",
        ] {
            assert_eq!(guest.raw("GET", path, &[], b"").status, 403, "{path}");
            let bare = Desk::stranger(table.address());
            assert_eq!(
                bare.raw("GET", path, &[("Cookie", &asked)], b"").status,
                403,
                "{path}"
            );
        }
        for (path, body) in [
            ("/api/reset", json!({})),
            ("/api/launch", json!({"file": "room.yaml", "fresh": true})),
            ("/api/invite/rotate", json!({})),
            ("/api/scenario", json!({"document": {}, "revision": "x"})),
            ("/api/seats/release", json!({"seat": "beta"})),
            ("/api/audio", json!({})),
            ("/api/portraits", json!({})),
            ("/api/gm/act", json!({"op": "narrate", "text": "Mine."})),
        ] {
            let (status, refused) = guest.post(path, body);
            assert_eq!(status, 403, "{path}: {refused}");
            assert!(refused.on("error"), "{path}");
        }
    }
    assert_eq!(
        table.player().post("/api/reset", json!({})).1["error"],
        GM_ONLY
    );
}

#[test]
fn the_invite_holds_the_guest_token_alone() {
    let table = table();
    for desk in [table.gm(), table.player()] {
        let invite = desk.get("/api/seats").1["join_url"].clone();
        assert!(
            invite.s().ends_with(&format!("/join?k={GUEST}")),
            "{invite}"
        );
        assert!(!invite.s().contains(HOST), "{invite}");
    }
}

#[test]
fn a_wrong_token_opens_no_desk() {
    let table = table();
    let stranger = Desk::stranger(table.address());
    assert_eq!(stranger.raw("GET", "/join?k=wrong", &[], b"").status, 403);
    for path in ["/api/state", "/api/seats", "/api/stream"] {
        let reply = stranger.raw("GET", path, &[], b"");
        assert_eq!(reply.status, 403, "{path}");
        assert!(!reply.text().contains("Alpha"), "{path}");
    }
}

#[test]
fn a_public_address_is_the_one_players_are_sent() {
    let table = Table::written(WRITTEN, &["--public-url", "https://table.example"]);
    let invite = table.gm().get("/api/seats").1["join_url"].clone();
    assert_eq!(invite, format!("https://table.example/join?k={GUEST}"));
}

#[test]
fn one_player_alone_is_seated_by_their_link() {
    let mut alone = WRITTEN.to_string();
    for other in [
        "- {id: beta, name: Beta, hp: 2, max_hp: 2}\n",
        "- {id: gamma, name: Gamma, hp: 2, max_hp: 2}\n",
    ] {
        assert!(alone.contains(other));
        alone = alone.replace(other, "");
    }
    let table = Table::written(&alone, &[]);
    let party = table.browser(HOST).state()["party"].clone();
    assert_eq!(
        (each(&party, "id"), each(&party, "open")),
        (json!(["alpha"]), json!([true]))
    );
}

#[test]
fn the_two_tokens_must_differ() {
    let table = Table::on_a_shelf("room.yaml", &[]);
    std::fs::write(&table.scenario, WRITTEN).expect("the scenario");
    let same = [("ENEDI_HOST_TOKEN", "same"), ("ENEDI_GUEST_TOKEN", "same")];
    let why = table.try_start(&same).err().expect("a refusal");
    assert!(why.contains("must differ"), "{why}");
}
