//! The module that the deployed functions load, run here as they run it.
//!
//! `build-wasm.sh` makes it. Every request goes to the module and to the same Rust
//! outside it, and the two must agree.

use std::io::{Cursor, Write};

use enedi_core::library::sha256_hex;
use enedi_core::platform::b64_encode;
use enedi_platform::bridge::call_json;
use image::{ImageBuffer, Rgba};
use serde_json::{json, Value};
use wasmi::{Caller, Engine, Extern, Func, Instance, Linker, Memory, Module, Store, Val};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

const MB: usize = 1024 * 1024;

struct Rules {
    store: Store<()>,
    instance: Instance,
    memory: Memory,
}

impl Rules {
    fn load() -> Rules {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("target/wasm32-unknown-unknown/release/enedi_platform.wasm");
        let bytes = std::fs::read(&path).unwrap_or_else(|_| {
            panic!(
                "{} is missing. Run platform/services/build-wasm.sh first.",
                path.display()
            )
        });
        let engine = Engine::default();
        let module = Module::new(&engine, &bytes).expect("a module");
        let mut store = Store::new(&engine, ());
        let mut linker = Linker::new(&engine);
        // The two adapters give the module a clock, and nothing else that does anything.
        for import in module.imports() {
            let kind = import.ty().func().expect("only functions are asked for");
            let clock = import.name() == "enedi_now_ms";
            assert!(
                clock || import.module().starts_with("__wbindgen"),
                "the functions do not give the module {}",
                import.name()
            );
            let answer = Func::new(
                &mut store,
                kind.clone(),
                move |_: Caller<()>, _: &[Val], out: &mut [Val]| {
                    if clock {
                        out[0] = Val::I64(now_ms());
                    }
                    Ok(())
                },
            );
            linker
                .define(import.module(), import.name(), answer)
                .expect("one answer for each");
        }
        let instance = linker
            .instantiate_and_start(&mut store, &module)
            .expect("the module starts");
        let memory = instance
            .get_export(&store, "memory")
            .and_then(Extern::into_memory)
            .expect("its memory");
        Rules {
            store,
            instance,
            memory,
        }
    }

    fn run(&mut self, name: &str, given: &[i32]) -> i32 {
        let given: Vec<Val> = given.iter().map(|n| Val::I32(*n)).collect();
        let call = self
            .instance
            .get_func(&self.store, name)
            .unwrap_or_else(|| panic!("the module has no {name}"));
        let mut out = vec![Val::I32(0); call.ty(&self.store).results().len()];
        call.call(&mut self.store, &given, &mut out)
            .unwrap_or_else(|why| panic!("{name} stopped: {why}"));
        out.first().and_then(Val::i32).unwrap_or(0)
    }

    fn place(&mut self, bytes: &[u8]) -> i32 {
        let at = self.run("enedi_alloc", &[bytes.len() as i32]);
        self.memory
            .write(&mut self.store, at as u32 as usize, bytes)
            .expect("room for it");
        at
    }

    /// One request, with the package beside it as the functions hand it over.
    fn call(&mut self, op: &str, input: &Value, package: Option<&[u8]>) -> Value {
        let request = json!({"op": op, "input": input}).to_string();
        let at = self.place(request.as_bytes());
        let (size, beside) = match package {
            Some(bytes) => (bytes.len() as i32, self.place(bytes)),
            None => (0, 0),
        };
        let length = self.run("enedi_call", &[at, request.len() as i32, beside, size]);
        let from = self.run("enedi_result_ptr", &[]);
        let mut said = vec![0; length as u32 as usize];
        self.memory
            .read(&self.store, from as u32 as usize, &mut said)
            .expect("the answer");
        self.run("enedi_dealloc", &[at, request.len() as i32]);
        if package.is_some() {
            self.run("enedi_dealloc", &[beside, size]);
        }
        serde_json::from_slice(&said).expect("an answer in JSON")
    }

    /// The whole answer, which must be the one that the same Rust gives outside.
    fn asks(&mut self, op: &str, input: Value, package: Option<&[u8]>) -> Value {
        let inside = self.call(op, &input, package);
        let outside = call_json(&json!({"op": op, "input": input}).to_string(), package);
        let outside: Value = serde_json::from_str(&outside).expect("an answer in JSON");
        assert_eq!(inside, outside, "{op}");
        inside
    }

    fn value(&mut self, op: &str, input: Value, package: Option<&[u8]>) -> Value {
        let said = self.asks(op, input, package);
        assert_eq!(said["ok"], true, "{op}: {said}");
        said["value"].clone()
    }

    /// The refusal of this request, after its status or its kind is checked.
    fn refusal(&mut self, op: &str, input: Value, status: Option<u16>) -> String {
        let said = self.asks(op, input, None);
        assert_eq!(said["ok"], false, "{op}: {said}");
        if let Some(status) = status {
            assert_eq!(said["status"], status, "{op}: {said}");
        }
        let words = [&said["error"], &said["rejected"]];
        let words = words.iter().find_map(|words| words.as_str());
        words.expect("a reason").to_string()
    }
}

fn now_ms() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .expect("a clock")
        .as_millis() as i64
}

fn declared() -> Value {
    json!({"owns_rights": true, "ai_use": "none", "credits_sources": true, "accepts_terms": true})
}

fn seller() -> Value {
    json!({
        "id": "seller", "name": "Ada", "email_verified": true,
        "created_at": "2026-01-01T00:00:00Z", "banned": false, "admin": false,
        "approved": 1, "rejected": 0, "reports": 0,
    })
}

fn cover() -> Vec<u8> {
    let picture = ImageBuffer::from_fn(64, 64, |x: u32, y: u32| {
        let v = (x * x * 5 + y * 8 + ((x * 7919 + y * 104729) % 13)) % 256;
        Rgba([v as u8, (255 - v) as u8, (v * 3 % 256) as u8, 255])
    });
    let mut bytes = Cursor::new(Vec::new());
    picture
        .write_to(&mut bytes, image::ImageFormat::Png)
        .expect("a picture");
    bytes.into_inner()
}

fn pack(manifest: Value, files: &[(&str, &[u8])]) -> Vec<u8> {
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let plain = SimpleFileOptions::default().compression_method(CompressionMethod::Stored);
    let manifest = manifest.to_string();
    let first = [("enedi.json", manifest.as_bytes())];
    for (name, bytes) in first.iter().chain(files) {
        zip.start_file(*name, plain).expect("a file");
        zip.write_all(bytes).expect("its bytes");
    }
    zip.finish().expect("a package").into_inner()
}

/// Bytes that nothing can make smaller.
fn noise(length: usize) -> Vec<u8> {
    let mut state = 0x9e37_79b9_7f4a_7c15u64;
    let mut bytes = Vec::with_capacity(length + 8);
    while bytes.len() < length {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        bytes.extend(state.to_le_bytes());
    }
    bytes.truncate(length);
    bytes
}

fn big_book(sound: &[u8]) -> Vec<u8> {
    pack(
        json!({"kind": "ruleset", "item_id": "big", "main": "big.json", "cover": "cover.png"}),
        &[
            ("big.json", br#"{"id":"big"}"#),
            ("cover.png", &cover()),
            ("theme.ogg", sound),
        ],
    )
}

fn submission(row: Value, package: &[u8], ai: Value) -> Value {
    let mut whole = json!({
        "id": "00000000-0000-4000-8000-000000000001", "owner_id": "seller",
        "summary": "", "credits": {}, "declarations": declared(),
        "package_sha256": sha256_hex(package), "package_bytes": package.len(), "status": "draft",
    });
    let fields = whole.as_object_mut().expect("a row");
    fields.extend(row.as_object().expect("its own fields").clone());
    json!({
        "row": whole, "catalog": [], "peers": [], "same_package": [],
        "seller": {"created_at": "2026-01-01T00:00:00Z", "approved": 1, "rejected": 0, "reports": 0},
        "now_ms": 1_796_860_800_000_i64, "ai": ai,
    })
}

fn book() -> Value {
    json!({"kind": "ruleset", "item_id": "big", "title": "Big"})
}

#[test]
fn the_functions_load_the_module_and_hold_no_rules_of_their_own() {
    for folder in ["shop", "socialsync"] {
        let read = |name: &str| {
            let path = format!(
                "{}/../functions/{folder}/{name}",
                env!("CARGO_MANIFEST_DIR")
            );
            std::fs::read_to_string(&path).unwrap_or_else(|why| panic!("{path}: {why}"))
        };
        let (entry, loader) = (read("index.mjs"), read("rust.mjs"));
        assert!(entry.contains("from './rust.mjs'"), "{folder}");
        assert!(entry.contains("loadRust("), "{folder}");
        assert!(
            loader.contains("enedi_platform.wasm is missing"),
            "{folder}"
        );
        for old in ["checks.mjs", "sources.mjs", "is_admin_user"] {
            assert!(
                !entry.contains(old) && !loader.contains(old),
                "{folder}: {old}"
            );
        }
    }
    let mut rules = Rules::load();
    assert_eq!(rules.value("ping", json!({}), None), json!({"pong": true}));
}

#[test]
fn the_shop_function_asks_the_module_what_to_refuse() {
    let mut rules = Rules::load();
    let words = rules.refusal(
        "shop.require_submission_id",
        json!({"id": "nope"}),
        Some(400),
    );
    assert_eq!(words, "Missing submission id.");
    let words = rules.refusal("shop.missing_upload", json!({}), None);
    assert!(words.contains("did not arrive"), "{words}");
    let plan = rules.value("shop.ai_review_plan", json!({"configured": false}), None);
    assert_eq!(plan["skip"], true);
    assert_eq!(
        plan["unavailable"]["error"],
        "No AI reviewer is configured."
    );

    let words = rules.refusal(
        "shop.route",
        json!({"method": "GET", "path": "/submit/start"}),
        Some(405),
    );
    assert_eq!(words, "POST only.");
    let words = rules.refusal(
        "shop.route",
        json!({"method": "POST", "path": "/nope"}),
        Some(404),
    );
    assert_eq!(words, "Not found.");

    let mut start = json!({
        "caller": seller(),
        "body": {
            "kind": "scenario", "item_id": "fog-chapel", "title": "Fog",
            "package": {"bytes": 12, "sha256": "ab".repeat(32)}, "declarations": declared(),
        },
    });
    start["body"]["declarations"]["owns_rights"] = json!(false);
    let words = rules.refusal("shop.decide_start", start.clone(), Some(422));
    assert!(words.contains("rights"), "{words}");
    start["body"]["declarations"]["owns_rights"] = json!(true);
    start["caller"]["email_verified"] = json!(false);
    let words = rules.refusal("shop.decide_start", start, Some(403));
    assert!(words.contains("Verify your email"), "{words}");

    let mut admin = seller();
    admin["admin"] = json!(true);
    let row = json!({
        "id": "00000000-0000-4000-8000-000000000001", "owner_id": "seller", "status": "pending",
        "kind": "scenario", "item_id": "fog-chapel", "title": "Fog",
    });
    let words = rules.refusal(
        "shop.decide_review",
        json!({"caller": admin, "body": {"action": "publish_now"}, "row": row}),
        Some(400),
    );
    assert_eq!(words, "Unknown review action.");

    let need = json!({
        "kind": "ruleset", "item_id": "harbour", "title": "Harbour", "version": 2,
        "listing_key": "ab".repeat(16),
    });
    let words = rules.refusal(
        "shop.needed_listings",
        json!({"manifest": {"format": 2, "dependencies": [need]}, "listings": []}),
        Some(409),
    );
    assert_eq!(
        words,
        "This needs Harbour version 2 or later, which is not in the Shop."
    );

    let mut buyer = seller();
    buyer["id"] = json!("buyer");
    let old = json!({
        "id": "x", "owner_id": "seller", "kind": "scenario", "item_id": "fog", "title": "Fog",
        "status": "superseded",
    });
    let mut ask = json!({"caller": buyer, "row": old, "owned": true});
    assert_eq!(
        rules.value("shop.decide_download", ask.clone(), None)["id"],
        "x"
    );
    ask["owned"] = json!(false);
    rules.refusal("shop.decide_download", ask, Some(404));
}

#[test]
fn a_session_is_refused_for_the_reason_that_the_function_found() {
    let mut rules = Rules::load();
    let ask = |authorization: &str, jwt: Value, profile: Value| {
        json!({
            "authorization": authorization, "jwks_configured": true, "jwt": jwt,
            "profile": profile,
        })
    };
    for (authorization, status, words) in [
        ("", "invalid", "Sign in to use the store."),
        ("Bearer a.b.c", "expired", "Session expired."),
        ("Bearer not-a-jwt", "invalid", "Invalid session."),
    ] {
        let ask = ask(authorization, json!({"status": status}), seller());
        assert_eq!(rules.refusal("shop.decide_caller", ask, Some(401)), words);
    }
    let known = json!({"status": "ok", "sub": "seller"});
    let caller = rules.value(
        "shop.decide_caller",
        ask("Bearer a.b.c", known.clone(), seller()),
        None,
    );
    assert_eq!(caller["id"], "seller");
    let mut banned = seller();
    banned["banned"] = json!(true);
    let ask = ask("Bearer a.b.c", known, banned);
    assert_eq!(
        rules.refusal("shop.decide_caller", ask, Some(403)),
        "This account is banned."
    );
}

#[test]
fn a_planned_price_is_kept_and_one_out_of_range_is_refused() {
    let mut rules = Rules::load();
    let start = |price: Value, currency: Value| {
        json!({
            "caller": seller(),
            "body": {
                "kind": "scenario", "item_id": "fog-chapel", "title": "Fog",
                "price_minor": price, "price_currency": currency,
                "package": {"bytes": 12, "sha256": "ab".repeat(32)}, "declarations": declared(),
            },
        })
    };
    let plan = rules.value("shop.decide_start", start(json!(450), json!("GBP")), None);
    assert_eq!(plan["price_minor"], 450);
    assert_eq!(plan["price_currency"], "GBP");
    let mut none = start(Value::Null, Value::Null);
    let body = none["body"].as_object_mut().expect("a body");
    body.remove("price_minor");
    body.remove("price_currency");
    assert_eq!(
        rules.value("shop.decide_start", none.clone(), None)["price_minor"],
        0
    );
    let words = rules.refusal(
        "shop.decide_start",
        start(json!(450), json!("gold")),
        Some(422),
    );
    assert!(words.contains("currency"), "{words}");
    none["body"]["price_minor"] = json!(-1);
    let words = rules.refusal("shop.decide_start", none, Some(422));
    assert!(words.contains("planned price"), "{words}");
}

#[test]
fn the_checks_take_a_test_reviewers_word() {
    let lines: Vec<String> = (0..60)
        .map(|i| {
            format!("  - The lantern keeper of Vestry {i} hums an old song while the fog rolls over the drowned chapel steps.")
        })
        .collect();
    let zip = pack(
        json!({"kind": "scenario", "item_id": "fog-chapel", "main": "scenario.yaml"}),
        &[("scenario.yaml", lines.join("\n").as_bytes())],
    );
    let ai = json!({
        "originality": "likely_copied", "known_ip": ["Warhammer"], "ai_generated": "high",
        "quality": 1, "red_flags": ["Rules text pasted"], "recommendation": "reject",
        "summary": "x",
    });
    let row = json!({"kind": "scenario", "item_id": "fog-chapel", "title": "Fog"});
    let mut rules = Rules::load();
    let record = rules.value(
        "shop.assemble_checks",
        submission(row, &zip, ai),
        Some(&zip),
    );
    assert_eq!(record["risk"], "high");
    let flags = record["flags"].as_array().expect("flags");
    assert!(
        flags.iter().any(|flag| flag["code"] == "ai_copied"),
        "{record}"
    );
}

#[test]
fn a_package_handed_over_as_bytes_gets_the_same_answers_as_one_inside_the_json() {
    let mut rules = Rules::load();
    let zip = big_book(&noise(1000));
    let mut inside = book();
    inside["bytes_b64"] = json!(b64_encode(&zip));
    for op in [
        "shop.read_package",
        "shop.package_needs",
        "shop.fingerprint",
    ] {
        let beside = rules.value(op, book(), Some(&zip));
        assert_eq!(beside, rules.value(op, inside.clone(), None), "{op}");
    }
    let mut checks = submission(book(), &zip, json!({}));
    let record = rules.value("shop.assemble_checks", checks.clone(), Some(&zip));
    assert!(record["cover_b64"].is_string(), "{record}");
    checks["package_b64"] = json!(b64_encode(&zip));
    assert_eq!(record, rules.value("shop.assemble_checks", checks, None));

    let claim = json!({"bytes": zip.len(), "sha256": sha256_hex(&zip)});
    rules.value("shop.verify_package_bytes", claim.clone(), Some(&zip));
    for (op, input, package, words) in [
        (
            "shop.verify_package_bytes",
            claim,
            &zip[1..],
            "does not match its checksum",
        ),
        ("shop.read_package", book(), &[][..], "readable zip"),
    ] {
        let said = rules.asks(op, input, Some(package));
        assert_eq!(said["ok"], false);
        assert!(said.to_string().contains(words), "{said}");
    }
}

#[test]
fn a_package_near_the_limit_leaves_room_in_what_neon_gives_a_function() {
    let zip = big_book(&noise(96 * MB));
    let mut rules = Rules::load();
    let claim = json!({"bytes": zip.len(), "sha256": sha256_hex(&zip)});
    for (op, input) in [
        ("shop.verify_package_bytes", claim),
        ("shop.package_needs", book()),
        ("shop.fingerprint", book()),
        ("shop.assemble_checks", submission(book(), &zip, json!({}))),
    ] {
        let said = rules.call(op, &input, Some(&zip));
        assert_eq!(said["ok"], true, "{op}: {said}");
    }
    // A module's memory only grows, so this is the most that any of the calls held.
    let held = rules.memory.data_size(&rules.store) / MB;
    assert!(held < 300, "the rules held {held} MB");
}

#[test]
fn the_social_function_asks_the_module_what_to_sync() {
    let mut rules = Rules::load();
    let only = rules.value(
        "social.only_platform",
        json!({"body": {"platform": "bluesky"}}),
        None,
    );
    assert_eq!(only["only"], "bluesky");
    let skipped = json!({"only": "bluesky", "platform": "x"});
    assert_eq!(rules.value("social.include_account", skipped, None), false);
    let failed = json!({"skip": false, "message": "timeout"});
    assert_eq!(
        rules.value("social.sync_error", failed, None),
        "Sync failed: timeout"
    );
    assert_eq!(
        rules.value(
            "social.unauthorized",
            json!({"reason": "invalid token"}),
            None
        ),
        json!({"error": "unauthorized", "reason": "invalid token"})
    );

    for (trigger, authorization, set, status, reason) in [
        (None, "", true, "invalid", "sign in as a platform admin"),
        (None, "Bearer a.b.c", true, "expired", "session expired"),
        (None, "Bearer nope", true, "invalid", "invalid token"),
        (
            None,
            "Bearer a.b.c",
            false,
            "ok",
            "AUTH_BASE_URL is not set on this function",
        ),
        (Some("sched-1"), "", false, "invalid", ""),
    ] {
        let said = rules.asks(
            "social.decide_caller",
            json!({
                "trigger_invocation_id": trigger, "authorization": authorization,
                "jwks_configured": set, "jwt": {"status": status, "sub": "admin"},
                "role": "admin", "banned": false,
            }),
            None,
        );
        if reason.is_empty() {
            assert_eq!(said["value"]["caller"], "schedule", "{said}");
        } else {
            assert_eq!(
                (&said["status"], &said["reason"]),
                (&json!(401), &json!(reason))
            );
        }
    }
}
