//! Community work in the Shop, and the sheets for selling and reporting it.

use rune::{El, TextEdit, col, row, text};
use rune_kit::{Button, ButtonVariant, Field, Kit, SegmentedControl, Switch, TextArea, TextInput};

use crate::model::{CatalogItem, Studio};
use crate::money;
use crate::shell;
use crate::store::{AI_USES, Installed, Listing, REASONS, SubmitDraft};

/// Covers for approved community work of one kind (`scenario` or `ruleset`).
pub fn shelf(s: &Studio, k: &Kit, kind: &str) -> El {
    let store = &s.platform.store;
    let mut column = col().w_full().gap(12.0).key(format!("community-{kind}"));
    column = column.child(shell::kicker(k, "Community"));
    if s.platform.session.is_none() {
        return column.child(shell::prose(k, "Sign in to see work from other creators."));
    }
    let mut covers = Vec::new();
    for listing in store.listings.iter().filter(|row| row.kind == kind) {
        let id = listing.id.clone();
        let on = store.pick.as_deref() == Some(listing.id.as_str());
        let foot = match store.installed_for(listing) {
            Some(mine) if mine.version < listing.version => {
                format!("{} · Update", listing.owner_name)
            }
            Some(_) => format!("{} · In library", listing.owner_name),
            None => listing.owner_name.clone(),
        };
        let art = crate::listings::listing_art(listing, shell::COVER_CARD_W);
        covers.push(
            shell::cover_with_art(k, &listing.title, &foot, on, art.as_ref())
                .on_press(move |s: &mut Studio| s.pick_community(&id))
                .key(format!("community-card-{}", listing.id)),
        );
    }
    if covers.is_empty() {
        let empty = if store.loading {
            "Loading community work…"
        } else if kind == "scenario" {
            "No community scenarios yet. Submit one from Scenarios."
        } else {
            "No community rulesets yet. Submit one from Rulesets."
        };
        return column.child(shell::prose(k, empty));
    }
    column.child(shell::cover_rows(s, covers))
}

/// Inspector for the picked community listing, if one is picked.
pub fn panel(s: &Studio, k: &Kit, kind: &str) -> Option<El> {
    let store = &s.platform.store;
    let listing = store
        .listing(store.pick.as_deref()?)
        .filter(|row| row.kind == kind)?;
    let installed = store.installed_for(listing);
    let mut column = col()
        .key("community-inspector")
        .w_full()
        .h_full()
        .min_h(0.0)
        .padding(16.0)
        .gap(12.0)
        .child(shell::stack_title(k, &listing.title))
        .child(shell::kicker(
            k,
            if kind == "scenario" {
                "Community scenario"
            } else {
                "Community ruleset"
            },
        ));
    if let Some(art) = crate::store::cover(&listing.id, 248.0) {
        column = column.child(shell::picture(k, &listing.title, "", Some(&art)));
    }
    column = column
        .child(
            shell::scrolling(col().w_full().gap(12.0).child(shell::prose(
                k,
                if listing.summary.trim().is_empty() {
                    "No description."
                } else {
                    listing.summary.trim()
                },
            )))
            .grow(1.0)
            .min_h(0.0),
        )
        .child(shell::shop_credit_pills(k, &listing.credits))
        .child(seller(k, listing))
        .child(meta_line(k, listing));
    let id = listing.id.clone();
    let busy = store.working;
    match installed {
        Some(mine) if mine.version >= listing.version => {
            let key = listing.listing_key.clone();
            column = column.child(
                row()
                    .gap(8.0)
                    .w_full()
                    .child(
                        Button::new("In library")
                            .variant(ButtonVariant::Outline)
                            .disabled(true)
                            .on_press(|_: &mut Studio| {})
                            .build(k)
                            .key("community-owned"),
                    )
                    .child(
                        Button::new(if kind == "scenario" {
                            "Open in Play"
                        } else {
                            "Open in Rulesets"
                        })
                        .variant(ButtonVariant::Submit)
                        .on_press(move |s: &mut Studio| s.open_installed(&key))
                        .build(k)
                        .key("community-open"),
                    ),
            );
        }
        Some(_) => {
            column = column.child(
                Button::new(format!("Update to version {}", listing.version))
                    .variant(ButtonVariant::Submit)
                    .disabled(busy)
                    .help("Replace your copy with the newest approved version")
                    .on_press(move |s: &mut Studio| s.install_community(&id))
                    .build(k)
                    .w_full()
                    .key("community-update"),
            );
        }
        None => {
            column = column
                .child(
                    Button::new(if busy { "Adding…" } else { "Add to library" })
                        .variant(ButtonVariant::Submit)
                        .disabled(busy)
                        .help("Free while the store is in early access")
                        .on_press(move |s: &mut Studio| s.install_community(&id))
                        .build(k)
                        .w_full()
                        .key("community-add"),
                )
                .child(
                    shell::prose(
                        k,
                        &free_line(
                            s,
                            "The seller",
                            listing.price_minor,
                            &listing.price_currency,
                        ),
                    )
                    .key("community-price"),
                );
        }
    }
    if let Some(mine) = installed {
        column = column.children(versions(s, k, mine));
    }
    let report_id = listing.id.clone();
    column = column.child(
        Button::new("Report a problem")
            .variant(ButtonVariant::Ghost)
            .help("Copied work, stolen assets, low-effort AI content or anything broken")
            .on_press(move |s: &mut Studio| s.open_report(&report_id))
            .build(k)
            .key("community-report"),
    );
    Some(column)
}

/// Nothing is charged, so a planned price is always shown as one for later.
pub fn free_line(s: &Studio, who: &str, minor: i64, code: &str) -> String {
    let free = "Free while the store is in early access.";
    match money::shown(s, minor, code) {
        Some(price) => format!("{free} {who} plans to ask {price} later."),
        None => free.into(),
    }
}

/// The planned price of a built-in item, once an admin set one.
pub fn catalog_price(s: &Studio, k: &Kit, item: &CatalogItem) -> Option<El> {
    (item.price_minor > 0).then(|| {
        let line = free_line(s, "Enedi", item.price_minor, &item.price_currency);
        shell::prose(k, &line).key("shop-price")
    })
}

/// Which version a saved campaign plays, and the versions to go back to.
fn versions(s: &Studio, k: &Kit, mine: &Installed) -> Vec<El> {
    let store = &s.platform.store;
    let mut out = Vec::new();
    if let Some(pin) = store
        .pins
        .get(&mine.listing_key)
        .filter(|pin| pin.scenario.version != mine.version)
    {
        let key = mine.listing_key.clone();
        out.push(
            shell::prose(
                k,
                &format!(
                    "Your saved campaign plays version {} and stays on it until you move it.",
                    pin.scenario.version
                ),
            )
            .key("community-campaign-version"),
        );
        out.push(
            Button::new(format!("Move campaign to version {}", mine.version))
                .variant(ButtonVariant::Outline)
                .disabled(store.working)
                .help("Keeps the play so far. Refused if this version lacks something in use")
                .on_press(move |s: &mut Studio| s.upgrade_campaign(&key))
                .build(k)
                .w_full()
                .key("community-upgrade-campaign"),
        );
    }
    for version in store.kept.get(&mine.listing_key).into_iter().flatten() {
        let (key, version) = (mine.listing_key.clone(), *version);
        out.push(
            Button::new(format!("Go back to version {version}"))
                .variant(ButtonVariant::Ghost)
                .disabled(store.working)
                .help("Puts the copy kept on this computer back in your library")
                .on_press(move |s: &mut Studio| s.roll_back_community(&key, version))
                .build(k)
                .key(format!("community-roll-back-{version}")),
        );
    }
    out
}

fn seller(k: &Kit, listing: &Listing) -> El {
    col()
        .gap(4.0)
        .items_start()
        .key("community-seller")
        .child(shell::kicker(k, "Seller"))
        .child(value_chip(k, &listing.owner_name))
}

fn value_chip(k: &Kit, value: &str) -> El {
    row()
        .padding(6.0)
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

fn meta_line(k: &Kit, listing: &Listing) -> El {
    text(format!(
        "Version {} · {}",
        listing.version,
        size(listing.package_bytes)
    ))
    .font(k.ty.small)
    .color(shell::quiet(k))
    .key("community-meta")
}

pub fn size(bytes: i64) -> String {
    let bytes = bytes.max(0) as f64;
    if bytes >= 1024.0 * 1024.0 {
        format!("{:.1} MB", bytes / 1024.0 / 1024.0)
    } else {
        format!("{} KB", (bytes / 1024.0).ceil() as i64)
    }
}

/// Card foot text for one of your own items: its store status, if sent.
pub fn store_foot(s: &Studio, kind: &str, item_id: &str) -> Option<&'static str> {
    let row = s.platform.store.latest_mine(kind, item_id)?;
    (row.status != "withdrawn").then(|| row.status_label())
}

// ---- Sheets ---------------------------------------------------------------------

pub(crate) fn sheet(
    window: (f32, f32),
    key: &str,
    on_close: impl Fn(&mut Studio) + 'static,
    panel: El,
) -> El {
    row()
        .key(key.to_string())
        .absolute(0.0, 0.0)
        .w(window.0)
        .h(window.1)
        .child(
            col()
                .grow(1.0)
                .h_full()
                .fill(shell::color("#0c0a08").alpha(0.55))
                .on_press(on_close)
                .key(format!("{key}-scrim")),
        )
        .child(panel.w(560.0).shrink().min_w(340.0).h_full())
}

pub(crate) fn sheet_body(
    k: &Kit,
    title: &str,
    key: &str,
    on_close: impl Fn(&mut Studio) + 'static,
    body: El,
    footer: El,
) -> El {
    col()
        .w_full()
        .h_full()
        .fill(shell::plate(k))
        .border_sides([0.0, 0.0, 0.0, 1.0], shell::strong(k).alpha(0.10))
        .key(format!("{key}-panel"))
        .child(
            row()
                .w_full()
                .padding(16.0)
                .items_center()
                .gap(8.0)
                .child(shell::stack_title(k, title).grow(1.0).min_w(0.0))
                .child(
                    Button::new("Close")
                        .variant(ButtonVariant::Ghost)
                        .on_press(on_close)
                        .build(k)
                        .key(format!("{key}-close")),
                ),
        )
        .child(
            col()
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(rune::ScrollSpec {
                    stick_bottom: false,
                })
                .px(16.0)
                .pb(16.0)
                .child(body),
        )
        .child(
            footer
                .padding(16.0)
                .border_sides([1.0, 0.0, 0.0, 0.0], shell::strong(k).alpha(0.10)),
        )
}

pub(crate) fn note(k: &Kit, value: &str, key: &str) -> El {
    text(value.to_owned())
        .font(k.ty.small)
        .color(shell::status_color(k, value))
        .wrap()
        .w_full()
        .min_w(0.0)
        .key(key.to_string())
}

pub(crate) fn draft_input(
    k: &Kit,
    label: &str,
    placeholder: &str,
    edit: &TextEdit,
    key: &str,
    on_edit: impl Fn(&mut Studio) -> &mut TextEdit + 'static,
) -> El {
    Field::new()
        .label(label)
        .control(
            TextInput::new(edit)
                .label(label)
                .placeholder(placeholder)
                .width(None)
                .on_edit(on_edit)
                .on_change(|_: &mut Studio, _| {})
                .build(k)
                .w_full()
                .min_w(0.0)
                .key(key.to_string()),
        )
        .build(k)
}

pub(crate) fn draft_area(
    k: &Kit,
    label: &str,
    edit: &TextEdit,
    rows: usize,
    key: &str,
    on_edit: impl Fn(&mut Studio) -> &mut TextEdit + 'static,
) -> El {
    Field::new()
        .label(label)
        .control(
            TextArea::new(edit)
                .label(label)
                .width(None)
                .rows(rows)
                .on_edit(on_edit)
                .on_change(|_: &mut Studio, _| {})
                .build(k)
                .key(key.to_string()),
        )
        .build(k)
}

fn submit_edit(s: &mut Studio, pick: fn(&mut SubmitDraft) -> &mut TextEdit) -> &mut TextEdit {
    let draft = s
        .platform
        .store
        .submit
        .get_or_insert_with(|| unreachable_draft());
    pick(draft)
}

/// Only reached if an edit lands after the sheet closed; the edit is dropped.
fn unreachable_draft() -> SubmitDraft {
    SubmitDraft {
        kind: String::new(),
        item_id: String::new(),
        title: TextEdit::new(""),
        summary: TextEdit::new(""),
        price: TextEdit::new(""),
        currency: enedi_core::platform::currency::fallback(),
        designer: TextEdit::new(""),
        author: TextEdit::new(""),
        publisher: TextEdit::new(""),
        developer: TextEdit::new(""),
        owns_rights: false,
        ai_use: 0,
        ai_details: TextEdit::new(""),
        sources: TextEdit::new(""),
        credits_sources: false,
        accepts_terms: false,
        stage: String::new(),
        error: String::new(),
        sending: false,
    }
}

fn toggle(s: &mut Studio, flip: fn(&mut SubmitDraft)) {
    if let Some(draft) = s.platform.store.submit.as_mut() {
        flip(draft);
    }
}

const RULES: &str = "Only submit work you made or have the rights to sell. No copied books, \
scenarios or art from other creators or publishers, no assets lifted from other games, and \
no bulk AI-generated content. Every submission is checked against the catalog and other \
sellers and reviewed by a person before it appears in the Shop.";

/// Right-hand sheet: package one of your items for store review.
pub fn submit_sheet(s: &Studio, k: &Kit, window: (f32, f32), layer: &mut Vec<El>) -> Option<El> {
    let store = &s.platform.store;
    let draft = store.submit.as_ref()?;
    let kind_label = if draft.kind == "scenario" {
        "scenario"
    } else {
        "rule set"
    };
    let mut body = col().w_full().min_w(0.0).gap(14.0).key("submit-body");
    body = body.child(shell::prose(k, RULES));

    if let Some(previous) = store.latest_mine(&draft.kind, &draft.item_id) {
        let mut status = col()
            .gap(6.0)
            .w_full()
            .min_w(0.0)
            .items_start()
            .key("submit-status")
            .child(shell::kicker(k, &format!("Version {}", previous.version)))
            .child(value_chip(k, previous.status_label()));
        if !previous.review_note.trim().is_empty() {
            status = status
                .child(shell::kicker(k, "Reviewer's note"))
                .child(shell::prose(k, previous.review_note.trim()).key("submit-review-note"));
        }
        if matches!(previous.status.as_str(), "pending" | "changes_requested") {
            let id = previous.id.clone();
            status = status.child(
                Button::new("Withdraw")
                    .variant(ButtonVariant::Ghost)
                    .disabled(store.working)
                    .help("Take this version out of review")
                    .on_press(move |s: &mut Studio| s.withdraw_submission(&id))
                    .build(k)
                    .key("submit-withdraw"),
            );
        }
        body = body.child(status);
    }

    // Short fields sit two to a line where the window has room for them.
    let wide = window.0 >= 700.0;
    let pair = |first: El, second: El| {
        if wide {
            row()
                .w_full()
                .min_w(0.0)
                .gap(12.0)
                .items_start()
                .child(col().w(0.0).grow(1.0).min_w(0.0).child(first))
                .child(col().w(0.0).grow(1.0).min_w(0.0).child(second))
        } else {
            col()
                .w_full()
                .min_w(0.0)
                .gap(14.0)
                .child(first)
                .child(second)
        }
    };
    body = body
        .child(shell::kicker(k, "Listing"))
        .child(draft_input(
            k,
            "Title",
            "What players see in the Shop",
            &draft.title,
            "submit-title",
            |s| submit_edit(s, |d| &mut d.title),
        ))
        .child(draft_area(
            k,
            "Description",
            &draft.summary,
            4,
            "submit-summary",
            |s| submit_edit(s, |d| &mut d.summary),
        ))
        .child(shell::kicker(k, "Price"))
        .child(pair(
            draft_input(
                k,
                "Planned price",
                "Leave empty for free",
                &draft.price,
                "submit-price",
                |s| submit_edit(s, |d| &mut d.price),
            ),
            money::picker(
                s,
                k,
                layer,
                "submit-currency",
                "Price currency",
                None,
                Some(draft.currency),
                |s, currency| {
                    if let (Some(draft), Some(currency)) =
                        (s.platform.store.submit.as_mut(), currency)
                    {
                        draft.currency = currency;
                    }
                },
            ),
        ))
        .child(
            shell::prose(
                k,
                "Players see this converted to their own currency. Nobody is charged and nothing \
is paid out: everything stays free while the store is in early access.",
            )
            .key("submit-price-note"),
        )
        .child(shell::kicker(k, "Credits"))
        .child(pair(
            draft_input(
                k,
                "Designer",
                "Who designed it",
                &draft.designer,
                "submit-credit-designer",
                |s| submit_edit(s, |d| &mut d.designer),
            ),
            draft_input(
                k,
                "Author",
                "Who wrote it",
                &draft.author,
                "submit-credit-author",
                |s| submit_edit(s, |d| &mut d.author),
            ),
        ))
        .child(pair(
            draft_input(
                k,
                "Publisher",
                "Optional",
                &draft.publisher,
                "submit-credit-publisher",
                |s| submit_edit(s, |d| &mut d.publisher),
            ),
            draft_input(
                k,
                "Developer",
                "Optional",
                &draft.developer,
                "submit-credit-developer",
                |s| submit_edit(s, |d| &mut d.developer),
            ),
        ))
        .child(shell::kicker(k, "Declarations"))
        .child(
            Switch::new(draft.owns_rights)
                .label(format!(
                    "I made this {kind_label} or hold the rights to sell it"
                ))
                .on_toggle(|s: &mut Studio| toggle(s, |d| d.owns_rights = !d.owns_rights))
                .build(k)
                .key("submit-owns-rights"),
        )
        .child(
            Field::new()
                .label("AI use")
                .control(
                    SegmentedControl::new(&AI_USES.map(|(_, label)| label), Some(draft.ai_use))
                        .label("AI use")
                        .width(None)
                        .on_pick(|s: &mut Studio, at, _| {
                            if let Some(draft) = s.platform.store.submit.as_mut() {
                                draft.ai_use = at;
                            }
                        })
                        .build(k)
                        .key("submit-ai-use"),
                )
                .build(k),
        );
    if draft.ai_use > 0 {
        body = body.child(draft_area(
            k,
            "How was AI used?",
            &draft.ai_details,
            3,
            "submit-ai-details",
            |s| submit_edit(s, |d| &mut d.ai_details),
        ));
    }
    body = body
        .child(draft_area(
            k,
            "Sources (fonts, music, art or text by others, with licences)",
            &draft.sources,
            3,
            "submit-sources",
            |s| submit_edit(s, |d| &mut d.sources),
        ))
        .child(
            Switch::new(draft.credits_sources)
                .label("Everything by someone else is credited above, with permission to use it")
                .on_toggle(|s: &mut Studio| toggle(s, |d| d.credits_sources = !d.credits_sources))
                .build(k)
                .key("submit-credits-sources"),
        )
        .child(
            Switch::new(draft.accepts_terms)
                .label("I accept the store content rules")
                .on_toggle(|s: &mut Studio| toggle(s, |d| d.accepts_terms = !d.accepts_terms))
                .build(k)
                .key("submit-accepts-terms"),
        );

    let mut footer = col().w_full().gap(8.0).key("submit-footer");
    if !draft.stage.is_empty() {
        footer = footer.child(note(k, &draft.stage, "submit-stage"));
    }
    if !draft.error.is_empty() {
        footer = footer.child(note(k, &draft.error, "submit-error"));
    }
    footer = footer.child(
        Button::new(if draft.sending {
            "Sending…"
        } else {
            "Submit for review"
        })
        .variant(ButtonVariant::Submit)
        .disabled(draft.sending)
        .on_press(|s: &mut Studio| s.send_submission())
        .build(k)
        .w_full()
        .key("submit-send"),
    );
    let title = format!("Submit {kind_label} to the Shop");
    Some(sheet(
        window,
        "submit-sheet",
        |s| s.close_submit(),
        sheet_body(k, &title, "submit", |s| s.close_submit(), body, footer),
    ))
}

/// Right-hand sheet: report a community listing to the admins.
pub fn report_sheet(s: &Studio, k: &Kit, window: (f32, f32)) -> Option<El> {
    let draft = s.platform.store.report.as_ref()?;
    let mut reasons = col().w_full().gap(6.0).key("report-reasons");
    for (index, (_, label)) in REASONS.iter().enumerate() {
        let on = draft.reason == Some(index);
        reasons = reasons.child(
            Button::new(*label)
                .variant(if on {
                    ButtonVariant::Submit
                } else {
                    ButtonVariant::Outline
                })
                .on_press(move |s: &mut Studio| {
                    if let Some(draft) = s.platform.store.report.as_mut() {
                        draft.reason = Some(index);
                        draft.error.clear();
                    }
                })
                .build(k)
                .w_full()
                .key(format!("report-reason-{index}")),
        );
    }
    let body = col()
        .w_full()
        .min_w(0.0)
        .gap(14.0)
        .key("report-body")
        .child(shell::prose(
            k,
            &format!(
                "What's wrong with {}? An admin reviews every report.",
                draft.title
            ),
        ))
        .child(reasons)
        .child(draft_area(
            k,
            "Details (links to the original help)",
            &draft.details,
            4,
            "report-details",
            |s| {
                &mut s
                    .platform
                    .store
                    .report
                    .get_or_insert_with(|| crate::store::ReportDraft {
                        submission_id: String::new(),
                        title: String::new(),
                        reason: None,
                        details: TextEdit::new(""),
                        error: String::new(),
                        sending: false,
                    })
                    .details
            },
        ));
    let mut footer = col().w_full().gap(8.0).key("report-footer");
    if !draft.error.is_empty() {
        footer = footer.child(note(k, &draft.error, "report-error"));
    }
    footer = footer.child(
        Button::new(if draft.sending {
            "Sending…"
        } else {
            "Send report"
        })
        .variant(ButtonVariant::Danger)
        .disabled(draft.sending)
        .on_press(|s: &mut Studio| s.send_report())
        .build(k)
        .w_full()
        .key("report-send"),
    );
    Some(sheet(
        window,
        "report-sheet",
        |s| s.close_report(),
        sheet_body(
            k,
            "Report a problem",
            "report",
            |s| s.close_report(),
            body,
            footer,
        ),
    ))
}
