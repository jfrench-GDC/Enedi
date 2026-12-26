use enedi_core::native_host::NativeHost;
use serde_json::json;

fn live_lantern_snapshot() -> serde_json::Value {
    json!({
        "id": "live-lantern",
        "entities": {
            "hall": {"id": "hall", "kind": "location", "name": "Hall"},
            "ada": {"id": "ada", "kind": "pc", "name": "Ada"},
            "bo": {"id": "bo", "kind": "pc", "name": "Bo"}
        },
        "runtime": {
            "document": {
                "zones": [
                    {"id": "hand", "initial": ["lantern_notes"], "owner": "personal", "visibility": "owner"},
                    {"id": "spent", "initial": [], "owner": "personal", "visibility": "owner"},
                    {"id": "opposition", "initial": ["tangled_mark"], "owner": "opposition", "visibility": "owner"}
                ],
                "cards": [
                    {"id": "lantern_notes", "label": "Lantern Notes"},
                    {"id": "tangled_mark", "label": "Tangled Mark"}
                ]
            }
        },
        "procedure_state": {
            "zones": {
                "opposition": ["tangled_mark"],
                "ada/hand": ["lantern_notes"],
                "ada/spent": [],
                "bo/hand": ["lantern_notes"],
                "bo/spent": []
            }
        }
    })
}

fn lantern_campaign() -> serde_json::Value {
    json!({
        "document": {
            "procedures": [{
                "id": "interpret",
                "steps": [{"op": "move", "card": "lantern_notes", "from": "hand", "to": "spent"}]
            }],
            "zones": [
                {"id": "hand", "initial": ["lantern_notes"], "owner": "personal", "visibility": "owner"},
                {"id": "spent", "initial": [], "owner": "personal", "visibility": "owner"},
                {"id": "opposition", "initial": ["tangled_mark"], "owner": "opposition", "visibility": "owner"}
            ],
            "cards": [
                {"id": "lantern_notes", "label": "Lantern Notes"},
                {"id": "tangled_mark", "label": "Tangled Mark"}
            ]
        },
        "seats": ["ada", "bo"],
        "turn_order": ["ada", "bo"],
        "session": {
            "seats": ["ada", "bo"],
            "zones": {
                "opposition": ["tangled_mark"],
                "ada/hand": ["lantern_notes"],
                "ada/spent": [],
                "bo/hand": ["lantern_notes"],
                "bo/spent": []
            }
        }
    })
}

fn temp_host() -> (std::path::PathBuf, NativeHost) {
    let dir = std::env::temp_dir().join(format!(
        "enedi-guest-join-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("table.sqlite");
    let host = NativeHost::open(
        path.to_str().unwrap(),
        "lantern-campaign",
        lantern_campaign(),
    )
    .unwrap();
    host.request(json!({"op": "tokens", "host_token": "host-token", "guest_token": "guest-token"}))
        .unwrap();
    (dir, host)
}

fn assert_public_guest_view(body: &serde_json::Value, label: &str) {
    assert!(
        body.get("view").is_some(),
        "{label} lost the public campaign view: {body}"
    );
    let zones = &body["view"]["session"]["zones"];
    assert!(
        zones.get("opposition").is_none(),
        "{label} leaked opposition: {body}"
    );
    assert_ne!(
        zones.get("hand"),
        Some(&json!(["lantern_notes"])),
        "{label} leaked Ada's hand: {body}"
    );
}

#[test]
fn a_lobby_guest_keeps_the_public_join_view_on_the_native_table() {
    let (dir, host) = temp_host();
    let ada = host
        .client_request(json!({
            "op": "join",
            "connection_id": "phone",
            "token": "guest-token",
            "seat": "ada",
            "claim_id": "claim-ada"
        }))
        .unwrap();
    assert_eq!(ada["code"], "CLAIMED", "{ada}");
    let ada_token = ada["connection_token"].as_str().unwrap();
    let ada_view = host
        .client_request(json!({
            "op": "view",
            "connection_id": "phone",
            "connection_token": ada_token
        }))
        .unwrap();
    assert_eq!(
        ada_view["view"]["session"]["zones"]["hand"],
        json!(["lantern_notes"]),
        "{ada_view}"
    );
    let guest = host
        .client_request(json!({
            "op": "join",
            "connection_id": "tablet",
            "token": "guest-token"
        }))
        .unwrap();
    assert_eq!(guest["code"], "JOINED", "{guest}");
    assert_public_guest_view(&guest, "lobby guest join");
    let guest_token = guest["connection_token"].as_str().unwrap();
    let guest_view = host
        .client_request(json!({
            "op": "view",
            "connection_id": "tablet",
            "connection_token": guest_token
        }))
        .unwrap();
    assert_eq!(guest_view["code"], "VISIBLE", "{guest_view}");
    assert_public_guest_view(&guest_view, "lobby guest view");
    let impostor = host
        .client_request(json!({
            "op": "join",
            "connection_id": "ada",
            "token": "guest-token"
        }))
        .unwrap();
    assert_eq!(impostor["code"], "JOINED", "{impostor}");
    assert_public_guest_view(&impostor, "impostor join");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_unclaimed_party_connection_id_keeps_the_public_join_view_on_the_native_table() {
    let (dir, host) = temp_host();
    let impostor = host
        .client_request(json!({
            "op": "join",
            "connection_id": "bo",
            "token": "guest-token"
        }))
        .unwrap();
    assert_eq!(impostor["code"], "JOINED", "{impostor}");
    assert_public_guest_view(&impostor, "unclaimed party connection");
    let token = impostor["connection_token"].as_str().unwrap();
    let played = host
        .client_request(json!({
            "op": "submit",
            "connection_id": "bo",
            "connection_token": token,
            "command": {"type": "play", "schema": 1, "id": "cmd-open-bo", "procedure": "interpret", "actor": "bo", "inputs": {}}
        }))
        .unwrap();
    assert_eq!(played["code"], "ACTOR_MISMATCH", "{played}");
    assert!(!played["applied"].as_bool().unwrap());
    let _ = std::fs::remove_dir_all(&dir);
}

fn assert_public_live_guest_view(body: &serde_json::Value, label: &str) {
    assert!(
        body.get("view").is_some(),
        "{label} lost the public campaign view: {body}"
    );
    let zones = &body["view"]["procedure_state"]["zones"];
    assert!(
        zones.get("opposition").is_none(),
        "{label} leaked opposition: {body}"
    );
    assert_ne!(
        zones.get("hand"),
        Some(&json!(["lantern_notes"])),
        "{label} leaked a personal hand: {body}"
    );
}

#[test]
fn a_live_snapshot_guest_keeps_the_public_join_view_on_the_native_table() {
    let dir = std::env::temp_dir().join(format!(
        "enedi-live-guest-join-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("table.sqlite");
    let host = NativeHost::open(
        path.to_str().unwrap(),
        "live-lantern",
        live_lantern_snapshot(),
    )
    .unwrap();
    host.request(json!({"op": "tokens", "host_token": "host-token", "guest_token": "guest-token"}))
        .unwrap();
    let ada = host
        .client_request(json!({
            "op": "join",
            "connection_id": "phone",
            "token": "guest-token",
            "seat": "ada",
            "claim_id": "claim-ada"
        }))
        .unwrap();
    assert_eq!(ada["code"], "CLAIMED", "{ada}");
    let ada_token = ada["connection_token"].as_str().unwrap();
    let ada_view = host
        .client_request(json!({
            "op": "view",
            "connection_id": "phone",
            "connection_token": ada_token
        }))
        .unwrap();
    assert_eq!(
        ada_view["view"]["procedure_state"]["zones"]["hand"],
        json!(["lantern_notes"]),
        "{ada_view}"
    );
    let guest = host
        .client_request(json!({
            "op": "join",
            "connection_id": "tablet",
            "token": "guest-token"
        }))
        .unwrap();
    assert_eq!(guest["code"], "JOINED", "{guest}");
    assert_public_live_guest_view(&guest, "live lobby guest join");
    let opposition = host
        .client_request(json!({
            "op": "join",
            "connection_id": "opposition",
            "token": "guest-token"
        }))
        .unwrap();
    assert_eq!(opposition["code"], "JOINED", "{opposition}");
    assert_public_live_guest_view(&opposition, "live opposition join");
    let claimed = host
        .client_request(json!({
            "op": "claim",
            "connection_id": "tablet",
            "connection_token": guest["connection_token"],
            "seat": "opposition",
            "claim_id": "claim-opp"
        }))
        .unwrap();
    assert_eq!(claimed["code"], "SEAT_MISMATCH", "{claimed}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_campaign_with_no_party_list_refuses_player_submit_on_the_native_table() {
    let dir = std::env::temp_dir().join(format!(
        "enedi-bare-submit-{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("table.sqlite");
    let host = NativeHost::open(
        path.to_str().unwrap(),
        "bare-play",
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
                }],
                "zones": [
                    {"id": "hand", "initial": ["lantern_notes"], "owner": "personal", "visibility": "owner"},
                    {"id": "opposition", "initial": ["tangled_mark"], "owner": "opposition", "visibility": "owner"}
                ]
            },
            "procedure_state": {
                "zones": {
                    "opposition": ["tangled_mark"],
                    "ada/hand": ["lantern_notes"]
                }
            }
        }),
    )
    .unwrap();
    host.request(json!({"op": "tokens", "host_token": "host-token", "guest_token": "guest-token"}))
        .unwrap();
    let guest = host
        .client_request(json!({
            "op": "join",
            "connection_id": "tablet",
            "token": "guest-token"
        }))
        .unwrap();
    assert_eq!(guest["code"], "JOINED", "{guest}");
    assert!(guest.get("view").is_some(), "{guest}");
    let zones = &guest["view"]["procedure_state"]["zones"];
    assert!(zones.get("opposition").is_none(), "{guest}");
    assert!(zones.get("ada/hand").is_none(), "{guest}");
    let played = host
        .client_request(json!({
            "op": "submit",
            "connection_id": "tablet",
            "connection_token": guest["connection_token"],
            "command": {"type": "play", "schema": 1, "id": "cmd-bare-guest", "procedure": "mark", "actor": "tablet", "inputs": {}}
        }))
        .unwrap();
    assert_eq!(played["code"], "ACTOR_MISMATCH", "{played}");
    assert!(!played["applied"].as_bool().unwrap());
    let opposition = host
        .client_request(json!({
            "op": "join",
            "connection_id": "opposition",
            "token": "guest-token"
        }))
        .unwrap();
    assert_eq!(opposition["code"], "JOINED", "{opposition}");
    let opposition_play = host
        .client_request(json!({
            "op": "submit",
            "connection_id": "opposition",
            "connection_token": opposition["connection_token"],
            "command": {"type": "play", "schema": 1, "id": "cmd-bare-opp", "procedure": "mark", "actor": "opposition", "inputs": {}}
        }))
        .unwrap();
    assert_eq!(
        opposition_play["code"], "ACTOR_MISMATCH",
        "{opposition_play}"
    );
    assert!(!opposition_play["applied"].as_bool().unwrap());
    let _ = std::fs::remove_dir_all(&dir);
}
