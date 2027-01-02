//! The Enedi platform: the News feed, Enedi accounts, and the admin editor's writes.
//!
//! Content lives in Neon Postgres behind the Data API; accounts are Neon Auth.
//! Every call runs on a worker thread and reports back through one channel that
//! `take_platform` drains from the app's poll. Neon Auth supplies role, banned,
//! and email verification. `enedi_platform::accounts` decides admin and listing
//! access. Row-level security in the database remains the write guard; `admin`
//! here chooses which controls to show. Schema and the social sync function:
//! `platform/` at the repo root.

use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::io::Read;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Mutex, OnceLock};
use std::time::Duration;
use web_time::{Instant, SystemTime, UNIX_EPOCH};

use rune::TextEdit;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

#[cfg(not(feature = "native"))]
use crate::keyring;
use crate::model::Studio;
#[cfg(not(feature = "native"))]
use crate::ureq;

const AUTH_URL: &str =
    "https://ep-orange-violet-bgpbc8fe.neonauth.c-9.eu-central-1.aws.neon.tech/enedi/auth";
const REST_URL: &str =
    "https://ep-orange-violet-bgpbc8fe.apirest.c-9.eu-central-1.aws.neon.tech/enedi/rest/v1";
const SYNC_URL: &str =
    "https://br-falling-salad-bge6drs1-socialsync.compute.c-9.eu-central-1.aws.neon.tech/";
const SHOP_URL: &str =
    "https://br-falling-salad-bge6drs1-shop.compute.c-9.eu-central-1.aws.neon.tech";
/// Neon Auth checks the Origin header, and trusts localhost origins.
const ORIGIN: &str = "http://localhost";
const SESSION_COOKIE: &str = "__Secure-neon-auth.session_token";
const KEY_SERVICE: &str = "com.dungeonmaster.studio";
const KEY_SESSION: &str = "enedi-session";
/// Opening News reuses a feed younger than this.
const FRESH: Duration = Duration::from_secs(300);
/// Neon Auth JWTs last 15 minutes and anonymous ones an hour; refresh well before.
const USER_TOKEN_TTL: Duration = Duration::from_secs(10 * 60);
const ANON_TOKEN_TTL: Duration = Duration::from_secs(45 * 60);
const IMAGE_LIMIT: u64 = 6 * 1024 * 1024;

pub(crate) fn auth_url() -> String {
    std::env::var("DM_PLATFORM_AUTH").unwrap_or_else(|_| AUTH_URL.into())
}

pub(crate) fn rest_url() -> String {
    std::env::var("DM_PLATFORM_REST").unwrap_or_else(|_| REST_URL.into())
}

pub(crate) fn sync_url() -> String {
    std::env::var("DM_PLATFORM_SYNC").unwrap_or_else(|_| SYNC_URL.into())
}

pub(crate) fn shop_url() -> String {
    std::env::var("DM_PLATFORM_SHOP").unwrap_or_else(|_| SHOP_URL.into())
}

pub const KINDS: [(&str, &str); 4] = [
    ("news", "News"),
    ("update", "Update"),
    ("event", "Event"),
    ("release", "Release"),
];

pub const PLATFORMS: [(&str, &str); 6] = [
    ("x", "X"),
    ("bluesky", "Bluesky"),
    ("discord", "Discord"),
    ("youtube", "YouTube"),
    ("instagram", "Instagram"),
    ("tiktok", "TikTok"),
];

pub fn kind_name(id: &str) -> &str {
    KINDS
        .iter()
        .find(|(key, _)| *key == id)
        .map_or(id, |(_, name)| name)
}

pub fn platform_name(id: &str) -> &str {
    PLATFORMS
        .iter()
        .find(|(key, _)| *key == id)
        .map_or(id, |(_, name)| name)
}

/// What the sync function needs in `source_id`, per platform.
pub fn source_hint(platform: &str) -> (&'static str, &'static str) {
    match platform {
        "x" => (
            "Handle",
            "Optional user id. Found from the handle on first sync.",
        ),
        "bluesky" => (
            "Handle",
            "Optional. The handle is enough (name.bsky.social).",
        ),
        "discord" => (
            "Handle",
            "Channel id to mirror (Developer Mode → Copy Channel ID).",
        ),
        "youtube" => (
            "Handle",
            "Optional channel id (UC…). Found from the @handle on first sync.",
        ),
        "instagram" => (
            "Handle",
            "Optional Instagram user id. Defaults to the token's account.",
        ),
        "tiktok" => ("Handle", "Not needed. The TikTok token picks the account."),
        _ => ("Handle", ""),
    }
}

/// Where "Follow" goes: the saved profile link, else the profile page for the handle.
/// Discord has no public profile page, so it needs a saved invite link.
pub fn follow_url(account: &SocialAccount) -> Option<String> {
    if account.profile_url.starts_with("https://") {
        return Some(account.profile_url.clone());
    }
    let handle = account.handle.trim().trim_start_matches('@');
    if handle.is_empty()
        || !handle
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "._-".contains(c))
    {
        return None;
    }
    match account.platform.as_str() {
        "x" => Some(format!("https://x.com/{handle}")),
        "bluesky" => Some(format!("https://bsky.app/profile/{handle}")),
        "youtube" => Some(format!("https://www.youtube.com/@{handle}")),
        "instagram" => Some(format!("https://www.instagram.com/{handle}/")),
        "tiktok" => Some(format!("https://www.tiktok.com/@{handle}")),
        _ => None,
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct NewsPost {
    pub id: String,
    pub kind: String,
    pub title: String,
    pub summary: String,
    pub body: String,
    pub image_url: String,
    pub link_url: String,
    pub pinned: bool,
    pub published: bool,
    pub published_at: Option<String>,
    pub created_at: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct ShopRelease {
    pub id: String,
    pub item_kind: String,
    pub item_id: String,
    pub title: String,
    pub blurb: String,
    pub price_label: String,
    pub image_url: String,
    pub published: bool,
    pub released_at: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Featured {
    pub id: String,
    pub scenario_id: String,
    pub title: String,
    pub blurb: String,
    pub ruleset: String,
    pub image_url: String,
    pub rank: i64,
    pub published: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SocialAccount {
    pub platform: String,
    pub handle: String,
    pub profile_url: String,
    pub source_id: String,
    pub enabled: bool,
    pub last_synced_at: Option<String>,
    pub last_error: String,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct SocialPost {
    pub id: String,
    pub platform: String,
    pub external_id: String,
    pub author: String,
    pub text: String,
    pub url: String,
    pub media_url: String,
    pub posted_at: String,
    pub published: bool,
    pub manual: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Feed {
    pub posts: Vec<NewsPost>,
    pub releases: Vec<ShopRelease>,
    pub featured: Vec<Featured>,
    pub accounts: Vec<SocialAccount>,
    pub social: Vec<SocialPost>,
    /// What admins changed about the built-in items in the Shop.
    pub catalog: Vec<crate::listings::CatalogRow>,
    /// Unix seconds when this feed was read.
    pub fetched_at: u64,
}

impl Feed {
    pub fn is_empty(&self) -> bool {
        self.posts.is_empty()
            && self.releases.is_empty()
            && self.featured.is_empty()
            && self.social.is_empty()
    }

    fn image_urls(&self) -> Vec<String> {
        let mut urls: Vec<String> = self
            .posts
            .iter()
            .map(|post| post.image_url.clone())
            .chain(self.featured.iter().map(|row| row.image_url.clone()))
            .chain(self.releases.iter().map(|row| row.image_url.clone()))
            .chain(self.social.iter().map(|row| row.media_url.clone()))
            .filter(|url| url.starts_with("https://"))
            .collect();
        urls.dedup();
        urls.truncate(60);
        urls
    }
}

/// A signed-in Enedi account. `cookie` is the Neon Auth session cookie
/// (`name=value`), kept in the system keychain.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Session {
    pub cookie: String,
    pub user_id: String,
    pub email: String,
    pub name: String,
    #[serde(default)]
    pub role: String,
    #[serde(default)]
    pub banned: bool,
    #[serde(default)]
    pub email_verified: bool,
}

impl Session {
    /// Platform admin as decided by `enedi_platform::accounts`. A banned
    /// admin is not an admin. The name stays for existing Studio callers.
    pub fn is_admin_role(&self) -> bool {
        enedi_platform::accounts::is_admin_user(&self.role, self.banned)
    }

    pub fn email_is_verified(&self) -> bool {
        self.email_verified
    }
}

/// Which form the sign-in screen shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AuthStep {
    SignIn,
    Create,
    /// A verification code was emailed to `platform.email`.
    Verify,
    /// Sign in with an emailed code instead of a password.
    Code,
    CodeSent,
    Forgot,
    /// A reset code was emailed; enter it with a new password.
    Reset,
}

/// What a sign-in request came back with.
enum AuthReply {
    Session(Session),
    /// The account exists but the email isn't verified; a code was sent.
    Verify,
    CodeSent,
    ResetSent,
    Failed(String),
}

/// A finished background job, applied on the UI thread.
pub(crate) type Apply = Box<dyn FnOnce(&mut Studio) + Send>;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Table {
    Posts,
    Releases,
    Featured,
    Accounts,
    Social,
}

impl Table {
    fn path(self) -> &'static str {
        match self {
            Table::Posts => "news_posts",
            Table::Releases => "shop_releases",
            Table::Featured => "featured_scenarios",
            Table::Accounts => "social_accounts",
            Table::Social => "social_posts",
        }
    }

    fn key(self) -> &'static str {
        if self == Table::Accounts {
            "platform"
        } else {
            "id"
        }
    }

    pub fn noun(self) -> &'static str {
        match self {
            Table::Posts => "Post",
            Table::Releases => "Release",
            Table::Featured => "Featured scenario",
            Table::Accounts => "Channel",
            Table::Social => "Social post",
        }
    }
}

/// The admin editor's open record. One at a time; text fields are shared
/// across tables where the meaning lines up (summary is a release's blurb).
pub struct Draft {
    pub table: Option<Table>,
    /// The row being edited; `None` writes a new row.
    pub id: Option<String>,
    pub kind: String,
    pub pinned: bool,
    pub published: bool,
    /// Shop item a release points at: (`scenario` | `ruleset`, id).
    pub item: Option<(String, String)>,
    pub scenario_id: String,
    pub ruleset: String,
    pub rank: i64,
    pub platform: String,
    pub enabled: bool,
    pub manual: bool,
    pub title: TextEdit,
    pub summary: TextEdit,
    pub body: TextEdit,
    pub image: TextEdit,
    pub link: TextEdit,
    pub price: TextEdit,
    pub handle: TextEdit,
    pub source: TextEdit,
    pub author: TextEdit,
    /// Which select menu is open, if any.
    pub menu: String,
    pub confirm_delete: bool,
    pub error: String,
}

impl Default for Draft {
    fn default() -> Self {
        Self {
            table: None,
            id: None,
            kind: "news".into(),
            pinned: false,
            published: false,
            item: None,
            scenario_id: String::new(),
            ruleset: String::new(),
            rank: 0,
            platform: "bluesky".into(),
            enabled: false,
            manual: true,
            title: TextEdit::new(""),
            summary: TextEdit::new(""),
            body: TextEdit::new(""),
            image: TextEdit::new(""),
            link: TextEdit::new(""),
            price: TextEdit::new(""),
            handle: TextEdit::new(""),
            source: TextEdit::new(""),
            author: TextEdit::new(""),
            menu: String::new(),
            confirm_delete: false,
            error: String::new(),
        }
    }
}

impl Draft {
    pub fn is_open(&self, table: Table) -> bool {
        self.table == Some(table)
    }

    /// The row body sent to the Data API, or what is missing.
    pub fn row(&self) -> Result<Value, String> {
        let text = |edit: &TextEdit| edit.text.trim().to_string();
        let url = |edit: &TextEdit, label: &str| -> Result<String, String> {
            let value = edit.text.trim().to_string();
            if value.is_empty() || value.starts_with("https://") {
                Ok(value)
            } else {
                Err(format!("{label} must start with https://."))
            }
        };
        let titled = || -> Result<String, String> {
            let title = text(&self.title);
            match title.chars().count() {
                0 => Err("Give it a title.".into()),
                1..=200 => Ok(title),
                _ => Err("Keep the title under 200 characters.".into()),
            }
        };
        match self.table.ok_or("Nothing is open.")? {
            Table::Posts => Ok(json!({
                "kind": self.kind,
                "title": titled()?,
                "summary": text(&self.summary),
                "body": text(&self.body),
                "image_url": url(&self.image, "Image")?,
                "link_url": url(&self.link, "Link")?,
                "pinned": self.pinned,
                "published": self.published,
            })),
            Table::Releases => {
                let (kind, id) = self.item.clone().ok_or("Pick the Shop item.")?;
                Ok(json!({
                    "item_kind": kind,
                    "item_id": id,
                    "title": titled()?,
                    "blurb": text(&self.summary),
                    "price_label": text(&self.price),
                    "image_url": url(&self.image, "Image")?,
                    "published": self.published,
                }))
            }
            Table::Featured => {
                if self.scenario_id.is_empty() {
                    return Err("Pick the scenario.".into());
                }
                Ok(json!({
                    "scenario_id": self.scenario_id,
                    "title": titled()?,
                    "blurb": text(&self.summary),
                    "ruleset": self.ruleset,
                    "image_url": url(&self.image, "Image")?,
                    "rank": self.rank,
                    "published": self.published,
                }))
            }
            Table::Accounts => Ok(json!({
                "handle": text(&self.handle).trim_start_matches('@'),
                "profile_url": url(&self.link, "Profile link")?,
                "source_id": text(&self.source),
                "enabled": self.enabled,
            })),
            Table::Social => {
                if !self.manual {
                    return Ok(json!({ "published": self.published }));
                }
                let body = text(&self.body);
                if body.is_empty() {
                    return Err("Write the post.".into());
                }
                let mut row = json!({
                    "platform": self.platform,
                    "author": text(&self.author),
                    "text": body,
                    "url": url(&self.link, "Link")?,
                    "media_url": url(&self.image, "Image")?,
                    "published": self.published,
                    "manual": true,
                });
                if self.id.is_none() {
                    row["external_id"] = json!(format!("manual-{}", now_millis()));
                    row["posted_at"] = json!(iso_now());
                }
                Ok(row)
            }
        }
    }
}

enum Outcome {
    Feed(Result<Fetched, String>),
    Images,
    Auth(AuthReply),
    Saved(Result<String, String>),
    Synced(Result<String, String>),
    Apply(Apply),
}

struct Fetched {
    feed: Feed,
    admin: bool,
    /// The saved session no longer works; the feed was read signed out.
    expired: bool,
}

pub struct Platform {
    pub feed: Option<Feed>,
    pub session: Option<Session>,
    pub admin: bool,
    /// Last problem or result, shown on News and Account.
    pub note: String,
    pub account_note: String,
    pub loading: bool,
    pub signing: bool,
    pub saving: bool,
    pub syncing: bool,
    /// Admins see drafts and edit controls only with this on.
    pub editing: bool,
    /// Which sign-in form is showing.
    pub step: AuthStep,
    /// Studio opens on the sign-in screen until someone signs in.
    pub gate: bool,
    pub open_post: Option<String>,
    pub draft: Draft,
    pub email: TextEdit,
    pub password: TextEdit,
    pub name: TextEdit,
    pub code: TextEdit,
    /// The last link handed to the system browser (tests read this).
    pub opened: Option<String>,
    pub users: crate::users::Users,
    pub store: crate::store::Store,
    pub rates: crate::money::Rates,
    fetched: Option<Instant>,
    pending: usize,
    tx: Sender<Outcome>,
    rx: Receiver<Outcome>,
}

impl Platform {
    pub fn new() -> Self {
        Self::restored(load_session())
    }

    /// Start from the sign-in saved last time. Its role shows the Admin pages at
    /// once; the server still decides what they may do, and News reads it again.
    pub(crate) fn restored(session: Option<Session>) -> Self {
        let (tx, rx) = mpsc::channel();
        Self {
            feed: load_cached_feed(),
            admin: session.as_ref().is_some_and(Session::is_admin_role),
            session,
            note: String::new(),
            account_note: String::new(),
            loading: false,
            signing: false,
            saving: false,
            syncing: false,
            editing: false,
            step: AuthStep::SignIn,
            gate: !cfg!(test),
            open_post: None,
            draft: Draft::default(),
            email: TextEdit::new(""),
            password: TextEdit::new(""),
            name: TextEdit::new(""),
            code: TextEdit::new(""),
            opened: None,
            users: crate::users::Users::default(),
            store: crate::store::Store::new(),
            rates: crate::money::Rates::default(),
            fetched: None,
            pending: 0,
            tx,
            rx,
        }
    }

    pub fn busy(&self) -> bool {
        self.pending > 0
    }

    /// The sign-in screen covers the window.
    pub fn gated(&self) -> bool {
        self.gate && self.session.is_none()
    }

    fn spawn(&mut self, job: impl FnOnce() -> Outcome + Send + 'static) {
        if cfg!(test) {
            return;
        }
        let tx = self.tx.clone();
        self.pending += 1;
        crate::net::background(move || {
            let _ = tx.send(job());
        });
    }

    /// Run `job` off the UI thread; what it returns is applied in the next poll.
    pub(crate) fn run(&mut self, job: impl FnOnce() -> Apply + Send + 'static) {
        self.spawn(move || Outcome::Apply(job()));
    }
}

impl Default for Platform {
    fn default() -> Self {
        Self::new()
    }
}

// ---- HTTP ------------------------------------------------------------------

pub(crate) fn agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(8))
            .timeout(Duration::from_secs(20))
            .user_agent(concat!("EnediStudio/", env!("CARGO_PKG_VERSION")))
            .build()
    })
}

/// Package uploads, downloads and the store's checks can take minutes.
pub(crate) fn slow_agent() -> &'static ureq::Agent {
    static AGENT: OnceLock<ureq::Agent> = OnceLock::new();
    AGENT.get_or_init(|| {
        ureq::AgentBuilder::new()
            .timeout_connect(Duration::from_secs(10))
            .timeout(Duration::from_secs(300))
            .user_agent(concat!("EnediStudio/", env!("CARGO_PKG_VERSION")))
            .build()
    })
}

#[derive(Debug)]
pub(crate) enum Fail {
    Offline,
    Expired,
    Refused(String),
}

impl Fail {
    pub(crate) fn text(self) -> String {
        match self {
            Fail::Offline => "Can't reach Enedi. Check your connection.".into(),
            Fail::Expired => "Your Enedi session ended. Sign in again.".into(),
            Fail::Refused(why) => why,
        }
    }
}

pub(crate) struct Reply {
    pub status: u16,
    pub body: String,
    cookies: Vec<String>,
    jwt: Option<String>,
}

impl Reply {
    pub(crate) fn ok(&self) -> bool {
        (200..300).contains(&self.status)
    }

    /// Better Auth / PostgREST error code, e.g. `EMAIL_NOT_VERIFIED` or `23505`.
    pub(crate) fn code(&self) -> String {
        serde_json::from_str::<Value>(&self.body)
            .ok()
            .and_then(|value| value.get("code")?.as_str().map(str::to_string))
            .unwrap_or_default()
    }

    pub(crate) fn refusal(&self, fallback: &str) -> Fail {
        let message = serde_json::from_str::<Value>(&self.body)
            .ok()
            .and_then(|value| {
                let code = value
                    .get("code")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_string();
                let text = value
                    .get("message")
                    .or_else(|| value.get("error"))
                    .or_else(|| value.get("reason"))
                    .and_then(Value::as_str)
                    .map(str::to_string);
                if code == "42501"
                    || text
                        .as_deref()
                        .is_some_and(|t| t.contains("row-level security"))
                {
                    Some("Only Enedi platform admins can do that.".to_string())
                } else {
                    text.map(|text| auth_message(&code, &text))
                }
            });
        Fail::Refused(message.unwrap_or_else(|| format!("{fallback} ({}).", self.status)))
    }
}

/// Plain words for Better Auth's error codes.
fn auth_message(code: &str, fallback: &str) -> String {
    match code {
        "INVALID_EMAIL_OR_PASSWORD" => "That email and password don't match.".into(),
        "INVALID_OTP" => "That code isn't right. Check the email, or send a new code.".into(),
        "OTP_EXPIRED" => "That code has expired. Send a new one.".into(),
        "TOO_MANY_ATTEMPTS" => "Too many tries. Send a new code.".into(),
        "PASSWORD_TOO_SHORT" => "Passwords are at least 8 characters.".into(),
        "PASSWORD_TOO_LONG" => "That password is too long.".into(),
        "INVALID_EMAIL" => "Enter a valid email address.".into(),
        "BANNED_USER" => {
            "This account is suspended. Contact Enedi support if you think that's a mistake.".into()
        }
        "YOU_CANNOT_BAN_YOURSELF" => "You can't ban your own account.".into(),
        _ => fallback.to_string(),
    }
}

pub(crate) fn send(request: ureq::Request, body: Option<&Value>) -> Result<Reply, Fail> {
    let result = match body {
        Some(body) => request
            .set("Content-Type", "application/json")
            .send_string(&body.to_string()),
        None => request.call(),
    };
    let response = match result {
        Ok(response) | Err(ureq::Error::Status(_, response)) => response,
        Err(ureq::Error::Transport(_)) => return Err(Fail::Offline),
    };
    let status = response.status();
    let cookies = response
        .all("set-cookie")
        .into_iter()
        .map(str::to_string)
        .collect();
    let jwt = response
        .header("set-auth-jwt")
        .map(str::to_string)
        .filter(|jwt| !jwt.is_empty());
    let mut body = String::new();
    let _ = response
        .into_reader()
        .take(4 * 1024 * 1024)
        .read_to_string(&mut body);
    Ok(Reply {
        status,
        body,
        cookies,
        jwt,
    })
}

/// The `name=value` pair of the Neon Auth session cookie among `Set-Cookie` headers.
pub fn session_cookie(headers: &[String]) -> Option<String> {
    headers.iter().find_map(|header| {
        let pair = header.split(';').next()?.trim();
        let value = pair.strip_prefix(SESSION_COOKIE)?.strip_prefix('=')?;
        (!value.is_empty()).then(|| pair.to_string())
    })
}

struct Cached {
    token: String,
    at: Instant,
    user: Option<String>,
}

fn token_cache() -> &'static Mutex<Option<Cached>> {
    static CACHE: OnceLock<Mutex<Option<Cached>>> = OnceLock::new();
    CACHE.get_or_init(|| Mutex::new(None))
}

pub(crate) fn forget_token() {
    *token_cache().lock().unwrap_or_else(|err| err.into_inner()) = None;
}

/// JWT from `set-auth-jwt`, or from the get-session /token JSON body Neon Auth may return instead.
fn jwt_from_reply(reply: &Reply) -> Option<String> {
    reply.jwt.clone().or_else(|| {
        serde_json::from_str::<Value>(&reply.body)
            .ok()
            .and_then(|value| {
                value
                    .pointer("/session/token")
                    .or_else(|| value.get("token"))
                    .and_then(Value::as_str)
                    .filter(|token| !token.is_empty())
                    .map(str::to_string)
            })
    })
}

fn session_reply_alive(reply: &Reply) -> bool {
    reply.ok()
        && serde_json::from_str::<Value>(&reply.body)
            .ok()
            .is_some_and(|value| {
                value.get("user").is_some_and(Value::is_object)
                    || value.get("session").is_some_and(Value::is_object)
            })
}

/// A Data API bearer token: the account's JWT when signed in, else anonymous.
pub(crate) fn bearer(session: Option<&Session>) -> Result<String, Fail> {
    let user = session.map(|session| session.cookie.clone());
    {
        let cache = token_cache().lock().unwrap_or_else(|err| err.into_inner());
        if let Some(cached) = cache.as_ref() {
            let ttl = if cached.user.is_some() {
                USER_TOKEN_TTL
            } else {
                ANON_TOKEN_TTL
            };
            if cached.user == user && cached.at.elapsed() < ttl {
                return Ok(cached.token.clone());
            }
        }
    }
    let token = match session {
        Some(session) => {
            let reply = send(
                agent()
                    .get(&format!("{}/get-session", auth_url()))
                    .set("Origin", ORIGIN)
                    .set("Cookie", &session.cookie),
                None,
            )?;
            // A missing JWT header alone is not a dead session (cookie-cache replies can omit it).
            // Only clear the keychain-backed session on 401 / empty session body.
            if reply.status == 401
                || (!session_reply_alive(&reply) && jwt_from_reply(&reply).is_none())
            {
                return Err(Fail::Expired);
            }
            jwt_from_reply(&reply).ok_or_else(|| {
                Fail::Refused(
                    "Enedi is signed in but did not return a feed token. Try again in a moment."
                        .into(),
                )
            })?
        }
        None => {
            let reply = send(
                agent()
                    .get(&format!("{}/token/anonymous", auth_url()))
                    .set("Origin", ORIGIN),
                None,
            )?;
            if !reply.ok() {
                return Err(reply.refusal("Enedi would not open the feed"));
            }
            jwt_from_reply(&reply)
                .ok_or_else(|| Fail::Refused("Enedi returned no feed token.".into()))?
        }
    };
    *token_cache().lock().unwrap_or_else(|err| err.into_inner()) = Some(Cached {
        token: token.clone(),
        at: Instant::now(),
        user,
    });
    Ok(token)
}

pub(crate) fn rest(
    method: &str,
    path: &str,
    token: &str,
    body: Option<&Value>,
) -> Result<Reply, Fail> {
    send(
        agent()
            .request(method, &format!("{}/{path}", rest_url()))
            .set("Authorization", &format!("Bearer {token}"))
            .set("Prefer", "return=minimal"),
        body,
    )
}

/// POST to a Better Auth endpoint as the signed-in account.
pub(crate) fn auth_post(session: &Session, path: &str, body: &Value) -> Result<Reply, Fail> {
    let reply = send(
        agent()
            .post(&format!("{}/{path}", auth_url()))
            .set("Origin", ORIGIN)
            .set("Cookie", &session.cookie),
        Some(body),
    )?;
    if reply.status == 401 {
        return Err(Fail::Expired);
    }
    Ok(reply)
}

pub(crate) fn rows<T: DeserializeOwned>(token: &str, path: &str) -> Result<Vec<T>, Fail> {
    let reply = rest("GET", path, token, None)?;
    if !reply.ok() {
        return Err(reply.refusal("Enedi could not read the feed"));
    }
    serde_json::from_str(&reply.body)
        .map_err(|_| Fail::Refused("The News feed was not readable.".into()))
}

fn fetch(session: Option<Session>) -> Result<Fetched, String> {
    let (token, expired) = match session.as_ref() {
        Some(signed) => match bearer(Some(signed)) {
            Ok(token) => (token, false),
            Err(Fail::Expired) => (bearer(None).map_err(Fail::text)?, true),
            Err(other) => return Err(other.text()),
        },
        None => (bearer(None).map_err(Fail::text)?, false),
    };
    let admin = if expired {
        false
    } else if let Some(signed) = session.as_ref() {
        session_for(signed.cookie.clone())
            .ok()
            .is_some_and(|fresh| fresh.is_admin_role())
    } else {
        false
    };
    let feed = Feed {
        posts: rows(&token, "news_posts?select=*&order=pinned.desc,published_at.desc.nullsfirst,created_at.desc&limit=60")
            .map_err(Fail::text)?,
        releases: rows(&token, "shop_releases?select=*&order=released_at.desc&limit=30").map_err(Fail::text)?,
        featured: rows(&token, "featured_scenarios?select=*&order=rank.asc,created_at.asc&limit=30")
            .map_err(Fail::text)?,
        accounts: rows(&token, "social_accounts?select=*&order=platform.asc").map_err(Fail::text)?,
        social: {
            #[cfg(feature = "native")]
            {
                if !crate::native_platform::sync_uses_http() {
                    crate::native_platform::social_posts()?
                        .into_iter()
                        .filter_map(|row| serde_json::from_value(row).ok())
                        .collect()
                } else {
                    rows(&token, "social_posts?select=*&order=posted_at.desc&limit=40")
                        .map_err(Fail::text)?
                }
            }
            #[cfg(not(feature = "native"))]
            {
                rows(&token, "social_posts?select=*&order=posted_at.desc&limit=40")
                    .map_err(Fail::text)?
            }
        },
        // A store without this table, or one bad answer, must not cost the News feed
        // or bring hidden items back: keep what was last known.
        catalog: rows(&token, "shop_catalog?select=*&limit=500").unwrap_or_else(|_| {
            load_cached_feed()
                .map(|feed| feed.catalog)
                .unwrap_or_default()
        }),
        fetched_at: now_secs(),
    };
    crate::listings::fetch_pictures(
        &token,
        feed.catalog.iter().filter_map(|row| row.picture_id.clone()),
    );
    Ok(Fetched {
        feed,
        admin,
        expired,
    })
}

fn public_post(path: &str, body: &Value) -> Result<Reply, String> {
    send(
        agent()
            .post(&format!("{}/{path}", auth_url()))
            .set("Origin", ORIGIN),
        Some(body),
    )
    .map_err(Fail::text)
}

/// The account behind a session cookie, read back from Neon Auth.
fn session_for(cookie: String) -> Result<Session, String> {
    let reply = send(
        agent()
            .get(&format!("{}/get-session", auth_url()))
            .set("Origin", ORIGIN)
            .set("Cookie", &cookie),
        None,
    )
    .map_err(Fail::text)?;
    let user = serde_json::from_str::<Value>(&reply.body)
        .ok()
        .and_then(|value| value.get("user").cloned())
        .filter(|user| user.is_object())
        .ok_or("Enedi did not return a session.")?;
    let field = |name: &str| {
        user.get(name)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_string()
    };
    forget_token();
    let flag = |camel: &str, snake: &str| {
        user.get(camel)
            .or_else(|| user.get(snake))
            .and_then(Value::as_bool)
            .unwrap_or(false)
    };
    Ok(Session {
        cookie,
        user_id: field("id"),
        email: field("email"),
        name: field("name"),
        role: field("role"),
        banned: flag("banned", "banned"),
        email_verified: flag("emailVerified", "email_verified"),
    })
}

/// Turn a sign-in reply into a session, or say why not.
fn signed(reply: Reply, fallback: &str) -> AuthReply {
    if !reply.ok() {
        if reply.code() == "EMAIL_NOT_VERIFIED" {
            return AuthReply::Verify;
        }
        return AuthReply::Failed(reply.refusal(fallback).text());
    }
    match session_cookie(&reply.cookies) {
        Some(cookie) => session_for(cookie).map_or_else(AuthReply::Failed, AuthReply::Session),
        None => AuthReply::Verify,
    }
}

fn sign_in(email: String, password: String) -> AuthReply {
    match public_post(
        "sign-in/email",
        &json!({ "email": email, "password": password }),
    ) {
        Ok(reply) => signed(reply, "Enedi did not sign you in"),
        Err(err) => AuthReply::Failed(err),
    }
}

/// Live tests: a real session for a test account.
#[cfg(test)]
pub(crate) fn live_sign_in(email: &str, password: &str) -> Result<Session, String> {
    match sign_in(email.into(), password.into()) {
        AuthReply::Session(session) => Ok(session),
        AuthReply::Failed(err) => Err(err),
        _ => Err("the account needs verifying".into()),
    }
}

/// Neon Auth answers the same whether or not the email is taken, so a new
/// account always lands on the code step.
fn sign_up(name: String, email: String, password: String) -> AuthReply {
    match public_post(
        "sign-up/email",
        &json!({ "name": name, "email": email, "password": password }),
    ) {
        Ok(reply) => signed(reply, "Enedi could not create the account"),
        Err(err) => AuthReply::Failed(err),
    }
}

fn verify_email(email: String, code: String, password: String) -> AuthReply {
    match public_post(
        "email-otp/verify-email",
        &json!({ "email": email, "otp": code }),
    ) {
        Ok(reply)
            if reply.ok() && session_cookie(&reply.cookies).is_none() && !password.is_empty() =>
        {
            sign_in(email, password)
        }
        Ok(reply) if reply.ok() && session_cookie(&reply.cookies).is_none() => {
            AuthReply::Failed("Email verified. Sign in with your password.".into())
        }
        Ok(reply) => signed(reply, "Enedi could not verify that code"),
        Err(err) => AuthReply::Failed(err),
    }
}

fn send_code(email: String, kind: &'static str) -> AuthReply {
    match public_post(
        "email-otp/send-verification-otp",
        &json!({ "email": email, "type": kind }),
    ) {
        Ok(reply) if reply.ok() => {
            if kind == "sign-in" {
                AuthReply::CodeSent
            } else {
                AuthReply::Verify
            }
        }
        Ok(reply) => AuthReply::Failed(reply.refusal("Enedi could not send a code").text()),
        Err(err) => AuthReply::Failed(err),
    }
}

fn sign_in_code(email: String, code: String) -> AuthReply {
    match public_post("sign-in/email-otp", &json!({ "email": email, "otp": code })) {
        Ok(reply) => signed(reply, "Enedi did not sign you in"),
        Err(err) => AuthReply::Failed(err),
    }
}

fn forgot_password(email: String) -> AuthReply {
    match public_post("forget-password/email-otp", &json!({ "email": email })) {
        Ok(reply) if reply.ok() => AuthReply::ResetSent,
        Ok(reply) => AuthReply::Failed(reply.refusal("Enedi could not send a reset code").text()),
        Err(err) => AuthReply::Failed(err),
    }
}

fn reset_password(email: String, code: String, password: String) -> AuthReply {
    match public_post(
        "email-otp/reset-password",
        &json!({ "email": email, "otp": code, "password": password }),
    ) {
        Ok(reply) if reply.ok() => sign_in(email, password),
        Ok(reply) => AuthReply::Failed(reply.refusal("Enedi could not reset the password").text()),
        Err(err) => AuthReply::Failed(err),
    }
}

/// Google's ID token, exchanged for an Enedi session.
fn sign_in_google() -> AuthReply {
    let token = match crate::google::id_token() {
        Ok(token) => token,
        Err(err) => return AuthReply::Failed(err),
    };
    let body = json!({ "provider": "google", "idToken": { "token": token } });
    match public_post("sign-in/social", &body) {
        Ok(reply) => signed(reply, "Enedi did not accept the Google sign-in"),
        Err(err) => AuthReply::Failed(err),
    }
}

fn write(
    session: Session,
    table: Table,
    key: Option<String>,
    row: Option<Value>,
) -> Result<String, String> {
    let token = bearer(Some(&session)).map_err(Fail::text)?;
    let filter = key
        .as_ref()
        .map(|key| format!("{}?{}=eq.{}", table.path(), table.key(), encode(key)));
    let reply = match (&filter, &row) {
        (Some(path), Some(row)) => rest("PATCH", path, &token, Some(row)),
        (None, Some(row)) => rest("POST", table.path(), &token, Some(row)),
        (Some(path), None) => rest("DELETE", path, &token, None),
        (None, None) => return Err("Nothing to save.".into()),
    }
    .map_err(Fail::text)?;
    if !reply.ok() {
        return Err(reply.refusal("Enedi did not save that").text());
    }
    Ok(match (&key, &row) {
        (_, None) => format!("{} deleted.", table.noun()),
        (None, _) => format!("{} added.", table.noun()),
        _ => format!("{} saved.", table.noun()),
    })
}

fn sync(session: Session) -> Result<String, String> {
    #[cfg(feature = "native")]
    if !crate::native_platform::sync_uses_http() {
        let body = crate::native_platform::sync(&session)?;
        return Ok(sync_summary(&body));
    }
    let token = bearer(Some(&session)).map_err(Fail::text)?;
    let reply = send(
        agent()
            .post(&sync_url())
            .set("Authorization", &format!("Bearer {token}")),
        Some(&json!({})),
    )
    .map_err(Fail::text)?;
    if !reply.ok() {
        return Err(reply.refusal("The social sync did not run").text());
    }
    Ok(sync_summary(&reply.body))
}

/// One line from the sync function's `{report: {platform: {ok, posts|error}}}`.
pub fn sync_summary(body: &str) -> String {
    let report = serde_json::from_str::<Value>(body)
        .ok()
        .and_then(|value| value.get("report").and_then(Value::as_object).cloned())
        .unwrap_or_default();
    if report.is_empty() {
        return "Nothing to sync. Turn on a channel first.".into();
    }
    let mut parts = Vec::new();
    for (platform, result) in &report {
        let name = platform_name(platform);
        if result.get("ok").and_then(Value::as_bool) == Some(true) {
            let count = result.get("posts").and_then(Value::as_u64).unwrap_or(0);
            parts.push(format!("{name} {count}"));
        } else {
            parts.push(format!("{name} needs attention"));
        }
    }
    format!("Synced: {}.", parts.join(", "))
}

fn sign_out_remote(session: Session) {
    let _ = send(
        agent()
            .post(&format!("{}/sign-out", auth_url()))
            .set("Origin", ORIGIN)
            .set("Cookie", &session.cookie),
        Some(&json!({})),
    );
}

pub(crate) fn first_paragraph(text: &str) -> String {
    const MAX: usize = 280;
    let flowing = crate::shell::reflow(text.trim());
    let first = flowing.split("\n\n").next().unwrap_or_default().trim();
    if first.chars().count() <= MAX {
        return first.to_string();
    }
    let head: String = first.chars().take(MAX).collect();
    if let Some(end) = head.rfind(['.', '!', '?']).filter(|end| *end > MAX / 3) {
        return head[..=end].to_string();
    }
    let cut = head.rfind(char::is_whitespace).unwrap_or(head.len());
    format!("{}…", head[..cut].trim_end())
}

pub(crate) fn encode(value: &str) -> String {
    value
        .bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            _ => format!("%{b:02X}"),
        })
        .collect()
}

// ---- Local state: keychain session, cached feed, downloaded pictures --------

/// Last Enedi session JSON read from or written to Keychain in this process.
/// `None` = not loaded yet; `Some(None)` = known absent/cleared; `Some(Some(_))` = payload.
/// Platform polls and token refresh reuse memory and must not re-hit Keychain every TTL.
fn session_secret() -> &'static Mutex<Option<Option<String>>> {
    static SESSION: OnceLock<Mutex<Option<Option<String>>>> = OnceLock::new();
    SESSION.get_or_init(|| Mutex::new(None))
}

fn session_cache_matches(cached: &Option<Option<String>>, desired: &Option<String>) -> bool {
    matches!(cached, Some(current) if current == desired)
}

fn load_session() -> Option<Session> {
    if cfg!(test) {
        return None;
    }
    let mut cache = session_secret()
        .lock()
        .unwrap_or_else(|err| err.into_inner());
    if let Some(cached) = cache.as_ref() {
        return cached
            .as_ref()
            .and_then(|text| serde_json::from_str(text).ok());
    }
    let text = keyring::Entry::new(KEY_SERVICE, KEY_SESSION)
        .ok()
        .and_then(|entry| entry.get_password().ok());
    *cache = Some(text.clone());
    text.and_then(|payload| serde_json::from_str(&payload).ok())
}

fn save_session(session: Option<&Session>) -> Result<(), String> {
    if cfg!(test) {
        return Ok(());
    }
    let desired = session.map(|session| serde_json::to_string(session).unwrap_or_default());
    let mut cache = session_secret()
        .lock()
        .unwrap_or_else(|err| err.into_inner());
    if session_cache_matches(&cache, &desired) {
        return Ok(());
    }
    let entry = keyring::Entry::new(KEY_SERVICE, KEY_SESSION)
        .map_err(|err| format!("Could not reach the system keychain: {err}"))?;
    let result = match desired.as_deref() {
        Some(payload) => entry.set_password(payload),
        None => match entry.delete_credential() {
            Err(keyring::Error::NoEntry) => Ok(()),
            other => other,
        },
    };
    result.map_err(|err| format!("Could not save your Enedi session to the keychain: {err}"))?;
    *cache = Some(desired);
    Ok(())
}

fn feed_path() -> PathBuf {
    crate::hold::data_root().join("platform-feed.json")
}

fn load_cached_feed() -> Option<Feed> {
    if cfg!(test) {
        return None;
    }
    serde_json::from_str(&std::fs::read_to_string(feed_path()).ok()?).ok()
}

fn store_feed(feed: &Feed) {
    if cfg!(test) {
        return;
    }
    if let Ok(text) = serde_json::to_string(feed) {
        let path = feed_path();
        let tmp = path.with_extension("json.tmp");
        if std::fs::write(&tmp, text).is_ok() {
            let _ = std::fs::rename(tmp, path);
        }
    }
}

/// Where a downloaded News picture lives. Only https links are fetched.
pub fn image_path(url: &str) -> Option<PathBuf> {
    if !url.starts_with("https://") {
        return None;
    }
    let mut hasher = DefaultHasher::new();
    url.hash(&mut hasher);
    Some(
        crate::hold::data_root()
            .join("platform-images")
            .join(format!("{:016x}.img", hasher.finish())),
    )
}

fn download_images(urls: Vec<String>) {
    for url in urls {
        let Some(path) = image_path(&url) else {
            continue;
        };
        if path.is_file() {
            continue;
        }
        let Ok(response) = agent().get(&url).call() else {
            continue;
        };
        let mut bytes = Vec::new();
        if response
            .into_reader()
            .take(IMAGE_LIMIT + 1)
            .read_to_end(&mut bytes)
            .is_err()
            || bytes.len() as u64 > IMAGE_LIMIT
            || !is_picture(&bytes)
        {
            continue;
        }
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let tmp = path.with_extension("part");
        if std::fs::write(&tmp, &bytes).is_ok() {
            let _ = std::fs::rename(tmp, &path);
        }
    }
}

pub(crate) fn is_picture(bytes: &[u8]) -> bool {
    bytes.starts_with(&[0xFF, 0xD8, 0xFF])
        || bytes.starts_with(b"\x89PNG")
        || bytes.starts_with(b"GIF8")
        || (bytes.len() > 12 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WEBP")
}

/// Hand an https link to the system browser.
pub fn open_link(url: &str) -> Result<(), String> {
    let url = url.trim();
    if !url.starts_with("https://") || url.chars().any(|c| c.is_whitespace() || c.is_control()) {
        return Err("That link can't be opened.".into());
    }
    if cfg!(test) {
        return Ok(());
    }
    #[cfg(target_arch = "wasm32")]
    return crate::net::open_tab(url);
    #[cfg(not(target_arch = "wasm32"))]
    {
        #[cfg(target_os = "macos")]
        let mut command = std::process::Command::new("open");
        #[cfg(target_os = "windows")]
        let mut command = {
            let mut command = std::process::Command::new("rundll32");
            command.arg("url.dll,FileProtocolHandler");
            command
        };
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        let mut command = std::process::Command::new("xdg-open");
        command
            .arg(url)
            .spawn()
            .map(|_| ())
            .map_err(|err| format!("Could not open the browser: {err}"))
    }
}

// ---- Time ---------------------------------------------------------------------

fn now_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

fn now_millis() -> u128 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}

pub(crate) fn iso_now() -> String {
    let secs = now_secs() as i64;
    let (y, m, d) = civil(secs.div_euclid(86_400));
    let rem = secs.rem_euclid(86_400);
    format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}Z",
        rem / 3600,
        rem % 3600 / 60,
        rem % 60
    )
}

fn days_from_civil(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

fn civil(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (
        if m <= 2 {
            yoe + era * 400 + 1
        } else {
            yoe + era * 400
        },
        m,
        d,
    )
}

/// Unix seconds for an ISO-8601 stamp such as `2026-12-10T04:01:23.78+00:00`.
pub fn parse_stamp(stamp: &str) -> Option<i64> {
    let stamp = stamp.trim();
    let num = |range: std::ops::Range<usize>| stamp.get(range)?.parse::<i64>().ok();
    let (y, mo, d) = (num(0..4)?, num(5..7)?, num(8..10)?);
    let (h, mi, s) = (
        num(11..13).unwrap_or(0),
        num(14..16).unwrap_or(0),
        num(17..19).unwrap_or(0),
    );
    let tail = stamp.get(19..).unwrap_or("");
    let tail = tail.trim_start_matches(|c: char| c == '.' || c.is_ascii_digit());
    let offset = match tail.chars().next() {
        Some(sign @ ('+' | '-')) => {
            let hh = tail.get(1..3)?.parse::<i64>().ok()?;
            let mm = tail
                .get(4..6)
                .or_else(|| tail.get(3..5))
                .and_then(|v| v.parse::<i64>().ok())
                .unwrap_or(0);
            let total = hh * 3600 + mm * 60;
            if sign == '+' { total } else { -total }
        }
        _ => 0,
    };
    Some(days_from_civil(y, mo, d) * 86_400 + h * 3600 + mi * 60 + s - offset)
}

/// "5m ago", "3h ago", "2d ago", then "4 Dec" or "4 Dec 2025".
pub fn ago(stamp: &str, now: u64) -> String {
    parse_stamp(stamp)
        .map(|at| ago_secs(at, now))
        .unwrap_or_default()
}

pub fn ago_secs(at: i64, now: u64) -> String {
    let delta = now as i64 - at;
    if delta < 60 {
        return "just now".into();
    }
    if delta < 3600 {
        return format!("{}m ago", delta / 60);
    }
    if delta < 86_400 {
        return format!("{}h ago", delta / 3600);
    }
    if delta < 7 * 86_400 {
        return format!("{}d ago", delta / 86_400);
    }
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let (y, m, d) = civil(at.div_euclid(86_400));
    let (this_year, _, _) = civil(now as i64 / 86_400);
    let month = MONTHS[(m - 1).clamp(0, 11) as usize];
    if y == this_year {
        format!("{d} {month}")
    } else {
        format!("{d} {month} {y}")
    }
}

pub fn now() -> u64 {
    now_secs()
}

// ---- Studio --------------------------------------------------------------------

impl Studio {
    /// Read the feed if it is missing or stale (or always, with `force`).
    pub fn refresh_news(&mut self, force: bool) {
        let p = &mut self.platform;
        if p.loading || (!force && p.fetched.is_some_and(|at| at.elapsed() < FRESH)) {
            return;
        }
        p.loading = true;
        let session = p.session.clone();
        p.spawn(move || Outcome::Feed(fetch(session)));
    }

    pub fn toggle_news_editing(&mut self) {
        let p = &mut self.platform;
        p.editing = !p.editing && p.admin;
        if !p.editing {
            p.draft = Draft::default();
        }
    }

    pub fn toggle_news_post(&mut self, id: &str) {
        let open = &mut self.platform.open_post;
        *open = if open.as_deref() == Some(id) {
            None
        } else {
            Some(id.to_string())
        };
    }

    /// The primary button of whichever sign-in form is showing.
    pub fn platform_sign_in(&mut self) {
        let p = &mut self.platform;
        if p.signing {
            return;
        }
        let email = p.email.text.trim().to_string();
        let password = p.password.text.clone();
        let name = p.name.text.trim().to_string();
        let code: String = p.code.text.chars().filter(char::is_ascii_digit).collect();
        if email.is_empty() || !email.contains('@') {
            p.account_note = "Enter your email.".into();
            return;
        }
        let needs_password = matches!(
            p.step,
            AuthStep::SignIn | AuthStep::Create | AuthStep::Reset
        );
        if needs_password && password.chars().count() < 8 {
            p.account_note = if p.step == AuthStep::Reset {
                "Choose a new password of at least 8 characters.".into()
            } else {
                "Passwords are at least 8 characters.".into()
            };
            return;
        }
        let needs_code = matches!(
            p.step,
            AuthStep::Verify | AuthStep::CodeSent | AuthStep::Reset
        );
        if needs_code && code.len() != 6 {
            p.account_note = "Enter the 6-digit code from the email.".into();
            return;
        }
        if p.step == AuthStep::Create && name.is_empty() {
            p.account_note = "Enter the name to show on your account.".into();
            return;
        }
        p.signing = true;
        let step = p.step;
        p.account_note = match step {
            AuthStep::Create => "Creating your account…",
            AuthStep::Verify => "Checking the code…",
            AuthStep::Code => "Sending a code…",
            AuthStep::Forgot => "Sending a reset code…",
            AuthStep::Reset => "Saving your new password…",
            AuthStep::SignIn | AuthStep::CodeSent => "Signing in…",
        }
        .into();
        p.spawn(move || {
            Outcome::Auth(match step {
                AuthStep::SignIn => sign_in(email, password),
                AuthStep::Create => sign_up(name, email, password),
                AuthStep::Verify => verify_email(email, code, password),
                AuthStep::Code => send_code(email, "sign-in"),
                AuthStep::CodeSent => sign_in_code(email, code),
                AuthStep::Forgot => forgot_password(email),
                AuthStep::Reset => reset_password(email, code, password),
            })
        });
    }

    /// Switch the sign-in form, keeping the email typed so far.
    pub fn set_auth_step(&mut self, step: AuthStep) {
        let p = &mut self.platform;
        p.step = step;
        p.account_note.clear();
        p.code = TextEdit::new("");
        if step == AuthStep::Create
            && p.name.text.trim().is_empty()
            && !self.account.name.trim().is_empty()
        {
            p.name = TextEdit::new(self.account.name.trim());
        }
    }

    /// Email another verification or sign-in code.
    pub fn resend_code(&mut self) {
        let p = &mut self.platform;
        let email = p.email.text.trim().to_string();
        if p.signing || email.is_empty() {
            return;
        }
        let kind = match p.step {
            AuthStep::Verify => "email-verification",
            AuthStep::Reset => {
                p.signing = true;
                p.account_note = "Sending a new code…".into();
                p.spawn(move || Outcome::Auth(forgot_password(email)));
                return;
            }
            _ => "sign-in",
        };
        p.signing = true;
        p.account_note = "Sending a new code…".into();
        p.spawn(move || Outcome::Auth(send_code(email, kind)));
    }

    pub fn google_sign_in(&mut self) {
        let p = &mut self.platform;
        if p.signing {
            return;
        }
        if !crate::google::configured() {
            p.account_note = crate::google::unavailable().into();
            return;
        }
        p.signing = true;
        p.account_note = "Finish signing in with Google in your browser…".into();
        p.spawn(|| Outcome::Auth(sign_in_google()));
    }

    pub fn platform_sign_out(&mut self) {
        let p = &mut self.platform;
        if let Some(session) = p.session.take()
            && !cfg!(test)
        {
            crate::net::background(move || sign_out_remote(session));
        }
        forget_token();
        if let Err(err) = save_session(None) {
            p.account_note = err;
        } else {
            p.account_note = "Signed out.".into();
        }
        p.admin = false;
        p.editing = false;
        p.draft = Draft::default();
        p.password = TextEdit::new("");
        p.step = AuthStep::SignIn;
        p.users = crate::users::Users::default();
        p.store.signed_out();
        if matches!(
            self.surface,
            crate::model::Surface::Users | crate::model::Surface::Review
        ) {
            self.show_news();
        }
        self.refresh_news(true);
    }

    /// Open a blank record in the admin editor.
    pub fn news_new(&mut self, table: Table) {
        let mut draft = Draft {
            table: Some(table),
            ..Draft::default()
        };
        if table == Table::Featured {
            draft.rank = self
                .platform
                .feed
                .as_ref()
                .and_then(|feed| feed.featured.iter().map(|row| row.rank).max())
                .map_or(0, |rank| rank + 1);
        }
        self.platform.draft = draft;
    }

    /// Open an existing row in the admin editor.
    pub fn news_edit(&mut self, table: Table, key: &str) {
        let Some(feed) = self.platform.feed.as_ref() else {
            return;
        };
        let mut draft = Draft {
            table: Some(table),
            id: Some(key.to_string()),
            ..Draft::default()
        };
        let set = |edit: &mut TextEdit, value: &str| *edit = TextEdit::new(value);
        match table {
            Table::Posts => {
                let Some(row) = feed.posts.iter().find(|row| row.id == key) else {
                    return;
                };
                draft.kind = row.kind.clone();
                draft.pinned = row.pinned;
                draft.published = row.published;
                set(&mut draft.title, &row.title);
                set(&mut draft.summary, &row.summary);
                set(&mut draft.body, &row.body);
                set(&mut draft.image, &row.image_url);
                set(&mut draft.link, &row.link_url);
            }
            Table::Releases => {
                let Some(row) = feed.releases.iter().find(|row| row.id == key) else {
                    return;
                };
                draft.item = Some((row.item_kind.clone(), row.item_id.clone()));
                draft.published = row.published;
                set(&mut draft.title, &row.title);
                set(&mut draft.summary, &row.blurb);
                set(&mut draft.price, &row.price_label);
                set(&mut draft.image, &row.image_url);
            }
            Table::Featured => {
                let Some(row) = feed.featured.iter().find(|row| row.id == key) else {
                    return;
                };
                draft.scenario_id = row.scenario_id.clone();
                draft.ruleset = row.ruleset.clone();
                draft.rank = row.rank;
                draft.published = row.published;
                set(&mut draft.title, &row.title);
                set(&mut draft.summary, &row.blurb);
                set(&mut draft.image, &row.image_url);
            }
            Table::Accounts => {
                let Some(row) = feed.accounts.iter().find(|row| row.platform == key) else {
                    return;
                };
                draft.platform = row.platform.clone();
                draft.enabled = row.enabled;
                set(&mut draft.handle, &row.handle);
                set(&mut draft.link, &row.profile_url);
                set(&mut draft.source, &row.source_id);
            }
            Table::Social => {
                let Some(row) = feed.social.iter().find(|row| row.id == key) else {
                    return;
                };
                draft.platform = row.platform.clone();
                draft.published = row.published;
                draft.manual = row.manual;
                set(&mut draft.author, &row.author);
                set(&mut draft.body, &row.text);
                set(&mut draft.link, &row.url);
                set(&mut draft.image, &row.media_url);
            }
        }
        self.platform.draft = draft;
    }

    pub fn news_cancel(&mut self) {
        self.platform.draft = Draft::default();
    }

    /// Pick the Shop item a release points at; fills an empty title from it.
    pub fn news_pick_item(&mut self, kind: &str, id: &str, title: &str) {
        let draft = &mut self.platform.draft;
        draft.item = Some((kind.to_string(), id.to_string()));
        draft.menu.clear();
        if draft.title.text.trim().is_empty() {
            draft.title = TextEdit::new(title);
        }
    }

    /// Pick the scenario to feature; fills its title and ruleset.
    pub fn news_pick_scenario(&mut self, id: &str) {
        let scene = self
            .scenarios
            .iter()
            .find(|scene| scene.id == id)
            .cloned()
            .or_else(|| crate::model::shop_offer_scenario(id));
        let draft = &mut self.platform.draft;
        draft.menu.clear();
        draft.scenario_id = id.to_string();
        if let Some(scene) = scene {
            draft.ruleset = scene.ruleset.clone();
            if draft.title.text.trim().is_empty() {
                draft.title = TextEdit::new(&scene.title);
            }
            if draft.summary.text.trim().is_empty() {
                let first = first_paragraph(&scene.description);
                draft.summary = TextEdit::new(&first);
            }
        }
    }

    pub fn news_save(&mut self) {
        let p = &mut self.platform;
        let Some(table) = p.draft.table else { return };
        let Some(session) = p.session.clone() else {
            p.draft.error = "Sign in on the Account page first.".into();
            return;
        };
        let row = match p.draft.row() {
            Ok(row) => row,
            Err(err) => {
                p.draft.error = err;
                return;
            }
        };
        p.draft.error.clear();
        p.saving = true;
        let key = p.draft.id.clone();
        p.spawn(move || Outcome::Saved(write(session, table, key, Some(row))));
    }

    pub fn news_delete(&mut self) {
        let p = &mut self.platform;
        let (Some(table), Some(key)) = (p.draft.table, p.draft.id.clone()) else {
            return;
        };
        if !p.draft.confirm_delete {
            p.draft.confirm_delete = true;
            return;
        }
        let Some(session) = p.session.clone() else {
            return;
        };
        p.saving = true;
        p.spawn(move || Outcome::Saved(write(session, table, Some(key), None)));
    }

    /// Publish or hide one row without opening the editor.
    pub fn news_set_published(&mut self, table: Table, key: &str, published: bool) {
        let p = &mut self.platform;
        let Some(session) = p.session.clone() else {
            return;
        };
        let field = if table == Table::Accounts {
            "enabled"
        } else {
            "published"
        };
        let key = key.to_string();
        p.saving = true;
        p.spawn(move || {
            Outcome::Saved(write(
                session,
                table,
                Some(key),
                Some(json!({ field: published })),
            ))
        });
    }

    /// Swap a featured scenario with its neighbour (`-1` up, `1` down).
    pub fn news_move_featured(&mut self, id: &str, step: i64) {
        let p = &mut self.platform;
        let Some(feed) = p.feed.as_ref() else { return };
        let Some(session) = p.session.clone() else {
            return;
        };
        let Some(at) = feed.featured.iter().position(|row| row.id == id) else {
            return;
        };
        let to = at as i64 + step;
        if to < 0 || to as usize >= feed.featured.len() {
            return;
        }
        let a = feed.featured[at].clone();
        let b = feed.featured[to as usize].clone();
        let (rank_a, rank_b) = if a.rank == b.rank {
            (b.rank + step, a.rank)
        } else {
            (b.rank, a.rank)
        };
        p.saving = true;
        p.spawn(move || {
            Outcome::Saved(
                write(
                    session.clone(),
                    Table::Featured,
                    Some(a.id),
                    Some(json!({ "rank": rank_a })),
                )
                .and_then(|_| {
                    write(
                        session,
                        Table::Featured,
                        Some(b.id),
                        Some(json!({ "rank": rank_b })),
                    )
                })
                .map(|_| "Order saved.".into()),
            )
        });
    }

    pub fn sync_socials(&mut self) {
        let p = &mut self.platform;
        let Some(session) = p.session.clone() else {
            return;
        };
        if p.syncing {
            return;
        }
        p.syncing = true;
        p.note = "Syncing channels…".into();
        p.spawn(move || Outcome::Synced(sync(session)));
    }

    pub fn open_news_link(&mut self, url: &str) {
        match open_link(url) {
            Ok(()) => self.platform.opened = Some(url.to_string()),
            Err(err) => self.show_flash(err),
        }
    }

    /// A featured scenario starts from Play when it is on this machine.
    pub fn open_featured(&mut self, scenario_id: &str) {
        if self.scenarios.iter().any(|scene| scene.id == scenario_id) {
            self.show_play();
            self.pick_table_scenario(scenario_id);
        } else if crate::model::shop_offer_scenario(scenario_id).is_some() {
            self.show_library();
            self.pick_shop_scenario(scenario_id);
        } else {
            self.show_flash("That scenario isn't on this machine yet.");
        }
    }

    /// A release opens its Shop page. A ruleset you have opens with your rulesets.
    pub fn open_release(&mut self, kind: &str, id: &str) {
        match kind {
            "scenario"
                if self.scenarios.iter().any(|scene| scene.id == id)
                    || crate::model::shop_offer_scenario(id).is_some() =>
            {
                self.show_library();
                self.pick_shop_scenario(id);
            }
            "ruleset" if self.books.iter().any(|book| book.id == id) => {
                self.show_my_rules();
                self.open_ruleset(id);
            }
            "asset" => self.show_shop(crate::model::ShopSection::Assets),
            _ => self.show_flash("That item isn't in your Shop yet. Update Enedi to see it."),
        }
    }

    /// Drain finished platform jobs. True when the page needs a redraw.
    pub fn take_platform(&mut self) -> bool {
        let mut changed = false;
        loop {
            let outcome = match self.platform.rx.try_recv() {
                Ok(outcome) => outcome,
                Err(TryRecvError::Empty | TryRecvError::Disconnected) => break,
            };
            self.platform.pending = self.platform.pending.saturating_sub(1);
            self.apply_platform(outcome);
            changed = true;
        }
        changed
    }

    fn apply_platform(&mut self, outcome: Outcome) {
        match outcome {
            Outcome::Feed(result) => {
                let p = &mut self.platform;
                p.loading = false;
                p.fetched = Some(Instant::now());
                match result {
                    Ok(fetched) => {
                        if fetched.expired {
                            p.session = None;
                            let _ = save_session(None);
                            p.note = Fail::Expired.text();
                            p.account_note = Fail::Expired.text();
                        } else if p.note.starts_with("Can't reach") {
                            p.note.clear();
                        }
                        p.admin = fetched.admin;
                        if !p.admin {
                            p.editing = false;
                        }
                        store_feed(&fetched.feed);
                        let urls = fetched.feed.image_urls();
                        p.feed = Some(fetched.feed);
                        p.spawn(move || {
                            download_images(urls);
                            Outcome::Images
                        });
                    }
                    Err(err) => p.note = err,
                }
            }
            Outcome::Images => {}
            Outcome::Auth(reply) => self.apply_auth(reply),
            Outcome::Apply(apply) => apply(self),
            Outcome::Saved(result) => {
                self.platform.saving = false;
                match result {
                    Ok(message) => {
                        self.platform.draft = Draft::default();
                        self.show_flash(message);
                        self.refresh_news(true);
                    }
                    Err(err) => {
                        if self.platform.draft.table.is_some() {
                            self.platform.draft.error = err;
                        } else {
                            self.platform.note = err;
                        }
                    }
                }
            }
            Outcome::Synced(result) => {
                self.platform.syncing = false;
                match result {
                    Ok(summary) => {
                        self.platform.note = summary;
                        self.refresh_news(true);
                    }
                    Err(err) => self.platform.note = err,
                }
            }
        }
    }

    fn apply_auth(&mut self, reply: AuthReply) {
        let p = &mut self.platform;
        p.signing = false;
        match reply {
            AuthReply::Session(session) => {
                let who = if session.name.is_empty() {
                    session.email.clone()
                } else {
                    session.name.clone()
                };
                p.account_note = match save_session(Some(&session)) {
                    Ok(()) => format!("Signed in as {who}."),
                    Err(err) => format!(
                        "Signed in as {who}, but you'll need to sign in again next time. {err}"
                    ),
                };
                let was_gated = p.gated();
                p.admin = session.is_admin_role();
                p.session = Some(session.clone());
                p.password = TextEdit::new("");
                p.code = TextEdit::new("");
                p.step = AuthStep::SignIn;
                if self.account.name.trim().is_empty() && !session.name.trim().is_empty() {
                    self.pull_account();
                    self.account.name = session.name.trim().to_string();
                    self.account_name = TextEdit::new(session.name.trim());
                    self.keep_account();
                }
                // A table link stays at its table once the browser signs in.
                if was_gated
                    && !(crate::net::IN_BROWSER && self.surface == crate::model::Surface::Desk)
                {
                    self.show_news();
                }
                self.refresh_news(true);
                self.refresh_store(true);
            }
            AuthReply::Verify => {
                p.step = AuthStep::Verify;
                p.code = TextEdit::new("");
                p.account_note = format!(
                    "We emailed a 6-digit code to {}. Enter it to confirm your email.",
                    p.email.text.trim()
                );
            }
            AuthReply::CodeSent => {
                p.step = AuthStep::CodeSent;
                p.code = TextEdit::new("");
                p.account_note = format!(
                    "If {} has an Enedi account, a sign-in code is on its way.",
                    p.email.text.trim()
                );
            }
            AuthReply::ResetSent => {
                p.step = AuthStep::Reset;
                p.code = TextEdit::new("");
                p.password = TextEdit::new("");
                p.account_note = format!(
                    "If {} has an Enedi account, a reset code is on its way. Enter it with a new password.",
                    p.email.text.trim()
                );
            }
            AuthReply::Failed(err) => {
                if err.starts_with("Email verified") {
                    p.step = AuthStep::SignIn;
                }
                p.account_note = err;
            }
        }
    }

    /// Test hook: apply a sign-in reply as if a request had just finished.
    #[cfg(test)]
    pub fn take_auth_for_test(&mut self, session: Option<Session>, verify: bool) {
        let reply = match (session, verify) {
            (Some(session), _) => AuthReply::Session(session),
            (None, true) => AuthReply::Verify,
            (None, false) => AuthReply::Failed("That email and password don't match.".into()),
        };
        self.apply_auth(reply);
    }

    /// Test hook: deliver a feed as if it had just arrived.
    #[cfg(test)]
    pub fn take_feed_for_test(&mut self, feed: Feed, admin: bool, session: Option<Session>) {
        self.platform.session = session;
        self.apply_platform(Outcome::Feed(Ok(Fetched {
            feed,
            admin,
            expired: false,
        })));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blurbs_end_on_a_sentence_or_a_word() {
        assert_eq!(first_paragraph("Short one.\n\nSecond."), "Short one.");
        let long = format!(
            "{} Then the fires died and nobody knew why at all.",
            "The village waits. ".repeat(13)
        );
        let blurb = first_paragraph(&long);
        assert!(blurb.ends_with("waits."), "{blurb}");
        let words = "word ".repeat(80);
        let blurb = first_paragraph(&words);
        assert!(
            blurb.ends_with("word…") && blurb.chars().count() <= 281,
            "{blurb}"
        );
    }

    #[test]
    fn follow_links_come_from_the_profile_or_the_handle() {
        let account = |platform: &str, handle: &str, profile: &str| SocialAccount {
            platform: platform.into(),
            handle: handle.into(),
            profile_url: profile.into(),
            ..SocialAccount::default()
        };
        assert_eq!(
            follow_url(&account("youtube", "@Enedi", "")).as_deref(),
            Some("https://www.youtube.com/@Enedi")
        );
        assert_eq!(
            follow_url(&account("bluesky", "enedi.bsky.social", "")).as_deref(),
            Some("https://bsky.app/profile/enedi.bsky.social")
        );
        assert_eq!(
            follow_url(&account("discord", "123", "https://discord.gg/enedi")).as_deref(),
            Some("https://discord.gg/enedi")
        );
        assert_eq!(follow_url(&account("discord", "123", "")), None);
        assert_eq!(follow_url(&account("x", "a/b?c", "")), None);
        assert_eq!(
            follow_url(&account("x", "enedi", "http://x.com/enedi")).as_deref(),
            Some("https://x.com/enedi")
        );
    }

    #[test]
    fn the_session_cookie_is_found_among_set_cookie_headers() {
        let headers = vec![
            "__Secure-neon-auth.state=abc; Path=/".to_string(),
            "__Secure-neon-auth.session_token=tok.sig%3D; Max-Age=604800; Path=/; HttpOnly; Secure"
                .to_string(),
        ];
        assert_eq!(
            session_cookie(&headers).as_deref(),
            Some("__Secure-neon-auth.session_token=tok.sig%3D")
        );
        assert_eq!(
            session_cookie(&["__Secure-neon-auth.session_token=; Max-Age=0".to_string()]),
            None
        );
    }

    #[test]
    fn session_keychain_writes_are_skipped_when_memory_already_matches() {
        assert!(session_cache_matches(&Some(None), &None));
        assert!(session_cache_matches(
            &Some(Some("{\"a\":1}".into())),
            &Some("{\"a\":1}".into())
        ));
        assert!(
            !session_cache_matches(&None, &None),
            "unloaded cache must still read the OS once"
        );
        assert!(!session_cache_matches(
            &Some(Some("old".into())),
            &Some("new".into())
        ));
        assert!(!session_cache_matches(&Some(Some("x".into())), &None));
    }

    #[test]
    fn jwt_comes_from_header_or_session_body_and_alive_sessions_are_not_empty() {
        let header = Reply {
            status: 200,
            body: String::new(),
            cookies: vec![],
            jwt: Some("header.jwt".into()),
        };
        assert_eq!(jwt_from_reply(&header).as_deref(), Some("header.jwt"));
        let body = Reply {
            status: 200,
            body: r#"{"session":{"token":"body.jwt"},"user":{"id":"u"}}"#.into(),
            cookies: vec![],
            jwt: None,
        };
        assert_eq!(jwt_from_reply(&body).as_deref(), Some("body.jwt"));
        assert!(session_reply_alive(&body));
        let dead = Reply {
            status: 200,
            body: "null".into(),
            cookies: vec![],
            jwt: None,
        };
        assert!(!session_reply_alive(&dead));
        assert!(jwt_from_reply(&dead).is_none());
    }

    #[test]
    fn admin_decision_rejects_non_admin_and_banned_admin() {
        let user = Session {
            role: "user".into(),
            banned: false,
            email_verified: true,
            ..Session::default()
        };
        assert!(!user.is_admin_role());
        let admin = Session {
            role: "user, admin".into(),
            banned: false,
            email_verified: true,
            ..Session::default()
        };
        assert!(admin.is_admin_role());
        let banned = Session {
            role: "admin".into(),
            banned: true,
            email_verified: true,
            ..Session::default()
        };
        assert!(!banned.is_admin_role());
        assert!(admin.email_is_verified());
        let unverified = Session {
            role: "user".into(),
            email_verified: false,
            ..Session::default()
        };
        assert!(!unverified.email_is_verified());
        assert!(enedi_platform::accounts::may_read_submission(
            "seller-1", "seller-1", "user", false
        ));
        assert!(!enedi_platform::accounts::may_read_submission(
            "seller-2", "seller-1", "user", false
        ));
        assert!(enedi_platform::accounts::may_read_review_queue(
            "admin", false
        ));
    }

    #[test]
    fn data_api_rows_parse_with_nulls_and_unknown_columns() {
        let posts: Vec<NewsPost> = serde_json::from_str(
            r#"[{"id":"1","kind":"news","title":"Hi","summary":"","body":"","image_url":"","link_url":"",
                "pinned":true,"published":true,"published_at":null,"author_id":"u","created_at":"2026-12-10T00:00:00+00:00",
                "updated_at":"2026-12-10T00:00:00+00:00"}]"#,
        )
        .unwrap();
        assert_eq!(posts[0].title, "Hi");
        assert!(posts[0].pinned && posts[0].published_at.is_none());
        let accounts: Vec<SocialAccount> = serde_json::from_str(
            r#"[{"platform":"x","last_synced_at":null,"last_error":"Add X_BEARER_TOKEN"}]"#,
        )
        .unwrap();
        assert_eq!(accounts[0].last_error, "Add X_BEARER_TOKEN");
    }

    #[test]
    fn stamps_parse_with_offsets_and_read_as_ages() {
        let base = parse_stamp("2026-12-10T04:00:00+00:00").unwrap();
        assert_eq!(parse_stamp("2026-12-10T05:30:00.123456+01:30"), Some(base));
        assert_eq!(parse_stamp("2026-12-10T04:00:00Z"), Some(base));
        let now = base as u64;
        assert_eq!(ago("2026-12-10T03:58:00Z", now), "2m ago");
        assert_eq!(ago("2026-12-09T22:00:00Z", now), "6h ago");
        assert_eq!(ago("2026-12-07T04:00:00Z", now), "3d ago");
        assert_eq!(ago("2026-11-02T10:00:00Z", now), "2 Nov");
        assert_eq!(ago("2025-11-02T10:00:00Z", now), "2 Nov 2025");
        assert_eq!(ago("not a date", now), "");
        assert_eq!(
            parse_stamp(&iso_now()).map(|at| (at - now_secs() as i64).abs() < 2),
            Some(true)
        );
    }

    #[test]
    fn drafts_validate_before_anything_is_sent() {
        let mut draft = Draft {
            table: Some(Table::Posts),
            ..Draft::default()
        };
        assert_eq!(draft.row().unwrap_err(), "Give it a title.");
        draft.title = TextEdit::new("Dicebound 1.1");
        draft.link = TextEdit::new("http://insecure.example");
        assert_eq!(draft.row().unwrap_err(), "Link must start with https://.");
        draft.link = TextEdit::new("https://enedi.app/notes");
        draft.published = true;
        let row = draft.row().unwrap();
        assert_eq!(row["title"], "Dicebound 1.1");
        assert_eq!(row["published"], true);
        assert_eq!(row["kind"], "news");

        let release = Draft {
            table: Some(Table::Releases),
            title: TextEdit::new("Bell"),
            ..Draft::default()
        };
        assert_eq!(release.row().unwrap_err(), "Pick the Shop item.");
        let featured = Draft {
            table: Some(Table::Featured),
            title: TextEdit::new("Bell"),
            ..Draft::default()
        };
        assert_eq!(featured.row().unwrap_err(), "Pick the scenario.");

        let manual = Draft {
            table: Some(Table::Social),
            ..Draft::default()
        };
        assert_eq!(manual.row().unwrap_err(), "Write the post.");
        let manual = Draft {
            table: Some(Table::Social),
            body: TextEdit::new("Live now"),
            ..Draft::default()
        };
        let row = manual.row().unwrap();
        assert!(row["external_id"].as_str().unwrap().starts_with("manual-"));
        assert_eq!(row["manual"], true);

        let synced = Draft {
            table: Some(Table::Social),
            manual: false,
            published: false,
            ..Draft::default()
        };
        assert_eq!(synced.row().unwrap(), json!({ "published": false }));

        let channel = Draft {
            table: Some(Table::Accounts),
            handle: TextEdit::new("@enedi"),
            enabled: true,
            ..Draft::default()
        };
        assert_eq!(channel.row().unwrap()["handle"], "enedi");
    }

    #[test]
    fn sync_reports_read_as_one_line() {
        let body = r#"{"ok":true,"report":{"bluesky":{"ok":true,"posts":6},"x":{"ok":false,"error":"Add X_BEARER_TOKEN"}}}"#;
        assert_eq!(sync_summary(body), "Synced: Bluesky 6, X needs attention.");
        assert_eq!(
            sync_summary(r#"{"ok":true,"report":{}}"#),
            "Nothing to sync. Turn on a channel first."
        );
    }

    #[test]
    fn only_https_links_and_pictures_are_used() {
        assert!(open_link("https://bsky.app/profile/enedi").is_ok());
        assert!(open_link("file:///etc/passwd").is_err());
        assert!(open_link("https://x.com/a b").is_err());
        assert!(image_path("http://example.com/a.jpg").is_none());
        assert_eq!(image_path("https://a/b.jpg"), image_path("https://a/b.jpg"));
        assert!(is_picture(b"\x89PNG\r\n") && !is_picture(b"<html>"));
        assert_eq!(encode("a b/c"), "a%20b%2Fc");
    }

    /// Reads the live feed anonymously. `cargo test -- --ignored live_feed`.
    #[test]
    #[ignore]
    fn live_feed_reads_anonymously() {
        let fetched = fetch(None).expect("feed");
        assert!(!fetched.admin);
        assert!(fetched.feed.posts.iter().all(|post| post.published));
    }
}
