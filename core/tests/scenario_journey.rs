//! Requirement 28: one scenario from a file on disk to a table and back.
//!
//! It is imported, edited, exported, brought in again, published, installed,
//! played, saved and opened again, by the code Studio and the host run.

mod support;

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use enedi_core::content;
use enedi_core::library::{
    current_pin, package_ruleset, package_scenario, pinned_content, saved_campaign, Library, Shelf,
    Source, Wanted,
};
use enedi_core::native_host::NativeHost;
use enedi_core::packages::{campaign_pin, listing_key, Dependency};
use enedi_core::scenario_file;
use enedi_core::scenario_seed::campaign_from_scenario;
use enedi_core::scene_graph::SceneGraph;
use serde_json::{json, Value};
use support::{Shop, BUYER, SELLER};

const HARBOUR: &str = "id: harbour
title: The Harbour
description: A quiet port.
ruleset: tide
starting_location: quay
author: R. Hale
designer: M. Osei
art: harbour.yaml|map.png
locations:
- id: quay
  name: The Quay
  description: Wet boards.
  ambience: gulls.ogg
  exits: [vault, lane]
  exit_locks:
    vault: {requires_fact: tide-table, hint: The vault floods at high tide.}
  features:
  - {id: crate, name: A crate, text: It holds rope., sounds: {open: gulls.ogg}}
- {id: lane, name: Tar Lane, exits: [quay]}
- {id: vault, name: The Vault, exits: [quay]}
npcs:
- id: mara
  name: Mara
  location: quay
  portrait: mara.png
  personality: MARA-PRIVATE
  reacts_to: tide-table
facts:
- {id: tide-table, text: The tide turns at nine., known_by: []}
- {id: smuggler, text: SECRET-SMUGGLER is Mara., kind: gm_secret}
objectives:
- {name: Open the vault, description: Find a way in.}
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
- {id: j-gang, text: ENTRY-GANG, unlock: {on: defeat, enemy: knife}}
party:
- {id: ada, name: Ada}
- {id: bram, name: Bram}
";

const FILES: &[(&str, &str)] = &[
    ("art/map.png", "a map"),
    ("audio/gulls.ogg", "gulls"),
    ("portraits/mara.png", "a face"),
];

fn put(path: &Path, bytes: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, bytes).unwrap();
}

/// The document every reader makes of a file, without the marks that say where
/// the file sits.
fn document(path: &Path) -> Value {
    let report: Value =
        serde_json::from_str(&content::import_scenario_file(path.to_str().unwrap())).unwrap();
    assert_eq!(report["ok"], true, "{report}");
    let mut document = report["document"].clone();
    document.as_object_mut().unwrap().remove("built_in");
    document
}

fn holds_files(scenarios: &Path, stem: &str) {
    for (name, bytes) in FILES {
        let (kind, file) = name.split_once('/').unwrap();
        let path = scenarios.join(format!("{stem}.{kind}")).join(file);
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            *bytes,
            "{}",
            path.display()
        );
    }
}

struct Table {
    host: NativeHost,
    id: String,
    count: usize,
}

impl Table {
    fn open(database: &str, id: &str, seed: Value) -> Self {
        let host = NativeHost::open(database, id, seed).unwrap();
        let table = Self {
            host,
            id: id.into(),
            count: 0,
        };
        let (gm, guest) = ("host", "guest");
        table.ask(json!({"op": "tokens", "host_token": gm, "guest_token": guest}));
        table.ask(json!({"op": "authenticate", "connection_id": "gm", "token": gm}));
        table.ask(json!({"op": "attach", "connection_id": "gm", "campaign_id": id}));
        for seat in ["ada", "bram"] {
            table.ask(json!({
                "op": "join", "connection_id": seat, "token": guest,
                "campaign_id": id, "seat": seat, "claim_id": format!("claim-{seat}"),
            }));
        }
        table
    }

    fn ask(&self, body: Value) -> Value {
        let reply = self.host.request(body).unwrap();
        assert_eq!(reply["ok"], true, "{}: {}", reply["code"], reply["message"]);
        // Whatever was asked, the live graph is in step with the campaign.
        let saved = self.host.snapshot();
        let campaign = &saved["campaigns"][&self.id];
        assert_eq!(*self.host.world().graph, SceneGraph::of(campaign));
        reply
    }

    fn does(&mut self, who: &str, mut command: Value) {
        self.count += 1;
        command["id"] = json!(format!("c{}", self.count));
        self.ask(json!({"op": "scenario", "connection_id": who, "command": command}));
    }

    fn view(&self, who: &str) -> Value {
        self.ask(json!({"op": "project", "connection_id": who}))["view"].clone()
    }
}

#[test]
fn requirement_28_a_scenario_keeps_itself_from_import_to_a_reopened_table() {
    let root = std::env::temp_dir().join(format!("enedi-req-28-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let seller = Shelf::at(&root.join("seller"));
    let from = root.join("desk/harbour.yaml");
    put(&from, HARBOUR);
    for (name, bytes) in FILES {
        put(&root.join("desk").join(format!("harbour.{name}")), bytes);
    }

    // Import, then an edit through the writer a page and the desktop share.
    let opened = scenario_file::import(&seller.scenarios, &json!({"path": from})).unwrap();
    assert_eq!(opened["missing"], json!([]), "{opened}");
    holds_files(&seller.scenarios, "harbour");
    let page = scenario_file::open(&seller.scenarios, "harbour.yaml").unwrap();
    let edited = page["text"]
        .as_str()
        .unwrap()
        .replace("Wet boards.", "Dry boards.");
    let draft = json!({"file": "harbour.yaml", "text": edited, "revision": page["revision"]});
    scenario_file::save(&seller.scenarios, &draft).unwrap();
    let stale = scenario_file::save(&seller.scenarios, &draft).unwrap_err();
    assert!(stale.contains("changed on disk"), "{stale}");
    let authored = document(&seller.scenarios.join("harbour.yaml"));
    assert_eq!(authored["locations"][0]["description"], "Dry boards.");
    assert_eq!(authored["author"], "R. Hale");

    // Export to both formats, and in again under the same id.
    let mut again = Shelf::at(&root.join("again"));
    for encoding in ["yaml", "json"] {
        again = Shelf::at(&root.join(format!("again-{encoding}")));
        let out = root.join("out");
        let path =
            scenario_file::export(&seller.scenarios, "harbour.yaml", encoding, &out).unwrap();
        let back = scenario_file::import(&again.scenarios, &json!({"path": path})).unwrap();
        assert_eq!(back["id"], "harbour");
        assert_eq!(document(&again.scenarios.join("harbour.yaml")), authored);
        holds_files(&again.scenarios, "harbour");
    }

    // Publish what came back, with the rules it needs.
    let rules = json!({"id": "tide", "name": "Tide", "procedures": {"procedures": [{
        "id": "ask", "label": "Ask the harbourmaster",
        "steps": [{"op": "emit", "event": "learn", "for": "scenario", "payload": {"fact": "tide-table"}}],
    }]}});
    put(&again.rulesets.join("tide.json"), &rules.to_string());
    let mut shop = Shop { state: json!({}) };
    let no_pictures = |_: &str, _: &str| -> Option<PathBuf> { None };
    let source = |id: &str, file: &str, ruleset: &str| Source {
        id: id.into(),
        title: id.into(),
        file: file.into(),
        ruleset: ruleset.into(),
        ..Source::default()
    };
    let book = package_ruleset(&source("tide", "tide.json", ""), &again, &no_pictures).unwrap();
    shop.publish("ruleset", "tide", &book.bytes);
    let needs = [Dependency {
        kind: "ruleset".into(),
        item_id: "tide".into(),
        listing_key: listing_key(SELLER, "ruleset", "tide"),
        version: 1,
        id: "tide".into(),
        title: "Tide".into(),
    }];
    let package = package_scenario(
        &source("harbour", "harbour.yaml", "tide"),
        &needs,
        &again,
        &no_pictures,
        &|_| false,
    )
    .unwrap();
    let listing = shop.publish("scenario", "harbour", &package.bytes);

    // Install it into another person's library.
    let mut library = Library {
        shelf: Shelf::at(&root.join("buyer")),
        installed: Vec::new(),
        listed: BTreeMap::new(),
        scenario_ids: BTreeSet::new(),
        ruleset_ids: BTreeSet::new(),
        built_in: BTreeSet::new(),
    };
    let wanted = Wanted {
        submission_id: listing,
        listing_key: listing_key(SELLER, "scenario", "harbour"),
        kind: "scenario".into(),
        item_id: "harbour".into(),
        title: "The Harbour".into(),
        least: 1,
        route: "/install",
    };
    let shop = std::cell::RefCell::new(shop);
    let row = library
        .add(&wanted, &|id, route| {
            shop.borrow_mut().fetch(BUYER, id, route)
        })
        .unwrap();
    let stem = row.file.trim_end_matches(".yaml");
    holds_files(&library.shelf.scenarios, stem);
    let mut installed = document(&library.shelf.scenarios.join(&row.file));
    for (key, held) in [("id", &row.local_id), ("ruleset", &row.local_id)] {
        // A buyer's library may rename a package. Everything inside keeps its name.
        assert!(installed[key].is_string(), "{key} of {held}");
        installed[key] = authored[key].clone();
    }
    assert_eq!(installed, authored);

    // Play it: a place, a feature, an item, a fact, a rule, a fight, a journal.
    let pin = current_pin(&row.file, &library.installed).unwrap();
    let database = root.join("table.sqlite");
    let database = database.to_str().unwrap();
    let seed = |row_id: &str| {
        let path = pinned_content(
            &library.shelf,
            &library.installed,
            &pin,
            &root.join("content"),
        )
        .unwrap()
        .unwrap_or_else(|| library.shelf.scenarios.join(&row.file));
        let mut seed = campaign_from_scenario(&path, row_id).unwrap();
        seed["package"] = json!(pin);
        seed
    };
    let mut table = Table::open(database, &row.local_id, seed(&row.local_id));
    table.does("ada", json!({"type": "examine", "feature": "crate"}));
    table.does("ada", json!({"type": "take", "item": "ledger"}));
    table.does("ada", json!({"type": "read", "item": "ledger"}));
    table.ask(json!({
        "op": "submit", "connection_id": "ada",
        "command": {"type": "play", "id": "ask-1", "procedure": "ask", "actor": "ada", "inputs": {}},
    }));
    table.does("ada", json!({"type": "move", "location": "vault"}));
    table.does("gm", json!({"type": "defeat", "enemy": "knife"}));
    let objective = json!({"type": "objective", "name": "Open the vault", "status": "complete"});
    table.does("gm", objective);

    let (ada, bram) = (table.view("ada"), table.view("bram"));
    for words in ["LEDGER-PAGE", "ENTRY-TIDE", "ENTRY-GANG", "The tide turns"] {
        assert!(ada.to_string().contains(words), "{words}: {ada}");
    }
    for private in ["LEDGER-PAGE", "ENTRY-TIDE", "MARA-PRIVATE", "SMUGGLER"] {
        assert!(!bram.to_string().contains(private), "{private}: {bram}");
    }
    let graph = table.host.world().graph;
    assert!(graph.reach("ada").contains("ledger"));
    assert!(!graph.reach("bram").contains("ledger"));
    // Those who stand in the harbour remember what is said there.
    let said = json!({"op": "transcript", "connection_id": "ada", "text": "Remember the tide."});
    table.ask(said);
    let memories = |table: &Table| {
        let saved = table.host.snapshot();
        saved["campaigns"][&table.id]["memories"].clone()
    };
    let remembered = memories(&table);
    assert!(
        remembered.to_string().contains("Remember the tide."),
        "{remembered}"
    );
    for who in ["ada", "bram", "gm"] {
        assert!(table.view(who).get("memories").is_none(), "{who}");
    }
    let played = table.view("gm");
    drop(table);

    // Open it again. The save is what is played, on the version it began with.
    let table = Table::open(database, &row.local_id, seed(&row.local_id));
    assert_eq!(table.view("ada"), ada);
    assert_eq!(table.view("bram"), bram);
    assert_eq!(table.view("gm"), played);
    assert_eq!(memories(&table), remembered);
    let saved = saved_campaign(database, &row.local_id).unwrap();
    assert_eq!(campaign_pin(&saved).unwrap().scenario.version, 1);
    assert_eq!(saved["current_location"], "vault");
    assert_eq!(saved["scenario"]["npcs"][0]["portrait"], "mara.png");
    std::fs::remove_dir_all(&root).unwrap();
}

/// One request to a running host, as the status and the JSON it answered.
fn ask_desk(
    port: u16,
    token: &str,
    method: &str,
    path: &str,
    body: Option<&Value>,
) -> (u16, Value) {
    use std::io::{Read, Write};
    let mut stream = std::net::TcpStream::connect(("127.0.0.1", port)).unwrap();
    let body = body.map(Value::to_string).unwrap_or_default();
    write!(
        stream,
        "{method} {path} HTTP/1.1\r\nHost: localhost\r\nCookie: dm_token={token}\r\n\
         Content-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
    .unwrap();
    let mut reply = String::new();
    stream.read_to_string(&mut reply).unwrap();
    let (head, body) = reply.split_once("\r\n\r\n").unwrap();
    let status = head.split(' ').nth(1).unwrap().parse().unwrap();
    (status, serde_json::from_str(body).unwrap_or(Value::Null))
}

#[test]
fn requirement_28_a_design_edit_saves_the_file_and_the_game_goes_on_with_it() {
    let root = std::env::temp_dir().join(format!("enedi-design-28-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let path = root.join("scenarios/harbour.yaml");
    let journal = root.join("scenarios/harbour_journal.yaml");
    let (main, entries) = HARBOUR.split_once("journal:\n").unwrap();
    let (entries, party) = entries.split_once("party:\n").unwrap();
    let procedures = "procedures:\n- id: ask\n  steps:\n  - {op: emit, event: learn, for: scenario, payload: {fact: tide-table}}\n";
    put(
        &path,
        &format!("{main}journal_file: harbour_journal.yaml\nparty:\n{party}{procedures}"),
    );
    put(&journal, &format!("journal:\n{entries}"));

    let database = root.join("table.sqlite");
    let database = database.to_str().unwrap();
    let seed = campaign_from_scenario(&path, "harbour").unwrap();
    let mut table = Table::open(database, "harbour", seed);
    table.host = table.host.with_scenario(path.to_str().unwrap(), false);
    table.does("ada", json!({"type": "examine", "feature": "crate"}));
    table.does("ada", json!({"type": "take", "item": "ledger"}));
    let host = std::sync::Arc::new(table.host);
    let listener = enedi_core::native_host::serve(host.clone(), "127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    std::thread::spawn({
        let host = host.clone();
        move || enedi_core::native_host::serve_forever(host, listener)
    });
    let files = || {
        let read = |path: &Path| std::fs::read_to_string(path).unwrap();
        (read(&path), read(&journal))
    };
    let campaign = || host.snapshot()["campaigns"]["harbour"].clone();
    let save = |body: Value| ask_desk(port, "host", "POST", "/api/scenario", Some(&body));

    for method in ["GET", "POST"] {
        let (status, body) = ask_desk(port, "guest", method, "/api/scenario", None);
        assert_eq!(status, 403, "{body}");
        assert!(!body.to_string().contains("SMUGGLER"), "{body}");
    }
    let (status, page) = ask_desk(port, "host", "GET", "/api/scenario", None);
    assert_eq!(status, 200, "{page}");
    assert_eq!(page["document"]["journal"].as_array().unwrap().len(), 3);
    let (before, playing) = (files(), campaign());

    // Each of these is refused, and neither the files nor the game move.
    let mut edit = page["document"].clone();
    edit["title"] = json!("The Drowned Harbour");
    edit["genre"] = json!("gothic");
    edit["locations"][0]["description"] = json!("The boards are under water.");
    edit["journal"][1]["text"] = json!("ENTRY-REWRITTEN");
    let mut broken = edit.clone();
    broken["locations"][0]["exits"] = json!(["nowhere"]);
    let mut nameless = edit.clone();
    nameless["genre"] = json!("cyberpunk");
    let mut taken = edit.clone();
    taken["items"] = json!([]);
    let mut other_rules = edit.clone();
    other_rules["ruleset"] = json!("fate");
    for (document, says) in [
        (&broken, "nowhere"),
        (&nameless, "genre"),
        (&taken, "ledger"),
        (&other_rules, "rule set"),
    ] {
        let (status, body) = save(json!({"document": document, "revision": page["revision"]}));
        assert_eq!(status, 400, "{says}: {body}");
        assert!(body["error"].as_str().unwrap().contains(says), "{body}");
    }
    let (status, stale) = save(json!({"document": edit, "revision": "stale"}));
    assert_eq!(status, 409, "{stale}");
    let dry = json!({"document": broken, "revision": page["revision"], "dry": true});
    let (status, checked) = save(dry);
    assert_eq!((status, &checked["ok"]), (200, &json!(false)), "{checked}");
    assert_eq!(files(), before);
    assert_eq!(campaign(), playing);

    // A good edit is in both files, and in the game that is being played.
    let (status, saved) = save(json!({"document": edit, "revision": page["revision"]}));
    assert_eq!(status, 200, "{saved}");
    let (main, words) = files();
    assert!(
        main.contains("Drowned") && main.contains("procedures:"),
        "{main}"
    );
    assert!(!main.contains("ENTRY-REWRITTEN") && words.contains("ENTRY-REWRITTEN"));
    let (_, again) = ask_desk(port, "host", "GET", "/api/scenario", None);
    assert_eq!(again["revision"], saved["revision"]);
    assert_eq!(again["document"], saved["document"]);
    let live = campaign();
    assert_eq!(live["title"], "The Drowned Harbour");
    assert_eq!(live["progress"], playing["progress"]);
    assert_eq!(live["document"], playing["document"]);
    let (_, state) = ask_desk(port, "host", "GET", "/api/state", None);
    assert!(state.to_string().contains("under water"), "{state}");

    // The table opens again on the edited scenario.
    let kept = campaign_from_scenario(&path, "harbour").unwrap();
    assert_eq!(kept["scenario_revision"], live["scenario_revision"]);
    assert_eq!(
        saved_campaign(database, "harbour").unwrap()["scenario"],
        live["scenario"]
    );

    // Someone deletes the file. The sheet says so in plain words, and play goes on.
    std::fs::remove_file(&path).unwrap();
    let (status, gone) = ask_desk(port, "host", "GET", "/api/scenario", None);
    assert_eq!(status, 400, "{gone}");
    let said = gone["error"].as_str().unwrap();
    assert!(said.contains("no longer in the library"), "{said}");
    let (status, state) = ask_desk(port, "host", "GET", "/api/state", None);
    assert_eq!(status, 200, "{state}");
    std::fs::remove_dir_all(&root).unwrap();
}
