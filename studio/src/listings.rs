//! What an admin changes in the Shop: which built-in items it shows, and what any
//! listing says. Built-in items keep their own words in the app; the store holds
//! only what differs. Hiding or editing one never touches the game itself.

use std::path::PathBuf;

use enedi_core::platform::currency::{self, Currency};
use enedi_core::platform::{b64_decode, b64_encode};
use rune::{El, TextEdit, col, row, text};
use rune_kit::{Button, ButtonVariant, Kit};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::community::{draft_area, draft_input};
use crate::model::{CatalogItem, Credits, Studio, Upload};
use crate::money;
use crate::platform::{self, Apply, Fail, Session};
use crate::shelf_files::Incoming;
use crate::shell;
use crate::store::Listing;

/// A picture travels through the Data API as text, so it stays small.
const PICTURE_LIMIT: usize = 1_000_000;

/// What the store says about one built-in item. Whatever is `None` is shown the
/// way the app itself describes the item.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct CatalogRow {
    pub kind: String,
    pub item_id: String,
    pub hidden: bool,
    pub title: Option<String>,
    pub summary: Option<String>,
    pub credits: Option<Credits>,
    pub picture_id: Option<String>,
    pub price_minor: Option<i64>,
    pub price_currency: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Target {
    /// `kind` and id of something that comes with the app.
    BuiltIn(String, String),
    /// A seller's approved submission.
    Seller(String),
}

#[derive(Clone, Debug, PartialEq)]
pub enum Picture {
    /// The game's own picture, or the one the seller sent.
    Own,
    /// One an admin chose earlier.
    Stored(String),
    /// One chosen just now, not sent yet.
    Chosen { name: String, bytes: Vec<u8> },
}

pub struct ListingDraft {
    pub target: Target,
    pub title: TextEdit,
    pub summary: TextEdit,
    pub designer: TextEdit,
    pub author: TextEdit,
    pub publisher: TextEdit,
    pub developer: TextEdit,
    /// What the Shop says it will cost later, in `currency`. Empty is free.
    pub price: TextEdit,
    pub currency: &'static Currency,
    pub picture: Picture,
    pub error: String,
}

impl ListingDraft {
    fn new(
        target: Target,
        title: &str,
        summary: &str,
        credits: &Credits,
        price: (i64, &'static Currency),
        picture: Option<&str>,
    ) -> Self {
        Self {
            target,
            title: TextEdit::new(title),
            summary: TextEdit::new(summary),
            designer: TextEdit::new(&credits.designer),
            author: TextEdit::new(&credits.author),
            publisher: TextEdit::new(&credits.publisher),
            developer: TextEdit::new(&credits.developer),
            price: TextEdit::new(&match price {
                (0, _) => String::new(),
                (minor, currency) => currency.plain(minor),
            }),
            currency: price.1,
            picture: picture.map_or(Picture::Own, |id| Picture::Stored(id.to_string())),
            error: String::new(),
        }
    }

    fn credits(&self) -> Credits {
        let said = |edit: &TextEdit| edit.text.trim().to_string();
        Credits {
            designer: said(&self.designer),
            author: said(&self.author),
            publisher: said(&self.publisher),
            developer: said(&self.developer),
        }
    }

    fn problem(&self) -> Option<String> {
        let title = self.title.text.trim().chars().count();
        if title == 0 {
            return Some("Give it a title.".into());
        }
        if title > 200 {
            return Some("Keep the title under 200 characters.".into());
        }
        if self.summary.text.trim().chars().count() > 4000 {
            return Some("Keep the description under 4,000 characters.".into());
        }
        self.currency.read(&self.price.text).err()
    }

    /// The function to call and what to send it. `own` is how the app describes a
    /// built-in item: what matches it is sent as nothing, so the listing keeps
    /// following the game.
    pub fn request(&self, own: Option<&CatalogItem>, picture: Option<String>) -> (&str, Value) {
        let (title, summary) = (self.title.text.trim(), self.summary.text.trim());
        let credits = self.credits();
        // `problem` has refused anything that does not read.
        let price = self.currency.read(&self.price.text).unwrap_or(0);
        match &self.target {
            Target::BuiltIn(kind, id) => {
                let changed = |now: &str, was: Option<&str>| {
                    (was.map(str::trim) != Some(now)).then(|| now.to_string())
                };
                (
                    "rpc/admin_edit_catalog",
                    json!({
                        "item_kind": kind,
                        "item": id,
                        "new_title": changed(title, own.map(|item| item.title.as_str())),
                        "new_summary": changed(summary, own.map(|item| item.description.as_str())),
                        "new_credits": (own.map(|item| &item.credit) != Some(&credits)).then_some(&credits),
                        "new_price_minor": (price > 0).then_some(price),
                        "new_price_currency": (price > 0).then_some(self.currency.code),
                        "new_picture": picture,
                    }),
                )
            }
            Target::Seller(id) => (
                "rpc/admin_edit_listing",
                json!({
                    "submission": id,
                    "new_title": title,
                    "new_summary": summary,
                    "new_credits": credits,
                    "new_price_minor": price,
                    "new_price_currency": self.currency.code,
                    "new_picture": picture,
                }),
            ),
        }
    }
}

// ---- Pictures ------------------------------------------------------------------

fn picture_path(id: &str) -> Option<PathBuf> {
    if id.is_empty() || !id.chars().all(|c| c.is_ascii_hexdigit() || c == '-') {
        return None;
    }
    Some(
        crate::hold::data_root()
            .join("platform-images")
            .join(format!("listing-{id}.img")),
    )
}

pub fn picture(id: &str, width: f32) -> Option<rune::Pixels> {
    crate::pictures::open_at(&picture_path(id)?, width)
}

/// What a seller's listing shows: the picture an admin chose, else the cover sent.
pub fn listing_art(listing: &Listing, width: f32) -> Option<rune::Pixels> {
    match listing.picture_id.as_deref() {
        Some(id) => picture(id, width),
        None => crate::store::cover(&listing.id, width),
    }
}

/// Download the chosen pictures that are not on this computer yet.
pub fn fetch_pictures(token: &str, ids: impl Iterator<Item = String>) {
    #[derive(Deserialize)]
    struct Row {
        data: String,
    }
    for id in ids {
        let Some(path) = picture_path(&id).filter(|path| !path.is_file()) else {
            continue;
        };
        let Ok(rows) =
            platform::rows::<Row>(token, &format!("shop_pictures?select=id,data&id=eq.{id}"))
        else {
            continue;
        };
        let Some(bytes) = rows
            .first()
            .and_then(|row| b64_decode(&row.data))
            .filter(|bytes| platform::is_picture(bytes))
        else {
            continue;
        };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let tmp = path.with_extension("part");
        if std::fs::write(&tmp, bytes).is_ok() {
            let _ = std::fs::rename(tmp, path);
        }
    }
}

// ---- Requests ------------------------------------------------------------------

fn call(session: &Session, path: &str, body: &Value) -> Result<String, String> {
    let token = platform::bearer(Some(session)).map_err(Fail::text)?;
    let reply = platform::rest("POST", path, &token, Some(body)).map_err(Fail::text)?;
    if !reply.ok() {
        return Err(reply.refusal("Enedi could not change the listing").text());
    }
    Ok(reply.body)
}

fn send_picture(session: &Session, bytes: &[u8]) -> Result<String, String> {
    let data = b64_encode(bytes);
    let reply = call(session, "rpc/admin_add_picture", &json!({ "data": data }))?;
    serde_json::from_str(&reply).map_err(|_| "The picture was not stored.".to_string())
}

impl Studio {
    pub fn catalog_row(&self, kind: &str, id: &str) -> Option<&CatalogRow> {
        self.platform
            .feed
            .as_ref()?
            .catalog
            .iter()
            .find(|row| row.kind == kind && row.item_id == id)
    }

    /// Whether an admin took this built-in item off the Shop's shelves. Only the
    /// Shop asks: Play, your own shelves and saved campaigns never do.
    pub fn catalog_hidden(&self, kind: &str, id: &str) -> bool {
        self.catalog_row(kind, id).is_some_and(|row| row.hidden)
    }

    /// Take a built-in item off the Shop's shelves, or put it back.
    pub fn hide_catalog_item(&mut self, kind: &str, id: &str, hide: bool) {
        let Some(session) = self.platform.session.clone() else {
            return;
        };
        if std::mem::replace(&mut self.platform.store.working, true) {
            return;
        }
        let body = json!({ "item_kind": kind, "item": id, "hide": hide });
        self.platform.run(move || {
            let result = call(&session, "rpc/admin_hide_catalog", &body);
            Box::new(move |s: &mut Studio| {
                s.platform.store.working = false;
                match result {
                    Ok(_) => {
                        s.show_flash(if hide {
                            "Hidden from the Shop."
                        } else {
                            "Back in the Shop."
                        });
                        s.refresh_news(true);
                    }
                    Err(err) => s.show_flash(err),
                }
            }) as Apply
        });
    }

    /// Open the editor on whatever the review page shows.
    pub fn edit_listing(&mut self) {
        let store = &self.platform.store;
        let priced = |minor, code: &str| {
            let currency = currency::find(code).unwrap_or_else(|| money::home(&self.account));
            (minor, currency)
        };
        let draft = if let Some(key) = store.catalog_pick.as_deref() {
            self.shop_catalog()
                .iter()
                .find(|item| item.key() == key)
                .map(|item| {
                    ListingDraft::new(
                        Target::BuiltIn(item.kind.into(), item.id.clone()),
                        &item.title,
                        &item.description,
                        &item.credit,
                        priced(item.price_minor, &item.price_currency),
                        item.picture.as_deref(),
                    )
                })
        } else {
            store.reviewing().map(|sub| {
                ListingDraft::new(
                    Target::Seller(sub.id.clone()),
                    &sub.title,
                    &sub.summary,
                    &sub.credits,
                    priced(sub.price_minor, &sub.price_currency),
                    sub.picture_id.as_deref(),
                )
            })
        };
        self.platform.store.editing = draft;
    }

    pub fn pick_listing_picture(&mut self, tx: &mut rune::Tx) {
        let options = rune::FileDialogOptions {
            title: "Choose a picture".into(),
            ..Default::default()
        }
        .filter("Pictures", &["png", "jpg", "jpeg", "webp"]);
        self.choose_files(options, false, Upload::ListingPicture, tx);
    }

    pub fn take_listing_picture(&mut self, file: &Incoming) {
        let Some(draft) = self.platform.store.editing.as_mut() else {
            return;
        };
        draft.error = if file.bytes.len() > PICTURE_LIMIT {
            "Choose a picture smaller than 1 MB.".into()
        } else if !platform::is_picture(&file.bytes) {
            "That file isn't a picture the Shop can show.".into()
        } else {
            draft.picture = Picture::Chosen {
                name: file.name.clone(),
                bytes: file.bytes.clone(),
            };
            String::new()
        };
    }

    pub fn save_listing(&mut self) {
        let Some(session) = self.platform.session.clone() else {
            return;
        };
        let own = match self.platform.store.editing.as_ref().map(|d| &d.target) {
            Some(Target::BuiltIn(kind, id)) => self.own_catalog_item(kind, id),
            _ => None,
        };
        let store = &mut self.platform.store;
        let Some(draft) = store.editing.as_mut() else {
            return;
        };
        if store.working {
            return;
        }
        if let Some(problem) = draft.problem() {
            draft.error = problem;
            return;
        }
        draft.error.clear();
        store.working = true;
        let (chosen, stored) = match &draft.picture {
            Picture::Own => (None, None),
            Picture::Stored(id) => (None, Some(id.clone())),
            Picture::Chosen { bytes, .. } => (Some(bytes.clone()), None),
        };
        let (path, mut body) = draft.request(own.as_ref(), stored);
        let path = path.to_string();
        self.platform.run(move || {
            let result = chosen
                .map(|bytes| send_picture(&session, &bytes))
                .transpose()
                .and_then(|id| {
                    if let Some(id) = id {
                        body["new_picture"] = json!(id);
                    }
                    call(&session, &path, &body)
                });
            Box::new(move |s: &mut Studio| {
                let store = &mut s.platform.store;
                store.working = false;
                match result {
                    Ok(_) => {
                        store.editing = None;
                        s.show_flash("Listing saved.");
                        s.refresh_news(true);
                        s.refresh_store(true);
                    }
                    Err(err) => match store.editing.as_mut() {
                        Some(draft) => draft.error = err,
                        None => s.show_flash(err),
                    },
                }
            }) as Apply
        });
    }

    /// Put a built-in item's own words back in the editor. Saving then clears
    /// what the store holds.
    pub fn restore_own_listing(&mut self) {
        let own = match self.platform.store.editing.as_ref().map(|d| &d.target) {
            Some(Target::BuiltIn(kind, id)) => self.own_catalog_item(kind, id),
            _ => None,
        };
        if let Some(own) = own {
            self.platform.store.editing = Some(ListingDraft::new(
                Target::BuiltIn(own.kind.into(), own.id.clone()),
                &own.title,
                &own.description,
                &own.credit,
                (0, money::home(&self.account)),
                None,
            ));
        }
    }
}

// ---- The editor ------------------------------------------------------------------

fn edit(s: &mut Studio, pick: fn(&mut ListingDraft) -> &mut TextEdit) -> &mut TextEdit {
    // Only empty if an edit lands after the editor closed; the edit is then dropped
    // with the next one that opens.
    pick(s.platform.store.editing.get_or_insert_with(|| {
        ListingDraft::new(
            Target::Seller(String::new()),
            "",
            "",
            &Credits::default(),
            (0, currency::fallback()),
            None,
        )
    }))
}

/// The form that replaces the review panel while a listing is being edited.
pub fn editor(s: &Studio, k: &Kit, layer: &mut Vec<El>, draft: &ListingDraft) -> El {
    let busy = s.platform.store.working;
    let built_in = matches!(draft.target, Target::BuiltIn(..));
    let picture = match &draft.picture {
        Picture::Own if built_in => "The game's own picture".to_string(),
        Picture::Own => "The picture the seller sent".to_string(),
        Picture::Stored(_) => "A picture chosen here".to_string(),
        Picture::Chosen { name, .. } => name.clone(),
    };
    let mut pictures = row().w_full().gap(8.0).flex_wrap().child(
        Button::new("Choose a picture")
            .variant(ButtonVariant::Outline)
            .disabled(busy)
            .on_press_tx(|s: &mut Studio, tx| s.pick_listing_picture(tx))
            .build(k)
            .key("listing-picture"),
    );
    if draft.picture != Picture::Own {
        pictures = pictures.child(
            Button::new("Use the original")
                .variant(ButtonVariant::Ghost)
                .disabled(busy)
                .on_press(|s: &mut Studio| {
                    if let Some(draft) = s.platform.store.editing.as_mut() {
                        draft.picture = Picture::Own;
                    }
                })
                .build(k)
                .key("listing-picture-own"),
        );
    }
    let mut body = col()
        .key("listing-editor")
        .w_full()
        .min_w(0.0)
        .padding(16.0)
        .gap(14.0)
        .child(shell::stack_title(k, "Edit listing"))
        .child(shell::prose(
            k,
            if built_in {
                "Changes what the Shop shows to everyone. The game itself stays the same."
            } else {
                "Changes what the Shop shows to everyone. The seller's package stays the same, and a new version from them brings its own words."
            },
        ))
        .child(draft_input(k, "Title", "What players see in the Shop", &draft.title, "listing-title", |s| {
            edit(s, |d| &mut d.title)
        }))
        .child(draft_area(k, "Description", &draft.summary, 5, "listing-summary", |s| {
            edit(s, |d| &mut d.summary)
        }))
        .child(draft_input(k, "Planned price", "Leave empty for free", &draft.price, "listing-price", |s| {
            edit(s, |d| &mut d.price)
        }))
        .child(money::picker(
            s,
            k,
            layer,
            "listing-currency",
            "Price currency",
            None,
            Some(draft.currency),
            |s, currency| {
                if let (Some(draft), Some(currency)) = (s.platform.store.editing.as_mut(), currency)
                {
                    draft.currency = currency;
                }
            },
        ))
        .child(shell::prose(
            k,
            "Players see this converted to their own currency. Nobody is charged while the store is in early access.",
        ))
        .child(draft_input(k, "Designer", "Who designed it", &draft.designer, "listing-designer", |s| {
            edit(s, |d| &mut d.designer)
        }))
        .child(draft_input(k, "Author", "Who wrote it", &draft.author, "listing-author", |s| {
            edit(s, |d| &mut d.author)
        }))
        .child(draft_input(k, "Publisher", "Optional", &draft.publisher, "listing-publisher", |s| {
            edit(s, |d| &mut d.publisher)
        }))
        .child(draft_input(k, "Developer", "Optional", &draft.developer, "listing-developer", |s| {
            edit(s, |d| &mut d.developer)
        }))
        .child(shell::kicker(k, "Picture"))
        .child(shell::prose(k, &picture))
        .child(pictures);
    if !draft.error.is_empty() {
        body = body.child(
            text(draft.error.clone())
                .font(k.ty.small)
                .color(shell::status_color(k, &draft.error))
                .wrap()
                .w_full()
                .key("listing-error"),
        );
    }
    let mut buttons = row()
        .w_full()
        .gap(8.0)
        .flex_wrap()
        .child(
            Button::new(if busy { "Saving…" } else { "Save listing" })
                .variant(ButtonVariant::Submit)
                .disabled(busy)
                .on_press(|s: &mut Studio| s.save_listing())
                .build(k)
                .key("listing-save"),
        )
        .child(
            Button::new("Cancel")
                .variant(ButtonVariant::Ghost)
                .on_press(|s: &mut Studio| s.platform.store.editing = None)
                .build(k)
                .key("listing-cancel"),
        );
    if built_in {
        buttons = buttons.child(
            Button::new("Use the game's own words")
                .variant(ButtonVariant::Ghost)
                .disabled(busy)
                .on_press(|s: &mut Studio| s.restore_own_listing())
                .build(k)
                .key("listing-restore"),
        );
    }
    shell::scrolling(body.child(buttons))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game() -> CatalogItem {
        CatalogItem {
            kind: "scenario",
            id: "ember-hollow".into(),
            title: "Ember Hollow".into(),
            system: "Ember-Lite".into(),
            description: "A dying fire.".into(),
            credit: Credits::enedi(),
            archived: false,
            hidden: false,
            picture: None,
            price_minor: 0,
            price_currency: String::new(),
        }
    }

    #[test]
    fn only_what_differs_from_the_game_is_stored() {
        let own = game();
        let mut draft = ListingDraft::new(
            Target::BuiltIn("scenario".into(), own.id.clone()),
            &own.title,
            &own.description,
            &own.credit,
            (0, currency::fallback()),
            None,
        );
        draft.summary = TextEdit::new("Keep the fire lit. ");
        let (path, body) = draft.request(Some(&own), Some("p1".into()));
        assert_eq!(path, "rpc/admin_edit_catalog");
        assert_eq!(body["item"], "ember-hollow");
        assert_eq!(body["new_title"], Value::Null, "the title follows the game");
        assert_eq!(body["new_credits"], Value::Null);
        assert_eq!(body["new_summary"], "Keep the fire lit.");
        assert_eq!(body["new_picture"], "p1");
        assert_eq!(body["new_price_minor"], Value::Null, "free");
        draft.price = TextEdit::new("4.50");
        let (_, body) = draft.request(Some(&own), None);
        assert_eq!(body["new_price_minor"], 450);
        assert_eq!(body["new_price_currency"], "USD");
    }

    #[test]
    fn a_sellers_listing_is_sent_whole() {
        let draft = ListingDraft::new(
            Target::Seller("s1".into()),
            "Fog Chapel",
            "",
            &Credits::enedi(),
            (450, currency::find("GBP").unwrap()),
            None,
        );
        let (path, body) = draft.request(None, None);
        assert_eq!(path, "rpc/admin_edit_listing");
        assert_eq!(body["submission"], "s1");
        assert_eq!(body["new_title"], "Fog Chapel");
        assert_eq!(body["new_credits"]["author"], "Enedi");
        assert_eq!(body["new_price_minor"], 450, "the seller's price stays");
        assert_eq!(body["new_price_currency"], "GBP");
    }

    #[test]
    fn a_listing_needs_a_title() {
        let mut draft = ListingDraft::new(
            Target::Seller("s1".into()),
            " ",
            "",
            &Credits::default(),
            (0, currency::fallback()),
            None,
        );
        assert!(draft.problem().is_some());
        draft.title = TextEdit::new("Fog");
        assert!(draft.problem().is_none());
        draft.summary = TextEdit::new(&"é".repeat(4000));
        assert!(draft.problem().is_none(), "characters, not bytes");
        draft.price = TextEdit::new("cheap");
        assert!(draft.problem().is_some(), "a price is a number");
        draft.price = TextEdit::new("");
        draft.summary = TextEdit::new(&"x".repeat(4001));
        assert!(draft.problem().is_some());
    }

    #[test]
    fn a_picture_survives_the_trip_as_text() {
        for size in [1usize, 2, 3, 4, 1000] {
            let bytes: Vec<u8> = (0..size).map(|n| (n * 7 % 256) as u8).collect();
            assert_eq!(b64_decode(&b64_encode(&bytes)), Some(bytes));
        }
    }
}
