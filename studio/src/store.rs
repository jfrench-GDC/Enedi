//! The community store: sellers submit scenarios and rule sets for review,
//! admins approve them, and everyone can add approved work to their library.
//!
//! Packages are zips with an `enedi.json` manifest. The `shop` Neon Function
//! (platform/functions/shop) takes uploads, runs the automatic checks and
//! hands out download links; listings, a seller's own submissions and the
//! review queue are read through the Data API under row-level security.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::Duration;
use web_time::Instant;

pub use enedi_core::library::Installed;
use enedi_core::library::{
    Fetched, Library, MAX_PACKAGE, Package, Shelf, Source, Wanted, package_ruleset,
    package_scenario, sha256_hex, write_file,
};
use enedi_core::packages::{Dependency, Pin, listing_key};
use enedi_core::platform::currency::{self, Currency};
use rune::TextEdit;
use serde::Deserialize;
use serde_json::{Value, json};

use crate::model::{Book, Credits, Scenario, Studio, Surface};
use crate::money;
use crate::platform::{self, Apply, Fail, Session};
#[cfg(not(feature = "native"))]
use crate::ureq;

const FRESH: Duration = Duration::from_secs(120);

pub const AI_USES: [(&str, &str); 3] = [
    ("none", "No AI"),
    ("assisted", "AI-assisted"),
    ("generated", "AI-generated"),
];
pub const REASONS: [(&str, &str); 6] = [
    ("copyright", "Copyrighted work"),
    ("stolen", "Stolen from another creator"),
    ("ai_slop", "Low-effort AI content"),
    ("offensive", "Offensive or harmful"),
    ("broken", "Broken or doesn't run"),
    ("other", "Something else"),
];

// ---- Rows ---------------------------------------------------------------------

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Listing {
    pub id: String,
    pub kind: String,
    pub item_id: String,
    pub title: String,
    pub summary: String,
    pub price_minor: i64,
    pub price_currency: String,
    pub credits: Credits,
    pub version: i64,
    pub owner_name: String,
    pub package_bytes: i64,
    pub package_sha256: String,
    pub has_cover: bool,
    pub approved_at: Option<String>,
    pub listing_key: String,
    /// A picture an admin chose in place of the seller's cover.
    pub picture_id: Option<String>,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Submission {
    pub id: String,
    pub owner_id: String,
    pub owner_name: String,
    pub kind: String,
    pub item_id: String,
    pub title: String,
    pub summary: String,
    pub price_minor: i64,
    pub price_currency: String,
    pub credits: Credits,
    pub declarations: Value,
    pub version: i64,
    pub status: String,
    pub risk: String,
    pub package_bytes: i64,
    pub cover_key: String,
    pub files: Value,
    pub review_note: String,
    pub reviewed_at: Option<String>,
    pub submitted_at: Option<String>,
    pub approved_at: Option<String>,
    pub created_at: String,
    pub picture_id: Option<String>,
}

impl Submission {
    pub fn status_label(&self) -> &'static str {
        status_label(&self.status)
    }

    pub fn declared(&self, key: &str) -> String {
        match self.declarations.get(key) {
            Some(Value::String(text)) => text.clone(),
            Some(Value::Bool(flag)) => {
                if *flag {
                    "Yes".into()
                } else {
                    "No".into()
                }
            }
            _ => String::new(),
        }
    }
}

pub fn status_label(status: &str) -> &'static str {
    match status {
        "pending" => "In review",
        "changes_requested" => "Changes requested",
        "approved" => "In the Shop",
        "rejected" => "Rejected",
        "removed" => "Removed from the Shop",
        "withdrawn" => "Withdrawn",
        "superseded" => "Replaced by a newer version",
        _ => "Not sent",
    }
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Flag {
    pub level: String,
    pub code: String,
    pub message: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Duplicate {
    pub source: String,
    pub key: String,
    pub title: String,
    pub same_files: Vec<String>,
    pub similar_images: Vec<String>,
    pub text_similarity: f64,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Checks {
    pub submission_id: String,
    pub flags: Vec<Flag>,
    pub duplicates: Vec<Duplicate>,
    pub ai: Value,
    pub seller: Value,
    pub fingerprint: Value,
    pub ran_at: String,
}

impl Checks {
    pub fn preview(&self) -> String {
        self.fingerprint
            .get("preview")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    }
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Report {
    pub id: String,
    pub submission_id: String,
    pub reporter_id: String,
    pub reason: String,
    pub details: String,
    pub status: String,
    pub resolution: String,
    pub created_at: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Event {
    pub id: i64,
    pub submission_id: String,
    pub actor_id: String,
    pub action: String,
    pub note: String,
    pub at: String,
}

// ---- State --------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ReviewTab {
    Pending,
    Changes,
    Reports,
    Approved,
    Closed,
}

impl ReviewTab {
    pub const ALL: [ReviewTab; 5] = [
        ReviewTab::Pending,
        ReviewTab::Changes,
        ReviewTab::Reports,
        ReviewTab::Approved,
        ReviewTab::Closed,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ReviewTab::Pending => "To review",
            ReviewTab::Changes => "Changes requested",
            ReviewTab::Reports => "Reports",
            ReviewTab::Approved => "In the Shop",
            ReviewTab::Closed => "Rejected & removed",
        }
    }

    pub fn holds(self, status: &str) -> bool {
        match self {
            ReviewTab::Pending => status == "pending",
            ReviewTab::Changes => status == "changes_requested",
            ReviewTab::Approved => status == "approved",
            ReviewTab::Closed => matches!(status, "rejected" | "removed"),
            ReviewTab::Reports => false,
        }
    }
}

pub struct SubmitDraft {
    pub kind: String,
    pub item_id: String,
    pub title: TextEdit,
    pub summary: TextEdit,
    /// What the seller plans to ask, in `currency`. Empty means free.
    pub price: TextEdit,
    pub currency: &'static Currency,
    pub designer: TextEdit,
    pub author: TextEdit,
    pub publisher: TextEdit,
    pub developer: TextEdit,
    pub owns_rights: bool,
    pub ai_use: usize,
    pub ai_details: TextEdit,
    pub sources: TextEdit,
    pub credits_sources: bool,
    pub accepts_terms: bool,
    pub stage: String,
    pub error: String,
    pub sending: bool,
}

impl SubmitDraft {
    pub fn credits(&self) -> Credits {
        Credits {
            designer: self.designer.text.trim().to_string(),
            author: self.author.text.trim().to_string(),
            publisher: self.publisher.text.trim().to_string(),
            developer: self.developer.text.trim().to_string(),
        }
    }

    /// Carry the listing's words into the item itself, so whoever installs it
    /// sees them too. A description the item already has stays as it is, since
    /// the listing may show only its first paragraph. True when anything changed.
    fn carry_into(
        &self,
        title: &mut String,
        description: &mut String,
        credit: &mut Credits,
    ) -> bool {
        let before = (title.clone(), description.clone(), credit.clone());
        *title = self.title.text.trim().to_string();
        if description.trim().is_empty() {
            *description = self.summary.text.trim().to_string();
        }
        *credit = self.credits();
        before != (title.clone(), description.clone(), credit.clone())
    }

    /// The declarations the store requires, or what is missing.
    pub fn declarations(&self) -> Result<Value, String> {
        if self.title.text.trim().is_empty() {
            return Err("Give it a title.".into());
        }
        if self.credits().is_empty() {
            return Err("Credit at least one designer or author.".into());
        }
        if !self.owns_rights {
            return Err("Confirm you made this work or hold the rights to sell it.".into());
        }
        let (ai_use, _) = AI_USES[self.ai_use.min(AI_USES.len() - 1)];
        if ai_use != "none" && self.ai_details.text.trim().chars().count() < 10 {
            return Err("Describe how AI tools were used.".into());
        }
        if !self.credits_sources {
            return Err("Confirm third-party material is credited under Sources.".into());
        }
        if !self.accepts_terms {
            return Err("Accept the store content rules.".into());
        }
        Ok(json!({
            "owns_rights": true,
            "ai_use": ai_use,
            "ai_details": self.ai_details.text.trim(),
            "sources": self.sources.text.trim(),
            "credits_sources": true,
            "accepts_terms": true,
        }))
    }
}

pub struct ReportDraft {
    pub submission_id: String,
    pub title: String,
    pub reason: Option<usize>,
    pub details: TextEdit,
    pub error: String,
    pub sending: bool,
}

pub struct Store {
    pub listings: Vec<Listing>,
    pub mine: Vec<Submission>,
    pub queue: Vec<Submission>,
    pub reports: Vec<Report>,
    pub installed: Vec<Installed>,
    /// The versions saved campaigns play, by the scenario's listing key.
    pub pins: BTreeMap<String, Pin>,
    /// Earlier versions kept on this computer, by listing key.
    pub kept: BTreeMap<String, Vec<i64>>,
    /// Community listing open in the Shop inspector.
    pub pick: Option<String>,
    pub review_tab: ReviewTab,
    pub review_pick: Option<String>,
    /// Catalog item open on the review page, as `kind:id`.
    pub catalog_pick: Option<String>,
    /// The listing being edited on the review page.
    pub editing: Option<crate::listings::ListingDraft>,
    pub checks: Option<Checks>,
    pub events: Vec<Event>,
    pub review_note: TextEdit,
    pub confirm: Option<String>,
    pub submit: Option<SubmitDraft>,
    pub report: Option<ReportDraft>,
    pub loading: bool,
    pub working: bool,
    pub note: String,
    pub review_message: String,
    fetched: Option<Instant>,
}

impl Store {
    pub fn new() -> Self {
        Self {
            listings: Vec::new(),
            mine: Vec::new(),
            queue: Vec::new(),
            reports: Vec::new(),
            installed: load_installed(),
            pins: BTreeMap::new(),
            kept: BTreeMap::new(),
            pick: None,
            review_tab: ReviewTab::Pending,
            review_pick: None,
            catalog_pick: None,
            editing: None,
            checks: None,
            events: Vec::new(),
            review_note: TextEdit::new(""),
            confirm: None,
            submit: None,
            report: None,
            loading: false,
            working: false,
            note: String::new(),
            review_message: String::new(),
            fetched: None,
        }
    }

    pub fn signed_out(&mut self) {
        let installed = std::mem::take(&mut self.installed);
        *self = Self::new();
        self.installed = installed;
    }

    /// The newest submission of one of your items, ignoring abandoned drafts.
    pub fn latest_mine(&self, kind: &str, item_id: &str) -> Option<&Submission> {
        self.mine
            .iter()
            .filter(|row| row.kind == kind && row.item_id == item_id && row.status != "draft")
            .max_by(|a, b| {
                a.version
                    .cmp(&b.version)
                    .then_with(|| a.created_at.cmp(&b.created_at))
            })
    }

    pub fn listing(&self, id: &str) -> Option<&Listing> {
        self.listings.iter().find(|row| row.id == id)
    }

    pub fn installed_for(&self, listing: &Listing) -> Option<&Installed> {
        self.installed
            .iter()
            .find(|row| row.listing_key == listing.listing_key)
    }

    pub fn reviewing(&self) -> Option<&Submission> {
        let id = self.review_pick.as_deref()?;
        self.queue.iter().find(|row| row.id == id)
    }

    pub fn pending_count(&self) -> usize {
        self.queue
            .iter()
            .filter(|row| row.status == "pending")
            .count()
    }

    pub fn open_reports(&self) -> usize {
        self.reports
            .iter()
            .filter(|row| row.status == "open")
            .count()
    }
}

impl Default for Store {
    fn default() -> Self {
        Self::new()
    }
}

// ---- Local files ----------------------------------------------------------------

/// This machine's library folders.
pub(crate) fn shelf() -> Shelf {
    let scenarios = crate::hold::scenarios_dir();
    Shelf {
        art: crate::audio::beside_kind(crate::assets::LIBRARY, "art")
            .unwrap_or_else(|| scenarios.join("library.art")),
        rulesets: crate::hold::rulesets_dir(),
        kept: crate::hold::data_root().join("editions"),
        scenarios,
    }
}

fn picture(owner: &str, name: &str) -> Option<PathBuf> {
    crate::audio::picture_path(owner, name)
}

fn scenario_source(scene: &Scenario) -> Source {
    Source {
        id: scene.id.clone(),
        title: scene.title.clone(),
        file: scene.file.clone(),
        art: scene.art.clone(),
        ruleset: scene.ruleset.clone(),
    }
}

fn installed_path() -> PathBuf {
    crate::hold::data_root().join("community.json")
}

pub(crate) fn load_installed() -> Vec<Installed> {
    if cfg!(test) {
        return Vec::new();
    }
    std::fs::read_to_string(installed_path())
        .ok()
        .and_then(|text| serde_json::from_str(&text).ok())
        .unwrap_or_default()
}

fn save_installed(rows: &[Installed]) {
    if cfg!(test) {
        return;
    }
    if let Ok(text) = serde_json::to_string_pretty(rows) {
        let path = installed_path();
        let tmp = path.with_extension("json.tmp");
        if std::fs::write(&tmp, text).is_ok() {
            let _ = std::fs::rename(tmp, path);
        }
    }
}

/// Cached cover for a submission, downloaded from its signed link.
pub fn cover_path(submission_id: &str) -> Option<PathBuf> {
    if submission_id.is_empty()
        || !submission_id
            .chars()
            .all(|c| c.is_ascii_hexdigit() || c == '-')
    {
        return None;
    }
    Some(
        crate::hold::data_root()
            .join("platform-images")
            .join(format!("cover-{submission_id}.img")),
    )
}

pub fn cover(submission_id: &str, width: f32) -> Option<rune::Pixels> {
    cover_path(submission_id).and_then(|path| crate::pictures::open_at(&path, width))
}

// ---- Requests -------------------------------------------------------------------

fn shop_post(session: &Session, route: &str, body: &Value, slow: bool) -> Result<Value, String> {
    #[cfg(feature = "native")]
    if !crate::native_platform::shop_uses_http() {
        return crate::native_platform::shop_post(session, route, body);
    }
    let token = platform::bearer(Some(session)).map_err(Fail::text)?;
    let agent = if slow {
        platform::slow_agent()
    } else {
        platform::agent()
    };
    let reply = platform::send(
        agent
            .post(&format!("{}{route}", platform::shop_url()))
            .set("Authorization", &format!("Bearer {token}")),
        Some(body),
    )
    .map_err(Fail::text)?;
    if !reply.ok() {
        return Err(reply.refusal("The store refused that").text());
    }
    serde_json::from_str(&reply.body).map_err(|_| "The store's reply was unreadable.".to_string())
}

fn fetch_bytes(url: &str, limit: usize) -> Result<Vec<u8>, String> {
    #[cfg(feature = "native")]
    if !crate::native_platform::shop_uses_http()
        && crate::native_platform::is_native_object_url(url)
    {
        return crate::native_platform::fetch_signed(url, limit);
    }
    let response = match platform::slow_agent().get(url).call() {
        Ok(response) => response,
        Err(ureq::Error::Status(code, _)) => return Err(format!("The download failed ({code}).")),
        Err(ureq::Error::Transport(_)) => return Err(Fail::Offline.text()),
    };
    let mut bytes = Vec::new();
    response
        .into_reader()
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| "The download was interrupted.".to_string())?;
    if bytes.len() > limit {
        return Err("The download is larger than the store allows.".into());
    }
    Ok(bytes)
}

struct Loaded {
    listings: Vec<Listing>,
    mine: Vec<Submission>,
    queue: Option<Vec<Submission>>,
    reports: Option<Vec<Report>>,
}

fn load(session: &Session, admin: bool) -> Result<Loaded, String> {
    #[cfg(feature = "native")]
    if !crate::native_platform::shop_uses_http() {
        let (listings, mine, queue, reports) = crate::native_platform::listings(session, admin)?;
        return Ok(Loaded {
            listings: listings
                .into_iter()
                .filter_map(|row| serde_json::from_value(row).ok())
                .collect(),
            mine: mine
                .into_iter()
                .filter_map(|row| serde_json::from_value(row).ok())
                .collect(),
            queue: queue.map(|rows| {
                rows.into_iter()
                    .filter_map(|row| serde_json::from_value(row).ok())
                    .collect()
            }),
            reports: reports.map(|rows| {
                rows.into_iter()
                    .filter_map(|row| serde_json::from_value(row).ok())
                    .collect()
            }),
        });
    }
    let token = platform::bearer(Some(session)).map_err(Fail::text)?;
    let listings = platform::rows(
        &token,
        "shop_listings?select=*&order=approved_at.desc&limit=200",
    )
    .map_err(Fail::text)?;
    let mine = platform::rows(
        &token,
        &format!(
            "shop_submissions?select=*&owner_id=eq.{}&order=created_at.desc&limit=200",
            platform::encode(&session.user_id)
        ),
    )
    .map_err(Fail::text)?;
    let (queue, reports) = if admin {
        (
            Some(platform::rows(&token, "shop_submissions?select=*&status=neq.draft&order=submitted_at.desc.nullslast&limit=300").map_err(Fail::text)?),
            Some(platform::rows(&token, "shop_reports?select=*&order=created_at.desc&limit=300").map_err(Fail::text)?),
        )
    } else {
        (None, None)
    };
    Ok(Loaded {
        listings,
        mine,
        queue,
        reports,
    })
}

/// Download covers that aren't cached yet.
fn fetch_covers(session: &Session, ids: Vec<String>) {
    let missing: Vec<String> = ids
        .into_iter()
        .filter(|id| cover_path(id).is_some_and(|path| !path.is_file()))
        .collect();
    if missing.is_empty() {
        return;
    }
    let Ok(reply) = shop_post(session, "/covers", &json!({ "ids": missing }), false) else {
        return;
    };
    let Some(urls) = reply.get("covers").and_then(Value::as_object) else {
        return;
    };
    for (id, url) in urls {
        let (Some(path), Some(url)) = (cover_path(id), url.as_str()) else {
            continue;
        };
        if let Ok(bytes) = fetch_bytes(url, 8 * 1024 * 1024) {
            let tmp = path.with_extension("part");
            if write_file(&tmp, &bytes).is_ok() {
                let _ = std::fs::rename(tmp, &path);
            }
        }
    }
}

/// A shop released before planned prices ignores one. Say so before anything
/// uploads, so that a price is never lost without a word.
fn keeps_price(sent: &Value, started: &Value) -> Result<(), String> {
    let kept = ["price_minor", "price_currency"]
        .iter()
        .all(|name| started[*name] == sent[*name]);
    if kept || sent["price_minor"].as_i64().unwrap_or(0) == 0 {
        return Ok(());
    }
    Err("The Shop can't keep a planned price yet. Clear the price to submit without one.".into())
}

fn submit(session: &Session, draft: Value, package: Package) -> Result<String, String> {
    let mut body = draft;
    body["package"] = json!({ "bytes": package.bytes.len(), "sha256": package.sha256 });
    let started = shop_post(session, "/submit/start", &body, false)?;
    keeps_price(&body, &started)?;
    let id = started
        .get("id")
        .and_then(Value::as_str)
        .ok_or("The store did not open a submission.")?
        .to_string();
    let url = started
        .get("upload_url")
        .and_then(Value::as_str)
        .ok_or("The store gave no upload link.")?;
    let native_upload = {
        #[cfg(feature = "native")]
        {
            crate::native_platform::is_native_object_url(url)
        }
        #[cfg(not(feature = "native"))]
        {
            false
        }
    };
    if native_upload {
        #[cfg(feature = "native")]
        crate::native_platform::put_signed(url, &package.bytes)?;
    } else {
        match platform::slow_agent()
            .put(url)
            .set("Content-Type", "application/zip")
            .send_bytes(&package.bytes)
        {
            Ok(_) => {}
            Err(ureq::Error::Status(code, _)) => {
                return Err(format!("The upload was refused ({code})."));
            }
            Err(ureq::Error::Transport(_)) => return Err(Fail::Offline.text()),
        }
    }
    shop_post(session, "/submit/finish", &json!({ "id": id }), true)?;
    Ok(id)
}

/// Fetch a package. `/install` also records that this account owns it, which
/// is what lets them fetch this version again after a newer one replaces it.
fn download(session: &Session, id: &str, route: &str) -> Result<Fetched, String> {
    let info = match shop_post(session, route, &json!({ "id": id }), false) {
        // The service deployed before this one has no `/install`.
        Err(err) if route == "/install" && err == "Not found." => {
            shop_post(session, "/download", &json!({ "id": id }), false)?
        }
        other => other?,
    };
    let url = info
        .get("url")
        .and_then(Value::as_str)
        .ok_or("The store gave no download link.")?;
    let bytes = fetch_bytes(url, MAX_PACKAGE)?;
    let expected = info
        .get("sha256")
        .and_then(Value::as_str)
        .unwrap_or_default();
    if sha256_hex(&bytes) != expected {
        return Err("The download didn't match its checksum. Try again.".into());
    }
    let text = |row: &Value, name: &str| row.get(name).and_then(Value::as_str).map(str::to_string);
    Ok(Fetched {
        bytes,
        version: info.get("version").and_then(Value::as_i64).unwrap_or(1),
        needs: info
            .get("dependencies")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(|row| Some((text(row, "listing_key")?, text(row, "id")?)))
            .collect(),
    })
}

fn review_detail(session: &Session, id: &str) -> Result<(Option<Checks>, Vec<Event>), String> {
    let token = platform::bearer(Some(session)).map_err(Fail::text)?;
    let id = platform::encode(id);
    let checks: Vec<Checks> = platform::rows(
        &token,
        &format!("shop_checks?select=*&submission_id=eq.{id}"),
    )
    .map_err(Fail::text)?;
    let events: Vec<Event> = platform::rows(
        &token,
        &format!("shop_events?select=*&submission_id=eq.{id}&action=neq.installed&order=at.asc"),
    )
    .map_err(Fail::text)?;
    Ok((checks.into_iter().next(), events))
}

/// Take up what changed on disk. A failed add can still have added a rule set
/// it needed, so the list is saved either way.
fn library_changed(library: Library, done: Result<String, String>) -> Apply {
    let read: Vec<Scenario> = library
        .installed
        .iter()
        .filter(|row| row.kind == "scenario")
        .filter_map(|row| crate::catalog::read_scenario(&library.shelf.scenarios.join(&row.file)))
        .collect();
    let books: Vec<Book> = crate::catalog::rules()
        .1
        .into_iter()
        .filter(|book| {
            library
                .installed
                .iter()
                .any(|row| row.kind == "ruleset" && row.local_id == book.id)
        })
        .collect();
    Box::new(move |s: &mut Studio| {
        for scene in read {
            match s.scenarios.iter_mut().find(|row| row.id == scene.id) {
                Some(row) => *row = scene,
                None => s.scenarios.push(scene),
            }
        }
        for book in books {
            match s.books.iter_mut().find(|row| row.id == book.id) {
                Some(row) => *row = book,
                None => s.books.push(book),
            }
        }
        let store = &mut s.platform.store;
        store.working = false;
        store.installed = library.installed;
        save_installed(&store.installed);
        s.refresh_pins();
        s.show_flash(done.unwrap_or_else(|err| err));
    })
}

// ---- Studio ---------------------------------------------------------------------

impl Studio {
    /// Read listings, your submissions and (for admins) the review queue.
    pub fn refresh_store(&mut self, force: bool) {
        let p = &mut self.platform;
        let Some(session) = p.session.clone() else {
            return;
        };
        let store = &mut p.store;
        if store.loading || (!force && store.fetched.is_some_and(|at| at.elapsed() < FRESH)) {
            return;
        }
        store.loading = true;
        let admin = p.admin || session.is_admin_role();
        p.run(move || {
            let result = load(&session, admin);
            if let Ok(loaded) = &result {
                let mut ids: Vec<String> = loaded
                    .listings
                    .iter()
                    .filter(|row| row.has_cover)
                    .map(|row| row.id.clone())
                    .collect();
                ids.extend(
                    loaded
                        .mine
                        .iter()
                        .filter(|row| !row.cover_key.is_empty())
                        .map(|row| row.id.clone()),
                );
                if let Some(queue) = &loaded.queue {
                    ids.extend(
                        queue
                            .iter()
                            .filter(|row| !row.cover_key.is_empty())
                            .map(|row| row.id.clone()),
                    );
                }
                ids.sort();
                ids.dedup();
                fetch_covers(&session, ids);
                if let Ok(token) = platform::bearer(Some(&session)) {
                    crate::listings::fetch_pictures(
                        &token,
                        loaded
                            .listings
                            .iter()
                            .filter_map(|row| row.picture_id.clone()),
                    );
                }
            }
            Box::new(move |s: &mut Studio| {
                let store = &mut s.platform.store;
                store.loading = false;
                store.fetched = Some(Instant::now());
                match result {
                    Ok(loaded) => {
                        store.listings = loaded.listings;
                        store.mine = loaded.mine;
                        if let Some(queue) = loaded.queue {
                            store.queue = queue;
                        }
                        if let Some(reports) = loaded.reports {
                            store.reports = reports;
                        }
                        store.note.clear();
                    }
                    Err(err) => store.note = err,
                }
            }) as Apply
        });
    }

    // -- Selling --

    pub fn open_submit_scenario(&mut self, id: &str) {
        let Some(scene) = self.scenarios.iter().find(|scene| scene.id == id).cloned() else {
            return;
        };
        if scene.built_in {
            self.show_flash("Catalog scenarios can't be sold. Make a copy and make it your own.");
            return;
        }
        self.open_submit(
            "scenario",
            &scene.id,
            &scene.title,
            &crate::platform::first_paragraph(&scene.description),
            &scene.credit,
        );
    }

    pub fn open_submit_ruleset(&mut self, id: &str) {
        let Some(book) = self.books.iter().find(|book| book.id == id).cloned() else {
            return;
        };
        if book.built_in {
            self.show_flash("Catalog rule sets can't be sold. Make a copy and make it your own.");
            return;
        }
        self.open_submit(
            "ruleset",
            &book.id,
            &book.name,
            book.says.trim(),
            &book.credit,
        );
    }

    /// A page has no library folder of its own to pack from or install into, so
    /// it says where that is done and starts nothing.
    fn needs_desktop(&mut self) -> bool {
        if cfg!(target_arch = "wasm32") {
            self.show_flash("Open Studio on your computer to publish or install.");
        }
        cfg!(target_arch = "wasm32")
    }

    pub(crate) fn open_submit(
        &mut self,
        kind: &str,
        item_id: &str,
        title: &str,
        summary: &str,
        credit: &Credits,
    ) {
        if self.needs_desktop() {
            return;
        }
        let me = self.account.name.trim().to_string();
        let credits = if credit.is_empty() {
            Credits::owned_by(&me)
        } else {
            credit.clone()
        };
        let sent = self.platform.store.latest_mine(kind, item_id);
        let summary = sent
            .map(|row| row.summary.trim())
            .filter(|text| !text.is_empty())
            .unwrap_or(summary)
            .to_string();
        let priced = sent.filter(|row| row.price_minor > 0);
        let currency = priced
            .and_then(|row| currency::find(&row.price_currency))
            .unwrap_or_else(|| money::home(&self.account));
        let price = priced
            .map(|row| currency.plain(row.price_minor))
            .unwrap_or_default();
        let previous = sent.map(|row| row.declarations.clone());
        let declared = |key: &str| {
            previous
                .as_ref()
                .and_then(|d| d.get(key))
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        };
        let ai_use = AI_USES
            .iter()
            .position(|(id, _)| *id == declared("ai_use"))
            .unwrap_or(0);
        self.platform.store.submit = Some(SubmitDraft {
            kind: kind.into(),
            item_id: item_id.into(),
            title: TextEdit::new(title),
            summary: TextEdit::new(&summary),
            price: TextEdit::new(&price),
            currency,
            designer: TextEdit::new(&credits.designer),
            author: TextEdit::new(&credits.author),
            publisher: TextEdit::new(&credits.publisher),
            developer: TextEdit::new(&credits.developer),
            owns_rights: false,
            ai_use,
            ai_details: TextEdit::new(&declared("ai_details")),
            sources: TextEdit::new(&declared("sources")),
            credits_sources: false,
            accepts_terms: false,
            stage: String::new(),
            error: String::new(),
            sending: false,
        });
        self.refresh_store(false);
    }

    pub fn close_submit(&mut self) {
        if self
            .platform
            .store
            .submit
            .as_ref()
            .is_some_and(|draft| draft.sending)
        {
            return;
        }
        self.platform.store.submit = None;
    }

    /// Save the submit sheet's title, description and credits in the item being sent.
    fn keep_listing_words(&mut self, scenarios: &Path) -> Result<(), String> {
        let Some(draft) = self.platform.store.submit.as_ref() else {
            return Ok(());
        };
        if draft.kind == "scenario" {
            let Some(at) = self.scenarios.iter().position(|s| s.id == draft.item_id) else {
                return Ok(());
            };
            let mut scene = self.scenarios[at].clone();
            if !draft.carry_into(&mut scene.title, &mut scene.description, &mut scene.credit) {
                return Ok(());
            }
            let reply = crate::catalog::apply_board_in(&scene, false, false, scenarios)?;
            if reply["ok"] != true {
                let issues = reply["issues"].as_array().into_iter().flatten();
                return Err(issues
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(" "));
            }
            self.scenarios[at] = crate::catalog::read_scenario(&scenarios.join(&scene.file))
                .ok_or("The saved scenario did not open again.")?;
        } else {
            let Some(at) = self.books.iter().position(|b| b.id == draft.item_id) else {
                return Ok(());
            };
            let mut book = self.books[at].clone();
            if !draft.carry_into(&mut book.name, &mut book.says, &mut book.credit) {
                return Ok(());
            }
            self.books[at] = crate::catalog::save_rules(&book, false)?;
        }
        self.load_fields();
        Ok(())
    }

    pub fn send_submission(&mut self) {
        let Some(session) = self.platform.session.clone() else {
            self.show_flash("Sign in to submit to the store.");
            return;
        };
        let Some(draft) = self.platform.store.submit.as_ref() else {
            return;
        };
        if draft.sending {
            return;
        }
        let checked = draft
            .declarations()
            .and_then(|value| Ok((value, draft.currency.read(&draft.price.text)?)));
        let (declarations, price) = match checked {
            Ok(checked) => checked,
            Err(err) => {
                if let Some(draft) = self.platform.store.submit.as_mut() {
                    draft.error = err;
                }
                return;
            }
        };
        let (kind, item_id) = (draft.kind.clone(), draft.item_id.clone());
        let dirty_here = self.dirty
            && match kind.as_str() {
                "scenario" => self.scenario.as_deref() == Some(item_id.as_str()),
                _ => self.book.as_deref() == Some(item_id.as_str()),
            };
        let packaged = if dirty_here {
            Err("Save your changes first, then submit.".to_string())
        } else if let Err(err) = self.keep_listing_words(&crate::hold::scenarios_dir()) {
            Err(format!("The title and credits were not saved. {err}"))
        } else if kind == "scenario" {
            self.scenarios
                .iter()
                .find(|scene| scene.id == item_id)
                .ok_or("Scenario not found.".to_string())
                .and_then(|scene| {
                    let needs = self.ruleset_needs(&scene.ruleset, &session.user_id)?;
                    package_scenario(&scenario_source(scene), &needs, &shelf(), &picture, &|id| {
                        self.built_in_ruleset(id)
                    })
                })
        } else {
            self.books
                .iter()
                .find(|book| book.id == item_id)
                .ok_or("Rule set not found.".to_string())
                .and_then(|book| {
                    let source = Source {
                        id: book.id.clone(),
                        title: book.name.clone(),
                        file: format!("{}.json", book.id),
                        art: book.art.clone(),
                        ruleset: String::new(),
                    };
                    package_ruleset(&source, &shelf(), &picture)
                })
        };
        let Some(draft) = self.platform.store.submit.as_mut() else {
            return;
        };
        let package = match packaged {
            Ok(package) => package,
            Err(err) => {
                draft.error = err;
                return;
            }
        };
        let body = json!({
            "kind": kind,
            "item_id": item_id,
            "title": draft.title.text.trim(),
            "summary": draft.summary.text.trim(),
            "price_minor": price,
            "price_currency": draft.currency.code,
            "credits": draft.credits(),
            "declarations": declarations,
        });
        draft.error.clear();
        draft.sending = true;
        draft.stage = if package.skipped.is_empty() {
            format!(
                "Uploading {} files and running the store checks…",
                package.files
            )
        } else {
            format!(
                "Uploading {} files (left out {}: not allowed in the store)…",
                package.files,
                package.skipped.join(", ")
            )
        };
        self.platform.run(move || {
            let result = submit(&session, body, package);
            Box::new(move |s: &mut Studio| {
                if let Some(draft) = s.platform.store.submit.as_mut() {
                    draft.sending = false;
                    draft.stage.clear();
                }
                match result {
                    Ok(_) => {
                        s.platform.store.submit = None;
                        s.show_flash("Submitted for review. We'll show the result here.");
                        s.refresh_store(true);
                    }
                    Err(err) => {
                        if let Some(draft) = s.platform.store.submit.as_mut() {
                            draft.error = err;
                        }
                    }
                }
            }) as Apply
        });
    }

    pub fn withdraw_submission(&mut self, id: &str) {
        let Some(session) = self.platform.session.clone() else {
            return;
        };
        let id = id.to_string();
        self.platform.store.working = true;
        self.platform.run(move || {
            let result = shop_post(&session, "/submit/withdraw", &json!({ "id": id }), false);
            Box::new(move |s: &mut Studio| {
                s.platform.store.working = false;
                match result {
                    Ok(_) => {
                        s.platform.store.submit = None;
                        s.show_flash("Withdrawn from the store.");
                        s.refresh_store(true);
                    }
                    Err(err) => s.show_flash(err),
                }
            }) as Apply
        });
    }

    // -- Buying --

    pub fn pick_community(&mut self, id: &str) {
        self.shop_pick = None;
        self.platform.store.pick = Some(id.to_string());
        self.refresh_pins();
    }

    fn built_in_ruleset(&self, id: &str) -> bool {
        self.books.iter().any(|book| book.id == id && book.built_in)
    }

    /// The Shop listing a scenario's rule set comes from. A built-in one needs
    /// no listing.
    fn ruleset_needs(&self, ruleset: &str, me: &str) -> Result<Vec<Dependency>, String> {
        if ruleset.is_empty() || self.built_in_ruleset(ruleset) {
            return Ok(Vec::new());
        }
        let store = &self.platform.store;
        let title = self
            .books
            .iter()
            .find(|book| book.id == ruleset)
            .map_or(ruleset, |book| book.name.as_str())
            .to_string();
        let need = |item_id: &str, listing_key: String, version: i64| Dependency {
            kind: "ruleset".into(),
            item_id: item_id.into(),
            listing_key,
            version,
            id: ruleset.into(),
            title: title.clone(),
        };
        if let Some(row) = store
            .installed
            .iter()
            .find(|row| row.kind == "ruleset" && row.local_id == ruleset && !row.item_id.is_empty())
        {
            return Ok(vec![need(
                &row.item_id,
                row.listing_key.clone(),
                row.version,
            )]);
        }
        let approved = store
            .mine
            .iter()
            .filter(|row| {
                row.kind == "ruleset" && row.item_id == ruleset && row.status == "approved"
            })
            .map(|row| row.version)
            .max()
            .ok_or_else(|| {
                format!(
                    "This plays on your rule set {title}. Submit that first. \
                     Once it is approved, submit the scenario."
                )
            })?;
        Ok(vec![need(
            ruleset,
            listing_key(me, "ruleset", ruleset),
            approved,
        )])
    }

    fn library(&self) -> Library {
        let store = &self.platform.store;
        Library {
            shelf: shelf(),
            installed: store.installed.clone(),
            listed: store
                .listings
                .iter()
                .map(|row| (row.listing_key.clone(), row.id.clone()))
                .collect(),
            scenario_ids: self.scenarios.iter().map(|row| row.id.clone()).collect(),
            ruleset_ids: self.books.iter().map(|book| book.id.clone()).collect(),
            built_in: self
                .books
                .iter()
                .filter(|book| book.built_in)
                .map(|book| book.id.clone())
                .collect(),
        }
    }

    /// Add an approved community item (or try one under review, for admins).
    pub fn install_community(&mut self, submission_id: &str) {
        if self.needs_desktop() {
            return;
        }
        let Some(session) = self.platform.session.clone() else {
            return;
        };
        let store = &self.platform.store;
        let want = if let Some(listing) = store.listing(submission_id) {
            Wanted {
                submission_id: listing.id.clone(),
                listing_key: listing.listing_key.clone(),
                kind: listing.kind.clone(),
                item_id: listing.item_id.clone(),
                title: listing.title.clone(),
                least: 1,
                route: "/install",
            }
        } else if let Some(row) = store.queue.iter().find(|row| row.id == submission_id) {
            Wanted {
                submission_id: row.id.clone(),
                listing_key: format!("review:{}", row.id),
                kind: row.kind.clone(),
                item_id: row.item_id.clone(),
                title: row.title.clone(),
                least: 1,
                route: "/download",
            }
        } else {
            return;
        };
        if store.working {
            return;
        }
        let mut library = self.library();
        self.platform.store.working = true;
        self.show_flash(format!("Adding {}…", want.title));
        self.platform.run(move || {
            let result = library.add(&want, &|id, route| download(&session, id, route));
            let done = result.map(|_| format!("{} is in your library.", want.title));
            library_changed(library, done)
        });
    }

    /// Put an earlier version kept on this computer back in the library.
    /// Saved campaigns stay on the version they were started on.
    pub fn roll_back_community(&mut self, listing_key: &str, version: i64) {
        if self.platform.store.working {
            return;
        }
        let mut library = self.library();
        let key = listing_key.to_string();
        self.platform.store.working = true;
        self.platform.run(move || {
            let result = library.roll_back(&key, version);
            let done = result.map(|row| format!("{} is back to version {version}.", row.title));
            library_changed(library, done)
        });
    }

    /// Read which version each installed scenario's saved campaign plays, and
    /// which earlier versions are still here.
    pub fn refresh_pins(&mut self) {
        let shelf = shelf();
        let store = &mut self.platform.store;
        store.kept = store
            .installed
            .iter()
            .map(|row| {
                let mut versions = shelf.versions(&row.listing_key);
                versions.retain(|version| *version != row.version);
                (row.listing_key.clone(), versions)
            })
            .collect();
        #[cfg(not(target_arch = "wasm32"))]
        {
            let database = crate::table::campaign_database();
            store.pins = store
                .installed
                .iter()
                .filter(|row| row.kind == "scenario")
                .filter_map(|row| {
                    let saved = enedi_core::library::saved_campaign(&database, &row.local_id)?;
                    let pin = enedi_core::packages::campaign_pin(&saved)?;
                    Some((row.listing_key.clone(), pin))
                })
                .collect();
        }
    }

    /// Move the saved campaign of an installed scenario to the installed
    /// version. A refusal leaves the campaign on the version it had.
    pub fn upgrade_campaign(&mut self, listing_key: &str) {
        #[cfg(not(target_arch = "wasm32"))]
        {
            let store = &self.platform.store;
            let Some(row) = store
                .installed
                .iter()
                .find(|row| row.listing_key == listing_key)
                .cloned()
            else {
                return;
            };
            if self
                .desk
                .as_ref()
                .is_some_and(|desk| desk.scenario_id == row.local_id)
                || crate::table::launching()
            {
                self.show_flash("Close the table before changing this campaign's version.");
                return;
            }
            let moved = crate::native_table::upgrade_campaign(
                &crate::table::campaign_database(),
                &row,
                &store.installed,
                &shelf(),
            );
            self.refresh_pins();
            self.show_flash(match moved {
                Ok(()) => format!("Your campaign now plays version {}.", row.version),
                Err(err) => err,
            });
        }
        #[cfg(target_arch = "wasm32")]
        let _ = listing_key;
    }

    /// Open what an installed community item became on this machine.
    pub fn open_installed(&mut self, listing_key: &str) {
        let Some(row) = self
            .platform
            .store
            .installed
            .iter()
            .find(|row| row.listing_key == listing_key)
            .cloned()
        else {
            return;
        };
        if row.kind == "scenario" {
            self.pick_table_scenario(&row.local_id);
            self.show_play();
        } else {
            self.show_my_rules();
            self.open_rules_book(&row.local_id);
        }
    }

    // -- Reports --

    pub fn open_report(&mut self, submission_id: &str) {
        let Some(listing) = self.platform.store.listing(submission_id) else {
            return;
        };
        self.platform.store.report = Some(ReportDraft {
            submission_id: listing.id.clone(),
            title: listing.title.clone(),
            reason: None,
            details: TextEdit::new(""),
            error: String::new(),
            sending: false,
        });
    }

    pub fn close_report(&mut self) {
        self.platform.store.report = None;
    }

    pub fn send_report(&mut self) {
        let Some(session) = self.platform.session.clone() else {
            return;
        };
        let Some(draft) = self.platform.store.report.as_mut() else {
            return;
        };
        if draft.sending {
            return;
        }
        let Some(reason) = draft
            .reason
            .and_then(|at| REASONS.get(at))
            .map(|(id, _)| *id)
        else {
            draft.error = "Choose what's wrong.".into();
            return;
        };
        let details = draft.details.text.trim().to_string();
        if reason == "other" && details.chars().count() < 10 {
            draft.error = "Tell us what's wrong.".into();
            return;
        }
        draft.error.clear();
        draft.sending = true;
        let body =
            json!({ "submission_id": draft.submission_id, "reason": reason, "details": details });
        self.platform.run(move || {
            let result = platform::bearer(Some(&session))
                .map_err(Fail::text)
                .and_then(|token| {
                    let reply = platform::rest("POST", "shop_reports", &token, Some(&body))
                        .map_err(Fail::text)?;
                    if reply.ok() {
                        Ok(())
                    } else if reply.code() == "23505" {
                        Err("You've already reported this. An admin will look at it.".into())
                    } else {
                        Err(reply.refusal("Enedi could not send the report").text())
                    }
                });
            Box::new(move |s: &mut Studio| match result {
                Ok(()) => {
                    s.platform.store.report = None;
                    s.show_flash("Thanks. An admin will review your report.");
                }
                Err(err) => {
                    if let Some(draft) = s.platform.store.report.as_mut() {
                        draft.sending = false;
                        draft.error = err;
                    }
                }
            }) as Apply
        });
    }

    // -- Review (admins) --

    pub fn show_review(&mut self) {
        if !self.platform.admin {
            self.show_news();
            return;
        }
        self.enter_surface(Surface::Review);
        self.refresh_store(true);
    }

    pub fn set_review_tab(&mut self, tab: ReviewTab) {
        let store = &mut self.platform.store;
        store.review_tab = tab;
        store.review_pick = None;
        store.catalog_pick = None;
        store.editing = None;
        store.checks = None;
        store.events.clear();
        store.confirm = None;
    }

    /// Open something from Enedi's own catalog. There is nothing to decide on it.
    pub fn pick_review_catalog(&mut self, key: &str) {
        self.set_review_tab(ReviewTab::Approved);
        self.platform.store.catalog_pick = Some(key.to_string());
    }

    pub fn pick_review(&mut self, id: &str) {
        let store = &mut self.platform.store;
        store.review_pick = Some(id.to_string());
        store.catalog_pick = None;
        store.editing = None;
        store.checks = None;
        store.events.clear();
        store.confirm = None;
        store.review_message.clear();
        store.review_note = TextEdit::new("");
        if let Some(row) = store.queue.iter().find(|row| row.id == id) {
            if store.review_tab == ReviewTab::Reports || !store.review_tab.holds(&row.status) {
                store.review_tab = ReviewTab::ALL
                    .into_iter()
                    .find(|tab| tab.holds(&row.status))
                    .unwrap_or(store.review_tab);
            }
        }
        let Some(session) = self.platform.session.clone() else {
            return;
        };
        let id = id.to_string();
        self.platform.run(move || {
            let result = review_detail(&session, &id);
            Box::new(move |s: &mut Studio| {
                let store = &mut s.platform.store;
                if store.review_pick.as_deref() != Some(id.as_str()) {
                    return;
                }
                match result {
                    Ok((checks, events)) => {
                        store.checks = checks;
                        store.events = events;
                    }
                    Err(err) => store.review_message = err,
                }
            }) as Apply
        });
    }

    /// Approve, request changes, reject or remove the open submission.
    pub fn review_action(&mut self, action: &str) {
        let Some(session) = self.platform.session.clone() else {
            return;
        };
        let store = &mut self.platform.store;
        let Some(id) = store.review_pick.clone() else {
            return;
        };
        if store.working {
            return;
        }
        let note = store.review_note.text.trim().to_string();
        if action != "approve" && note.chars().count() < 5 {
            store.review_message =
                "Write a note for the seller first. They see it with the result.".into();
            return;
        }
        if matches!(action, "reject" | "remove") && store.confirm.as_deref() != Some(action) {
            store.confirm = Some(action.to_string());
            return;
        }
        store.working = true;
        store.confirm = None;
        store.review_message = "Saving…".into();
        let action = action.to_string();
        self.platform.run(move || {
            let result = shop_post(
                &session,
                "/admin/review",
                &json!({ "id": id, "action": action, "note": note }),
                false,
            );
            Box::new(move |s: &mut Studio| {
                let store = &mut s.platform.store;
                store.working = false;
                match result {
                    Ok(reply) => {
                        let status = reply
                            .get("status")
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                            .to_string();
                        store.review_message.clear();
                        store.review_note = TextEdit::new("");
                        if let Some(row) = store.queue.iter_mut().find(|row| row.id == id) {
                            row.status = status.clone();
                        }
                        s.show_flash(format!("Marked {}.", status_label(&status).to_lowercase()));
                        s.refresh_store(true);
                        s.pick_review(&id);
                    }
                    Err(err) => store.review_message = err,
                }
            }) as Apply
        });
    }

    pub fn cancel_review_confirm(&mut self) {
        self.platform.store.confirm = None;
    }

    pub fn recheck_submission(&mut self) {
        let Some(session) = self.platform.session.clone() else {
            return;
        };
        let store = &mut self.platform.store;
        let Some(id) = store.review_pick.clone() else {
            return;
        };
        if store.working {
            return;
        }
        store.working = true;
        store.review_message = "Running the checks again…".into();
        self.platform.run(move || {
            let result = shop_post(&session, "/admin/recheck", &json!({ "id": id }), true);
            Box::new(move |s: &mut Studio| {
                s.platform.store.working = false;
                match result {
                    Ok(_) => {
                        s.platform.store.review_message = "Checks updated.".into();
                        s.refresh_store(true);
                        s.pick_review(&id);
                    }
                    Err(err) => s.platform.store.review_message = err,
                }
            }) as Apply
        });
    }

    /// Hand the package's signed link to the browser for a manual look.
    pub fn download_submission(&mut self) {
        let Some(session) = self.platform.session.clone() else {
            return;
        };
        let Some(id) = self.platform.store.review_pick.clone() else {
            return;
        };
        self.platform.run(move || {
            let result = shop_post(&session, "/download", &json!({ "id": id }), false);
            Box::new(move |s: &mut Studio| match result {
                Ok(reply) => match reply.get("url").and_then(Value::as_str) {
                    Some(url) => s.open_news_link(url),
                    None => s.show_flash("The store gave no download link."),
                },
                Err(err) => s.show_flash(err),
            }) as Apply
        });
    }

    /// Close a report: `resolved` (acted on) or `dismissed` (nothing wrong).
    pub fn resolve_report(&mut self, report_id: &str, status: &str) {
        let Some(session) = self.platform.session.clone() else {
            return;
        };
        let note = self.platform.store.review_note.text.trim().to_string();
        let body = json!({
            "status": status,
            "resolution": note,
            "resolved_by": session.user_id,
            "resolved_at": platform::iso_now(),
        });
        let path = format!("shop_reports?id=eq.{}", platform::encode(report_id));
        self.platform.store.working = true;
        self.platform.run(move || {
            let result = platform::bearer(Some(&session))
                .map_err(Fail::text)
                .and_then(|token| {
                    let reply =
                        platform::rest("PATCH", &path, &token, Some(&body)).map_err(Fail::text)?;
                    if reply.ok() {
                        Ok(())
                    } else {
                        Err(reply.refusal("Enedi could not update the report").text())
                    }
                });
            Box::new(move |s: &mut Studio| {
                s.platform.store.working = false;
                match result {
                    Ok(()) => {
                        s.show_flash("Report closed.");
                        s.refresh_store(true);
                    }
                    Err(err) => s.show_flash(err),
                }
            }) as Apply
        });
    }

    /// Deliver store data as if it had just loaded (tests and snapshot scenes).
    pub fn seed_store(
        &mut self,
        listings: Vec<Listing>,
        mine: Vec<Submission>,
        queue: Vec<Submission>,
        reports: Vec<Report>,
    ) {
        let store = &mut self.platform.store;
        store.listings = listings;
        store.mine = mine;
        store.queue = queue;
        store.reports = reports;
        store.loading = false;
        store.fetched = Some(Instant::now());
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use enedi_core::library::{Placement, install_scenario, unpack};

    #[test]
    fn the_listing_words_are_saved_in_the_scenario_that_is_sent() {
        let root = std::env::temp_dir().join(format!("studio-listing-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let file = root.join("untitled-scenario.yaml");
        std::fs::write(
            &file,
            "id: untitled-scenario\ntitle: Untitled scenario\nruleset: dicebound\nstarting_location: start\nlocations:\n- id: start\n  name: Bedroom\nauthor: Justin\n",
        )
        .unwrap();
        let mut s = Studio::sample();
        s.scenarios
            .push(crate::catalog::read_scenario(&file).unwrap());
        s.open_submit_scenario("untitled-scenario");
        let draft = s.platform.store.submit.as_mut().unwrap();
        assert_eq!(draft.title.text, "Untitled scenario");
        draft.title = TextEdit::new("Test Scenario");
        draft.summary = TextEdit::new("Five rooms and a locked door.");
        draft.designer = TextEdit::new("Mira");
        s.keep_listing_words(&root).unwrap();

        let saved = crate::catalog::read_scenario(&file).unwrap();
        assert_eq!(saved.title, "Test Scenario");
        assert_eq!(saved.description, "Five rooms and a locked door.");
        assert_eq!(saved.credit.designer, "Mira");
        assert_eq!(saved.credit.author, "Justin");
        assert_eq!(saved.places[0].name, "Bedroom");
        let held = s.scenarios.iter().find(|row| row.id == saved.id).unwrap();
        assert_eq!(held.title, "Test Scenario");

        // A shorter pitch in the Shop leaves the scenario's own description alone,
        // and is still there when the sheet is opened again.
        let draft = s.platform.store.submit.as_mut().unwrap();
        draft.summary = TextEdit::new("Escape the house.");
        let before = std::fs::read(&file).unwrap();
        s.keep_listing_words(&root).unwrap();
        assert_eq!(std::fs::read(&file).unwrap(), before);
        s.platform.store.mine.push(Submission {
            kind: "scenario".into(),
            item_id: "untitled-scenario".into(),
            status: "pending".into(),
            summary: "Escape the house.".into(),
            ..Submission::default()
        });
        s.open_submit_scenario("untitled-scenario");
        let draft = s.platform.store.submit.as_ref().unwrap();
        assert_eq!(draft.title.text, "Test Scenario");
        assert_eq!(draft.summary.text, "Escape the house.");
        assert_eq!(draft.designer.text, "Mira");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn declarations_are_required_before_anything_uploads() {
        let mut draft = SubmitDraft {
            kind: "scenario".into(),
            item_id: "fog".into(),
            title: TextEdit::new("Fog"),
            summary: TextEdit::new(""),
            price: TextEdit::new(""),
            currency: currency::fallback(),
            designer: TextEdit::new(""),
            author: TextEdit::new("Mira"),
            publisher: TextEdit::new(""),
            developer: TextEdit::new(""),
            owns_rights: false,
            ai_use: 1,
            ai_details: TextEdit::new(""),
            sources: TextEdit::new(""),
            credits_sources: false,
            accepts_terms: false,
            stage: String::new(),
            error: String::new(),
            sending: false,
        };
        assert!(
            draft
                .declarations()
                .unwrap_err()
                .contains("hold the rights")
        );
        draft.owns_rights = true;
        assert!(draft.declarations().unwrap_err().contains("AI tools"));
        draft.ai_details = TextEdit::new("Cover painted over an AI sketch");
        draft.credits_sources = true;
        assert!(draft.declarations().unwrap_err().contains("content rules"));
        draft.accepts_terms = true;
        let value = draft.declarations().unwrap();
        assert_eq!(value["ai_use"], "assisted");
        draft.author = TextEdit::new("");
        assert!(draft.declarations().unwrap_err().contains("Credit"));
    }

    /// Full round trip against the live store. Needs a verified admin test account:
    /// DM_LIVE_EMAIL, DM_LIVE_PASSWORD_FILE, DM_PLATFORM_SHOP, and DM_CONTENT pointing at scratch content.
    #[test]
    #[ignore]
    fn live_submit_review_and_install() {
        assert!(
            std::env::var("DM_PLATFORM_SHOP").is_ok_and(|url| !url.is_empty()),
            "live store needs DM_PLATFORM_SHOP"
        );
        let email = std::env::var("DM_LIVE_EMAIL").expect("DM_LIVE_EMAIL");
        let password = std::fs::read_to_string(
            std::env::var("DM_LIVE_PASSWORD_FILE").expect("DM_LIVE_PASSWORD_FILE"),
        )
        .unwrap();
        assert!(
            std::env::var("DM_CONTENT").is_ok_and(|dir| dir.starts_with("/tmp/")),
            "run against scratch content only"
        );
        let session = platform::live_sign_in(&email, password.trim()).expect("sign in");
        assert!(
            session.is_admin_role(),
            "the test account reviews its own submission"
        );

        let dir = crate::hold::scenarios_dir();
        let library_art =
            crate::audio::beside_kind(crate::assets::LIBRARY, "art").expect("library art shelf");
        let picture = std::fs::read_dir(&library_art)
            .unwrap()
            .flatten()
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .find(|name| {
                name.rsplit_once('.')
                    .is_some_and(|(_, ext)| ["png", "jpg", "webp"].contains(&ext))
            })
            .expect("a library picture");
        let yaml = format!(
            "id: store-probe\ntitle: The Lamplighter's Debt\nruleset: ember-lite\nart: library.yaml|{picture}\n\
             description: |\n  A lamplighter owes a debt to the river spirits and the town must decide whether to pay it.\n  \
             The players walk the flooded lanes at dusk, bargaining with ferrymen and listening for the bell beneath the water.\n\
             starting_location: quay\nlocations:\n  - id: quay\n    name: The Low Quay\n    \
             description: Lanterns sway over black water while the ferrymen wait for payment.\n"
        );
        std::fs::write(dir.join("store-probe.yaml"), yaml).unwrap();
        let scene = crate::catalog::read_scenario(&dir.join("store-probe.yaml"))
            .expect("probe scenario reads");

        let package = package_scenario(
            &scenario_source(&scene),
            &[],
            &shelf(),
            &super::picture,
            &|_| true,
        )
        .expect("package");
        let unpacked = unpack(&package.bytes).unwrap();
        let names: Vec<&str> = unpacked
            .files
            .iter()
            .map(|(name, _)| name.as_str())
            .collect();
        assert!(
            names.contains(&format!("store-probe.art/{picture}").as_str()),
            "borrowed art travels: {names:?}"
        );
        let main = String::from_utf8_lossy(
            &unpacked
                .files
                .iter()
                .find(|(name, _)| name == "store-probe.yaml")
                .unwrap()
                .1,
        )
        .into_owned();
        assert!(
            main.contains(&format!("store-probe.yaml|{picture}")),
            "{main}"
        );

        let body = json!({
            "kind": "scenario",
            "item_id": scene.id,
            "title": scene.title,
            "summary": "Live test submission.",
            "credits": { "designer": "Store Probe" },
            "declarations": {
                "owns_rights": true, "ai_use": "none", "ai_details": "", "sources": "",
                "credits_sources": true, "accepts_terms": true
            },
        });
        let id = submit(&session, body, package).expect("submit");
        let loaded = load(&session, true).expect("load");
        let mine = loaded
            .mine
            .iter()
            .find(|row| row.id == id)
            .expect("listed under mine");
        assert_eq!(mine.status, "pending");
        assert!(
            loaded
                .queue
                .as_ref()
                .unwrap()
                .iter()
                .any(|row| row.id == id),
            "admins see it in the queue"
        );
        let (checks, _) = review_detail(&session, &id).expect("checks");
        let checks = checks.expect("checks ran");
        assert!(
            !checks.flags.is_empty(),
            "at least the seller and AI notes are flagged"
        );
        eprintln!(
            "risk {} · flags {:?}",
            mine.risk,
            checks
                .flags
                .iter()
                .map(|f| f.code.as_str())
                .collect::<Vec<_>>()
        );

        shop_post(
            &session,
            "/admin/review",
            &json!({ "id": id, "action": "approve", "note": "" }),
            false,
        )
        .expect("approve");
        let loaded = load(&session, true).expect("load");
        let listing = loaded
            .listings
            .iter()
            .find(|row| row.id == id)
            .expect("approved work is listed");
        assert!(!listing.listing_key.is_empty());
        assert!(listing.has_cover, "the cover was stored");

        let got = download(&session, &id, "/install").expect("download");
        let package = unpack(&got.bytes).unwrap();
        let installs =
            std::env::temp_dir().join(format!("enedi-live-install-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&installs);
        let placement = Placement {
            stem: "store-probe-community".into(),
            id: "store-probe-community".into(),
        };
        let file = install_scenario(&package, &placement, &[], &installs).expect("install");
        let installed =
            crate::catalog::read_scenario(&installs.join(&file)).expect("installed scenario reads");
        assert_eq!(installed.id, "store-probe-community");
        assert_eq!(installed.title, "The Lamplighter's Debt");
        assert!(
            installs
                .join(format!("store-probe-community.art/{picture}"))
                .is_file()
        );

        shop_post(
            &session,
            "/admin/review",
            &json!({ "id": id, "action": "remove", "note": "Live test cleanup." }),
            false,
        )
        .expect("remove");
        let loaded = load(&session, true).expect("load");
        assert!(
            !loaded.listings.iter().any(|row| row.id == id),
            "removed work leaves the Shop"
        );
        let _ = std::fs::remove_dir_all(&installs);
        let _ = std::fs::remove_file(dir.join("store-probe.yaml"));
    }

    #[test]
    fn a_shop_that_drops_the_price_is_refused_before_the_upload() {
        let sent = json!({ "price_minor": 450, "price_currency": "GBP" });
        let kept = json!({ "id": "a", "price_minor": 450, "price_currency": "GBP" });
        assert!(keeps_price(&sent, &kept).is_ok());
        let err = keeps_price(&sent, &json!({ "id": "a" })).unwrap_err();
        assert!(err.contains("planned price"), "{err}");
        assert!(
            keeps_price(
                &json!({ "price_minor": 0, "price_currency": "GBP" }),
                &json!({ "id": "a" })
            )
            .is_ok()
        );
    }

    #[test]
    fn rows_parse_from_the_data_api() {
        let listing: Vec<Listing> = serde_json::from_str(
            r#"[{"id":"a","kind":"scenario","item_id":"fog","title":"Fog","summary":"","credits":{"designer":"Mira"},
                "version":2,"owner_name":"Mira","package_bytes":10,"package_sha256":"x","has_cover":true,
                "approved_at":"2026-12-10T00:00:00+00:00","listing_key":"k"}]"#,
        )
        .unwrap();
        assert_eq!(listing[0].credits.designer, "Mira");
        let checks: Vec<Checks> = serde_json::from_str(
            r#"[{"submission_id":"a","flags":[{"level":"high","code":"copied_text","message":"m"}],
                "duplicates":[{"source":"catalog","key":"k","title":"Ember","same_files":["a.png"],"similar_images":[],"text_similarity":1}],
                "ai":{"error":"x"},"seller":{},"fingerprint":{"preview":"The lantern"},"ran_at":"2026"}]"#,
        )
        .unwrap();
        assert_eq!(checks[0].duplicates[0].text_similarity, 1.0);
        assert_eq!(checks[0].preview(), "The lantern");
        assert_eq!(status_label("changes_requested"), "Changes requested");
    }
}
