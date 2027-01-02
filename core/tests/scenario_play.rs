//! Requirement 21: scenario state, knowledge, and the GM on a native table.

use std::path::PathBuf;

use enedi_core::scenario_seed::campaign_from_scenario;
use enedi_core::session_host::session_host;
use serde_json::{json, Value};

const HARBOUR: &str = r#"
id: harbour
title: The Harbour
description: A quiet port.
ruleset: harbour-rules
starting_location: quay
locations:
- id: quay
  name: The Quay
  description: Wet boards.
  exits: [vault, lane]
  exit_locks:
    vault: {requires_fact: tide-table, hint: The vault floods at high tide.}
  features:
  - {id: crate, name: A crate, text: It holds rope.}
  - {id: hatch, name: A hatch, text: It drops into the dark., hidden: true}
- id: lane
  name: Tar Lane
  exits: [quay]
- id: vault
  name: The Vault
  exits: [quay]
npcs:
- {id: mara, name: Mara, location: quay, personality: MARA-PRIVATE, reacts_to: tide-table}
- {id: stowaway, name: STOWAWAY, location: quay, hidden: true}
facts:
- {id: tide-table, text: The tide turns at nine., known_by: []}
- {id: smuggler, text: SECRET-SMUGGLER is Mara., kind: gm_secret}
objectives:
- {name: Open the vault, description: Find a way in.}
- {name: Name the smuggler, description: AIM-SMUGGLER, requires_fact: smuggler}
items:
- {id: ledger, name: A ledger, at: quay, feature: crate, text: LEDGER-PAGE}
encounters:
- id: gang
  name: The gang
  location: lane
  enemies: [{id: knife, name: Knife, hp: 3}]
journal:
- {id: j-start, title: Landfall, text: You came by night., unlock: {on: start}}
- {id: j-tide, text: ENTRY-TIDE, unlock: {on: learn, fact: tide-table}}
- {id: j-vault, text: ENTRY-VAULT, unlock: {on: enter, location: vault}}
- {id: j-stowaway, text: ENTRY-STOWAWAY, unlock: {on: talk, npc: stowaway}}
- {id: j-gang, text: ENTRY-GANG, unlock: {on: defeat, enemy: knife}}
party:
- {id: ada, name: Ada}
- {id: bram, name: Bram}
procedures:
- id: ask-the-harbourmaster
  steps:
  - {op: emit, event: learn, for: scenario, payload: {fact: tide-table}}
"#;

struct Table {
    state: Value,
    count: usize,
}

impl Table {
    fn open() -> Self {
        Self::of(HARBOUR)
    }

    fn of(scenario: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "enedi-scenario-play-{}-{:?}",
            std::process::id(),
            std::thread::current().id()
        ));
        std::fs::create_dir_all(&dir).unwrap();
        let path: PathBuf = dir.join("harbour.yaml");
        std::fs::write(&path, scenario).unwrap();
        let campaign = campaign_from_scenario(&path, "harbour").unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
        let mut table = Table {
            state: json!({}),
            count: 0,
        };
        table.ask(json!({"op": "save", "campaign_id": "harbour", "campaign": campaign}));
        table.ask(json!({"op": "tokens", "host_token": "host", "guest_token": "guest"}));
        table.ask(json!({"op": "authenticate", "connection_id": "gm", "token": "host"}));
        table.ask(json!({"op": "attach", "connection_id": "gm", "campaign_id": "harbour"}));
        for seat in ["ada", "bram"] {
            table.ask(json!({
                "op": "join", "connection_id": seat, "token": "guest",
                "campaign_id": "harbour", "seat": seat, "claim_id": format!("claim-{seat}"),
            }));
        }
        table
    }

    fn try_ask(&mut self, mut request: Value) -> Value {
        request["state"] = self.state.clone();
        let reply: Value =
            serde_json::from_str(&session_host(&request.to_string()).unwrap()).unwrap();
        self.state = reply["state"].clone();
        reply
    }

    fn ask(&mut self, request: Value) -> Value {
        let reply = self.try_ask(request);
        assert_eq!(reply["ok"], true, "{}: {}", reply["code"], reply["message"]);
        reply
    }

    fn command(&mut self, who: &str, mut command: Value) -> Value {
        self.count += 1;
        if command.get("id").is_none() {
            command["id"] = json!(format!("c{}", self.count));
        }
        self.try_ask(json!({"op": "scenario", "connection_id": who, "command": command}))
    }

    fn does(&mut self, who: &str, command: Value) -> Value {
        let reply = self.command(who, command);
        assert_eq!(reply["ok"], true, "{}", reply["message"]);
        reply
    }

    /// A refusal names a reason and leaves the saved campaign as it was.
    fn refuses(&mut self, who: &str, command: Value) -> String {
        let before = self.campaign();
        let reply = self.command(who, command);
        assert_eq!(reply["ok"], false, "{reply}");
        assert_eq!(self.campaign(), before);
        reply["message"].as_str().unwrap().to_string()
    }

    fn campaign(&self) -> Value {
        self.state["campaigns"]["harbour"].clone()
    }

    fn view(&mut self, who: &str) -> Value {
        self.ask(json!({"op": "project", "connection_id": who}))["view"].clone()
    }
}

fn names(rows: &Value, key: &str) -> Vec<String> {
    rows.as_array()
        .unwrap()
        .iter()
        .map(|row| row[key].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn requirement_21_a_rule_teaches_one_seat_and_opens_its_door_journal_and_links() {
    let mut table = Table::open();
    assert_eq!(
        names(&table.view("ada")["play"]["journal"], "id"),
        ["j-start"]
    );
    let hint = table.refuses("ada", json!({"type": "move", "location": "vault"}));
    assert_eq!(hint, "The vault floods at high tide.");

    // Naming facts in the command does not decide what the table holds.
    let played = table.ask(json!({
        "op": "submit", "connection_id": "ada",
        "command": {"type": "play", "id": "learn-1", "procedure": "ask-the-harbourmaster",
                    "actor": "ada", "inputs": {}, "facts": []},
    }));
    assert_eq!(played["result"]["receipt"]["grants"], json!(["tide-table"]));

    let ada = table.view("ada");
    assert_eq!(names(&ada["facts"], "id"), ["tide-table"]);
    assert_eq!(names(&ada["play"]["journal"], "id"), ["j-start", "j-tide"]);
    let bram = table.view("bram");
    assert_eq!(bram["facts"], json!([]));
    assert!(!bram.to_string().contains("ENTRY-TIDE"));
    // Bram has not learned it, so the same door stays shut for him.
    table.refuses("bram", json!({"type": "move", "location": "vault"}));

    let links = table.view("gm");
    let links = enedi_core::scene_graph::SceneGraph::of(&links).links(&links);
    assert!(links
        .contains(&json!({"from": "mara", "to": "tide-table", "kind": "reacts_to", "met": true})));
    assert!(links.contains(
        &json!({"from": "Name the smuggler", "to": "smuggler", "kind": "requires_fact", "met": false})
    ));

    table.does("ada", json!({"type": "move", "location": "vault"}));
    assert_eq!(table.campaign()["current_location"], "vault");
    assert!(table.view("bram").to_string().contains("ENTRY-VAULT"));
}

#[test]
fn requirement_21_a_lesson_that_waits_for_the_gm_reaches_the_seat_that_asked() {
    let ask = r#"
- id: ask-leave
  steps:
  - {op: choice, as: n, type: number, participant: gm, prompt: How high?, external: {domain: {type: integer, min: 1, max: 100}, audience: gm, timeout: hold, continuation: resume}}
  - {op: emit, event: learn, for: scenario, payload: {fact: tide-table}}
"#;
    let mut table = Table::of(&format!("{}{ask}", HARBOUR.trim_end()));
    let play = |id: &str, actor: &str| json!({"type": "play", "id": id, "procedure": "ask-leave", "actor": actor, "inputs": {}});
    let answer =
        |id: &str| json!({"type": "answer", "id": id, "actor": "", "choice": {"value": 5}});

    // A rule the GM runs for nobody teaches nobody.
    table.ask(json!({"op": "submit", "connection_id": "gm", "command": play("p1", "")}));
    table.ask(json!({"op": "submit", "connection_id": "gm", "command": answer("a1")}));
    assert_eq!(table.campaign()["facts"][0]["known_by"], json!([]));

    table.ask(json!({"op": "submit", "connection_id": "ada", "command": play("p2", "ada")}));
    assert_eq!(table.view("ada")["facts"], json!([]));
    table.ask(json!({"op": "submit", "connection_id": "gm", "command": answer("a2")}));
    assert_eq!(table.campaign()["facts"][0]["known_by"], json!(["ada"]));
    let ada = table.view("ada");
    assert_eq!(names(&ada["facts"], "id"), ["tide-table"]);
    assert_eq!(names(&ada["play"]["journal"], "id"), ["j-start", "j-tide"]);
    assert_eq!(table.view("bram")["facts"], json!([]));
}

#[test]
fn requirement_21_each_seat_and_a_spectator_see_only_what_they_may() {
    let mut table = Table::open();
    table.ask(json!({
        "op": "join", "connection_id": "watcher", "token": "guest", "campaign_id": "harbour",
    }));
    for who in ["ada", "bram", "watcher"] {
        let seen = table.view(who).to_string();
        for private in [
            "SECRET-SMUGGLER",
            "AIM-SMUGGLER",
            "MARA-PRIVATE",
            "ENTRY-",
            "STOWAWAY",
            "LEDGER-PAGE",
            "It drops",
            "It holds rope",
            "Tar Lane",
            "The gang",
        ] {
            assert!(!seen.contains(private), "{who} can read {private}: {seen}");
        }
    }
    assert_eq!(
        table.view("watcher")["play"]["location"]["exits"],
        json!([])
    );

    // A guess about something hidden reads the same as a guess about nothing.
    let hidden = table.refuses("ada", json!({"type": "examine", "feature": "hatch"}));
    let absent = table.refuses("ada", json!({"type": "examine", "feature": "nothing"}));
    assert_eq!(hidden, absent);
    let hidden = table.refuses("ada", json!({"type": "talk", "npc": "stowaway"}));
    let absent = table.refuses("ada", json!({"type": "talk", "npc": "nobody"}));
    assert_eq!(hidden, absent);
    let far = table.refuses("ada", json!({"type": "move", "location": "atlantis"}));
    table.does("ada", json!({"type": "move", "location": "lane"}));
    assert_eq!(
        far,
        table.refuses("ada", json!({"type": "move", "location": "vault"}))
    );
    table.does("ada", json!({"type": "move", "location": "quay"}));

    table.refuses("ada", json!({"type": "take", "item": "ledger"}));
    table.does("ada", json!({"type": "examine", "feature": "crate"}));
    table.does("ada", json!({"type": "take", "item": "ledger"}));
    table.does("ada", json!({"type": "read", "item": "ledger"}));
    assert!(table.view("ada").to_string().contains("LEDGER-PAGE"));
    assert!(!table.view("bram").to_string().contains("LEDGER-PAGE"));
    table.refuses("bram", json!({"type": "take", "item": "ledger"}));
}

#[test]
fn requirement_21_the_human_gm_reveals_to_one_seat_and_players_cannot() {
    let mut table = Table::open();
    for command in [
        json!({"type": "reveal_fact", "fact": "smuggler", "to": "ada"}),
        json!({"type": "add_fact", "text": "I win."}),
        json!({"type": "objective", "name": "Open the vault", "status": "complete"}),
        json!({"type": "teleport", "location": "vault"}),
        json!({"type": "reveal_feature", "feature": "hatch"}),
        json!({"type": "ai_permissions", "allow": ["move"]}),
        json!({"type": "defeat", "enemy": "knife"}),
        // A player cannot raise itself by naming another authority.
        json!({"type": "reveal_fact", "fact": "smuggler", "by": "gm"}),
    ] {
        table.refuses("ada", command);
    }
    table.refuses(
        "gm",
        json!({"type": "reveal_fact", "fact": "smuggler", "to": "nobody"}),
    );

    table.does(
        "gm",
        json!({"type": "reveal_fact", "fact": "smuggler", "to": "ada"}),
    );
    let ada = table.view("ada");
    assert_eq!(names(&ada["facts"], "id"), ["smuggler"]);
    assert_eq!(
        names(&ada["play"]["objectives"], "name"),
        ["Open the vault", "Name the smuggler"]
    );
    assert!(!table.view("bram").to_string().contains("SMUGGLER"));

    table.does(
        "gm",
        json!({"type": "objective", "name": "Open the vault", "status": "complete"}),
    );
    table.does("gm", json!({"type": "defeat", "enemy": "knife"}));
    let bram = table.view("bram");
    assert_eq!(bram["play"]["objectives"][0]["status"], "complete");
    assert!(bram.to_string().contains("ENTRY-GANG"));
}

#[test]
fn requirement_21_an_ai_gm_has_only_the_permissions_the_gm_gave() {
    let mut table = Table::open();
    let step = json!({"type": "move", "location": "lane", "by": "ai"});
    assert!(table.refuses("gm", step.clone()).contains("may not use"));
    for never in ["reveal_fact", "add_fact", "defeat", "ai_permissions"] {
        table.refuses("gm", json!({"type": "ai_permissions", "allow": [never]}));
    }
    table.does("gm", json!({"type": "ai_permissions", "allow": ["move"]}));
    table.does("gm", step);
    assert_eq!(table.campaign()["current_location"], "lane");
    for action in [
        json!({"type": "reveal_fact", "fact": "smuggler", "to": "all", "by": "ai"}),
        json!({"type": "objective", "name": "Open the vault", "status": "complete", "by": "ai"}),
        json!({"type": "ai_permissions", "allow": ["objective"], "by": "ai"}),
    ] {
        table.refuses("gm", action);
    }

    // A save edited by hand still cannot let the AI hand out a fact.
    let mut campaign = table.campaign();
    campaign["progress"]["ai"] = json!(["move", "reveal_fact"]);
    table.ask(json!({"op": "save", "campaign_id": "harbour", "campaign": campaign}));
    table.refuses(
        "gm",
        json!({"type": "reveal_fact", "fact": "smuggler", "by": "ai"}),
    );
}

#[test]
fn requirement_21_a_retry_changes_nothing_twice_and_a_failed_save_changes_nothing() {
    let mut table = Table::open();
    let add = json!({"type": "add_fact", "id": "note-1", "text": "The lamp is out."});
    table.does("gm", add.clone());
    let once = table.campaign();
    assert_eq!(table.does("gm", add)["code"], "DUPLICATE");
    assert_eq!(table.campaign(), once);
    let other = json!({"type": "add_fact", "id": "note-1", "text": "Another."});
    let reply = table.command("gm", other);
    assert_eq!(reply["code"], "COMMAND_CONFLICT");

    table.ask(json!({"op": "fail_save"}));
    let step = json!({"type": "move", "id": "step-1", "location": "lane"});
    let reply = table.command("ada", step.clone());
    assert_eq!(reply["code"], "SAVE_FAILED");
    assert_eq!(table.campaign(), once);
    assert_eq!(table.does("ada", step)["code"], "APPLIED");

    let dir = std::env::temp_dir().join(format!("enedi-scenario-reload-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("table.sqlite");
    let path = path.to_str().unwrap();
    table.ask(json!({"op": "persist", "path": path, "campaign_id": "harbour"}));
    let before = [table.view("ada"), table.view("bram"), table.view("gm")];
    table.ask(json!({"op": "restore", "path": path, "campaign_id": "harbour"}));
    assert_eq!(
        [table.view("ada"), table.view("bram"), table.view("gm")],
        before
    );
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn a_scenario_the_reader_refuses_never_reaches_a_table() {
    let dir = std::env::temp_dir().join(format!("enedi-scenario-refused-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("bad.yaml");
    std::fs::write(
        &path,
        HARBOUR.replace("exits: [vault, lane]", "exits: [vault, moon]"),
    )
    .unwrap();
    let error = campaign_from_scenario(&path, "bad").unwrap_err();
    assert!(error.contains("moon"), "{error}");
    std::fs::remove_dir_all(&dir).unwrap();
}

fn call(
    addr: std::net::SocketAddr,
    jar: &str,
    method: &str,
    path: &str,
    body: Value,
) -> (u16, Value, String) {
    use std::io::{Read, Write};
    let body = body.to_string();
    let mut stream = std::net::TcpStream::connect(addr).unwrap();
    write!(
        stream,
        "{method} {path} HTTP/1.1\r\nHost: localhost\r\nCookie: {jar}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    let mut reply = String::new();
    stream.read_to_string(&mut reply).unwrap();
    let status = reply.split(' ').nth(1).unwrap().parse().unwrap();
    let (head, json) = reply.split_once("\r\n\r\n").unwrap();
    let cookies: Vec<&str> = head
        .lines()
        .filter_map(|line| line.strip_prefix("Set-Cookie: "))
        .filter_map(|line| line.split(';').next())
        .collect();
    (
        status,
        serde_json::from_str(json).unwrap_or_else(|err| panic!("{err}: {reply}")),
        cookies.join("; "),
    )
}

#[test]
fn requirement_21_the_desk_paths_play_the_scenario_for_their_own_seat() {
    use enedi_core::native_host::{serve, serve_forever, NativeHost};
    let dir = std::env::temp_dir().join(format!("enedi-scenario-desk-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("harbour.yaml");
    std::fs::write(&path, HARBOUR).unwrap();
    let campaign = campaign_from_scenario(&path, "harbour").unwrap();
    let store = dir.join("table.sqlite");
    let host = std::sync::Arc::new(
        NativeHost::open(store.to_str().unwrap(), "harbour", campaign).unwrap(),
    );
    host.request(json!({"op": "tokens", "host_token": "host-token", "guest_token": "guest-token"}))
        .unwrap();
    let listener = serve(std::sync::Arc::clone(&host), "127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || serve_forever(host, listener));

    let mut jars = Vec::new();
    for seat in ["ada", "bram"] {
        let (_, _, jar) = call(addr, "dm_token=guest-token", "GET", "/api/state", json!({}));
        let (status, seen, jar) = call(
            addr,
            &jar,
            "POST",
            "/api/seats/claim",
            json!({"seat": seat}),
        );
        assert_eq!(status, 200, "{seen}");
        jars.push(jar);
    }
    let (_, first, _) = call(addr, &jars[0], "GET", "/api/state", json!({}));
    assert_eq!(first["places"], json!([{"id": "crate", "name": "A crate"}]));
    assert_eq!(first["ground"], json!([]), "the ledger is behind the crate");

    let (status, looked, _) = call(
        addr,
        &jars[0],
        "POST",
        "/api/examine",
        json!({"feature": "crate"}),
    );
    assert_eq!(status, 200, "{looked}");
    assert_eq!(looked["places"], json!([]));
    assert_eq!(looked["ground"][0]["id"], "ledger");
    assert_eq!(
        looked["journal_codex"]["evidence"][0]["text"],
        "It holds rope."
    );
    let (_, other, _) = call(addr, &jars[1], "GET", "/api/state", json!({}));
    assert_eq!(other["ground"], json!([]), "bram has not looked: {other}");

    let (status, taken, _) = call(
        addr,
        &jars[0],
        "POST",
        "/api/take",
        json!({"item": "ledger"}),
    );
    assert_eq!(status, 200, "{taken}");
    let (status, read, _) = call(
        addr,
        &jars[0],
        "POST",
        "/api/read",
        json!({"item": "ledger"}),
    );
    assert_eq!(status, 200, "{read}");
    assert_eq!(read["pc"]["inventory"][0]["text"], "LEDGER-PAGE");
    let (status, denied, _) = call(
        addr,
        &jars[1],
        "POST",
        "/api/take",
        json!({"item": "ledger"}),
    );
    assert_eq!(status, 400, "{denied}");

    let (status, shut, _) = call(
        addr,
        &jars[0],
        "POST",
        "/api/move",
        json!({"location": "vault"}),
    );
    assert_eq!(status, 400, "{shut}");
    assert_eq!(shut["state"]["location"]["id"], "quay");
    // The path decides the action, so a body cannot turn a move into a GM reveal.
    let smuggled = json!({"op": "reveal_fact", "by": "ai", "fact": "smuggler", "to": "ada", "location": "lane"});
    let (status, moved, _) = call(addr, &jars[0], "POST", "/api/move", smuggled);
    assert_eq!(status, 200, "{moved}");
    assert_eq!(moved["location"]["id"], "lane");
    assert!(!moved.to_string().contains("SECRET-SMUGGLER"), "{moved}");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A served harbour table, one GM and one player. The folder is the caller's.
fn harbour_desk(
    dir: &std::path::Path,
) -> (
    std::sync::Arc<enedi_core::native_host::NativeHost>,
    std::net::SocketAddr,
) {
    scenario_desk(dir, HARBOUR)
}

fn scenario_desk(
    dir: &std::path::Path,
    scenario: &str,
) -> (
    std::sync::Arc<enedi_core::native_host::NativeHost>,
    std::net::SocketAddr,
) {
    use enedi_core::native_host::{serve, serve_forever, NativeHost};
    std::fs::create_dir_all(dir).unwrap();
    let path = dir.join("harbour.yaml");
    std::fs::write(&path, scenario).unwrap();
    let campaign = campaign_from_scenario(&path, "harbour").unwrap();
    let store = dir.join("table.sqlite");
    let host = std::sync::Arc::new(
        NativeHost::open(store.to_str().unwrap(), "harbour", campaign).unwrap(),
    );
    host.request(json!({"op": "tokens", "host_token": "host-token", "guest_token": "guest-token"}))
        .unwrap();
    let listener = serve(std::sync::Arc::clone(&host), "127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let serving = std::sync::Arc::clone(&host);
    std::thread::spawn(move || serve_forever(serving, listener));
    (host, addr)
}

#[test]
fn requirement_26_the_gm_desk_is_saved_here_and_players_see_only_what_is_shown() {
    let dir = std::env::temp_dir().join(format!("enedi-gm-desk-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (host, addr) = harbour_desk(&dir);
    let (_, _, gm) = call(addr, "dm_token=host-token", "GET", "/api/state", json!({}));
    let (_, lobby, guest) = call(addr, "dm_token=guest-token", "GET", "/api/state", json!({}));
    assert_eq!(lobby["seats"][0]["id"], "ada");
    assert_eq!(
        lobby["seats"][0]["name"], "Ada",
        "a seat goes by its author's name"
    );
    let (status, seen, ada) = call(
        addr,
        &guest,
        "POST",
        "/api/seats/claim",
        json!({"seat": "ada"}),
    );
    assert_eq!(status, 200, "{seen}");
    let power = |body: Value| call(addr, &gm, "POST", "/api/gm/act", body);
    let does = |body: Value| {
        let (status, reply, _) = power(body.clone());
        assert_eq!(status, 200, "{body}: {reply}");
        reply
    };
    let world = || call(addr, &gm, "GET", "/api/gm/world", json!({})).1;
    let player = || call(addr, &ada, "GET", "/api/state", json!({})).1;

    does(json!({"op": "note_save", "title": "Hooks", "body": "GM-ONLY-NOTE"}));
    does(json!({"op": "table_save", "id": "omens", "name": "Omens", "rows": ["A bell"]}));
    assert_eq!(
        does(json!({"op": "table_roll", "table": "omens"}))["message"],
        "A bell"
    );
    does(json!({"op": "calendar", "day": 2, "minute": 65}));
    does(json!({"op": "weather_set", "label": "Fog"}));
    assert!(
        player()["shown"]["clock"].is_null(),
        "the date is not shared yet"
    );
    does(json!({"op": "calendar", "share": true}));
    assert!(player()["shown"]["clock"]
        .as_str()
        .unwrap()
        .ends_with("01:05"));
    assert_eq!(player()["shown"]["weather"], "Fog");

    let rolled = does(json!({"op": "roll", "formula": "2d6+3", "public": true}));
    let total = rolled["result"]["roll"]["total"].as_i64().unwrap();
    assert!((5..=15).contains(&total), "{rolled}");
    let said = player()["transcript"].to_string();
    assert!(
        said.contains(&format!("The GM rolls 2d6+3: {total}.")),
        "{said}"
    );

    // The knife waits in the lane, so the quay's fight has only the party.
    does(json!({"op": "init_roll"}));
    does(json!({"op": "init_set", "id": "knife", "value": 40}));
    let order = world()["desk"]["initiative"]["order"].clone();
    assert_eq!(order[0]["name"], "Knife");
    assert_eq!(order.as_array().unwrap().len(), 3);

    does(json!({"op": "battle_token", "location": "lane", "token": "knife", "x": 3, "y": 4}));
    does(json!({"op": "show", "kind": "battle", "ref": "lane"}));
    assert_eq!(player()["shown"]["show"]["battle"]["tokens"], json!([]));
    does(json!({"op": "battle_hide", "location": "lane", "token": "knife", "hidden": false}));
    let knife = player()["shown"]["show"]["battle"]["tokens"][0].clone();
    assert_eq!((&knife["x"], &knife["y"]), (&json!(3), &json!(4)));
    assert!(knife["hp"].is_null(), "a foe's health stays with the GM");
    assert_eq!(world()["battles"]["lane"]["tokens"][0]["hp"], 3);

    // The map holds the places somebody knows, and no name of any other.
    does(json!({"op": "show", "kind": "map"}));
    let map = player()["shown"]["show"]["map"].clone();
    assert_eq!(map["nodes"].as_array().unwrap().len(), 1, "{map}");
    does(json!({"op": "show", "kind": "card", "ref": "mara"}));
    let card = player()["shown"]["show"]["row"].clone();
    assert_eq!(card["name"], "Mara");
    does(json!({"op": "sound", "ambience": "rain.ogg"}));
    assert_eq!(player()["location"]["ambience"], "/audio/rain.ogg");
    does(json!({"op": "map_pos", "location": "vault", "x": 0.5, "y": 0.25}));
    assert_eq!(world()["locations"][2]["pos"], json!([0.5, 0.25]));

    let seen = player().to_string();
    for private in ["GM-ONLY-NOTE", "MARA-PRIVATE", "gm_desk", "Omens"] {
        assert!(
            !seen.contains(private),
            "{private} reached a player: {seen}"
        );
    }
    does(json!({"op": "curtain", "on": true}));
    assert!(player()["shown"]["show"].is_null());

    // A retry rolls nothing again, and a refusal or a failed save changes nothing.
    let once = json!({"op": "roll", "formula": "5d100", "command_id": "roll-1"});
    let first = does(once.clone());
    let rolls = world()["desk"]["rolls"].clone();
    assert_eq!(does(once)["result"], first["result"]);
    assert_eq!(world()["desk"]["rolls"], rolls);
    let before = world()["desk"].clone();
    for (body, why) in [
        (json!({"op": "roll", "formula": "lots"}), "lots"),
        (
            json!({"op": "show", "kind": "card", "ref": "nobody"}),
            "nobody",
        ),
        (
            json!({"op": "sound", "music": "../secret.ogg"}),
            "pick a sound",
        ),
        (
            json!({"op": "init_set", "id": "ada", "value": "high"}),
            "high",
        ),
    ] {
        let (status, refused, _) = power(body);
        assert_eq!(status, 400, "{refused}");
        assert!(
            refused["error"].as_str().unwrap().contains(why),
            "{refused}"
        );
    }
    host.request(json!({"op": "fail_save"})).unwrap();
    let (status, lost, _) = power(json!({"op": "narrate", "text": "LOST-LINE"}));
    assert_eq!(status, 400, "{lost}");
    assert_eq!(world()["desk"], before);
    assert!(!player()["transcript"].to_string().contains("LOST-LINE"));
    let (status, _, _) = call(addr, &ada, "POST", "/api/gm/act", json!({"op": "curtain"}));
    assert_eq!(status, 403);

    let log = does(json!({"op": "export_log"}));
    let log = std::fs::read_to_string(log["result"]["path"].as_str().unwrap()).unwrap();
    assert!(log.starts_with("# The Harbour"), "{log}");
    assert!(
        log.contains("GM-ONLY-NOTE") && log.contains("**Table:** The GM rolls"),
        "{log}"
    );

    // The desk is in the save file, so another process finds it.
    let store = dir.join("table.sqlite");
    let saved = call_saved(store.to_str().unwrap());
    for part in ["notes", "calendar", "initiative", "map", "sound", "rolls"] {
        assert_eq!(saved["gm_desk"][part], before[part], "{part}");
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

fn call_saved(path: &str) -> Value {
    let request = json!({"op": "restore", "path": path, "campaign_id": "harbour"});
    let reply: Value = serde_json::from_str(&session_host(&request.to_string()).unwrap()).unwrap();
    reply["state"]["campaigns"]["harbour"].clone()
}

#[test]
fn requirement_21_a_rule_that_ends_the_game_ends_it_for_the_table() {
    for (outcome, ends) in [
        ("defeat", "lost"),
        ("victory", "won"),
        ("the tide", "ended"),
    ] {
        let dir =
            std::env::temp_dir().join(format!("enedi-rule-end-{ends}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let harbour =
            format!("{HARBOUR}- id: finish\n  steps:\n  - {{op: end, outcome: {outcome}}}\n");
        let (_host, addr) = scenario_desk(&dir, &harbour);
        let (_, _, jar) = call(addr, "dm_token=guest-token", "GET", "/api/state", json!({}));
        let claim = json!({"seat": "ada"});
        let ada = call(addr, &jar, "POST", "/api/seats/claim", claim).2;
        let play = |rule: &str| {
            let body = json!({"op": "play", "type": "play", "procedure": rule});
            call(addr, &ada, "POST", "/api/act", body)
        };
        let status = || call(addr, &ada, "GET", "/api/state", json!({})).1["status"].clone();
        let (code, reply, _) = play("ask-the-harbourmaster");
        assert_eq!(code, 200, "{reply}");
        assert_eq!(status(), "active", "a finished rule is not a finished game");
        let (code, reply, _) = play("finish");
        assert_eq!(code, 200, "{reply}");
        assert_eq!(status(), ends);
        assert_ne!(play("ask-the-harbourmaster").0, 200);
        assert_eq!(status(), ends);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}

/// No provider is set up here, so a person makes every decision to the end.
#[test]
fn requirement_21_a_person_runs_the_whole_game_to_its_ending_without_a_model() {
    let dir = std::env::temp_dir().join(format!("enedi-whole-game-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let harbour = HARBOUR.replace(
        "starting_location: quay",
        "starting_location: quay\nending_location: lane",
    );
    let (host, addr) = scenario_desk(&dir, &harbour);
    let (_, _, gm) = call(addr, "dm_token=host-token", "GET", "/api/state", json!({}));
    let mut jars = Vec::new();
    for seat in ["ada", "bram"] {
        let (_, _, jar) = call(addr, "dm_token=guest-token", "GET", "/api/state", json!({}));
        let claim = json!({"seat": seat});
        jars.push(call(addr, &jar, "POST", "/api/seats/claim", claim).2);
    }
    let does = |jar: &str, path: &str, body: Value| {
        let (status, reply, _) = call(addr, jar, "POST", path, body.clone());
        assert_eq!(status, 200, "{path} {body}: {reply}");
        reply
    };
    let rules = |body: Value| does(&gm, "/api/gm/act", body);
    let status = |jar: &str| call(addr, jar, "GET", "/api/state", json!({})).1["status"].clone();

    // The party passes the ending place early. The aim is open, so play goes on.
    does(&jars[0], "/api/move", json!({"location": "lane"}));
    assert_eq!(status(&jars[0]), "active");
    does(&jars[1], "/api/move", json!({"location": "quay"}));
    does(&jars[0], "/api/examine", json!({"feature": "crate"}));
    does(&jars[0], "/api/take", json!({"item": "ledger"}));
    does(&jars[1], "/api/talk", json!({"npc": "mara"}));
    rules(json!({"op": "reveal_fact", "fact": "tide-table", "to": "ada"}));
    does(&jars[0], "/api/move", json!({"location": "vault"}));
    rules(json!({"op": "objective", "name": "Open the vault", "status": "complete"}));
    does(&jars[0], "/api/move", json!({"location": "quay"}));
    assert_eq!(status(&jars[1]), "active");
    does(&jars[1], "/api/move", json!({"location": "lane"}));
    for jar in [&gm, &jars[0], &jars[1]] {
        assert_eq!(status(jar), "won");
    }
    // The GM may still play a rule, and the ending stands.
    let rule = json!({"op": "play", "type": "play", "procedure": "ask-the-harbourmaster"});
    does(&gm, "/api/act", rule);
    assert_eq!(status(&jars[0]), "won");

    // A new aim takes the story up again, and the ending is kept in the save.
    rules(json!({"op": "objective", "name": "Open the vault", "status": "open"}));
    assert_eq!(status(&jars[0]), "active");
    // Every aim was lost, so the story ends as a loss.
    rules(json!({"op": "objective", "name": "Open the vault", "status": "failed"}));
    assert_eq!(status(&jars[0]), "lost");
    rules(json!({"op": "objective", "name": "Open the vault", "status": "complete"}));
    assert_eq!(status(&jars[0]), "won");

    // Nothing a player does after the end takes it away.
    let play = json!({"op": "play", "type": "play", "procedure": "ask-the-harbourmaster"});
    for (path, body) in [
        ("/api/act", play),
        ("/api/act", json!({"op": "end_turn"})),
        ("/api/move", json!({"location": "quay"})),
    ] {
        let (code, reply, _) = call(addr, &jars[0], "POST", path, body);
        assert_ne!(code, 200, "{path}: {reply}");
        assert!(reply.to_string().contains("This game is over."), "{reply}");
    }
    assert_eq!(status(&jars[0]), "won");
    drop(host);
    let store = dir.join("table.sqlite");
    let saved = enedi_core::library::saved_campaign(store.to_str().unwrap(), "harbour").unwrap();
    assert_eq!(saved["status"], "won");
    std::fs::remove_dir_all(&dir).unwrap();
}

#[test]
fn requirement_26_a_played_rule_keeps_the_gm_desk_and_never_carries_it_to_a_player() {
    let mut table = Table::open();
    let note = json!({
        "op": "desk", "connection_id": "gm",
        "command": {"id": "d1", "power": {"op": "note_save", "title": "T", "body": "GM-ONLY-NOTE"}},
    });
    table.ask(note.clone());
    let desk = table.campaign()["gm_desk"].clone();
    assert_eq!(desk["notes"][0]["body"], "GM-ONLY-NOTE");

    let played = table.ask(json!({
        "op": "submit", "connection_id": "ada",
        "command": {"type": "play", "id": "learn-1", "procedure": "ask-the-harbourmaster",
                    "actor": "ada", "inputs": {}, "facts": []},
    }));
    table.does("ada", json!({"type": "move", "location": "vault"}));
    assert_eq!(table.campaign()["gm_desk"], desk);
    for seen in [&played["view"], &played["result"], &table.view("ada")] {
        assert!(!seen.to_string().contains("GM-ONLY-NOTE"), "{seen}");
    }

    let mut theirs = note;
    theirs["connection_id"] = json!("ada");
    theirs["command"]["id"] = json!("d2");
    assert_eq!(table.try_ask(theirs)["code"], "ROLE_DENIED");
    assert_eq!(table.campaign()["gm_desk"], desk);
}
