//! The Shop service with one seller, one buyer and one reviewer, answered in
//! process by the code the hosted service runs.

use enedi_core::library::{sha256_hex, Fetched};
use enedi_core::platform::{b64_decode, b64_encode, platform_service, sign_token};
use serde_json::{json, Value};

const NOW: i64 = 1_767_000_000;
const SECRET: &str = "test-signing-secret";
const ISSUER: &str = "https://auth.test";
pub const SELLER: &str = "seller-1";
pub const BUYER: &str = "buyer-1";
const ADMIN: &str = "admin-1";

pub struct Shop {
    pub state: Value,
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

    pub fn submit(&mut self, kind: &str, item_id: &str, bytes: &[u8]) -> Result<String, String> {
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

    pub fn publish(&mut self, kind: &str, item_id: &str, bytes: &[u8]) -> String {
        let id = self.submit(kind, item_id, bytes).unwrap();
        self.call(
            ADMIN,
            "/admin/review",
            json!({"id": id, "action": "approve"}),
        )
        .unwrap();
        id
    }

    pub fn fetch(&mut self, who: &str, id: &str, route: &str) -> Result<Fetched, String> {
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
