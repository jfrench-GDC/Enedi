//! The table host serves Studio's browser build, and keeps the host's own files.

use std::io::Read as _;

use flate2::read::GzDecoder;
use serde_json::json;

use crate::program::{Desk, Table, GUEST, HOST, WRITTEN};
use crate::table::*;

const QUAY: &str = "id: quay\ntitle: Quay\nruleset: ember-lite\nstarting_location: quay\nlocations:\n- {id: quay, name: Quay, exits: []}\n";
const OVERLAY: &str = r#"{"id": "tide", "name": "Tide"}"#;
const PNG: &[u8] = b"\x89PNG\r\n\x1a\nrest";

fn table() -> crate::program::Table {
    let table = Table::written(WRITTEN, &[]);
    let web = table.folder.path().join("web");
    std::fs::create_dir_all(web.join("snippets/x/src")).expect("a folder");
    let app = "export default async function init() {}";
    std::fs::write(web.join("app.js"), app).expect("a page");
    std::fs::write(web.join("Inter-Regular.ttf"), b"font").expect("a page");
    std::fs::write(web.join("snippets/x/src/glue.js"), "export {}").expect("a page");
    table
}

fn status(desk: &Desk, path: &str) -> u16 {
    desk.raw("GET", path, &[], b"").status
}

fn kind(reply: &crate::program::Reply) -> &str {
    reply.header("content-type").split(';').next().unwrap_or("")
}

#[test]
fn every_page_is_studio_and_needs_the_token() {
    let table = table();
    for path in ["/", "/play", "/join", "/gm"] {
        assert_eq!(status(&table.browser("wrong"), path), 403, "{path}");
        let reply = table.browser(HOST).raw("GET", path, &[], b"");
        assert_eq!((reply.status, kind(&reply)), (200, "text/html"), "{path}");
        assert_eq!(reply.text(), "<title>desk</title>");
    }
}

#[test]
fn code_and_fonts_load_without_a_token() {
    let table = table();
    let reader = table.browser("wrong");
    for (path, said) in [
        ("/app.js", "text/javascript"),
        ("/app_bg.wasm", "application/wasm"),
        ("/Inter-Regular.ttf", "font/ttf"),
        ("/snippets/x/src/glue.js", "text/javascript"),
    ] {
        let reply = reader.raw("GET", path, &[], b"");
        assert_eq!((reply.status, kind(&reply)), (200, said), "{path}");
        assert!(!reply.bytes.is_empty(), "{path}");
    }
    for path in [
        "/snippets/../../index.html",
        "/snippets/..%2F..%2Findex.html",
        "/snippets/missing.js",
    ] {
        let reply = reader.raw("GET", path, &[], b"");
        assert!(!reply.text().contains("<title>desk</title>"), "{path}");
    }
}

#[test]
fn the_code_is_sent_small_and_only_once() {
    let table = table();
    let reader = table.browser("wrong");
    let reply = reader.raw("GET", "/app_bg.wasm", &[("Accept-Encoding", "gzip")], b"");
    assert_eq!(reply.header("content-encoding"), "gzip");
    let mut code = vec![];
    GzDecoder::new(&reply.bytes[..])
        .read_to_end(&mut code)
        .expect("the code");
    assert_eq!(code, b"\0asm");
    assert_eq!(reply.header("cache-control"), "no-cache");
    let known = [("If-None-Match", reply.header("etag"))];
    let again = reader.raw("GET", "/app_bg.wasm", &known, b"");
    assert_eq!((again.status, again.bytes.len()), (304, 0));
}

#[test]
fn studio_reads_the_scenarios_and_pictures_beside_the_table() {
    let table = table();
    let art = table.shelf().join("scenarios/room.art");
    std::fs::create_dir(&art).expect("a folder");
    std::fs::write(art.join("door.png"), PNG).expect("a picture");
    assert_eq!(
        status(&table.browser("wrong"), "/api/studio/scenarios"),
        403
    );
    let gm = table.gm();
    let files = gm.get("/api/studio/scenarios").1["files"].clone();
    let room = files
        .rows()
        .iter()
        .find(|row| row["file"] == "room.yaml")
        .expect("the room");
    assert!(room["text"].s().contains("title: Three seats"));
    assert_eq!(
        gm.get("/api/studio/scenario?file=room.yaml").1["file"],
        "room.yaml"
    );
    assert_eq!(
        status(&gm, "/api/studio/scenario?file=../web/index.html"),
        400
    );
    assert!(gm.get("/api/studio/assets").1["files"].has("room.art/door.png"));
    let door = "/api/studio/asset?path=room.art/door.png";
    let reply = gm.raw("GET", door, &[], b"");
    assert_eq!(
        (reply.status, kind(&reply), &reply.bytes[..]),
        (200, "image/png", PNG)
    );
    let part = gm.raw("GET", door, &[("Range", "bytes=1-3")], b"");
    assert_eq!((part.status, &part.bytes[..]), (206, &b"PNG"[..]));
    for bad in [
        "room.art/../room.yaml",
        "room.yaml",
        "../web/index.html",
        "",
    ] {
        assert_eq!(
            status(&gm, &format!("/api/studio/asset?path={bad}")),
            404,
            "{bad}"
        );
    }
}

#[test]
fn only_the_gm_page_changes_the_hosts_files() {
    let table = table();
    let (gm, scenarios) = (table.gm(), table.shelf().join("scenarios"));
    let shelved = || {
        let files = std::fs::read_dir(&scenarios).expect("the shelf");
        set(files.map(|file| {
            file.expect("a file")
                .file_name()
                .to_string_lossy()
                .into_owned()
        }))
    };
    let (told, quay) = gm.post(
        "/api/studio/scenario",
        json!({"file": "quay.yaml", "text": QUAY}),
    );
    assert_eq!(told, 200, "{quay}");
    let kept = shelved();
    for other in [table.player(), table.seat("alpha")] {
        for route in [
            "scenario",
            "scenario-remove",
            "scenario-copy",
            "scenario-import",
            "rules",
            "rules-reset",
            "asset-copy",
            "asset-remove",
        ] {
            let body = json!({
                "id": "tide", "text": OVERLAY, "file": "quay.yaml", "revision": quay["revision"],
            });
            assert_eq!(
                other.post(&format!("/api/studio/{route}"), body).0,
                403,
                "{route}"
            );
        }
        let pier = "/api/studio/asset?path=quay.art/pier.png";
        assert_eq!(other.raw("POST", pier, &[], PNG).status, 403);
    }
    assert_eq!(shelved(), kept);

    // A page that never read a file, or read an older one, cannot replace it.
    let edit = json!({
        "file": "quay.yaml", "text": QUAY.replace("Quay", "Pier"), "revision": quay["revision"],
    });
    assert_eq!(gm.post("/api/studio/scenario", edit.clone()).0, 200);
    let odd = json!({"file": "odd.yaml", "text": "id: odd\nwether: fog\n"});
    for stale in [edit, json!({"file": "quay.yaml", "text": QUAY}), odd] {
        assert_eq!(gm.post("/api/studio/scenario", stale).0, 400);
    }
    let text = std::fs::read_to_string(scenarios.join("quay.yaml")).expect("the scenario");
    assert!(text.contains("title: Pier"));
    assert!(!scenarios.join("odd.yaml").exists());
    let copy = json!({"file": "quay.yaml", "id": "pier"});
    assert_eq!(gm.post("/api/studio/scenario-copy", copy).1["id"], "pier");

    let (told, saved) = gm.post("/api/studio/rules", json!({"id": "tide", "text": OVERLAY}));
    assert_eq!(told, 200, "{saved}");
    let overlays = gm.get("/api/studio/rules").1["overlays"].clone();
    assert_eq!(overlays, json!({"tide": OVERLAY}));
    assert_eq!(
        gm.post("/api/studio/rules", json!({"id": "tide", "text": "{}"}))
            .0,
        400
    );
    let reset = json!({"id": "tide", "revision": saved["revision"]});
    assert_eq!(gm.post("/api/studio/rules-reset", reset).0, 200);

    let put = |path: &str| {
        gm.raw("POST", &format!("/api/studio/asset?path={path}"), &[], PNG)
            .status
    };
    assert_eq!((put("quay.art/pier.png"), put("../pier.png")), (200, 400));
    let copy = json!({"from": "quay.art/pier.png", "to": "quay.icons/pier.png"});
    assert_eq!(gm.post("/api/studio/asset-copy", copy).0, 200);
    let gone = json!({"path": "quay.art/pier.png"});
    assert_eq!(gm.post("/api/studio/asset-remove", gone).0, 200);
    let left = gm.get("/api/studio/assets").1["files"].clone();
    let left = if left.is_object() { keys(&left) } else { left };
    assert_eq!(left, json!(["quay.icons/pier.png"]));
    let now = gm.get("/api/studio/scenario?file=quay.yaml").1["revision"].clone();
    let gone = json!({"file": "quay.yaml", "revision": now});
    assert_eq!(gm.post("/api/studio/scenario-remove", gone).0, 200);
    assert!(!scenarios.join("quay.yaml").exists());
}

#[test]
fn the_relay_carries_only_calls_to_enedis_own_services() {
    let table = table();
    for desk in [table.player(), table.gm()] {
        for url in [
            "https://example.com/",
            "file:///etc/passwd",
            "http://127.0.0.1/",
            "",
        ] {
            let told = desk
                .post("/api/platform", json!({"method": "GET", "url": url}))
                .0;
            assert!([400, 403].contains(&told), "{url}: {told}");
        }
    }
    let stranger = table.browser("wrong");
    assert_eq!(
        stranger.raw("POST", "/api/platform", &[], b"{}").status,
        403
    );
}

#[test]
fn the_live_stream_needs_the_token_and_never_tells_it() {
    let table = table();
    assert_eq!(status(&table.browser("wrong"), "/api/stream"), 403);
    let reply = table.seat("alpha").raw("GET", "/api/stream", &[], b"");
    assert_eq!(
        (reply.status, reply.header("content-type")),
        (200, "text/event-stream")
    );
    assert!(reply.text().contains("state_revision"));
    for token in [HOST, GUEST] {
        assert!(!reply.text().contains(token));
    }
}
