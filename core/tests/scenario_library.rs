//! Requirement 28: one scenario goes in, is written, comes out, goes in again,
//! and is played, all through the routes and readers a host uses.

use enedi_core::native_host::{serve, serve_forever, NativeHost};
use enedi_core::scenario_file;
use enedi_core::scenario_play::{self, Authority};
use enedi_core::scenario_seed::campaign_from_scenario;
use enedi_core::scene_graph::SceneGraph;
use serde_json::{json, Value};
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::sync::Arc;

const QUAY: &str = r#"
id: quay
title: The Quay
ruleset: harbour-rules
designer: Mira Holt
author: R. Hale
starting_location: quay
art: quay.yaml|cover.png
journal_file: quay_journal.yaml
locations:
- id: quay
  name: The Quay
  exits: [vault]
  exit_locks:
    vault: {requires_fact: tide-table, hint: The vault floods at high tide.}
  features:
  - {id: crate, name: A crate, text: It holds rope.}
- {id: vault, name: The Vault, exits: [quay]}
npcs:
- {id: mara, name: Mara, location: quay, personality: Dry}
facts:
- {id: tide-table, text: The tide turns at nine., known_by: []}
objectives:
- {name: Open the vault, description: Find a way in.}
items:
- {id: ledger, name: A ledger, at: quay, feature: crate, text: LEDGER-PAGE}
encounters:
- id: gang
  name: The gang
  location: vault
  enemies: [{id: knife, name: Knife, hp: 3}]
party:
- {id: ada, name: Ada}
"#;
const JOURNAL: &str =
    "journal:\n- {id: landfall, title: Landfall, text: You came by night., unlock: {on: start}}\n";

fn ask(addr: SocketAddr, token: &str, method: &str, path: &str, body: &Value) -> (u16, Value) {
    let body = body.to_string();
    let mut stream = TcpStream::connect(addr).unwrap();
    write!(
        stream,
        "{method} {path} HTTP/1.1\r\nHost: {addr}\r\nCookie: dm_token={token}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    let mut reply = String::new();
    stream.read_to_string(&mut reply).unwrap();
    let status = reply[9..12].parse().unwrap();
    let body = reply.split_once("\r\n\r\n").unwrap().1;
    (status, serde_json::from_str(body).unwrap_or(Value::Null))
}

#[test]
fn requirement_28_a_scenario_goes_in_and_out_and_plays_the_same() {
    let dir = std::env::temp_dir().join(format!("enedi-library-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let (outside, content) = (dir.join("outside"), dir.join("content"));
    std::fs::create_dir_all(outside.join("quay.art")).unwrap();
    std::fs::create_dir_all(content.join("scenarios")).unwrap();
    std::fs::write(outside.join("quay.yaml"), QUAY).unwrap();
    std::fs::write(outside.join("quay_journal.yaml"), JOURNAL).unwrap();
    std::fs::write(outside.join("quay.art/cover.png"), "cover").unwrap();
    std::env::set_var("DM_CONTENT", &content);
    let library = content.join("scenarios");

    let seat = campaign_from_scenario(&outside.join("quay.yaml"), "desk").unwrap();
    let store = dir.join("desk.sqlite");
    let host = Arc::new(
        NativeHost::open(store.to_str().unwrap(), "desk", seat)
            .unwrap()
            .with_scenario(library.join("quay.yaml").to_str().unwrap(), false),
    );
    host.request(json!({"op": "tokens", "host_token": "host-token", "guest_token": "guest-token"}))
        .unwrap();
    let listener = serve(Arc::clone(&host), "127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    std::thread::spawn(move || serve_forever(host, listener));

    // Only the host may touch the library, and a refused file leaves it empty.
    let path = json!({"path": outside.join("quay.yaml")});
    let import = "/api/studio/scenario-import";
    assert_eq!(ask(addr, "guest-token", "POST", import, &path).0, 403);
    std::fs::write(
        outside.join("odd.yaml"),
        QUAY.replace("ruleset:", "rulset:"),
    )
    .unwrap();
    let (status, refused) = ask(
        addr,
        "host-token",
        "POST",
        import,
        &json!({"path": outside.join("odd.yaml")}),
    );
    assert_eq!(status, 400);
    assert!(
        refused["error"].as_str().unwrap().contains("/rulset"),
        "{refused}"
    );
    assert_eq!(std::fs::read_dir(&library).unwrap().count(), 0);

    let (status, made) = ask(addr, "host-token", "POST", import, &path);
    assert_eq!(status, 200, "{made}");
    assert_eq!(
        (&made["id"], &made["missing"]),
        (&json!("quay"), &json!([]))
    );

    // Author it, and refuse a second page that still holds the first text.
    let save = "/api/studio/scenario";
    let text = made["text"].as_str().unwrap();
    let edit = |title: &str| {
        json!({
            "file": "quay.yaml", "revision": made["revision"],
            "text": text.replace("The Quay", title),
        })
    };
    let (status, saved) = ask(addr, "host-token", "POST", save, &edit("The Long Quay"));
    assert_eq!(status, 200, "{saved}");
    let (status, stale) = ask(addr, "host-token", "POST", save, &edit("Lost"));
    assert_eq!(
        (status, &stale["error"]),
        (400, &json!(scenario_file::CHANGED))
    );
    let mut blind = edit("Lost");
    blind.as_object_mut().unwrap().remove("revision");
    let (status, taken) = ask(addr, "host-token", "POST", save, &blind);
    assert_eq!(
        (status, &taken["error"]),
        (400, &json!(scenario_file::TAKEN))
    );
    let (_, open) = ask(
        addr,
        "host-token",
        "GET",
        "/api/studio/scenario?file=quay.yaml",
        &json!({}),
    );
    assert_eq!(open["revision"], saved["revision"]);
    assert!(open["journal_text"].as_str().unwrap().contains("by night"));

    // The table plays this file, so it stays. Another one may go.
    let remove = "/api/studio/scenario-remove";
    let named = json!({"file": "quay.yaml", "revision": saved["revision"]});
    let (status, kept) = ask(addr, "host-token", "POST", remove, &named);
    assert_eq!(status, 400, "{kept}");
    assert!(kept["error"].as_str().unwrap().contains("is playing"));
    assert!(library.join("quay.yaml").is_file());
    let (_, spare) = ask(
        addr,
        "host-token",
        "POST",
        save,
        &json!({"file": "spare.yaml", "text": text.replace("id: quay\ntitle", "id: spare\ntitle")}),
    );
    let named = json!({"file": "spare.yaml", "revision": spare["revision"]});
    let (status, gone) = ask(addr, "host-token", "POST", remove, &named);
    assert_eq!(status, 200, "{gone}");
    assert!(!library.join("spare.yaml").exists());

    // Out as JSON, into another library, and onto a table.
    let away = scenario_file::export(&library, "quay.yaml", "json", &dir.join("out")).unwrap();
    let other = dir.join("other");
    let back = scenario_file::import(&other, &json!({"path": away})).unwrap();
    assert_eq!(back["file"], "quay.yaml");
    assert_eq!(
        std::fs::read(other.join("quay.art/cover.png")).unwrap(),
        b"cover"
    );
    let here = campaign_from_scenario(&library.join("quay.yaml"), "table").unwrap();
    let there = campaign_from_scenario(&other.join("quay.yaml"), "table").unwrap();
    assert_eq!(here["title"], "The Long Quay");
    let played = |campaign: Value| -> Value {
        let play = |campaign: &Value, command: Value| {
            scenario_play::apply(campaign, &command, Authority::Seat("ada")).unwrap()
        };
        let campaign = play(&campaign, json!({"op": "examine", "feature": "crate"}));
        let campaign = play(&campaign, json!({"op": "take", "item": "ledger"}));
        let campaign = play(&campaign, json!({"op": "talk", "npc": "mara"}));
        SceneGraph::of(&campaign).view(&campaign, "ada")
    };
    let seen = played(here);
    assert!(seen.to_string().contains("You came by night"), "{seen}");
    assert_eq!(seen, played(there));
    std::fs::remove_dir_all(&dir).unwrap();
}
