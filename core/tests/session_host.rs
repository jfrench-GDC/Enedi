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
