//! The scenario library, laid out as the main app's Scenarios page.
//!
//! Cards on the left, the table panel on the right. Editor and Rules live in the header.

use rune::{El, col, row, text};
use rune_kit::{Button, ButtonVariant, Kit, TextInput};

use crate::model::{Company, Studio};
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
        let join_foot = if s.desk.is_some() {
            "Return to the table"
        } else {
            "Paste a guest invite"
        };
        let join_art = crate::pictures::open_scenario_art("library.yaml|join-table.png");
        covers.push(
            shell::cover_with_art(k, "Join a table", join_foot, s.library_join, join_art.as_ref())
                .on_press(|s: &mut Studio| s.pick_join_table())
                .key("join-table"),
        );
    }
    for scene in s.scenarios.iter().filter(|scene| {
        !scene.file.is_empty() && s.scenario_archived(&scene.file) == s.archived_view
    }) {
        let id = scene.id.clone();
        let on = !s.library_join && s.scenario.as_deref() == Some(scene.id.as_str());
        let art = crate::pictures::open_scenario_art(&scene.art);
        covers.push(
            shell::cover_with_art(k, &scene.title, &scene.ruleset, on, art.as_ref())
                .on_press(move |s: &mut Studio| s.pick_scenario(&id))
                .key(format!("scenario-{}", scene.id)),
        );
    }
    shell::scrolling(
        col()
            .w_full()
            .padding(16.0)
            .pb(32.0)
            .pl(shell::PAGE_INSET)
            .gap(16.0)
            .child(if covers.is_empty() {
                shell::prose(
                    k,
                    if s.archived_view {
                        "Nothing archived yet."
                    } else {
                        "No scenarios here yet. Open Custom Scenarios to author one."
                    },
                )
            } else {
                shell::cover_rows(s, covers)
            }),
    )
}

fn join_panel(s: &Studio, k: &Kit) -> El {
    let mut column = col()
        .key("join-panel")
        .w_full()
        .h_full()
        .min_h(0.0)
        .padding(16.0)
        .gap(12.0)
        .child(shell::stack_title(k, "Join a table"));
    if s.desk.is_some() {
        column = column.child(
            Button::new("Return to current table")
                .variant(ButtonVariant::Submit)
                .help("Open the desk already running on this machine")
                .on_press(|s: &mut Studio| s.reveal_desk())
                .build(k)
                .w_full()
                .key("return-table"),
        );
    } else {
        column = column
            .child(
                TextInput::new(&s.desk_invite)
                    .label("Guest invite")
                    .width(None)
                    .on_edit(|s: &mut Studio| &mut s.desk_invite)
                    .on_change(|_: &mut Studio, _| {})
                    .build(k),
            )
            .child(
                Button::new("Join table")
                    .variant(ButtonVariant::Submit)
                    .disabled(s.desk_invite.text.trim().is_empty())
                    .help("Paste a guest invite URL first")
                    .on_press(|s: &mut Studio| s.join_desk())
                    .build(k)
                    .w_full()
                    .key("join-table-button"),
            );
    }
    column.child(status_line(k, shell::visible_status(s.surface, &s.status)))
}

fn status_line(k: &Kit, status: &str) -> El {
    if status.is_empty() {
        return col().key("library-status");
    }
    text(status.to_owned())
        .font(k.ty.small)
        .color(shell::status_color(status))
        .wrap()
        .w_full()
        .min_w(0.0)
        .key("library-status")
}

fn panel(s: &Studio, k: &Kit) -> El {
    if s.library_join {
        return join_panel(s, k);
    }
    let Some(scene) = s.open_scenario() else {
        return col()
            .key("shop-scenario-inspector")
            .padding(16.0)
            .child(shell::prose(
                k,
                "Pick a scenario to see what it is, whether it is in your library, and add it to your cart.",
            ));
    };
    let owned = !scene.file.is_empty();
    let cart_id = format!("scenario:{}", scene.id);
    let in_cart = s.shop_cart_has(&cart_id);
    let buy_id = scene.id.clone();
    let on_table = s
        .desk
        .as_ref()
        .is_some_and(|desk| desk.scenario_id == scene.id);
    let ruleset_line = if on_table {
        format!("{} · On the table", scene.ruleset)
    } else {
        scene.ruleset.clone()
    };
    let mut column = col()
        .key("shop-scenario-inspector")
        .w_full()
        .h_full()
        .min_h(0.0)
        .padding(16.0)
        .gap(12.0)
        .child(shell::stack_title(k, &scene.title))
        .child(shell::kicker(k, &ruleset_line))
        .child(
            shell::scrolling(col().w_full().gap(12.0).child(shell::prose(k, &scene.description)))
                .grow(1.0)
                .min_h(0.0),
        )
        .child(shell::shop_credit_pills(k, &scene.credit))
        .child(shell::shop_library_line(k, owned))
        .child(shell::shop_purchase_actions(
            k,
            owned,
            in_cart,
            &scene.id,
            &scene.title,
            &cart_id,
            move |s| s.buy_shop_scenario(&buy_id),
        ));
    if owned {
        column = column.child(
            row()
                .w_full()
                .gap(8.0)
                .child(
                    Button::new("Play")
                        .variant(ButtonVariant::Outline)
                        .help("Sit as a player")
                        .on_press(|s: &mut Studio| {
                            s.stage_picked();
                            s.set_company(Company::Solo);
                            s.play_table();
                        })
                        .build(k)
                        .grow(1.0)
                        .key("play-solo"),
                )
                .child(
                    Button::new("Host")
                        .variant(ButtonVariant::Outline)
                        .help("Sit as GM")
                        .on_press(|s: &mut Studio| {
                            s.stage_picked();
                            s.set_company(Company::Group);
                            s.set_guide(crate::model::Guide::Human);
                            s.play_table();
                        })
                        .build(k)
                        .grow(1.0)
                        .key("play-gm"),
                ),
        );
    }
    column.child(status_line(k, shell::visible_status(s.surface, &s.status)))
}
