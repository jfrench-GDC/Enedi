//! The scenario library, laid out as the main app's Scenarios page.
//!
//! Store scenarios: offers for sale and catalog work you own. Tables start from Play.

use rune::{El, col, row, text};
use rune_kit::{Button, ButtonVariant, Kit};

use crate::model::Studio;
use crate::shell;

pub fn panes(s: &Studio, k: &Kit) -> (El, El, El) {
    (col().w(0.0), page(s, k), panel(s, k))
}

fn page(s: &Studio, k: &Kit) -> El {
    row()
        .key("library-main")
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(cards(s, k).grow(1.0).min_h(0.0))
}

fn cards(s: &Studio, k: &Kit) -> El {
    let mut covers = Vec::new();
    if !s.archived_view {
        for offer in s.shop_offers() {
            let owned = s.scenarios.iter().any(|scene| scene.id == offer.id);
            let id = offer.id.clone();
            let on = s.shop_pick.as_deref() == Some(offer.id.as_str())
                || (owned
                    && s.platform.store.pick.is_none()
                    && s.scenario.as_deref() == Some(offer.id.as_str()));
            let shown = s.listed_scenario(&offer);
            let art = shown.art(shell::COVER_CARD_W, || None);
            covers.push(
                shell::cover_with_art(k, &shown.title, &shown.system, on, art.as_ref())
                    .on_press(move |s: &mut Studio| s.pick_shop_scenario(&id))
                    .key(format!("scenario-{}", offer.id)),
            );
        }
    }
    for scene in s.scenarios.iter().filter(|scene| {
        // The archive is how someone gets a scenario back, so nothing is hidden there.
        (s.in_shop_scenario(scene) || (s.archived_view && s.catalog_scenario(scene)))
            && s.scenario_archived(&scene.file) == s.archived_view
    }) {
        let id = scene.id.clone();
        let on = s.shop_pick.is_none()
            && s.platform.store.pick.is_none()
            && s.scenario.as_deref() == Some(scene.id.as_str());
        let shown = s.listed_scenario(scene);
        let art = shown.art(shell::COVER_CARD_W, || {
            crate::pictures::open_scenario_art(&scene.art)
        });
        covers.push(
            shell::cover_with_art(k, &shown.title, &shown.system, on, art.as_ref())
                .on_press(move |s: &mut Studio| s.pick_shop_scenario(&id))
                .key(format!("scenario-{}", scene.id)),
        );
    }
    let mut page = col()
        .w_full()
        .padding(16.0)
        .pb(32.0)
        .pl(shell::PAGE_INSET)
        .gap(16.0);
    page = page.child(shell::shop_sections(s, k));
    page = page.child(if covers.is_empty() {
        shell::prose(k, "Nothing archived yet.")
    } else {
        shell::cover_rows(s, covers)
    });
    if !s.archived_view {
        page = page.child(crate::community::shelf(s, k, "scenario"));
    }
    shell::scrolling(page)
}

fn status_line(k: &Kit, status: &str) -> El {
    if status.is_empty() {
        return col().key("library-status");
    }
    text(status.to_owned())
        .font(k.ty.small)
        .color(shell::status_color(k, status))
        .wrap()
        .w_full()
        .min_w(0.0)
        .key("library-status")
}

/// The work the side panel describes: the offer picked, or the scenario you have open.
fn shown(s: &Studio) -> Option<crate::model::Scenario> {
    s.shop_pick
        .as_deref()
        .and_then(crate::model::shop_offer_scenario)
        .or_else(|| {
            s.open_scenario()
                .filter(|scene| {
                    s.shop_pick.is_none() && (s.in_shop_scenario(scene) || scene.file.is_empty())
                })
                .cloned()
        })
}

/// A scenario is picked, so there is something to show beside the shelf.
pub fn inspects(s: &Studio) -> bool {
    s.platform.store.pick.is_some() || shown(s).is_some()
}

fn panel(s: &Studio, k: &Kit) -> El {
    if let Some(community) = crate::community::panel(s, k, "scenario") {
        return community;
    }
    let Some(scene) = &shown(s) else {
        return col().key("shop-scenario-inspector");
    };
    let owned = s.scenarios.iter().any(|row| row.id == scene.id);
    let shown = s.listed_scenario(scene);
    let cart_id = format!("scenario:{}", scene.id);
    let in_cart = s.shop_cart_has(&cart_id) || s.shop_cart_has(&scene.id);
    let buy_id = scene.id.clone();
    let mut column = col()
        .key("shop-scenario-inspector")
        .w_full()
        .h_full()
        .min_h(0.0)
        .padding(16.0)
        .gap(12.0)
        .child(shell::stack_title(k, &shown.title))
        .child(shell::kicker(k, &s.ruleset_label(&scene.ruleset)))
        .child(
            shell::scrolling(
                col()
                    .w_full()
                    .gap(12.0)
                    .child(shell::prose(k, &shown.description)),
            )
            .grow(1.0)
            .min_h(0.0),
        )
        .child(shell::shop_credit_pills(k, &shown.credit))
        .children(crate::community::catalog_price(s, k, &shown))
        .child(shell::shop_library_line(k, owned))
        .child(shell::shop_purchase_actions(
            k,
            owned,
            in_cart,
            &scene.id,
            &shown.title,
            &cart_id,
            move |s| s.buy_shop_scenario(&buy_id),
        ));
    if owned && scene.file.is_empty() {
        column = column.child(shell::prose(k, "Preview only — no file to run yet."));
    } else if owned {
        let play_id = scene.id.clone();
        column = column.child(
            Button::new("Open in Play")
                .variant(ButtonVariant::Outline)
                .help("Set up a table for this scenario on Play")
                .on_press(move |s: &mut Studio| {
                    s.pick_table_scenario(&play_id);
                    s.show_play();
                })
                .build(k)
                .w_full()
                .key("shop-open-play"),
        );
    }
    column.child(status_line(k, s.page_status()))
}
