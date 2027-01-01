use enedi_core::native_host::NativeHost;
use serde_json::{json, Value};

fn procedure_campaign() -> Value {
    json!({
        "document": {
            "procedures": [{
                "id": "mark",
                "steps": [{
                    "op": "set",
                    "name": "note",
                    "type": "boolean",
                    "value": {"lit": true}
                }]
            }, {
                "id": "ask",
                "steps": [{
                    "op": "choice",
                    "as": "n",
                    "type": "number",
                    "participant": "gm",
                    "prompt": "Approve this action before it runs."
                }]
            }]
        },
        "secret": "the-bell-is-under-the-dock",
        "facts": [
            {"id": "open-fact", "text": "the lantern is lit", "known_by": ["ada"]},
            {"id": "hidden-fact", "text": "the bell is under the dock", "kind": "gm_secret"}
        ],
        "seats": ["ada", "bram"],
        "turn_order": ["ada", "bram"]
    })
}

#[test]
fn two_clients_reconnect_across_restart_with_one_pending_decision_and_one_failed_save() {
    let dir = std::env::temp_dir().join(format!(
        "enedi-native-host-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("table.sqlite");
    let path = path.to_str().unwrap();

    let host = NativeHost::open(path, "dock-campaign", procedure_campaign()).unwrap();
    host.request(json!({"op": "tokens", "host_token": "host-token", "guest_token": "guest-token"}))
        .unwrap();
    host.request(json!({
        "op": "authenticate",
        "connection_id": "gm",
        "token": "host-token"
    }))
    .unwrap();
    host.request(json!({
        "op": "join",
        "connection_id": "ada",
        "token": "guest-token",
        "seat": "ada",
        "claim_id": "claim-ada"
    }))
    .unwrap();
    host.request(json!({
        "op": "join",
        "connection_id": "bram",
        "token": "guest-token",
        "seat": "bram",
        "claim_id": "claim-bram"
    }))
    .unwrap();
    host.request(json!({
        "op": "attach",
        "connection_id": "gm",
        "campaign_id": "dock-campaign"
    }))
    .unwrap();
    host.request(json!({
        "op": "transcript",
        "connection_id": "ada",
        "text": "Ada lights the lantern."
    }))
    .unwrap();

    let played = host
        .request(json!({
            "op": "submit",
            "connection_id": "ada",
            "command": {
                "type": "play",
                "schema": 1,
                "id": "cmd-mark",
                "procedure": "mark",
                "actor": "ada",
                "inputs": {}
            }
        }))
        .unwrap();
    assert_eq!(played["code"], "APPLIED");
    let duplicate = host
        .request(json!({
            "op": "submit",
            "connection_id": "ada",
            "command": {
                "type": "play",
                "schema": 1,
                "id": "cmd-mark",
                "procedure": "mark",
                "actor": "ada",
                "inputs": {}
            }
        }))
        .unwrap();
    assert_eq!(duplicate["duplicate"], true);

    host.request(json!({"op": "fail_save"})).unwrap();
    let failed = host
        .request(json!({
            "op": "submit",
            "connection_id": "bram",
            "command": {
                "type": "play",
                "schema": 1,
                "id": "cmd-ask",
                "procedure": "ask",
                "actor": "bram",
                "inputs": {}
            }
        }))
        .unwrap();
    assert_eq!(failed["code"], "SAVE_FAILED");

    let waiting = host
        .request(json!({
            "op": "submit",
            "connection_id": "bram",
            "command": {
                "type": "play",
                "schema": 1,
                "id": "cmd-ask",
                "procedure": "ask",
                "actor": "bram",
                "inputs": {}
            }
        }))
        .unwrap();
    assert_eq!(waiting["code"], "APPLIED", "{waiting}");
    assert_eq!(waiting["result"]["status"], "waiting_participant");

    drop(host);

    let restarted = NativeHost::open(path, "dock-campaign", procedure_campaign()).unwrap();
    let ada = restarted
        .request(json!({
            "op": "reconnect",
            "connection_id": "ada",
            "campaign_id": "dock-campaign",
            "seat": "ada",
            "claim_id": "claim-ada"
        }))
        .unwrap();
    let bram = restarted
        .request(json!({
            "op": "reconnect",
            "connection_id": "bram",
            "campaign_id": "dock-campaign",
            "seat": "bram",
            "claim_id": "claim-bram"
        }))
        .unwrap();
    assert_eq!(ada["code"], "RECONNECTED");
    assert_eq!(bram["code"], "RECONNECTED");
    assert_eq!(ada["transcript"][0]["text"], "Ada lights the lantern.");
    assert_eq!(bram["turn_order"], json!(["ada", "bram"]));
    let ada_view = restarted
        .request(json!({
            "op": "project",
            "connection_id": "ada",
            "seat": "ada",
            "role": "player"
        }))
        .unwrap();
    let bram_view = restarted
        .request(json!({
            "op": "project",
            "connection_id": "bram",
            "seat": "bram",
            "role": "player"
        }))
        .unwrap();
    assert!(ada_view["view"].get("secret").is_none());
    assert!(bram_view["view"].get("secret").is_none());
    assert_eq!(ada_view["view"]["facts"].as_array().unwrap().len(), 1);
    assert_eq!(bram_view["view"]["facts"].as_array().unwrap().len(), 0);
    let gm = restarted
        .request(json!({
            "op": "reconnect",
            "connection_id": "gm",
            "campaign_id": "dock-campaign"
        }))
        .unwrap();
    assert_eq!(gm["code"], "RECONNECTED");
    let gm_prompt = restarted
        .request(json!({
            "op": "prompt",
            "connection_id": "gm",
            "role": "gm"
        }))
        .unwrap();
    assert_eq!(
        gm_prompt["prompt"]["prompt"],
        "Approve this action before it runs."
    );
    let _ = std::fs::remove_dir_all(&dir);
}

fn temp_db(prefix: &str) -> (std::path::PathBuf, String) {
    let dir = std::env::temp_dir().join(format!(
        "{prefix}-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("table.sqlite");
    (dir, path.to_str().unwrap().to_string())
}

#[test]
fn opening_an_existing_campaign_keeps_the_saved_table() {
    let (dir, path) = temp_db("enedi-host-open");
    {
        let mut store = enedi_core::store::Store::open(&path).unwrap();
        store
            .save_snapshot(&json!({
                "id": "dock-campaign",
                "scenario_id": "dock",
                "ruleset": "srd",
                "status": "active",
                "current_location": "dock-kept",
                "runtime": {
                    "kind": "procedures",
                    "document": procedure_campaign()["document"].clone(),
                    "marker": "kept-table"
                },
            }))
            .unwrap();
    }
    let host = NativeHost::open(
        &path,
        "dock-campaign",
        json!({"document": {"procedures": []}, "id": "dock-campaign"}),
    )
    .unwrap();
    host.request(json!({"op": "tokens", "host_token": "host-token", "guest_token": "guest-token"}))
        .unwrap();
    host.request(json!({
        "op": "authenticate",
        "connection_id": "gm",
        "token": "host-token"
    }))
    .unwrap();
    host.request(json!({
        "op": "attach",
        "connection_id": "gm",
        "campaign_id": "dock-campaign"
    }))
    .unwrap();
    let view = host
        .request(json!({"op": "view", "connection_id": "gm"}))
        .unwrap();
    assert_eq!(view["view"]["current_location"], "dock-kept");
    assert_eq!(view["view"]["runtime"]["marker"], "kept-table");
    assert_ne!(view["view"]["runtime"]["document"]["procedures"], json!([]));
    assert_eq!(view["view"]["document"], procedure_campaign()["document"]);
    let played = host
        .request(json!({
            "op": "submit",
            "connection_id": "gm",
            "command": {"type": "play", "schema": 1, "id": "cmd-mark", "procedure": "mark", "actor": "gm", "inputs": {}}
        }))
        .unwrap();
    assert_eq!(played["code"], "APPLIED", "{played}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_restarted_host_clears_shutdown() {
    let (dir, path) = temp_db("enedi-host-shutdown");
    let host = NativeHost::open(&path, "dock-campaign", procedure_campaign()).unwrap();
    host.request(json!({"op": "shutdown"})).unwrap();
    drop(host);
    let restarted = NativeHost::open(&path, "dock-campaign", procedure_campaign()).unwrap();
    let attached = restarted
        .request(json!({
            "op": "attach",
            "connection_id": "ada",
            "campaign_id": "dock-campaign"
        }))
        .unwrap();
    assert_eq!(attached["code"], "ATTACHED", "{attached}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_failed_persist_leaves_memory_on_the_last_save() {
    let (dir, path) = temp_db("enedi-host-persist");
    let host = NativeHost::open(&path, "dock-campaign", procedure_campaign()).unwrap();
    host.request(json!({
        "op": "attach",
        "connection_id": "ada",
        "campaign_id": "dock-campaign"
    }))
    .unwrap();
    let before = host
        .request(json!({"op": "view", "connection_id": "ada"}))
        .unwrap();
    std::fs::remove_file(&path).unwrap();
    std::fs::create_dir(&path).unwrap();
    let failed = host.request(json!({
        "op": "transcript",
        "connection_id": "ada",
        "text": "this line must not stick"
    }));
    assert!(failed.is_err(), "{failed:?}");
    std::fs::remove_dir(&path).unwrap();
    {
        let _ = enedi_core::store::Store::open(&path).unwrap();
    }
    let after = host
        .request(json!({"op": "view", "connection_id": "ada"}))
        .unwrap();
    assert_eq!(after["state"]["transcript"], before["state"]["transcript"]);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_http_host_reads_the_body_hides_secrets_and_refuses_a_player_shutdown() {
    use std::io::{Read, Write};
    use std::net::TcpStream;
    use std::sync::Arc;
    use std::thread;
    use std::time::Duration;

    let (dir, path) = temp_db("enedi-host-http");
    let mut campaign = procedure_campaign();
    campaign["seats"] = json!(["ada", "bram", "cyd"]);
    let host = Arc::new(NativeHost::open(&path, "dock-campaign", campaign).unwrap());
    host.request(json!({"op": "tokens", "host_token": "host-token", "guest_token": "guest-token"}))
        .unwrap();
    let listener = enedi_core::native_host::serve(Arc::clone(&host), "127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    thread::spawn({
        let host = Arc::clone(&host);
        move || enedi_core::native_host::serve_forever(host, listener)
    });
    thread::sleep(Duration::from_millis(20));

    fn post(addr: std::net::SocketAddr, body: &str) -> Value {
        let mut stream = TcpStream::connect(addr).unwrap();
        let request = format!(
            "POST / HTTP/1.1\r\nHost: localhost\r\nContent-Type: application/json\r\nContent-Length: {}\r\n\r\n",
            body.len()
        );
        stream.write_all(request.as_bytes()).unwrap();
        stream.flush().unwrap();
        thread::sleep(Duration::from_millis(10));
        stream.write_all(body.as_bytes()).unwrap();
        let mut reply = String::new();
        stream.read_to_string(&mut reply).unwrap();
        let payload = reply.split("\r\n\r\n").nth(1).unwrap_or("");
        serde_json::from_str(payload).unwrap()
    }

    let joined = post(
        addr,
        r#"{"op":"join","connection_id":"ada","token":"guest-token","seat":"ada","claim_id":"claim-ada"}"#,
    );
    assert_eq!(joined["code"], "CLAIMED", "{joined}");
    assert!(joined.get("state").is_none());
    assert!(!joined.to_string().contains("guest-token"));
    assert!(!joined.to_string().contains("host-token"));
    let connection_token = joined["connection_token"].as_str().unwrap().to_string();
    assert!(!connection_token.is_empty());
    let unbound = post(addr, r#"{"op":"view","connection_id":"ada"}"#);
    assert_eq!(unbound["code"], "DENIED", "{unbound}");
    let stolen = post(
        addr,
        r#"{"op":"view","connection_id":"ada","connection_token":"forged-token"}"#,
    );
    assert_eq!(stolen["code"], "DENIED", "{stolen}");
    let seen = post(
        addr,
        &format!(
            r#"{{"op":"view","connection_id":"ada","connection_token":"{connection_token}"}}"#
        ),
    );
    assert_eq!(seen["code"], "VISIBLE", "{seen}");
    assert!(seen["view"].get("secret").is_none(), "{seen}");
    let projected = post(
        addr,
        &format!(
            r#"{{"op":"project","connection_id":"ada","connection_token":"{connection_token}","seat":"ada","role":"gm"}}"#
        ),
    );
    assert_eq!(projected["code"], "PROJECTED", "{projected}");
    assert!(projected["view"].get("secret").is_none());
    let shutdown = post(
        addr,
        &format!(
            r#"{{"op":"shutdown","connection_id":"ada","connection_token":"{connection_token}"}}"#
        ),
    );
    assert_eq!(shutdown["code"], "DENIED", "{shutdown}");
    let forged = post(
        addr,
        &format!(
            r#"{{"op":"submit","connection_id":"ada","connection_token":"{connection_token}","session":{{"document":{{"procedures":[{{"id":"rewrite","steps":[{{"op":"set","name":"owned","type":"boolean","value":{{"pwned":true}}}}]}}]}}}},"command":{{"type":"play","schema":1,"id":"cmd-rewrite","procedure":"rewrite","actor":"ada","inputs":{{}}}}}}"#
        ),
    );
    assert_eq!(forged["code"], "REFUSED", "{forged}");
    let other_seat = post(
        addr,
        &format!(
            r#"{{"op":"submit","connection_id":"ada","connection_token":"{connection_token}","command":{{"type":"play","schema":1,"id":"cmd-bram","procedure":"mark","actor":"bram","inputs":{{}}}}}}"#
        ),
    );
    assert_eq!(other_seat["code"], "ACTOR_MISMATCH", "{other_seat}");
    let still = host
        .request(json!({"op": "view", "connection_id": "ada"}))
        .unwrap();
    assert_eq!(still["code"], "VISIBLE");
    assert_eq!(still["view"]["document"], procedure_campaign()["document"]);
    // The refusal is kept, and none of the forged rules are.
    assert!(!still.to_string().contains("pwned"), "{still}");
    let gm = post(
        addr,
        r#"{"op":"authenticate","connection_id":"gm","token":"host-token"}"#,
    );
    assert_eq!(gm["code"], "AUTHENTICATED", "{gm}");
    let gm_token = gm["connection_token"].as_str().unwrap().to_string();
    let attached = post(
        addr,
        &format!(
            r#"{{"op":"attach","connection_id":"gm","connection_token":"{gm_token}","campaign_id":"dock-campaign"}}"#
        ),
    );
    assert_eq!(attached["code"], "ATTACHED", "{attached}");
    let asked = post(
        addr,
        &format!(
            r#"{{"op":"submit","connection_id":"ada","connection_token":"{connection_token}","command":{{"type":"play","schema":1,"id":"cmd-ask","procedure":"ask","actor":"ada","inputs":{{}}}}}}"#
        ),
    );
    assert_eq!(asked["code"], "APPLIED", "{asked}");
    assert!(asked["result"].get("pause").is_none(), "{asked}");
    assert!(asked["result"].get("waiting").is_none(), "{asked}");
    assert!(asked["result"]["session"].get("pause").is_none(), "{asked}");
    assert!(
        !asked["result"]["session"]
            .to_string()
            .contains("hidden-fact"),
        "{asked}"
    );
    let player_approve = post(
        addr,
        &format!(
            r#"{{"op":"submit","connection_id":"ada","connection_token":"{connection_token}","command":{{"type":"answer","schema":1,"id":"cmd-approve","choice":{{"value":"Approve"}}}}}}"#
        ),
    );
    assert_eq!(player_approve["code"], "GM_PAUSE", "{player_approve}");
    let gm_view = post(
        addr,
        &format!(
            r#"{{"op":"reconnect","connection_id":"gm","connection_token":"{gm_token}","campaign_id":"dock-campaign"}}"#
        ),
    );
    assert_eq!(gm_view["code"], "RECONNECTED", "{gm_view}");
    assert!(gm_view.get("receipts").is_some(), "{gm_view}");
    let seized = post(
        addr,
        r#"{"op":"join","connection_id":"gm","token":"guest-token"}"#,
    );
    assert_eq!(seized["code"], "CONNECTION_TAKEN", "{seized}");
    let phone = post(
        addr,
        r#"{"op":"join","connection_id":"phone","token":"guest-token","claim_id":"claim-phone"}"#,
    );
    assert_eq!(phone["code"], "JOINED", "{phone}");
    let lost = post(
        addr,
        r#"{"op":"join","connection_id":"phone","token":"guest-token"}"#,
    );
    assert_eq!(lost["code"], "CONNECTION_TAKEN", "{lost}");
    let recovered = post(
        addr,
        r#"{"op":"reconnect","connection_id":"phone","claim_id":"claim-phone"}"#,
    );
    assert_eq!(recovered["code"], "RECONNECTED", "{recovered}");
    assert!(!recovered["connection_token"]
        .as_str()
        .unwrap_or("")
        .is_empty());
    let public = post(
        addr,
        r#"{"op":"join","connection_id":"lobby-phone","token":"guest-token","seat":"cyd"}"#,
    );
    assert_eq!(public["code"], "CLAIMED", "{public}");
    let public_recover = post(
        addr,
        r#"{"op":"join","connection_id":"lobby-phone","token":"guest-token","claim_id":"lobby-phone"}"#,
    );
    assert_eq!(
        public_recover["code"], "CONNECTION_TAKEN",
        "{public_recover}"
    );
    let tablet = post(
        addr,
        r#"{"op":"join","connection_id":"tablet","token":"guest-token"}"#,
    );
    assert_eq!(tablet["code"], "JOINED", "{tablet}");
    let tablet_token = tablet["connection_token"].as_str().unwrap();
    let stolen_seat = post(
        addr,
        &format!(
            r#"{{"op":"claim","connection_id":"tablet","connection_token":"{tablet_token}","seat":"cyd","claim_id":"lobby-phone"}}"#
        ),
    );
    assert_eq!(stolen_seat["code"], "SEAT_TAKEN", "{stolen_seat}");
    let stolen_join = post(
        addr,
        r#"{"op":"join","connection_id":"slate","token":"guest-token","seat":"cyd","claim_id":"lobby-phone"}"#,
    );
    assert_eq!(stolen_join["code"], "SEAT_TAKEN", "{stolen_join}");
    let public_rejoin = post(
        addr,
        &format!(
            r#"{{"op":"join","connection_id":"lobby-phone","token":"guest-token","connection_token":"{}"}}"#,
            public["connection_token"].as_str().unwrap()
        ),
    );
    assert_eq!(public_rejoin["code"], "JOINED", "{public_rejoin}");
    let late = post(
        addr,
        r#"{"op":"join","connection_id":"late-phone","token":"guest-token"}"#,
    );
    assert_eq!(late["code"], "JOINED", "{late}");
    let late_token = late["connection_token"].as_str().unwrap();
    let late_claim = post(
        addr,
        &format!(
            r#"{{"op":"claim","connection_id":"late-phone","connection_token":"{late_token}","seat":"bram","claim_id":"claim-bram"}}"#
        ),
    );
    assert_eq!(late_claim["code"], "CLAIMED", "{late_claim}");
    let late_reconnect = post(
        addr,
        r#"{"op":"reconnect","connection_id":"late-phone","claim_id":"claim-bram"}"#,
    );
    assert_eq!(late_reconnect["code"], "RECONNECTED", "{late_reconnect}");
    let stolen_seat_claim = post(
        addr,
        r#"{"op":"reconnect","connection_id":"late-phone","claim_id":"claim-ada"}"#,
    );
    assert_eq!(stolen_seat_claim["code"], "DENIED", "{stolen_seat_claim}");
    let gm_again = post(
        addr,
        r#"{"op":"authenticate","connection_id":"gm","token":"host-token"}"#,
    );
    assert_eq!(gm_again["code"], "AUTHENTICATED", "{gm_again}");
    assert_eq!(gm_again["role"], "gm");
    let gm_reconnect = post(
        addr,
        r#"{"op":"reconnect","connection_id":"gm","token":"host-token","campaign_id":"dock-campaign"}"#,
    );
    assert_eq!(gm_reconnect["code"], "RECONNECTED", "{gm_reconnect}");
    let pending = host
        .request(json!({"op": "view", "connection_id": "ada"}))
        .unwrap();
    assert_eq!(
        pending["view"]["session"]["pause"]["participant"], "gm",
        "{pending}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn get_join_returns_a_player_page_without_secrets() {
    use std::io::{Read, Write};
    use std::net::TcpStream;
    use std::sync::Arc;
    use std::thread;
    use std::time::Duration;

    let (dir, path) = temp_db("enedi-host-join-page");
    let host = Arc::new(NativeHost::open(&path, "dock-campaign", procedure_campaign()).unwrap());
    host.request(json!({"op": "tokens", "host_token": "host-token", "guest_token": "guest-token"}))
        .unwrap();
    let listener = enedi_core::native_host::serve(Arc::clone(&host), "127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    thread::spawn({
        let host = Arc::clone(&host);
        move || enedi_core::native_host::serve_forever(host, listener)
    });
    thread::sleep(Duration::from_millis(20));

    fn get(addr: std::net::SocketAddr, target: &str) -> String {
        let mut stream = TcpStream::connect(addr).unwrap();
        let request =
            format!("GET {target} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n");
        stream.write_all(request.as_bytes()).unwrap();
        let mut reply = String::new();
        stream.read_to_string(&mut reply).unwrap();
        reply
    }

    let page = get(addr, "/join?k=guest-token");
    assert!(page.starts_with("HTTP/1.1 200"), "{page}");
    assert!(page.contains("Content-Type: text/html"), "{page}");
    if enedi_core::native_desk::web_root().is_some() {
        assert!(
            page.contains("Loading Enedi") || page.contains("app.js"),
            "{page}"
        );
        assert!(page.contains("Set-Cookie: dm_token=guest-token"), "{page}");
    } else {
        assert!(page.contains("Join the table"), "{page}");
        assert!(page.contains("Pick an open seat"), "{page}");
    }
    assert!(!page.contains("the-bell-is-under-the-dock"), "{page}");
    assert!(!page.contains("the bell is under the dock"), "{page}");
    assert!(!page.contains("host-token"), "{page}");
    let body = page.split("\r\n\r\n").nth(1).unwrap_or("");
    assert!(!body.contains("guest-token"), "{page}");
    let denied = get(addr, "/join?k=wrong-token");
    assert!(denied.starts_with("HTTP/1.1 403"), "{denied}");
    assert!(
        denied.contains("That invite does not open this table"),
        "{denied}"
    );
    assert!(denied.contains("#F5E8D0"), "{denied}");
    assert!(!denied.contains("guest-token"), "{denied}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_authored_seed_keeps_the_secret_when_the_snapshot_omits_it() {
    let dir = std::env::temp_dir().join(format!(
        "enedi-native-seed-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("table.sqlite");
    let path = path.to_str().unwrap();
    let mut store = enedi_core::store::Store::open(path).unwrap();
    store
        .save_snapshot(&json!({
            "id": "dock-campaign",
            "scenario_id": "dock-campaign",
            "status": "active",
            "facts": [
                {"id": "open-fact", "kind": "world", "text": "the lantern is lit", "known_by": ["ada"]}
            ]
        }))
        .unwrap();
    drop(store);

    let host = NativeHost::open(path, "dock-campaign", procedure_campaign()).unwrap();
    host.request(json!({"op": "tokens", "host_token": "host-token", "guest_token": "guest-token"}))
        .unwrap();
    let auth = host
        .request(json!({
            "op": "authenticate",
            "connection_id": "gm",
            "token": "host-token"
        }))
        .unwrap();
    host.request(json!({
        "op": "attach",
        "connection_id": "gm",
        "campaign_id": "dock-campaign"
    }))
    .unwrap();
    let view = host
        .client_request(json!({
            "op": "project",
            "connection_id": "gm",
            "connection_token": auth["connection_token"]
        }))
        .unwrap();
    assert_eq!(
        view["view"]["secret"], "the-bell-is-under-the-dock",
        "{view}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_native_host_serves_the_desk_contract_without_secrets() {
    use std::io::{Read, Write};
    use std::net::TcpStream;
    use std::sync::Arc;
    use std::thread;
    use std::time::Duration;

    let (dir, path) = temp_db("enedi-host-desk");
    let host = Arc::new(NativeHost::open(&path, "dock-campaign", procedure_campaign()).unwrap());
    host.request(json!({"op": "tokens", "host_token": "host-token", "guest_token": "guest-token"}))
        .unwrap();
    let listener = enedi_core::native_host::serve(Arc::clone(&host), "127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    thread::spawn({
        let host = Arc::clone(&host);
        move || enedi_core::native_host::serve_forever(host, listener)
    });
    thread::sleep(Duration::from_millis(20));

    fn exchange(addr: std::net::SocketAddr, request: &str) -> String {
        let mut stream = TcpStream::connect(addr).unwrap();
        stream.write_all(request.as_bytes()).unwrap();
        let mut reply = String::new();
        stream.read_to_string(&mut reply).unwrap();
        reply
    }

    let protocol = exchange(
        addr,
        "GET /api/protocol HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    );
    assert!(protocol.contains("\"schema\":1"), "{protocol}");
    let denied = exchange(
        addr,
        "GET /api/state HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
    );
    assert!(denied.starts_with("HTTP/1.1 403"), "{denied}");
    let joined = exchange(
        addr,
        "GET /api/state HTTP/1.1\r\nHost: localhost\r\nCookie: dm_token=guest-token\r\nConnection: close\r\n\r\n",
    );
    assert!(joined.starts_with("HTTP/1.1 200"), "{joined}");
    assert!(
        joined.contains("Set-Cookie: dm_token=guest-token"),
        "{joined}"
    );
    assert!(joined.contains("\"seated\":false"), "{joined}");
    assert!(!joined.contains("the-bell-is-under-the-dock"), "{joined}");
    assert!(!joined.contains("host-token"), "{joined}");
    let mut cookies = cookie_jar(&joined);
    let seats = exchange(
        addr,
        &format!(
            "GET /api/seats HTTP/1.1\r\nHost: localhost\r\nCookie: {cookies}\r\nConnection: close\r\n\r\n"
        ),
    );
    assert!(seats.contains("\"id\":\"ada\""), "{seats}");
    cookies = cookie_jar(&seats);
    let claim_body = r#"{"seat":"ada"}"#;
    let claimed = exchange(
        addr,
        &format!(
            "POST /api/seats/claim HTTP/1.1\r\nHost: localhost\r\nCookie: {cookies}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{claim_body}",
            claim_body.len()
        ),
    );
    assert!(claimed.starts_with("HTTP/1.1 200"), "{claimed}");
    assert!(claimed.contains("\"seated\":true"), "{claimed}");
    assert!(claimed.contains("the lantern is lit"), "{claimed}");
    assert!(!claimed.contains("the bell is under the dock"), "{claimed}");
    assert!(
        !claimed.contains("Actor unavailable"),
        "a seated player can use the authored Mark action: {claimed}"
    );
    cookies = cookie_jar(&claimed);
    let play = r#"{"type":"kernel_action","action":"mark","command_id":"cmd-mark"}"#;
    let played = exchange(
        addr,
        &format!(
            "POST /api/act HTTP/1.1\r\nHost: localhost\r\nCookie: {cookies}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{play}",
            play.len()
        ),
    );
    assert!(played.starts_with("HTTP/1.1 200"), "{played}");
    cookies = cookie_jar(&played);
    let glance = r#"{"type":"glance"}"#;
    let refused = exchange(
        addr,
        &format!(
            "POST /api/act HTTP/1.1\r\nHost: localhost\r\nCookie: {cookies}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{glance}",
            glance.len()
        ),
    );
    assert!(refused.starts_with("HTTP/1.1 400"), "{refused}");
    assert!(
        refused.contains("Use an action from this ruleset"),
        "{refused}"
    );
    let library = exchange(
        addr,
        &format!(
            "GET /api/library HTTP/1.1\r\nHost: localhost\r\nCookie: {cookies}\r\nConnection: close\r\n\r\n"
        ),
    );
    assert!(library.starts_with("HTTP/1.1 403"), "{library}");
    assert!(
        library.contains("the table library is for the host"),
        "{library}"
    );
    let relay_body =
        r#"{"method":"GET","url":"https://example.com/secret","headers":[],"body":null}"#;
    let relay = exchange(
        addr,
        &format!(
            "POST /api/platform HTTP/1.1\r\nHost: localhost\r\nCookie: {cookies}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{relay_body}",
            relay_body.len()
        ),
    );
    assert!(relay.starts_with("HTTP/1.1 403"), "{relay}");
    assert!(
        relay.contains("only Enedi platform addresses are relayed"),
        "{relay}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

fn desk_call(
    addr: std::net::SocketAddr,
    cookies: &str,
    method: &str,
    path: &str,
    body: &str,
) -> (u16, Value, String) {
    use std::io::{Read, Write};
    let mut stream = std::net::TcpStream::connect(addr).unwrap();
    write!(
        stream,
        "{method} {path} HTTP/1.1\r\nHost: localhost\r\nCookie: {cookies}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    let mut reply = String::new();
    stream.read_to_string(&mut reply).unwrap();
    let status = reply.split(' ').nth(1).unwrap().parse().unwrap();
    let (_, json) = reply.split_once("\r\n\r\n").unwrap();
    let json = serde_json::from_str(json).unwrap_or_else(|err| panic!("{err}: {reply}"));
    (status, json, cookie_jar(&reply))
}

fn served_desk(
    name: &str,
) -> (
    std::path::PathBuf,
    std::sync::Arc<NativeHost>,
    std::net::SocketAddr,
) {
    let (dir, path) = temp_db(name);
    let host = std::sync::Arc::new(
        NativeHost::open(&path, "dock-campaign", procedure_campaign()).unwrap(),
    );
    host.request(json!({"op": "tokens", "host_token": "host-token", "guest_token": "guest-token"}))
        .unwrap();
    let listener =
        enedi_core::native_host::serve(std::sync::Arc::clone(&host), "127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let served = std::sync::Arc::clone(&host);
    std::thread::spawn(move || enedi_core::native_host::serve_forever(served, listener));
    (dir, host, addr)
}

#[test]
fn a_guest_cannot_take_a_seat_by_naming_it_in_a_cookie() {
    let (dir, _host, addr) = served_desk("enedi-host-seat-cookie");
    let (_, _, ada) = desk_call(addr, "dm_token=guest-token", "GET", "/api/state", "");
    let (status, seen, ada) =
        desk_call(addr, &ada, "POST", "/api/seats/claim", r#"{"seat":"ada"}"#);
    assert_eq!(status, 200, "{seen}");
    assert_eq!(seen["seat"], "ada");

    let forged_first = "dm_token=guest-token; dm_seat=ada";
    let (status, first, _) = desk_call(addr, forged_first, "GET", "/api/state", "");
    assert_eq!(
        status, 403,
        "a new guest cannot open on a held seat: {first}"
    );
    let (_, _, other) = desk_call(addr, "dm_token=guest-token", "GET", "/api/state", "");
    let forged = format!("{other}; dm_seat=ada");
    let (_, again, _) = desk_call(addr, &forged, "GET", "/api/state", "");
    assert_eq!(again["seated"], false, "{again}");
    assert!(!again.to_string().contains("the lantern is lit"), "{again}");
    let act = r#"{"type":"kernel_action","action":"mark","command_id":"cmd-forged"}"#;
    let (status, refused, _) = desk_call(addr, &forged, "POST", "/api/act", act);
    assert_eq!(status, 400, "{refused}");

    let (_, kept, _) = desk_call(addr, &ada, "GET", "/api/state", "");
    assert_eq!(kept["seat"], "ada", "the claimed seat still plays: {kept}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_saved_receipt_does_not_hold_the_receipts_before_it() {
    let (dir, host, addr) = served_desk("enedi-host-receipts");
    let (_, _, ada) = desk_call(addr, "dm_token=guest-token", "GET", "/api/state", "");
    let (_, _, ada) = desk_call(addr, &ada, "POST", "/api/seats/claim", r#"{"seat":"ada"}"#);
    let mut sizes = Vec::new();
    for turn in 0..6 {
        let act =
            format!(r#"{{"type":"kernel_action","action":"mark","command_id":"cmd-{turn}"}}"#);
        let (status, played, _) = desk_call(addr, &ada, "POST", "/api/act", &act);
        assert_eq!(status, 200, "{played}");
        sizes.push(host.snapshot()["receipts"].to_string().len());
    }
    let snapshot = host.snapshot();
    let receipts = snapshot["receipts"].as_object().unwrap();
    assert_eq!(receipts.len(), 6);
    assert!(receipts.values().all(|row| row.get("state").is_none()));
    assert!(
        sizes[5] < sizes[2] * 4,
        "six plays must not double the save each time: {sizes:?}"
    );
    let (status, retried, _) = desk_call(
        addr,
        &ada,
        "POST",
        "/api/act",
        r#"{"type":"kernel_action","action":"mark","command_id":"cmd-0"}"#,
    );
    assert_eq!(status, 200, "{retried}");
    assert_eq!(host.snapshot()["receipts"].as_object().unwrap().len(), 6);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_campaign_remembers_every_command_across_later_ones_and_a_restart() {
    let (dir, host, addr) = served_desk("enedi-host-history");
    let (_, _, ada) = desk_call(addr, "dm_token=guest-token", "GET", "/api/state", "");
    let (_, _, ada) = desk_call(addr, &ada, "POST", "/api/seats/claim", r#"{"seat":"ada"}"#);
    for turn in 0..3 {
        let act =
            format!(r#"{{"type":"kernel_action","action":"mark","command_id":"cmd-{turn}"}}"#);
        let (status, played, _) = desk_call(addr, &ada, "POST", "/api/act", &act);
        assert_eq!(status, 200, "{played}");
    }
    let history = |host: &NativeHost| {
        let log = host.snapshot()["campaigns"]["dock-campaign"]["session"]["command_log"].clone();
        let mut rows: Vec<(i64, String)> = log
            .as_object()
            .unwrap()
            .iter()
            .map(|(id, row)| (row["seq"].as_i64().unwrap(), id.clone()))
            .collect();
        rows.sort();
        rows
    };
    let kept = history(&host);
    let names: Vec<(i64, &str)> = kept.iter().map(|(at, id)| (*at, id.as_str())).collect();
    assert_eq!(names, [(1, "cmd-0"), (2, "cmd-1"), (3, "cmd-2")]);

    // Neither a receipt nor a player's desk carries the history again.
    let receipt = host.snapshot()["receipts"]["cmd-2"].to_string();
    assert!(!receipt.contains("cmd-0"), "{receipt}");
    let (_, seen, _) = desk_call(addr, &ada, "GET", "/api/state", "");
    assert!(!seen.to_string().contains("command_log"), "{seen}");

    let path = host.path.clone();
    let opened = NativeHost::open(&path, "dock-campaign", json!({})).unwrap();
    assert_eq!(history(&opened), kept);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_gm_secret_told_to_one_seat_reaches_that_seat_once() {
    let (dir, host, addr) = served_desk("enedi-host-gm-fact");
    let mut seats = Vec::new();
    for seat in ["ada", "bram"] {
        let (_, _, jar) = desk_call(addr, "dm_token=guest-token", "GET", "/api/state", "");
        let claim = format!(r#"{{"seat":"{seat}"}}"#);
        let (status, seen, jar) = desk_call(addr, &jar, "POST", "/api/seats/claim", &claim);
        assert_eq!(status, 200, "{seen}");
        seats.push(jar);
    }
    let (_, _, gm) = desk_call(addr, "dm_token=host-token", "GET", "/api/state", "");
    let note =
        r#"{"op":"add_fact","text":"the tide hides a chest","secret":true,"command_id":"note-1"}"#;
    for _ in 0..2 {
        let (status, noted, _) = desk_call(addr, &gm, "POST", "/api/gm/act", note);
        assert_eq!(status, 200, "{noted}");
    }
    let facts = |host: &NativeHost| {
        host.snapshot()["campaigns"]["dock-campaign"]["facts"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|row| row["text"] == "the tide hides a chest")
            .cloned()
            .collect::<Vec<_>>()
    };
    let saved = facts(&host);
    assert_eq!(saved.len(), 1, "a retry stores one fact: {saved:?}");
    let reveal =
        |to: &str| json!({"op": "reveal_fact", "fact": saved[0]["id"], "to": to}).to_string();
    let (status, refused, _) = desk_call(addr, &gm, "POST", "/api/gm/act", &reveal("nobody"));
    assert_eq!(status, 400, "{refused}");
    assert_eq!(facts(&host), saved, "a refused reveal changes nothing");
    let sees = |jar: &str| {
        let (_, state, _) = desk_call(addr, jar, "GET", "/api/state", "");
        state.to_string().contains("the tide hides a chest")
    };
    assert!(!sees(&seats[0]) && !sees(&seats[1]));
    let (status, told, _) = desk_call(addr, &gm, "POST", "/api/gm/act", &reveal("ada"));
    assert_eq!(status, 200, "{told}");
    assert!(sees(&seats[0]), "the seat that was told sees the fact");
    assert!(!sees(&seats[1]), "the other seat does not");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Send a request whose body is not text.
fn upload(addr: std::net::SocketAddr, cookies: &str, query: &str, body: &[u8]) -> String {
    use std::io::{Read, Write};
    let mut stream = std::net::TcpStream::connect(addr).unwrap();
    let head = format!(
        "POST /api/transcribe{query} HTTP/1.1\r\nHost: localhost\r\nCookie: {cookies}\r\nContent-Type: audio/wav\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
        body.len()
    );
    // A refused upload closes the socket before the whole body is sent.
    let _ = stream.write_all(head.as_bytes());
    let _ = stream.write_all(body);
    let mut reply = String::new();
    let _ = stream.read_to_string(&mut reply);
    reply
}

#[test]
fn a_recording_reaches_dictation_only_from_someone_at_the_table() {
    let (dir, host, addr) = served_desk("enedi-host-voice");
    let (_, _, ada) = desk_call(addr, "dm_token=guest-token", "GET", "/api/state", "");
    let (status, voice, _) = desk_call(addr, &ada, "GET", "/api/voice", "");
    assert_eq!(status, 200);
    assert_eq!(voice["backend"], "parakeet");
    let before = host.snapshot();

    let clip = vec![0xff_u8; 3_000_000];
    let known = upload(addr, &ada, "", &clip);
    assert!(known.starts_with("HTTP/1.1 400"), "{known}");
    assert!(known.contains("\"ok\":false"), "{known}");
    let stranger = upload(addr, "dm_token=wrong", "", &clip);
    assert!(!stranger.contains("\"ok\""), "{stranger}");
    // Words for speech that is still going on follow the same rule.
    let live = upload(addr, &ada, "?live=1", &clip);
    assert!(live.starts_with("HTTP/1.1 400"), "{live}");
    let stranger = upload(addr, "dm_token=wrong", "?live=1", &clip);
    assert!(!stranger.contains("\"ok\""), "{stranger}");
    let empty = upload(addr, &ada, "", b"");
    assert!(empty.contains("the recording was empty"), "{empty}");
    assert_eq!(
        host.snapshot()["campaigns"],
        before["campaigns"],
        "dictation changes no table"
    );
    assert_eq!(
        host.snapshot()["connections"],
        before["connections"],
        "dictation opens no connection"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

fn cookie_jar(reply: &str) -> String {
    reply
        .lines()
        .filter_map(|line| line.strip_prefix("Set-Cookie: "))
        .filter_map(|cookie| cookie.split(';').next())
        .filter(|pair| !pair.ends_with('='))
        .collect::<Vec<_>>()
        .join("; ")
}

/// A table where one action teaches a fact and another does nothing much.
fn teaching_campaign() -> Value {
    let mut campaign = procedure_campaign();
    let teach = json!({
        "id": "learn-tides", "actor": "self", "player_action": true, "inputs": [],
        "steps": [{"op": "emit", "event": "learn", "for": "scenario",
                   "payload": {"fact": "tide-table"}}],
    });
    for doc in ["/document", "/session/document"] {
        if let Some(rows) = campaign
            .pointer_mut(&format!("{doc}/procedures"))
            .and_then(Value::as_array_mut)
        {
            rows.push(teach.clone());
        }
    }
    campaign["facts"] = json!([
        {"id": "tide-table", "text": "The tide turns at nine.", "known_by": []}
    ]);
    campaign
}

#[test]
fn a_long_game_adds_the_same_amount_to_the_save_with_each_action() {
    let (dir, path) = temp_db("enedi-host-long-game");
    let host = NativeHost::open(&path, "dock-campaign", teaching_campaign()).unwrap();
    let ask = |seat: &str, procedure: &str, turn: usize| {
        let reply = host
            .request(json!({
                "op": "submit", "connection_id": seat,
                "command": {"type": "play", "schema": 1, "id": format!("{procedure}-{turn}"),
                            "procedure": procedure, "actor": seat, "inputs": {}},
            }))
            .unwrap();
        assert_eq!(reply["code"], "APPLIED", "{reply}");
    };
    for seat in ["ada", "bram"] {
        host.request(json!({"op": "join", "connection_id": seat, "seat": seat,
                            "claim_id": format!("claim-{seat}")}))
            .unwrap();
    }
    let sizes: Vec<usize> = (0..60)
        .map(|turn| {
            ask("ada", "learn-tides", turn);
            host.snapshot().to_string().len()
        })
        .collect();
    let (early, late) = (sizes[19] - sizes[9], sizes[59] - sizes[49]);
    assert!(late < early * 11 / 10, "each action costs more: {sizes:?}");

    // What the first seat learned is theirs. The next seat to act does not learn it.
    ask("bram", "mark", 0);
    let known = host.snapshot()["campaigns"]["dock-campaign"]["facts"][0]["known_by"].clone();
    assert_eq!(known, json!(["ada"]));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn reading_the_table_does_not_write_the_save() {
    let (dir, host, addr) = served_desk("enedi-host-read-only");
    let (_, _, ada) = desk_call(addr, "dm_token=guest-token", "GET", "/api/state", "");
    let (_, _, ada) = desk_call(addr, &ada, "POST", "/api/seats/claim", r#"{"seat":"ada"}"#);
    // This number moves when any other connection writes the file.
    let watch = enedi_core::store::Store::open(&host.path).unwrap();
    let writes = || {
        watch
            .connection()
            .query_row("PRAGMA data_version", [], |row| row.get::<_, i64>(0))
            .unwrap()
    };
    desk_call(addr, &ada, "GET", "/api/state", "");
    let before = writes();
    for _ in 0..3 {
        let (status, _, _) = desk_call(addr, &ada, "GET", "/api/state", "");
        assert_eq!(status, 200);
    }
    assert_eq!(writes(), before);
    let act = r#"{"type":"kernel_action","action":"mark","command_id":"cmd-write"}"#;
    desk_call(addr, &ada, "POST", "/api/act", act);
    assert_ne!(writes(), before, "an action is saved");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A game that reads Focus from the sheet, needs Depth from it, and pays for Push.
fn sheet_scenario(folder: &std::path::Path) -> std::path::PathBuf {
    let file = folder.join("dock.yaml");
    let resource = |id: &str, initial: i64, more: Value| {
        let mut row = json!({"id": id, "label": id, "min": 0, "max": 20, "initial": initial,
            "owner": "personal"});
        for (key, value) in more.as_object().unwrap() {
            row[key] = value.clone();
        }
        row
    };
    let action = |id: &str, cost: i64, reads: &str| {
        json!({"id": id, "label": id, "player_action": true, "inputs": [], "outputs": [],
            "cost": [{"resource": "focus", "amount": cost}],
            "steps": [{"op": "adjust", "resource": "store", "amount": {"ref": reads}}]})
    };
    let scenario = json!({
        "id": "dock", "title": "Dock", "starting_location": "quay",
        "locations": [{"id": "quay", "name": "The Quay", "description": "Wet boards.", "exits": ["loft"]},
                      {"id": "loft", "name": "The Loft", "description": "Dry boards."}],
        "party": [
            {"id": "ada", "name": "Ada", "fields": {"focus": 3, "depth": 5}},
            {"id": "bo", "name": "Bo", "fields": {"focus": 9}},
        ],
        "npcs": [
            {"id": "mira", "name": "Mira", "location": "quay"},
            {"id": "lurker", "name": "Lurker", "location": "quay", "hidden": true},
            {"id": "far", "name": "Far", "location": "loft"},
        ],
        "encounters": [{"id": "fight", "name": "The Fight", "location": "quay", "enemies": [
            {"id": "eel", "name": "Eel", "hp": 4, "ac": 10}]}],
        "procedures": {
            "version": 1, "revision": "1",
            "resources": [
                resource("focus", 1, json!({"sheet": {"field": "focus"}, "read": "linked", "other_write": true})),
                resource("depth", 0, json!({"sheet": {"field": "depth"}, "missing": "required"})),
                resource("store", 0, json!({"owner": "shared"})),
            ],
            "procedures": [
                action("push", 2, "resource.depth"),
                {"id": "aid", "label": "aid", "player_action": true, "inputs": [], "outputs": [],
                 "steps": [{"op": "adjust", "resource": "focus", "target": "other", "amount": 2}]},
                {"id": "hail", "label": "hail", "player_action": true, "target": "other_actor",
                 "inputs": [], "outputs": [],
                 "steps": [{"op": "adjust", "resource": "store", "amount": 1}]},
            ],
        },
    });
    std::fs::write(&file, scenario.to_string()).unwrap();
    file
}

#[test]
fn a_table_plays_the_numbers_on_each_characters_sheet() {
    let (dir, path) = temp_db("enedi-host-sheets");
    let campaign =
        enedi_core::scenario_seed::campaign_from_scenario(&sheet_scenario(&dir), "dock").unwrap();
    let host = std::sync::Arc::new(NativeHost::open(&path, "dock", campaign).unwrap());
    host.request(json!({"op": "tokens", "host_token": "host-token", "guest_token": "guest-token"}))
        .unwrap();
    let listener =
        enedi_core::native_host::serve(std::sync::Arc::clone(&host), "127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let table = std::sync::Arc::clone(&host);
    std::thread::spawn(move || enedi_core::native_host::serve_forever(host, listener));
    let sit = |seat: &str| {
        let (_, _, jar) = desk_call(addr, "dm_token=guest-token", "GET", "/api/state", "");
        let body = json!({"seat": seat}).to_string();
        desk_call(addr, &jar, "POST", "/api/seats/claim", &body).2
    };
    let (ada, bo) = (sit("ada"), sit("bo"));
    let act = |jar: &str, action: &str, id: &str, target: Option<&str>| {
        let mut body = json!({"type": "kernel_action", "action": action, "command_id": id});
        if let Some(target) = target {
            body["target"] = json!(target);
        }
        desk_call(addr, jar, "POST", "/api/act", &body.to_string())
    };
    let panel = |jar: &str| {
        let state = desk_call(addr, jar, "GET", "/api/state", "").1;
        let row = |list: &str, id: &str| {
            let rows = state["authored"][list].as_array().unwrap();
            rows.iter()
                .find(|row| row["id"] == id)
                .cloned()
                .unwrap_or(Value::Null)
        };
        (
            row("resources", "focus")["current"].clone(),
            row("actions", "push")["blocked"].clone(),
            row("actions", "aid"),
            row("resources", "store")["current"].clone(),
        )
    };
    let missing = "The sheet has no number for depth. Fill the sheet to use this.";
    // Focus starts at 3 and 9 on the sheets. The book's own number is 1.
    let (focus, blocked, aid, store) = panel(&ada);
    assert_eq!((focus, blocked, store), (json!(3), json!(""), json!(0)));
    assert_eq!(aid["blocked"], "");
    assert_eq!(
        aid["targets"],
        json!([{"id": "bo", "name": "Bo", "kind": "pc"}])
    );
    assert_eq!(panel(&bo).0, 9);
    assert_eq!(panel(&bo).1, missing);

    let (status, reply, _) = act(&ada, "push", "one", None);
    assert_eq!(status, 200, "{reply}");
    let (focus, blocked, _, store) = panel(&ada);
    assert_eq!(
        (focus, blocked, store),
        (json!(1), json!("Insufficient focus"), json!(5))
    );
    let (status, reply, _) = act(&bo, "push", "two", None);
    assert_eq!((status, &reply["error"]), (400, &json!(missing)), "{reply}");
    // One player can help another, and the page does not say who is there.
    let (status, reply, _) = act(&ada, "aid", "three", Some("bo"));
    assert_eq!(status, 200, "{reply}");
    assert_eq!((panel(&ada).0, panel(&bo).0), (json!(1), json!(11)));
    // The book keeps focus on the sheet, so the sheet has the same number.
    let kept = |place: usize| {
        let saved = table.snapshot()["campaigns"]["dock"]["scenario"].clone();
        saved["party"][place]["fields"]["focus"].clone()
    };
    assert_eq!((kept(0), kept(1)), (json!(1), json!(11)));
    let (status, _, _) = act(&ada, "aid", "four", Some("nobody"));
    assert_eq!(status, 400);

    // An action can be aimed at anyone in the scene who is not hidden or beaten.
    let hailed = || {
        let state = desk_call(addr, &ada, "GET", "/api/state", "").1;
        let rows = state["authored"]["actions"].as_array().unwrap().clone();
        let row = rows.into_iter().find(|row| row["id"] == "hail").unwrap();
        let ids = row["targets"].as_array().unwrap().iter();
        ids.map(|row| row["id"].as_str().unwrap().to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(hailed(), ["bo", "mira", "eel"]);
    let (status, reply, _) = act(&ada, "hail", "five", Some("mira"));
    assert_eq!(status, 200, "{reply}");
    assert_eq!(panel(&ada).3, 6);
    assert_eq!(act(&ada, "hail", "six", Some("lurker")).0, 400);
    let (_, _, gm) = desk_call(addr, "dm_token=host-token", "GET", "/api/state", "");
    let body = json!({"type": "defeat", "enemy": "eel", "command_id": "beaten"}).to_string();
    let (status, reply, _) = desk_call(addr, &gm, "POST", "/api/act", &body);
    assert_eq!(status, 200, "{reply}");
    assert_eq!(hailed(), ["bo", "mira"]);
    let _ = std::fs::remove_dir_all(&dir);
}
