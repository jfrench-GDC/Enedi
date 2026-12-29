//! In-memory providers for tests. No live network, Neon, or S3.

use crate::shop::checks::{DuplicateSource, Fingerprint, Flag, SellerRecord};
use crate::shop::service::{ObjectStore, ShopStore, Submission};
use crate::social::parse::Post;
use crate::social::sync::{
    Account, AccountStore, FetchRequest, FetchResponse, Fetcher, PostStore, StoredToken, TokenStore,
};
use serde_json::Value;
use std::cell::RefCell;
use std::collections::HashMap;

#[derive(Default)]
pub struct MemoryShop {
    pub rows: HashMap<String, Submission>,
    pub checks: HashMap<String, (Fingerprint, Vec<Flag>)>,
    pub catalog: Vec<DuplicateSource>,
    pub sellers: HashMap<String, SellerRecord>,
    next: u64,
}

impl ShopStore for MemoryShop {
    fn next_id(&mut self) -> String {
        self.next += 1;
        format!("00000000-0000-4000-8000-{:012x}", self.next)
    }

    fn insert(&mut self, row: Submission) {
        self.rows.insert(row.id.clone(), row);
    }

    fn get(&self, id: &str) -> Option<Submission> {
        self.rows.get(id).cloned()
    }

    fn update(&mut self, row: Submission) {
        self.rows.insert(row.id.clone(), row);
    }

    fn max_version(&self, owner_id: &str, kind: &str, item_id: &str) -> i64 {
        self.rows
            .values()
            .filter(|r| {
                r.owner_id == owner_id
                    && r.kind == kind
                    && r.item_id == item_id
                    && r.status != "draft"
            })
            .map(|r| r.version)
            .max()
            .unwrap_or(0)
    }

    fn withdraw_siblings(&mut self, owner_id: &str, kind: &str, item_id: &str, keep: &str) {
        for row in self.rows.values_mut() {
            if row.owner_id == owner_id
                && row.kind == kind
                && row.item_id == item_id
                && row.id != keep
                && matches!(
                    row.status.as_str(),
                    "draft" | "pending" | "changes_requested"
                )
            {
                row.status = "withdrawn".into();
            }
        }
    }

    fn supersede_approved(&mut self, owner_id: &str, kind: &str, item_id: &str, keep: &str) {
        for row in self.rows.values_mut() {
            if row.owner_id == owner_id
                && row.kind == kind
                && row.item_id == item_id
                && row.id != keep
                && row.status == "approved"
            {
                row.status = "superseded".into();
            }
        }
    }

    fn catalog_fingerprints(&self) -> Vec<DuplicateSource> {
        self.catalog.clone()
    }

    fn peer_fingerprints(&self, owner_id: &str) -> Vec<DuplicateSource> {
        self.rows
            .values()
            .filter(|r| r.owner_id != owner_id && r.status != "draft" && r.status != "withdrawn")
            .filter_map(|r| {
                self.checks.get(&r.id).map(|(fp, _)| DuplicateSource {
                    source: "submission".into(),
                    key: r.id.clone(),
                    title: r.title.clone(),
                    fingerprint: fp.clone(),
                })
            })
            .collect()
    }

    fn same_package(&self, sha256: &str, owner_id: &str) -> Vec<(String, String)> {
        self.rows
            .values()
            .filter(|r| r.package_sha256 == sha256 && r.owner_id != owner_id && r.status != "draft")
            .map(|r| (r.id.clone(), r.title.clone()))
            .take(5)
            .collect()
    }

    fn save_checks(&mut self, submission_id: &str, fingerprint: Fingerprint, flags: Vec<Flag>) {
        self.checks
            .insert(submission_id.to_string(), (fingerprint, flags));
    }

    fn seller_record(&self, owner_id: &str) -> Option<SellerRecord> {
        self.sellers.get(owner_id).cloned()
    }
}

#[derive(Default)]
pub struct MemoryObjects {
    pub blobs: HashMap<String, Vec<u8>>,
}

impl ObjectStore for MemoryObjects {
    fn get(&self, key: &str) -> Option<Vec<u8>> {
        self.blobs.get(key).cloned()
    }

    fn put(&mut self, key: &str, bytes: Vec<u8>) {
        self.blobs.insert(key.to_string(), bytes);
    }

    fn sign_get(&self, key: &str) -> String {
        format!("memory://get/{key}")
    }

    fn sign_put(&self, key: &str) -> String {
        format!("memory://put/{key}")
    }
}

#[derive(Default)]
pub struct MemoryTokens {
    pub rows: HashMap<String, StoredToken>,
}

impl TokenStore for MemoryTokens {
    fn get(&self, key: &str) -> Option<StoredToken> {
        self.rows.get(key).cloned()
    }

    fn set(&mut self, key: &str, value: &str, now_ms: i64) {
        self.rows.insert(
            key.to_string(),
            StoredToken {
                value: value.to_string(),
                updated_at_ms: now_ms,
            },
        );
    }
}

#[derive(Default)]
pub struct MemoryPosts {
    pub rows: HashMap<(String, String), Post>,
}

impl PostStore for MemoryPosts {
    fn upsert(&mut self, platform: &str, post: &Post) {
        self.rows.insert(
            (platform.to_string(), post.external_id.clone()),
            post.clone(),
        );
    }

    fn get(&self, platform: &str, external_id: &str) -> Option<Post> {
        self.rows
            .get(&(platform.to_string(), external_id.to_string()))
            .cloned()
    }

    fn count(&self, platform: &str) -> usize {
        self.rows.keys().filter(|(p, _)| p == platform).count()
    }
}

#[derive(Default)]
pub struct MemoryAccounts {
    pub rows: Vec<Account>,
}

impl AccountStore for MemoryAccounts {
    fn enabled(&self) -> Vec<Account> {
        let mut rows: Vec<_> = self.rows.iter().filter(|a| a.enabled).cloned().collect();
        rows.sort_by(|a, b| a.platform.cmp(&b.platform));
        rows
    }

    fn mark_ok(&mut self, platform: &str, source_id: Option<&str>) {
        if let Some(row) = self.rows.iter_mut().find(|a| a.platform == platform) {
            row.last_error.clear();
            if let Some(id) = source_id.filter(|s| !s.is_empty()) {
                row.source_id = id.to_string();
            }
        }
    }

    fn mark_error(&mut self, platform: &str, message: &str) {
        if let Some(row) = self.rows.iter_mut().find(|a| a.platform == platform) {
            row.last_error = message.to_string();
        }
    }
}

pub struct MapFetcher {
    pub routes: RefCell<Vec<(String, FetchResponse)>>,
    pub seen: RefCell<Vec<FetchRequest>>,
}

impl MapFetcher {
    pub fn new() -> Self {
        Self {
            routes: RefCell::new(Vec::new()),
            seen: RefCell::new(Vec::new()),
        }
    }

    pub fn on(&self, url_contains: &str, status: u16, body: impl Into<String>) {
        self.routes.borrow_mut().push((
            url_contains.to_string(),
            FetchResponse {
                status,
                body: body.into(),
            },
        ));
    }
}

impl Default for MapFetcher {
    fn default() -> Self {
        Self::new()
    }
}

impl Fetcher for MapFetcher {
    fn fetch(&self, req: &FetchRequest) -> Result<FetchResponse, String> {
        self.seen.borrow_mut().push(req.clone());
        self.routes
            .borrow()
            .iter()
            .rev()
            .find(|(needle, _)| {
                req.url.contains(needle) || req.body.as_deref().is_some_and(|b| b.contains(needle))
            })
            .map(|(_, res)| res.clone())
            .ok_or_else(|| format!("no test route for {}", req.url))
    }
}

pub fn json_body(value: Value) -> String {
    value.to_string()
}
