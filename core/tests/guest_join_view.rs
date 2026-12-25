use enedi_core::native_host::NativeHost;
use serde_json::json;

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
