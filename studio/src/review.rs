//! Admin: the store review queue. Every community submission waits here until
//! an admin approves it, asks for changes, rejects it or removes it later.

use rune::{El, col, el, row, text};
use rune_kit::shell::SidebarRow;
use rune_kit::{Button, ButtonVariant, Field, Kit, TextArea};
use serde_json::Value;

use crate::model::{CatalogItem, Studio};
use crate::shell;
use crate::store::{Checks, ReviewTab, Submission, status_label};

pub fn page(s: &Studio, k: &Kit, layer: &mut Vec<El>) -> (El, El, El) {
    (tabs(s, k), list(s, k), detail(s, k, layer))
}

fn tabs(s: &Studio, k: &Kit) -> El {
    let store = &s.platform.store;
    let mut column = col()
        .w(200.0)
        .gap(2.0)
        .padding(8.0)
        .pl(shell::PAGE_INSET)
        .key("review-tabs");
    for tab in ReviewTab::ALL {
        let count = match tab {
            ReviewTab::Reports => store.open_reports(),
            _ => store
                .queue
                .iter()
                .filter(|row| tab.holds(&row.status))
                .count(),
        } + if tab == ReviewTab::Approved {
            s.shop_catalog().len()
        } else {
            0
        };
        let label = if count > 0 {
            format!("{} ({count})", tab.label())
        } else {
            tab.label().to_string()
        };
        column = column.child(
            SidebarRow::new(label)
                .selected(store.review_tab == tab)
                .on_select(move |s: &mut Studio, _| s.set_review_tab(tab))
                .build(k)
                .key(format!(
                    "review-tab-{}",
                    tab.label().to_lowercase().replace([' ', '&'], "-")
                )),
        );
    }
    column
}

fn risk_rank(risk: &str) -> u8 {
    match risk {
        "high" => 0,
        "medium" => 1,
        _ => 2,
    }
}

fn risk_color(k: &Kit, risk: &str) -> rune::Color {
    match risk {
        "high" => shell::color("#e07a6a"),
        "medium" => shell::color("#e0b86a"),
        "low" => shell::color("#9cc59a"),
        _ => shell::quiet(k),
    }
}

fn chip(k: &Kit, value: &str, color: rune::Color) -> El {
    row()
        .padding(4.0)
        .pl(8.0)
        .pr(8.0)
        .radius(2.0)
        .border(1.0, color.alpha(0.6))
        .shrink()
        .child(text(value.to_owned()).font(k.ty.small).color(color))
}

fn meta(k: &Kit, value: &str) -> El {
    text(value.to_owned())
        .font(k.ty.small)
        .color(shell::quiet(k))
        .wrap()
        .w_full()
        .min_w(0.0)
}

fn kind_label(kind: &str) -> &'static str {
    if kind == "scenario" {
        "Scenario"
    } else {
        "Rule set"
    }
}

fn day(at: &str) -> &str {
    at.get(..10).unwrap_or(at)
}

fn list(s: &Studio, k: &Kit) -> El {
    let store = &s.platform.store;
    let mut column = col()
        .w_full()
        .padding(16.0)
        .pb(32.0)
        .pl(shell::PAGE_INSET)
        .gap(8.0)
        .key("review-list")
        .child(shell::stack_title(k, store.review_tab.label()));
    if !store.note.is_empty() {
        column = column.child(
            text(store.note.clone())
                .font(k.ty.small)
                .color(shell::status_color(k, &store.note))
                .wrap()
                .w_full(),
        );
    }
    if store.review_tab == ReviewTab::Reports {
        return shell::scrolling(column.child(reports_list(s, k)));
    }
    let mut rows: Vec<&Submission> = store
        .queue
        .iter()
        .filter(|row| store.review_tab.holds(&row.status))
        .collect();
    rows.sort_by(|a, b| {
        risk_rank(&a.risk)
            .cmp(&risk_rank(&b.risk))
            .then_with(|| a.submitted_at.cmp(&b.submitted_at))
    });
    let catalog = store.review_tab == ReviewTab::Approved;
    if catalog {
        column = column.child(shell::kicker(k, "From sellers"));
    }
    if rows.is_empty() {
        let empty = if store.loading {
            "Loading…"
        } else if catalog {
            "Nothing from sellers yet."
        } else {
            "Nothing here."
        };
        column = column.child(shell::prose(k, empty));
    }
    for sub in rows {
        column = column.child(submission_row(s, k, sub));
    }
    if catalog {
        column = column.child(catalog_list(s, k));
    }
    shell::scrolling(column)
}

/// What the Shop lists from Enedi itself, which nobody submitted.
fn catalog_list(s: &Studio, k: &Kit) -> El {
    let mut column = col()
        .w_full()
        .gap(8.0)
        .mt(16.0)
        .key("review-catalog")
        .child(shell::kicker(k, "Built in"));
    for item in s.shop_catalog() {
        let key = item.key();
        let on = s.platform.store.catalog_pick.as_deref() == Some(key.as_str());
        let test_key = format!("review-catalog-{}-{}", item.kind, item.id);
        column = column.child(
            review_row(k, on)
                .on_press(move |s: &mut Studio| s.pick_review_catalog(&key))
                .key(test_key)
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(4.0)
                        .child(
                            text(item.title.clone())
                                .font(k.ty.body)
                                .color(shell::strong(k)),
                        )
                        .child(meta(
                            k,
                            &format!(
                                "{} · {}{}",
                                kind_label(item.kind),
                                item.system,
                                if item.hidden {
                                    " · hidden from the Shop"
                                } else if item.archived {
                                    " · archived on this computer"
                                } else {
                                    ""
                                }
                            ),
                        )),
                ),
        );
    }
    column
}

fn catalog_detail(k: &Kit, item: &CatalogItem, busy: bool) -> El {
    let (kind, id, hidden) = (item.kind, item.id.clone(), item.hidden);
    let toggle_id = item.id.clone();
    let mut body = col()
        .key("review-catalog-detail")
        .w_full()
        .min_w(0.0)
        .padding(16.0)
        .gap(14.0)
        .child(shell::stack_title(k, &item.title))
        .child(meta(
            k,
            &format!("{} · {} · Built in", kind_label(item.kind), item.system),
        ));
    if let Some(art) = item
        .picture
        .as_deref()
        .and_then(|id| crate::listings::picture(id, 248.0))
    {
        body = body.child(shell::picture(k, &item.title, "", Some(&art)));
    }
    if !item.description.trim().is_empty() {
        body = body.child(shell::prose(k, item.description.trim()));
    }
    if let Some(price) = crate::money::asked(item.price_minor, &item.price_currency) {
        body = body.child(meta(k, &format!("Planned price: {price}")));
    }
    body = body
        .child(shell::shop_credit_pills(k, &item.credit))
        .child(shell::prose(
            k,
            if hidden {
                "Hidden from the Shop. It still opens and plays for anyone who has it."
            } else {
                "This comes with Enedi. Hiding it takes it off the Shop's shelves for everyone. It still opens and plays, and saved campaigns carry on."
            },
        ));
    let mut buttons = row()
        .w_full()
        .gap(8.0)
        .flex_wrap()
        .child(action(
            k,
            "Edit listing",
            "review-edit",
            ButtonVariant::Submit,
            busy,
            |s| s.edit_listing(),
        ))
        .child(action(
            k,
            if hidden {
                "Bring back to the Shop"
            } else {
                "Hide from the Shop"
            },
            "review-catalog-hide",
            ButtonVariant::Outline,
            busy,
            move |s| s.hide_catalog_item(kind, &toggle_id, !hidden),
        ));
    if !hidden {
        buttons = buttons.child(action(
            k,
            "See it in the Shop",
            "review-catalog-open",
            ButtonVariant::Ghost,
            false,
            move |s| s.open_catalog_item(kind, &id),
        ));
    }
    shell::scrolling(body.child(buttons))
}

/// One thing to pick from a review list, marked while it is open.
fn review_row(k: &Kit, on: bool) -> El {
    row()
        .w_full()
        .min_w(0.0)
        .padding(10.0)
        .radius(6.0)
        .fill(if on { shell::line(k) } else { shell::plate(k) })
        .border(
            1.0,
            if on {
                shell::strong(k).alpha(0.5)
            } else {
                shell::line(k)
            },
        )
}

fn submission_row(s: &Studio, k: &Kit, sub: &Submission) -> El {
    let on = s.platform.store.review_pick.as_deref() == Some(sub.id.as_str());
    let reports = s
        .platform
        .store
        .reports
        .iter()
        .filter(|r| r.submission_id == sub.id && r.status == "open")
        .count();
    let id = sub.id.clone();
    let mut badges = row().gap(6.0).items_center().child(chip(
        k,
        &format!("{} risk", sub.risk),
        risk_color(k, &sub.risk),
    ));
    if reports > 0 {
        badges = badges.child(chip(
            k,
            &format!("{reports} report{}", if reports == 1 { "" } else { "s" }),
            risk_color(k, "high"),
        ));
    }
    let mut item = review_row(k, on)
        .gap(12.0)
        .items_center()
        .on_press(move |s: &mut Studio| s.pick_review(&id))
        .key(format!("review-{}", sub.id));
    if let Some(art) = crate::store::cover(&sub.id, 48.0) {
        item = item.child(
            el().w(48.0)
                .h(48.0)
                .radius(4.0)
                .clip_soft(0.0)
                .a11y_hidden()
                .child(
                    el().pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                        .pixels_fit(&art, rune::SurfaceFit::Fill),
                ),
        );
    }
    item.child(
        col()
            .grow(1.0)
            .min_w(0.0)
            .gap(4.0)
            .child(
                text(sub.title.clone())
                    .font(k.ty.body)
                    .color(shell::strong(k)),
            )
            .child(meta(
                k,
                &format!(
                    "{} · v{} · {} · sent {}",
                    kind_label(&sub.kind),
                    sub.version,
                    sub.owner_name,
                    day(sub.submitted_at.as_deref().unwrap_or(&sub.created_at))
                ),
            )),
    )
    .child(badges)
}

fn reports_list(s: &Studio, k: &Kit) -> El {
    let store = &s.platform.store;
    let mut column = col().w_full().gap(8.0).key("review-reports");
    let mut reports: Vec<_> = store.reports.iter().collect();
    reports.sort_by(|a, b| {
        (a.status != "open")
            .cmp(&(b.status != "open"))
            .then_with(|| b.created_at.cmp(&a.created_at))
    });
    if reports.is_empty() {
        return column.child(shell::prose(k, "No reports."));
    }
    for report in reports {
        let title = store
            .queue
            .iter()
            .find(|row| row.id == report.submission_id)
            .map(|row| row.title.clone())
            .unwrap_or_else(|| "Removed item".into());
        let reason = crate::store::REASONS
            .iter()
            .find(|(id, _)| *id == report.reason)
            .map(|(_, label)| *label)
            .unwrap_or("Other");
        let open = report.status == "open";
        let target = report.submission_id.clone();
        let mut card = col()
            .w_full()
            .min_w(0.0)
            .gap(6.0)
            .padding(10.0)
            .radius(6.0)
            .fill(shell::plate(k))
            .border(
                1.0,
                if open {
                    risk_color(k, "high").alpha(0.5)
                } else {
                    shell::line(k)
                },
            )
            .key(format!("report-{}", report.id))
            .child(
                row()
                    .w_full()
                    .gap(8.0)
                    .items_center()
                    .child(
                        text(title)
                            .font(k.ty.body)
                            .color(shell::strong(k))
                            .grow(1.0)
                            .min_w(0.0),
                    )
                    .child(chip(
                        k,
                        reason,
                        if open {
                            risk_color(k, "high")
                        } else {
                            shell::quiet(k)
                        },
                    )),
            )
            .child(meta(
                k,
                &format!(
                    "{} · {}",
                    day(&report.created_at),
                    if open { "Open" } else { &report.status }
                ),
            ));
        if !report.details.trim().is_empty() {
            card = card.child(shell::prose(k, report.details.trim()));
        }
        if !report.resolution.trim().is_empty() {
            card = card.child(meta(
                k,
                &format!("Resolution: {}", report.resolution.trim()),
            ));
        }
        card = card.child(
            Button::new("Open submission")
                .variant(ButtonVariant::Outline)
                .on_press(move |s: &mut Studio| s.pick_review(&target))
                .build(k)
                .key(format!("report-open-{}", report.id)),
        );
        column = column.child(card);
    }
    column
}

fn section(k: &Kit, label: &str) -> El {
    col()
        .w_full()
        .min_w(0.0)
        .gap(6.0)
        .child(shell::kicker(k, label))
}

fn flag_line(k: &Kit, level: &str, message: &str) -> El {
    let color = match level {
        "high" => risk_color(k, "high"),
        "medium" => risk_color(k, "medium"),
        _ => shell::quiet(k),
    };
    row()
        .w_full()
        .min_w(0.0)
        .gap(8.0)
        .items_start()
        .child(
            el().w(6.0)
                .h(6.0)
                .mt(6.0)
                .radius(3.0)
                .fill(color)
                .a11y_hidden(),
        )
        .child(
            text(message.to_owned())
                .font(k.ty.small)
                .color(shell::strong(k))
                .wrap()
                .grow(1.0)
                .min_w(0.0),
        )
}

fn checks_view(k: &Kit, checks: &Checks) -> El {
    let mut column = col().w_full().min_w(0.0).gap(14.0).key("review-checks");
    let mut flags = section(k, "Automatic checks");
    if checks.flags.is_empty() {
        flags = flags.child(meta(k, "Nothing flagged."));
    }
    for flag in &checks.flags {
        flags = flags.child(flag_line(k, &flag.level, &flag.message));
    }
    column = column.child(flags);

    if !checks.duplicates.is_empty() {
        let mut dupes = section(k, "Matches");
        for dupe in &checks.duplicates {
            let source = if dupe.source == "catalog" {
                "Catalog"
            } else {
                "Other seller"
            };
            let mut parts = vec![format!(
                "text {}%",
                (dupe.text_similarity * 100.0).round() as i64
            )];
            if !dupe.same_files.is_empty() {
                parts.push(format!("{} identical file(s)", dupe.same_files.len()));
            }
            if !dupe.similar_images.is_empty() {
                parts.push(format!("{} similar image(s)", dupe.similar_images.len()));
            }
            dupes = dupes.child(
                col()
                    .w_full()
                    .gap(2.0)
                    .child(
                        text(format!("{source}: {}", dupe.title))
                            .font(k.ty.small)
                            .color(shell::strong(k)),
                    )
                    .child(meta(k, &parts.join(" · ")))
                    .child(meta(
                        k,
                        &dupe
                            .same_files
                            .iter()
                            .chain(&dupe.similar_images)
                            .take(6)
                            .cloned()
                            .collect::<Vec<_>>()
                            .join(", "),
                    )),
            );
        }
        column = column.child(dupes);
    }

    let mut ai = section(k, "AI review notes");
    if let Some(error) = checks.ai.get("error").and_then(Value::as_str) {
        ai = ai
            .child(shell::prose(
                k,
                "No AI notes for this one. Review it by hand.",
            ))
            .child(meta(k, error));
    } else {
        let field = |key: &str| {
            checks
                .ai
                .get(key)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string()
        };
        let list = |key: &str| {
            checks.ai.get(key).and_then(Value::as_array).map(|items| {
                items
                    .iter()
                    .filter_map(Value::as_str)
                    .collect::<Vec<_>>()
                    .join(", ")
            })
        };
        ai = ai.child(shell::prose(k, &field("summary")));
        ai = ai.child(meta(
            k,
            &format!(
                "Originality: {} · AI-generated: {} · Quality: {}/5 · Suggests: {}",
                field("originality").replace('_', " "),
                field("ai_generated"),
                checks
                    .ai
                    .get("quality")
                    .and_then(Value::as_i64)
                    .unwrap_or(0),
                field("recommendation")
            ),
        ));
        if let Some(ip) = list("known_ip").filter(|text| !text.is_empty()) {
            ai = ai.child(meta(k, &format!("Protected names: {ip}")));
        }
        ai = ai.child(meta(k, "Notes only. The decision is yours."));
    }
    column = column.child(ai);

    let seller = &checks.seller;
    let number = |key: &str| seller.get(key).and_then(Value::as_i64).unwrap_or(0);
    column = column.child(section(k, "Seller").child(meta(
        k,
        &format!(
            "Account {} days old · {} approved · {} rejected or removed · {} reports{}",
            number("days"),
            number("approved"),
            number("rejected"),
            number("reports"),
            if seller.get("email_verified").and_then(Value::as_bool) == Some(true) {
                ""
            } else {
                " · email not verified"
            }
        ),
    )));

    let preview = checks.preview();
    if !preview.trim().is_empty() {
        let excerpt: String = preview.chars().take(2400).collect();
        column = column.child(
            section(k, "Text preview").child(
                text(excerpt)
                    .font(k.ty.small)
                    .color(shell::strong(k))
                    .wrap()
                    .w_full()
                    .min_w(0.0)
                    .selection_enabled(true)
                    .key("review-preview"),
            ),
        );
    }
    column
}

fn declarations_view(k: &Kit, sub: &Submission) -> El {
    let ai = sub.declared("ai_use");
    let price = crate::money::asked(sub.price_minor, &sub.price_currency);
    let mut column = section(k, "Seller declared")
        .child(
            meta(
                k,
                &format!("Planned price: {}", price.unwrap_or("free".into())),
            )
            .key("review-price"),
        )
        .child(meta(
            k,
            &format!("Owns the rights: {}", sub.declared("owns_rights")),
        ))
        .child(meta(
            k,
            &format!("AI use: {}", if ai.is_empty() { "not stated" } else { &ai }),
        ));
    let details = sub.declared("ai_details");
    if !details.trim().is_empty() {
        column = column.child(shell::prose(k, details.trim()));
    }
    let sources = sub.declared("sources");
    column.child(meta(
        k,
        &format!(
            "Sources: {}",
            if sources.trim().is_empty() {
                "none listed"
            } else {
                sources.trim()
            }
        ),
    ))
}

fn files_view(k: &Kit, sub: &Submission) -> El {
    let files = sub.files.as_array().cloned().unwrap_or_default();
    let mut column = section(
        k,
        &format!(
            "Files ({}, {})",
            files.len(),
            crate::community::size(sub.package_bytes)
        ),
    );
    for file in files.iter().take(40) {
        let path = file.get("path").and_then(Value::as_str).unwrap_or_default();
        let bytes = file.get("bytes").and_then(Value::as_i64).unwrap_or(0);
        column = column.child(meta(
            k,
            &format!("{path} · {}", crate::community::size(bytes)),
        ));
    }
    if files.len() > 40 {
        column = column.child(meta(k, &format!("…and {} more", files.len() - 40)));
    }
    column
}

fn action(
    k: &Kit,
    label: &str,
    key: &str,
    variant: ButtonVariant,
    disabled: bool,
    on: impl Fn(&mut Studio) + 'static,
) -> El {
    Button::new(label.to_owned())
        .variant(variant)
        .disabled(disabled)
        .on_press(on)
        .build(k)
        .key(key.to_string())
}

fn decide(s: &Studio, k: &Kit, sub: &Submission) -> El {
    let store = &s.platform.store;
    let busy = store.working;
    let mut column = col()
        .w_full()
        .min_w(0.0)
        .gap(8.0)
        .key("review-decide")
        .child(
        Field::new()
            .label("Note to the seller")
            .control(
                TextArea::new(&store.review_note)
                    .label("Note to the seller")
                    .placeholder(
                        "Required unless you approve. Say what to fix or why it was turned down.",
                    )
                    .width(None)
                    .rows(3)
                    .on_edit(|s: &mut Studio| &mut s.platform.store.review_note)
                    .on_change(|_: &mut Studio, _| {})
                    .build(k)
                    .key("review-note"),
            )
            .build(k),
    );
    if let Some(confirm) = store.confirm.as_deref() {
        let label = if confirm == "remove" {
            "Remove from the Shop"
        } else {
            "Reject submission"
        };
        let act = confirm.to_string();
        return column
            .child(shell::prose(
                k,
                &format!("{label}? The seller sees your note."),
            ))
            .child(
                row()
                    .gap(8.0)
                    .child(action(
                        k,
                        &format!("Yes, {}", label.to_lowercase()),
                        "review-confirm",
                        ButtonVariant::Danger,
                        busy,
                        move |s| s.review_action(&act),
                    ))
                    .child(action(
                        k,
                        "Cancel",
                        "review-cancel",
                        ButtonVariant::Ghost,
                        false,
                        |s| s.cancel_review_confirm(),
                    )),
            );
    }
    let mut buttons = row().w_full().gap(8.0).flex_wrap();
    match sub.status.as_str() {
        "pending" | "changes_requested" => {
            buttons = buttons
                .child(action(
                    k,
                    "Approve",
                    "review-approve",
                    ButtonVariant::Submit,
                    busy,
                    |s| s.review_action("approve"),
                ))
                .child(action(
                    k,
                    "Request changes",
                    "review-changes",
                    ButtonVariant::Outline,
                    busy,
                    |s| s.review_action("request_changes"),
                ))
                .child(action(
                    k,
                    "Reject",
                    "review-reject",
                    ButtonVariant::Danger,
                    busy,
                    |s| s.review_action("reject"),
                ));
        }
        "approved" => {
            buttons = buttons.child(action(
                k,
                "Edit listing",
                "review-edit",
                ButtonVariant::Submit,
                busy,
                |s| s.edit_listing(),
            ));
            buttons = buttons.child(action(
                k,
                "Remove from the Shop",
                "review-remove",
                ButtonVariant::Danger,
                busy,
                |s| s.review_action("remove"),
            ));
        }
        "rejected" | "removed" => {
            buttons = buttons.child(action(
                k,
                "Approve after all",
                "review-approve",
                ButtonVariant::Outline,
                busy,
                |s| s.review_action("approve"),
            ));
        }
        _ => {}
    }
    column = column.child(buttons);
    if !store.review_message.is_empty() {
        column = column.child(
            text(store.review_message.clone())
                .font(k.ty.small)
                .color(shell::status_color(k, &store.review_message))
                .wrap()
                .w_full()
                .key("review-message"),
        );
    }
    column
}

fn detail(s: &Studio, k: &Kit, layer: &mut Vec<El>) -> El {
    let store = &s.platform.store;
    if let Some(draft) = &store.editing {
        return crate::listings::editor(s, k, layer, draft);
    }
    if let Some(key) = store.catalog_pick.as_deref() {
        if let Some(item) = s.shop_catalog().iter().find(|item| item.key() == key) {
            return catalog_detail(k, item, store.working);
        }
    }
    let Some(sub) = store.reviewing() else {
        return col().key("review-detail").padding(16.0).child(shell::prose(
            k,
            "Pick a submission to see its checks and decide.",
        ));
    };
    let id = sub.id.clone();
    let mut body = col()
        .w_full()
        .min_w(0.0)
        .gap(14.0)
        .child(shell::stack_title(k, &sub.title))
        .child(meta(
            k,
            &format!(
                "{} · version {} · {} · {}",
                kind_label(&sub.kind),
                sub.version,
                sub.owner_name,
                status_label(&sub.status)
            ),
        ))
        .child(
            row()
                .gap(6.0)
                .items_center()
                .child(chip(
                    k,
                    &format!("{} risk", sub.risk),
                    risk_color(k, &sub.risk),
                ))
                .child(chip(k, status_label(&sub.status), shell::strong(k))),
        );
    if let Some(art) = crate::store::cover(&sub.id, 248.0) {
        body = body.child(shell::picture(k, &sub.title, "", Some(&art)));
    }
    if !sub.summary.trim().is_empty() {
        body = body.child(shell::prose(k, sub.summary.trim()));
    }
    body = body.child(shell::shop_credit_pills(k, &sub.credits));
    body = body.child(
        row()
            .w_full()
            .gap(8.0)
            .flex_wrap()
            .child(action(
                k,
                "Download package",
                "review-download",
                ButtonVariant::Outline,
                false,
                |s| s.download_submission(),
            ))
            .child(action(
                k,
                "Add to my library",
                "review-try",
                ButtonVariant::Outline,
                store.working,
                move |s| s.install_community(&id),
            ))
            .child(action(
                k,
                "Run checks again",
                "review-recheck",
                ButtonVariant::Ghost,
                store.working,
                |s| s.recheck_submission(),
            )),
    );
    body = body.child(decide(s, k, sub));
    if !sub.review_note.trim().is_empty() {
        body = body.child(
            section(k, "Last note to the seller").child(shell::prose(k, sub.review_note.trim())),
        );
    }
    match &store.checks {
        Some(checks) => body = body.child(checks_view(k, checks)),
        None => body = body.child(meta(k, "Loading checks…")),
    }
    body = body
        .child(declarations_view(k, sub))
        .child(files_view(k, sub));

    let reports: Vec<_> = store
        .reports
        .iter()
        .filter(|r| r.submission_id == sub.id)
        .collect();
    if !reports.is_empty() {
        let mut column = section(k, &format!("Player reports ({})", reports.len()));
        for report in reports {
            let reason = crate::store::REASONS
                .iter()
                .find(|(id, _)| *id == report.reason)
                .map(|(_, label)| *label)
                .unwrap_or("Other");
            let mut card = col().w_full().gap(4.0).child(
                text(format!("{reason} · {}", day(&report.created_at)))
                    .font(k.ty.small)
                    .color(shell::strong(k)),
            );
            if !report.details.trim().is_empty() {
                card = card.child(meta(k, report.details.trim()));
            }
            if report.status == "open" {
                let (resolve, dismiss) = (report.id.clone(), report.id.clone());
                card = card.child(
                    row()
                        .gap(8.0)
                        .child(action(
                            k,
                            "Mark handled",
                            &format!("report-resolve-{}", report.id),
                            ButtonVariant::Outline,
                            store.working,
                            move |s| s.resolve_report(&resolve, "resolved"),
                        ))
                        .child(action(
                            k,
                            "Dismiss",
                            &format!("report-dismiss-{}", report.id),
                            ButtonVariant::Ghost,
                            store.working,
                            move |s| s.resolve_report(&dismiss, "dismissed"),
                        )),
                );
            } else {
                card = card.child(meta(
                    k,
                    &format!(
                        "{}{}",
                        report.status,
                        if report.resolution.is_empty() {
                            String::new()
                        } else {
                            format!(": {}", report.resolution)
                        }
                    ),
                ));
            }
            column = column.child(card);
        }
        body = body.child(column);
    }

    if !store.events.is_empty() {
        let mut history = section(k, "History");
        for event in &store.events {
            let line = if event.note.trim().is_empty() {
                format!("{} · {}", day(&event.at), event.action.replace('_', " "))
            } else {
                format!(
                    "{} · {}: {}",
                    day(&event.at),
                    event.action.replace('_', " "),
                    event.note.trim()
                )
            };
            history = history.child(meta(k, &line));
        }
        body = body.child(history);
    }

    col()
        .key("review-detail")
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(shell::scrolling(body.padding(16.0)).grow(1.0).min_h(0.0))
}
