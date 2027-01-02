//! Admin › Users: who has an Enedi account, what they're doing, and the
//! controls to manage them. Lists come from the `admin_stats` / `admin_users`
//! database functions; actions go to Neon Auth's admin API. Studio asks
//! `enedi_platform::accounts` whether the caller may manage accounts. SQL
//! still refuses a non-admin as the database guard.

use rune::{El, TextEdit, col, el, row, text};
use rune_kit::{Button, ButtonVariant, Field, Kit, SegmentedControl, TextArea, TextInput};
use serde::Deserialize;
use serde_json::{Value, json};

use crate::model::Studio;
use crate::platform::{self, Apply, Fail, Session};
use crate::shell;

const PAGE: i64 = 50;
pub const BAN_LENGTHS: [(&str, Option<u64>); 4] = [
    ("1 day", Some(86_400)),
    ("7 days", Some(7 * 86_400)),
    ("30 days", Some(30 * 86_400)),
    ("Permanent", None),
];

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct Stats {
    pub users: i64,
    pub verified: i64,
    pub admins: i64,
    pub banned: i64,
    pub new_this_week: i64,
    pub active_today: i64,
    pub pending_reviews: i64,
    pub open_reports: i64,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default)]
pub struct UserRow {
    pub id: String,
    pub name: String,
    pub email: String,
    pub email_verified: bool,
    pub role: String,
    pub banned: bool,
    pub ban_reason: Option<String>,
    pub ban_expires: Option<String>,
    pub created_at: String,
    pub last_active: Option<String>,
    pub sessions: i64,
    pub submissions: i64,
    pub total: i64,
}

impl UserRow {
    /// The account still carries the admin role. A ban is a separate badge;
    /// platform admin itself is `is_admin_user(role, banned)`.
    pub fn is_admin(&self) -> bool {
        enedi_platform::accounts::role_includes_admin(&self.role)
    }

    pub fn is_platform_admin(&self) -> bool {
        enedi_platform::accounts::is_admin_user(&self.role, self.banned)
    }
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
#[serde(default, rename_all = "camelCase")]
pub struct UserSession {
    pub id: String,
    pub token: String,
    pub created_at: String,
    pub updated_at: String,
    pub expires_at: String,
    pub user_agent: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Confirm {
    Delete,
    SignOutAll,
}

#[derive(Default)]
pub struct Users {
    pub stats: Option<Stats>,
    pub rows: Vec<UserRow>,
    pub total: i64,
    pub offset: i64,
    pub search: TextEdit,
    pub loading: bool,
    pub selected: Option<String>,
    pub sessions: Vec<UserSession>,
    pub banning: bool,
    pub ban_reason: TextEdit,
    pub ban_for: usize,
    pub confirm: Option<Confirm>,
    pub working: bool,
    pub note: String,
}

impl Users {
    pub fn pick(&self) -> Option<&UserRow> {
        let id = self.selected.as_deref()?;
        self.rows.iter().find(|row| row.id == id)
    }
}

// ---- Requests ---------------------------------------------------------------

fn load(session: &Session, search: &str, offset: i64) -> Result<(Stats, Vec<UserRow>), String> {
    enedi_platform::accounts::require_platform_admin(&session.role, session.banned)
        .map_err(|err| err.error)?;
    let token = platform::bearer(Some(session)).map_err(Fail::text)?;
    let stats =
        platform::rest("POST", "rpc/admin_stats", &token, Some(&json!({}))).map_err(Fail::text)?;
    if !stats.ok() {
        return Err(stats.refusal("Enedi could not read account stats").text());
    }
    let stats: Stats = serde_json::from_str(&stats.body)
        .map_err(|_| "Account stats were unreadable.".to_string())?;
    let list = platform::rest(
        "POST",
        "rpc/admin_users",
        &token,
        Some(&json!({ "search": search, "lim": PAGE, "off": offset })),
    )
    .map_err(Fail::text)?;
    if !list.ok() {
        return Err(list.refusal("Enedi could not list accounts").text());
    }
    let rows: Vec<UserRow> = serde_json::from_str(&list.body)
        .map_err(|_| "The account list was unreadable.".to_string())?;
    Ok((stats, rows))
}

fn sessions(session: &Session, user_id: &str) -> Result<Vec<UserSession>, String> {
    let reply = platform::auth_post(
        session,
        "admin/list-user-sessions",
        &json!({ "userId": user_id }),
    )
    .map_err(Fail::text)?;
    if !reply.ok() {
        return Err(reply.refusal("Enedi could not list sessions").text());
    }
    let value: Value = serde_json::from_str(&reply.body).unwrap_or_default();
    Ok(
        serde_json::from_value(value.get("sessions").cloned().unwrap_or_default())
            .unwrap_or_default(),
    )
}

/// One admin action: the Better Auth path, its body, and what to say when it worked.
fn act(session: &Session, path: &str, body: Value, done: &str) -> Result<String, String> {
    let reply = platform::auth_post(session, path, &body).map_err(Fail::text)?;
    if !reply.ok() {
        return Err(reply.refusal("Enedi refused that change").text());
    }
    Ok(done.to_string())
}

fn send_reset(email: &str) -> Result<String, String> {
    let reply = platform::send(
        platform::agent()
            .post(&format!(
                "{}/forget-password/email-otp",
                platform::auth_url()
            ))
            .set("Origin", "http://localhost"),
        Some(&json!({ "email": email })),
    )
    .map_err(Fail::text)?;
    if !reply.ok() {
        return Err(reply.refusal("Enedi could not send the reset email").text());
    }
    Ok(format!("Password reset code sent to {email}."))
}

/// User agent → "Safari on macOS"-style label. The raw string stays out of view.
pub fn device(agent: &str) -> String {
    let browser = [
        ("Edg/", "Edge"),
        ("Chrome/", "Chrome"),
        ("Firefox/", "Firefox"),
        ("Safari/", "Safari"),
        ("EnediStudio", "Enedi Studio"),
        ("curl/", "curl"),
    ]
    .iter()
    .filter(|(needle, _)| agent.contains(needle))
    .map(|(_, name)| *name)
    .find(|name| *name != "Safari" || !agent.contains("Chrome/"))
    .unwrap_or("Unknown app");
    let os = [
        ("Windows", "Windows"),
        ("Mac OS X", "macOS"),
        ("Macintosh", "macOS"),
        ("iPhone", "iOS"),
        ("Android", "Android"),
        ("Linux", "Linux"),
    ]
    .iter()
    .find(|(needle, _)| agent.contains(needle))
    .map(|(_, name)| *name);
    match os {
        Some(os) => format!("{browser} on {os}"),
        None => browser.to_string(),
    }
}

// ---- Studio -------------------------------------------------------------------

impl Studio {
    pub fn show_users(&mut self) {
        if !self.platform.admin {
            self.show_news();
            return;
        }
        self.enter_surface(crate::model::Surface::Users);
        if self.platform.users.stats.is_none() {
            self.refresh_users();
        }
    }

    pub fn refresh_users(&mut self) {
        let p = &mut self.platform;
        let Some(session) = p.session.clone() else {
            return;
        };
        if enedi_platform::accounts::require_platform_admin(&session.role, session.banned).is_err()
        {
            p.users.note = "Admins only.".into();
            return;
        }
        if p.users.loading {
            return;
        }
        p.users.loading = true;
        let search = p.users.search.text.trim().to_string();
        let offset = p.users.offset;
        p.run(move || {
            let result = load(&session, &search, offset);
            Box::new(move |s: &mut Studio| {
                let users = &mut s.platform.users;
                users.loading = false;
                match result {
                    Ok((stats, rows)) => {
                        users.total = rows.first().map_or(0, |row| row.total);
                        users.stats = Some(stats);
                        users.rows = rows;
                        if users.pick().is_none() {
                            users.selected = None;
                        }
                    }
                    Err(err) => users.note = err,
                }
            }) as Apply
        });
    }

    pub fn search_users(&mut self) {
        self.platform.users.offset = 0;
        self.refresh_users();
    }

    pub fn page_users(&mut self, step: i64) {
        let users = &mut self.platform.users;
        let next = (users.offset + step * PAGE).max(0);
        if next == users.offset || next >= users.total.max(1) {
            return;
        }
        users.offset = next;
        self.refresh_users();
    }

    pub fn select_user(&mut self, id: &str) {
        let users = &mut self.platform.users;
        users.selected = Some(id.to_string());
        users.sessions.clear();
        users.banning = false;
        users.confirm = None;
        users.note.clear();
        users.ban_reason = TextEdit::new("");
        self.load_user_sessions();
    }

    fn load_user_sessions(&mut self) {
        let p = &mut self.platform;
        let (Some(session), Some(user)) = (p.session.clone(), p.users.selected.clone()) else {
            return;
        };
        p.run(move || {
            let result = sessions(&session, &user);
            Box::new(move |s: &mut Studio| {
                let users = &mut s.platform.users;
                if users.selected.as_deref() != Some(user.as_str()) {
                    return;
                }
                match result {
                    Ok(list) => users.sessions = list,
                    Err(err) => users.note = err,
                }
            }) as Apply
        });
    }

    /// Run one admin action on the selected account, then reload.
    fn user_action(
        &mut self,
        job: impl FnOnce(&Session) -> Result<String, String> + Send + 'static,
    ) {
        let p = &mut self.platform;
        let Some(session) = p.session.clone() else {
            return;
        };
        if enedi_platform::accounts::require_platform_admin(&session.role, session.banned).is_err()
        {
            p.users.note = "Admins only.".into();
            return;
        }
        if p.users.working {
            return;
        }
        p.users.working = true;
        p.users.note = "Working…".into();
        p.run(move || {
            let result = job(&session);
            Box::new(move |s: &mut Studio| {
                let users = &mut s.platform.users;
                users.working = false;
                users.confirm = None;
                match result {
                    Ok(done) => {
                        users.note = done.clone();
                        users.banning = false;
                        s.show_flash(done);
                    }
                    Err(err) => users.note = err,
                }
                s.refresh_users();
                s.load_user_sessions();
            }) as Apply
        });
    }

    fn picked_user(&self) -> Option<UserRow> {
        self.platform.users.pick().cloned()
    }

    fn is_me(&self, id: &str) -> bool {
        self.platform
            .session
            .as_ref()
            .is_some_and(|me| me.user_id == id)
    }

    pub fn user_set_admin(&mut self, admin: bool) {
        let Some(user) = self.picked_user() else {
            return;
        };
        if self.is_me(&user.id) && !admin {
            self.platform.users.note =
                "You can't remove your own admin role. Ask another admin.".into();
            return;
        }
        let role = if admin { "admin" } else { "user" };
        let done = if admin {
            format!("{} is now an admin.", user.name)
        } else {
            format!("{} is no longer an admin.", user.name)
        };
        self.user_action(move |session| {
            act(
                session,
                "admin/set-role",
                json!({ "userId": user.id, "role": role }),
                &done,
            )
        });
    }

    pub fn user_ban(&mut self) {
        let Some(user) = self.picked_user() else {
            return;
        };
        let users = &mut self.platform.users;
        if !users.banning {
            users.banning = true;
            users.confirm = None;
            return;
        }
        if self.is_me(&user.id) {
            self.platform.users.note = "You can't ban your own account.".into();
            return;
        }
        let users = &self.platform.users;
        let reason = users.ban_reason.text.trim().to_string();
        if reason.chars().count() < 3 {
            self.platform.users.note =
                "Give a reason. The player sees it when sign-in is refused.".into();
            return;
        }
        let (length, seconds) = BAN_LENGTHS[users.ban_for.min(BAN_LENGTHS.len() - 1)];
        let mut body = json!({ "userId": user.id, "banReason": reason });
        if let Some(seconds) = seconds {
            body["banExpiresIn"] = json!(seconds);
        }
        let done = format!("{} is banned ({}).", user.name, length.to_lowercase());
        self.user_action(move |session| act(session, "admin/ban-user", body, &done));
    }

    pub fn user_unban(&mut self) {
        let Some(user) = self.picked_user() else {
            return;
        };
        let done = format!("{} can sign in again.", user.name);
        self.user_action(move |session| {
            act(
                session,
                "admin/unban-user",
                json!({ "userId": user.id }),
                &done,
            )
        });
    }

    pub fn user_verify_email(&mut self) {
        let Some(user) = self.picked_user() else {
            return;
        };
        let done = format!("{} is marked verified.", user.email);
        self.user_action(move |session| {
            act(
                session,
                "admin/update-user",
                json!({ "userId": user.id, "data": { "emailVerified": true } }),
                &done,
            )
        });
    }

    pub fn user_send_reset(&mut self) {
        let Some(user) = self.picked_user() else {
            return;
        };
        self.user_action(move |_| send_reset(&user.email));
    }

    pub fn user_sign_out_everywhere(&mut self) {
        let Some(user) = self.picked_user() else {
            return;
        };
        if self.platform.users.confirm != Some(Confirm::SignOutAll) {
            self.platform.users.confirm = Some(Confirm::SignOutAll);
            return;
        }
        let done = format!("{} is signed out everywhere.", user.name);
        let me = self.is_me(&user.id);
        self.user_action(move |session| {
            act(
                session,
                "admin/revoke-user-sessions",
                json!({ "userId": user.id }),
                &done,
            )
        });
        if me {
            self.platform_sign_out();
        }
    }

    pub fn user_end_session(&mut self, token: &str) {
        let token = token.to_string();
        let mine = self
            .platform
            .session
            .as_ref()
            .is_some_and(|me| me.cookie.contains(&token));
        if mine {
            self.platform.users.note =
                "That's this Studio. Use Sign out on the Account page.".into();
            return;
        }
        self.user_action(move |session| {
            act(
                session,
                "admin/revoke-user-session",
                json!({ "sessionToken": token }),
                "Session ended.",
            )
        });
    }

    pub fn user_delete(&mut self) {
        let Some(user) = self.picked_user() else {
            return;
        };
        if self.is_me(&user.id) {
            self.platform.users.note = "You can't delete your own account here.".into();
            return;
        }
        if self.platform.users.confirm != Some(Confirm::Delete) {
            self.platform.users.confirm = Some(Confirm::Delete);
            return;
        }
        let done = format!("{} ({}) was deleted.", user.name, user.email);
        self.platform.users.selected = None;
        self.user_action(move |session| {
            act(
                session,
                "admin/remove-user",
                json!({ "userId": user.id }),
                &done,
            )
        });
    }

    pub fn cancel_user_confirm(&mut self) {
        let users = &mut self.platform.users;
        users.confirm = None;
        users.banning = false;
    }

    /// Deliver a user list as if it had just loaded (tests and snapshot scenes).
    pub fn seed_users(&mut self, stats: Stats, rows: Vec<UserRow>) {
        let users = &mut self.platform.users;
        users.loading = false;
        users.total = rows.first().map_or(0, |row| row.total);
        users.stats = Some(stats);
        users.rows = rows;
    }
}

// ---- Page -----------------------------------------------------------------------

pub fn page(s: &Studio, k: &Kit) -> (El, El, El) {
    let users = &s.platform.users;
    let mut body = col().w_full().min_w(0.0).gap(20.0).child(stats(s, k));
    body = body.child(search_bar(s, k));
    if !users.note.is_empty() && users.selected.is_none() {
        body = body.child(note(k, &users.note).key("users-note"));
    }
    let list = list(s, k);
    let layout = match detail(s, k) {
        Some(detail) => row()
            .w_full()
            .min_w(0.0)
            .gap(20.0)
            .items_start()
            .child(list.grow(1.0).min_w(0.0))
            .child(detail),
        None => row().w_full().min_w(0.0).child(list.grow(1.0).min_w(0.0)),
    };
    let page = col()
        .key("users-page")
        .w_full()
        .min_w(0.0)
        .padding(24.0)
        .pb(48.0)
        .pl(shell::PAGE_INSET)
        .child(body.child(layout));
    (col().w(0.0), shell::scrolling(page), col().w(0.0))
}

fn note(k: &Kit, value: &str) -> El {
    text(value.to_owned())
        .font(k.ty.small)
        .color(shell::status_color(k, value))
        .wrap()
        .w_full()
        .min_w(0.0)
}

fn chip(k: &Kit, value: &str) -> El {
    row()
        .padding(3.0)
        .pl(8.0)
        .pr(8.0)
        .radius(2.0)
        .border(1.0, shell::line(k))
        .fill(shell::plate(k))
        .shrink()
        .child(
            text(value.to_owned())
                .font(k.ty.small)
                .color(shell::strong(k)),
        )
}

fn meta(k: &Kit, value: &str) -> El {
    text(value.to_owned())
        .font(k.ty.small)
        .color(shell::quiet(k))
}

fn card(k: &Kit) -> El {
    col()
        .min_w(0.0)
        .padding(14.0)
        .gap(6.0)
        .radius(2.0)
        .fill(shell::plate(k))
        .border(1.0, shell::line(k))
}

fn stat(k: &Kit, label: &str, value: i64, key: &str) -> El {
    card(k)
        .w(150.0)
        .key(key.to_string())
        .child(
            text(value.to_string())
                .font(shell::serif(k, 26.0))
                .color(shell::strong(k)),
        )
        .child(meta(k, label))
}

fn stats(s: &Studio, k: &Kit) -> El {
    let Some(stats) = s.platform.users.stats.as_ref() else {
        return shell::prose(
            k,
            if s.platform.users.loading {
                "Loading accounts…"
            } else {
                "No account data yet."
            },
        )
        .key("users-loading");
    };
    let mut line = row()
        .w_full()
        .gap(12.0)
        .flex_wrap()
        .key("users-stats")
        .child(stat(k, "Accounts", stats.users, "users-stat-total"))
        .child(stat(
            k,
            "New this week",
            stats.new_this_week,
            "users-stat-new",
        ))
        .child(stat(
            k,
            "Active today",
            stats.active_today,
            "users-stat-active",
        ))
        .child(stat(k, "Verified", stats.verified, "users-stat-verified"))
        .child(stat(k, "Admins", stats.admins, "users-stat-admins"))
        .child(stat(k, "Banned", stats.banned, "users-stat-banned"));
    let reviews = stats.pending_reviews;
    let reports = stats.open_reports;
    // Two counts, two tiles. Both open the Store review page.
    line = line
        .child(
            stat(k, "To review", reviews, "users-stat-review").on_press(|s: &mut Studio| {
                s.show_review();
                s.set_review_tab(crate::store::ReviewTab::Pending);
            }),
        )
        .child(
            stat(k, "Open reports", reports, "users-stat-reports").on_press(|s: &mut Studio| {
                s.show_review();
                s.set_review_tab(crate::store::ReviewTab::Reports);
            }),
        );
    line
}

fn search_bar(s: &Studio, k: &Kit) -> El {
    let users = &s.platform.users;
    row()
        .w_full()
        .gap(8.0)
        .items_end()
        .key("users-search-bar")
        .child(
            Field::new()
                .label("Find an account")
                .control(
                    TextInput::new(&users.search)
                        .label("Find an account")
                        .placeholder("Name or email")
                        .spellcheck(false)
                        .width(None)
                        .on_edit(|s: &mut Studio| &mut s.platform.users.search)
                        .on_change(|_: &mut Studio, _| {})
                        .on_submit(|s: &mut Studio, _| s.search_users())
                        .build(k)
                        .w_full()
                        .min_w(0.0),
                )
                .build(k)
                .grow(1.0)
                .min_w(0.0),
        )
        .child(
            Button::new("Search")
                .variant(ButtonVariant::Outline)
                .on_press(|s: &mut Studio| s.search_users())
                .build(k)
                .key("users-search"),
        )
        .child(
            Button::new(if users.loading {
                "Loading…"
            } else {
                "Refresh"
            })
            .variant(ButtonVariant::Ghost)
            .disabled(users.loading)
            .on_press(|s: &mut Studio| s.refresh_users())
            .build(k)
            .key("users-refresh"),
        )
}

fn badges(k: &Kit, user: &UserRow) -> El {
    let mut tags = row().gap(6.0).items_center();
    if user.is_admin() {
        tags = tags.child(chip(k, "Admin"));
    }
    if user.banned {
        tags = tags.child(chip(k, "Banned"));
    }
    if !user.email_verified {
        tags = tags.child(chip(k, "Unverified"));
    }
    tags
}

fn list(s: &Studio, k: &Kit) -> El {
    let users = &s.platform.users;
    let now = platform::now();
    let mut column = col().w_full().min_w(0.0).gap(8.0).key("users-list");
    if users.rows.is_empty() {
        let empty = if users.loading {
            "Loading…"
        } else if users.search.text.trim().is_empty() {
            "No accounts yet."
        } else {
            "No accounts match."
        };
        return column.child(shell::prose(k, empty));
    }
    for user in &users.rows {
        let on = users.selected.as_deref() == Some(user.id.as_str());
        let id = user.id.clone();
        let active = user
            .last_active
            .as_deref()
            .map(|at| format!("Active {}", platform::ago(at, now)))
            .unwrap_or_else(|| "Never signed in".into());
        let name = if user.name.trim().is_empty() {
            "(no name)".to_string()
        } else {
            user.name.clone()
        };
        let line = row()
            .w_full()
            .min_w(0.0)
            .gap(12.0)
            .items_center()
            .child(
                col()
                    .grow(1.0)
                    .min_w(0.0)
                    .gap(3.0)
                    .child(
                        row()
                            .gap(8.0)
                            .items_center()
                            .child(text(name).font(k.ty.body).color(shell::strong(k)))
                            .child(badges(k, user)),
                    )
                    .child(meta(k, &user.email)),
            )
            .child(
                col()
                    .gap(3.0)
                    .items_end()
                    .child(meta(
                        k,
                        &format!("Joined {}", platform::ago(&user.created_at, now)),
                    ))
                    .child(meta(k, &active)),
            );
        let mut item = card(k)
            .w_full()
            .key(format!("user-{}", user.id))
            .child(line)
            .on_press(move |s: &mut Studio| s.select_user(&id));
        if on {
            item = item.border(1.0, shell::strong(k).alpha(0.5));
        }
        column = column.child(item);
    }
    if users.total > PAGE {
        let first = users.offset + 1;
        let last = (users.offset + users.rows.len() as i64).min(users.total);
        column = column.child(
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .key("users-pages")
                .child(meta(k, &format!("{first}–{last} of {}", users.total)).grow(1.0))
                .child(
                    Button::new("Previous")
                        .variant(ButtonVariant::Ghost)
                        .disabled(users.offset == 0)
                        .on_press(|s: &mut Studio| s.page_users(-1))
                        .build(k)
                        .key("users-prev"),
                )
                .child(
                    Button::new("Next")
                        .variant(ButtonVariant::Ghost)
                        .disabled(last >= users.total)
                        .on_press(|s: &mut Studio| s.page_users(1))
                        .build(k)
                        .key("users-next"),
                ),
        );
    }
    column
}

fn line(k: &Kit, label: &str, value: &str) -> El {
    col()
        .gap(2.0)
        .w_full()
        .min_w(0.0)
        .child(shell::kicker(k, label))
        .child(
            text(value.to_owned())
                .font(k.ty.body)
                .color(shell::strong(k))
                .wrap()
                .w_full()
                .min_w(0.0)
                .selection_enabled(true),
        )
}

fn action(
    k: &Kit,
    label: &str,
    key: &str,
    variant: ButtonVariant,
    disabled: bool,
    help: &str,
    on: impl Fn(&mut Studio) + 'static,
) -> El {
    let mut button = Button::new(label.to_owned())
        .variant(variant)
        .disabled(disabled)
        .on_press(on);
    if !help.is_empty() {
        button = button.help(help.to_owned());
    }
    button.build(k).w_full().key(key.to_string())
}

fn detail(s: &Studio, k: &Kit) -> Option<El> {
    let users = &s.platform.users;
    let user = users.pick()?;
    let now = platform::now();
    let me = s.is_me(&user.id);
    let busy = users.working;
    let mut panel = card(k)
        .w(360.0)
        .gap(12.0)
        .key("user-detail")
        .child(shell::stack_title(
            k,
            if user.name.trim().is_empty() {
                &user.email
            } else {
                &user.name
            },
        ))
        .child(badges(k, user))
        .child(line(
            k,
            "Email",
            &format!(
                "{}{}",
                user.email,
                if user.email_verified {
                    ""
                } else {
                    " (not verified)"
                }
            ),
        ))
        .child(line(k, "Joined", &platform::ago(&user.created_at, now)))
        .child(line(
            k,
            "Last active",
            &user
                .last_active
                .as_deref()
                .map(|at| platform::ago(at, now))
                .unwrap_or_else(|| "Never".into()),
        ))
        .child(line(k, "Store submissions", &user.submissions.to_string()))
        .child(
            text(format!("Account id {}", user.id))
                .font(k.ty.small)
                .color(shell::quiet(k))
                .selection_enabled(true)
                .key("user-detail-id"),
        );
    if user.banned {
        let until = user
            .ban_expires
            .as_deref()
            .map(|at| format!("until {}", platform::ago(at, now).trim_end_matches(" ago")))
            .unwrap_or_else(|| "permanently".into());
        panel = panel.child(line(
            k,
            "Banned",
            &format!("{} ({until})", user.ban_reason.clone().unwrap_or_default()),
        ));
    }

    panel = panel.child(shell::kicker(
        k,
        &format!("Sessions ({})", users.sessions.len()),
    ));
    if users.sessions.is_empty() {
        panel = panel.child(meta(k, "No active sessions."));
    }
    for session in &users.sessions {
        let token = session.token.clone();
        panel = panel.child(
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .key(format!("user-session-{}", session.id))
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(
                            text(device(session.user_agent.as_deref().unwrap_or_default()))
                                .font(k.ty.small)
                                .color(shell::strong(k)),
                        )
                        .child(meta(
                            k,
                            &format!("Active {}", platform::ago(&session.updated_at, now)),
                        )),
                )
                .child(
                    Button::new("End")
                        .variant(ButtonVariant::Ghost)
                        .disabled(busy)
                        .on_press(move |s: &mut Studio| s.user_end_session(&token))
                        .build(k)
                        .key(format!("user-session-end-{}", session.id)),
                ),
        );
    }

    let mine = if me { "This is your account" } else { "" };
    let mut actions = col().w_full().gap(8.0).key("user-actions");
    actions = actions.child(if users.confirm == Some(Confirm::SignOutAll) {
        action(
            k,
            "Confirm sign out everywhere",
            "user-signout-all",
            ButtonVariant::Danger,
            busy,
            "",
            |s| s.user_sign_out_everywhere(),
        )
    } else {
        action(
            k,
            "Sign out everywhere",
            "user-signout-all",
            ButtonVariant::Outline,
            busy || users.sessions.is_empty(),
            "",
            |s| s.user_sign_out_everywhere(),
        )
    });
    actions = actions.child(if user.is_admin() {
        action(
            k,
            "Remove admin",
            "user-admin",
            ButtonVariant::Outline,
            busy || me,
            mine,
            |s| s.user_set_admin(false),
        )
    } else {
        action(
            k,
            "Make admin",
            "user-admin",
            ButtonVariant::Outline,
            busy,
            "Admins edit News, manage accounts and review the store",
            |s| s.user_set_admin(true),
        )
    });
    if !user.email_verified {
        actions = actions.child(action(
            k,
            "Mark email verified",
            "user-verify",
            ButtonVariant::Outline,
            busy,
            "",
            |s| s.user_verify_email(),
        ));
    }
    actions = actions.child(action(
        k,
        "Email a password reset code",
        "user-reset",
        ButtonVariant::Outline,
        busy,
        "",
        |s| s.user_send_reset(),
    ));
    if user.banned {
        actions = actions.child(action(
            k,
            "Unban",
            "user-unban",
            ButtonVariant::Outline,
            busy,
            "",
            |s| s.user_unban(),
        ));
    } else if users.banning {
        let lengths: Vec<&str> = BAN_LENGTHS.iter().map(|(label, _)| *label).collect();
        actions = actions
            .child(
                Field::new()
                    .label("Reason")
                    .control(
                        TextArea::new(&users.ban_reason)
                            .label("Reason")
                            .width(None)
                            .rows(2)
                            .on_edit(|s: &mut Studio| &mut s.platform.users.ban_reason)
                            .on_change(|_: &mut Studio, _| {})
                            .build(k),
                    )
                    .build(k),
            )
            .child(
                SegmentedControl::new(&lengths, Some(users.ban_for))
                    .label("Ban length")
                    .width(None)
                    .on_pick(|s: &mut Studio, i, _| s.platform.users.ban_for = i)
                    .build(k)
                    .key("user-ban-length"),
            )
            .child(
                row()
                    .w_full()
                    .gap(8.0)
                    .child(
                        action(
                            k,
                            "Ban account",
                            "user-ban",
                            ButtonVariant::Danger,
                            busy,
                            "",
                            |s| s.user_ban(),
                        )
                        .grow(1.0),
                    )
                    .child(
                        Button::new("Cancel")
                            .variant(ButtonVariant::Ghost)
                            .on_press(|s: &mut Studio| s.cancel_user_confirm())
                            .build(k)
                            .key("user-ban-cancel"),
                    ),
            );
    } else {
        actions = actions.child(action(
            k,
            "Ban…",
            "user-ban",
            ButtonVariant::Outline,
            busy || me,
            mine,
            |s| s.user_ban(),
        ));
    }
    actions = actions.child(if users.confirm == Some(Confirm::Delete) {
        col()
            .w_full()
            .gap(6.0)
            .child(note(
                k,
                &format!(
                    "Delete {} and everything they own on Enedi? This can't be undone.",
                    user.email
                ),
            ))
            .child(
                row()
                    .w_full()
                    .gap(8.0)
                    .child(
                        action(
                            k,
                            "Delete account",
                            "user-delete",
                            ButtonVariant::Danger,
                            busy,
                            "",
                            |s| s.user_delete(),
                        )
                        .grow(1.0),
                    )
                    .child(
                        Button::new("Cancel")
                            .variant(ButtonVariant::Ghost)
                            .on_press(|s: &mut Studio| s.cancel_user_confirm())
                            .build(k)
                            .key("user-delete-cancel"),
                    ),
            )
    } else {
        action(
            k,
            "Delete account…",
            "user-delete",
            ButtonVariant::Danger,
            busy || me,
            mine,
            |s| s.user_delete(),
        )
    });
    panel = panel
        .child(
            el().w_full()
                .h(1.0)
                .fill(shell::strong(k).alpha(0.1))
                .a11y_hidden(),
        )
        .child(actions);
    if !users.note.is_empty() {
        panel = panel.child(note(k, &users.note).key("user-note"));
    }
    Some(panel)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn devices_read_as_browser_and_system() {
        assert_eq!(
            device(
                "Mozilla/5.0 (Macintosh; Intel Mac OS X 14_0) AppleWebKit/605 Version/17.0 Safari/605"
            ),
            "Safari on macOS"
        );
        assert_eq!(
            device("Mozilla/5.0 (Windows NT 10.0) Chrome/120 Safari/537"),
            "Chrome on Windows"
        );
        assert_eq!(device("EnediStudio/0.1.0"), "Enedi Studio");
        assert_eq!(device(""), "Unknown app");
    }

    #[test]
    fn admin_rows_parse_from_the_database() {
        let rows: Vec<UserRow> = serde_json::from_str(
            r#"[{"id":"u1","name":"Flow","email":"f@x.io","email_verified":true,"role":"user,admin","banned":false,
                "ban_reason":null,"ban_expires":null,"created_at":"2026-12-10T11:14:33+00:00","last_active":null,
                "sessions":2,"submissions":0,"total":4}]"#,
        )
        .unwrap();
        assert!(rows[0].is_admin() && rows[0].last_active.is_none());
        assert!(rows[0].is_platform_admin());
        assert_eq!(rows[0].total, 4);
        let banned_admin = UserRow {
            role: "admin".into(),
            banned: true,
            ..UserRow::default()
        };
        assert!(banned_admin.is_admin());
        assert!(!banned_admin.is_platform_admin());
        assert!(
            enedi_platform::accounts::require_platform_admin("user", false).is_err(),
            "a non-admin cannot list accounts"
        );
        let sessions: Vec<UserSession> = serde_json::from_str(
            r#"[{"id":"s1","token":"t","createdAt":"2026-12-10T11:14:52Z","updatedAt":"2026-12-10T11:14:52Z","expiresAt":"2026-12-17T11:14:52Z","userAgent":"curl/8","ipAddress":"x"}]"#,
        )
        .unwrap();
        assert_eq!(device(sessions[0].user_agent.as_deref().unwrap()), "curl");
    }
}
