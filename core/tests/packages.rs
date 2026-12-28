//! Requirement 53: marketplace and packages.
//!
//! One seller, one buyer, and one saved campaign, through the same Shop
//! service, library and table host that Studio uses.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use enedi_core::library::{
    current_pin, package_ruleset, package_scenario, pinned_content, saved_campaign, sha256_hex,
    Fetched, Installed, Library, Shelf, Source, Wanted,
};
use enedi_core::native_host::NativeHost;
use enedi_core::packages::{campaign_pin, listing_key, move_saved_campaign, Dependency};
use enedi_core::platform::{b64_decode, b64_encode, platform_service, sign_token};
use enedi_core::scenario_seed::campaign_from_scenario;
use serde_json::{json, Value};

const NOW: i64 = 1_767_000_000;
const SECRET: &str = "test-signing-secret";
const ISSUER: &str = "https://auth.test";
const SELLER: &str = "seller-1";
const BUYER: &str = "buyer-1";
const ADMIN: &str = "admin-1";

struct Shop {
    state: Value,
}

impl Shop {
    fn call(&mut self, who: &str, route: &str, body: Value) -> Result<Value, String> {
        let account = |admin: bool| json!({"name": "A", "email_verified": true, "admin": admin});
        let token = sign_token(SECRET.as_bytes(), who, ISSUER, NOW + 600);
        let request = json!({
            "op": "shop", "route": route, "method": "POST", "now": NOW, "body": body,
            "state": self.state,
            "headers": {"authorization": format!("Bearer {token}")},
            "providers": {
                "signing_secret": SECRET, "issuer": ISSUER,
                "accounts": {SELLER: account(false), BUYER: account(false), ADMIN: account(true)},
            },
        });
        let reply: Value =
            serde_json::from_str(&platform_service(&request.to_string()).unwrap()).unwrap();
        if reply["ok"] != json!(true) {
            return Err(reply["error"].as_str().unwrap_or_default().to_string());
        }
        self.state = reply["state"].clone();
        Ok(reply["result"].clone())
    }

    fn submit(&mut self, kind: &str, item_id: &str, bytes: &[u8]) -> Result<String, String> {
        let started = self.call(
            SELLER,
            "/submit/start",
            json!({
                "kind": kind, "item_id": item_id, "title": item_id,
                "package": {"bytes": bytes.len(), "sha256": sha256_hex(bytes)},
                "declarations": {"owns_rights": true, "ai_use": "none",
                                 "credits_sources": true, "accepts_terms": true},
            }),
        )?;
        let id = started["id"].as_str().unwrap().to_string();
        let key = format!("submissions/{SELLER}/{id}/package.zip");
        self.call(
            SELLER,
            "/upload",
            json!({"key": key, "bytes_b64": b64_encode(bytes)}),
        )?;
        self.call(SELLER, "/submit/finish", json!({"id": id}))?;
        Ok(id)
    }

    fn publish(&mut self, kind: &str, item_id: &str, bytes: &[u8]) -> String {
        let id = self.submit(kind, item_id, bytes).unwrap();
        self.call(
            ADMIN,
            "/admin/review",
            json!({"id": id, "action": "approve"}),
        )
        .unwrap();
        id
    }

    fn fetch(&mut self, who: &str, id: &str, route: &str) -> Result<Fetched, String> {
        let info = self.call(who, route, json!({"id": id}))?;
        let key = info["url"]
            .as_str()
            .unwrap()
            .trim_start_matches("https://packages.test/")
            .split('?')
            .next()
            .unwrap()
            .to_string();
        let bytes = b64_decode(self.state["objects"][&key].as_str().unwrap()).unwrap();
        assert_eq!(info["sha256"], sha256_hex(&bytes).as_str());
        let needs = info["dependencies"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|row| {
                let text = |name: &str| row[name].as_str().unwrap().to_string();
                (text("listing_key"), text("id"))
            })
            .collect();
        Ok(Fetched {
            bytes,
            version: info["version"].as_i64().unwrap(),
            needs,
        })
    }
}

fn write(path: &Path, text: &str) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

/// The seller's own files for one version of both items.
fn author(shelf: &Shelf, version: i64, seats: &[&str]) {
    let party: String = seats
        .iter()
        .map(|seat| format!("- id: {seat}\n  name: {seat}\n"))
        .collect();
    write(
        &shelf.scenarios.join("dock.yaml"),
        &format!(
            "id: dock\ntitle: Dock {version}\nruleset: tide\nstarting_location: pier\n\
             locations:\n- id: pier\n  name: Pier\nparty:\n{party}"
        ),
    );
    write(&shelf.scenarios.join("dock.art/map.png"), "a map");
    let book = json!({"id": "tide", "name": "Tide", "procedures": {"procedures": [{
        "id": "haul", "label": format!("Haul {version}"),
        "steps": [{"op": "set", "name": "note", "type": "boolean", "value": {"lit": true}}],
    }]}});
    write(&shelf.rulesets.join("tide.json"), &book.to_string());
}

fn source(id: &str, file: &str) -> Source {
    Source {
        id: id.into(),
        title: id.into(),
        file: file.into(),
        ruleset: if id == "dock" { "tide" } else { "" }.into(),
        ..Source::default()
    }
}

fn wanted(id: &str, kind: &str, item_id: &str) -> Wanted {
    Wanted {
        submission_id: id.into(),
        listing_key: listing_key(SELLER, kind, item_id),
        kind: kind.into(),
        item_id: item_id.into(),
        title: item_id.into(),
        least: 1,
        route: "/install",
    }
}

/// Open the buyer's table and return the rules label it plays with.
fn open_table(root: &Path, library: &Library, row: &Installed) -> Result<String, String> {
    let database = root.join("table.sqlite");
    let database = database.to_str().unwrap();
    let pin = saved_campaign(database, &row.local_id)
        .and_then(|saved| campaign_pin(&saved))
        .or_else(|| current_pin(&row.file, &library.installed))
        .unwrap();
    let path = pinned_content(
        &library.shelf,
        &library.installed,
        &pin,
        &root.join("content"),
    )?
    .unwrap_or_else(|| library.shelf.scenarios.join(&row.file));
    let mut seed = campaign_from_scenario(&path, &row.local_id)?;
    // The files the version pins are the ones laid out, whatever the save holds.
    let laid_out = seed["document"]["procedures"][0]["label"].clone();
    seed["package"] = json!(pin);
    let host = NativeHost::open(database, &row.local_id, seed)?;
    let playing =
        host.snapshot()["campaigns"][&row.local_id]["document"]["procedures"][0]["label"].clone();
    assert_eq!(playing, laid_out);
    Ok(playing.as_str().unwrap().to_string())
}

#[test]
fn requirement_53_a_package_goes_from_seller_to_a_campaign_that_keeps_its_version() {
    let root = std::env::temp_dir().join(format!("enedi-req-53-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&root);
    let seller = Shelf::at(&root.join("seller"));
    let mut shop = Shop { state: json!({}) };
    let no_pictures = |_: &str, _: &str| -> Option<PathBuf> { None };
    let need = |version: i64| Dependency {
        kind: "ruleset".into(),
        item_id: "tide".into(),
        listing_key: listing_key(SELLER, "ruleset", "tide"),
        version,
        id: "tide".into(),
        title: "Tide".into(),
    };
    let pack = |needs: &[Dependency]| {
        package_scenario(
            &source("dock", "dock.yaml"),
            needs,
            &seller,
            &no_pictures,
            &|_| false,
        )
        .map(|package| package.bytes)
    };
    let pack_rules = || {
        package_ruleset(&source("tide", "tide.json"), &seller, &no_pictures)
            .unwrap()
            .bytes
    };

    // Packaging and dependency declarations.
    author(&seller, 1, &["ada", "bram"]);
    let undeclared = pack(&[]).err().unwrap();
    assert!(undeclared.contains("tide"), "{undeclared}");
    let dock_1 = pack(&[need(1)]).unwrap();
    let early = shop.submit("scenario", "dock", &dock_1).unwrap_err();
    assert!(early.contains("Tide"), "{early}");

    // Package validation.
    let broken = shop
        .submit("ruleset", "tide", b"not a package")
        .unwrap_err();
    assert!(broken.contains("zip"), "{broken}");

    // Listings.
    shop.publish("ruleset", "tide", &pack_rules());
    let first = shop.publish("scenario", "dock", &dock_1);

    // Installation brings the rule set, and records ownership.
    let mut library = Library {
        shelf: Shelf::at(&root.join("buyer")),
        installed: Vec::new(),
        listed: BTreeMap::new(),
        scenario_ids: BTreeSet::new(),
        ruleset_ids: BTreeSet::new(),
        built_in: BTreeSet::new(),
    };
    let add = |library: &mut Library, shop: &mut Shop, id: &str| {
        let shop = std::cell::RefCell::new(shop);
        library.add(&wanted(id, "scenario", "dock"), &|id, route| {
            shop.borrow_mut().fetch(BUYER, id, route)
        })
    };
    let row = add(&mut library, &mut shop, &first).unwrap();
    assert_eq!(library.installed.len(), 2);
    let owned: Vec<&Value> = shop.state["entitlements"]
        .as_object()
        .unwrap()
        .values()
        .collect();
    assert_eq!(owned.len(), 2);
    assert!(owned.iter().all(|held| held["account_id"] == BUYER));
    assert_eq!(open_table(&root, &library, &row).unwrap(), "Haul 1");

    // An update moves the library and leaves the campaign where it was.
    author(&seller, 2, &["ada", "bram"]);
    shop.publish("ruleset", "tide", &pack_rules());
    let second = shop.publish("scenario", "dock", &pack(&[need(2)]).unwrap());
    let row = add(&mut library, &mut shop, &second).unwrap();
    assert_eq!(row.version, 2);
    assert_eq!(open_table(&root, &library, &row).unwrap(), "Haul 1");
    assert_eq!(
        shop.fetch(BUYER, &first, "/download").unwrap().version,
        1,
        "the owner can still fetch the version the campaign plays"
    );
    assert!(shop.fetch("admin-1", &first, "/download").is_ok());

    // Roll back, and forward again.
    assert_eq!(library.roll_back(&row.listing_key, 1).unwrap().version, 1);
    let row = library.roll_back(&row.listing_key, 2).unwrap();
    assert_eq!(row.version, 2);

    // The campaign moves only when asked.
    let database = root.join("table.sqlite");
    let database = database.to_str().unwrap();
    let upgrade = |library: &Library, row: &Installed| {
        let next = campaign_from_scenario(&library.shelf.scenarios.join(&row.file), &row.local_id)?;
        let pin = current_pin(&row.file, &library.installed).unwrap();
        move_saved_campaign(database, &row.local_id, &next, &pin)
    };
    upgrade(&library, &row).unwrap();
    assert_eq!(open_table(&root, &library, &row).unwrap(), "Haul 2");

    // Compatibility: a version without a seat in play installs, and the
    // campaign is refused and stays put.
    author(&seller, 3, &["ada"]);
    let third = shop.publish("scenario", "dock", &pack(&[need(2)]).unwrap());
    let row = add(&mut library, &mut shop, &third).unwrap();
    let refused = upgrade(&library, &row).unwrap_err();
    assert!(refused.contains("bram"), "{refused}");
    let held = saved_campaign(database, &row.local_id).unwrap();
    assert_eq!(campaign_pin(&held).unwrap().scenario.version, 2);
    assert_eq!(open_table(&root, &library, &row).unwrap(), "Haul 2");
    let _ = std::fs::remove_dir_all(&root);
}
