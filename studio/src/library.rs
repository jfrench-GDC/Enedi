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
    for scene in s.scenarios.iter().filter(|scene| {
        !scene.file.is_empty() && s.scenario_archived(&scene.file) == s.archived_view
    }) {
        let id = scene.id.clone();
        let file = scene.file.clone();
        let on = s.scenario.as_deref() == Some(scene.id.as_str());
        let archived = s.archived_view;
        let restore_file = file.clone();
        let pending = format!("scenario:{file}");
        let delete_file = file;
        let art = crate::pictures::open_scenario_art(&scene.art);
        covers.push(
            col()
                .w(260.0)
                .gap(8.0)
                .child(
                    shell::cover_with_art(k, &scene.title, &scene.ruleset, on, art.as_ref())
                        .on_press(move |s: &mut Studio| s.pick_scenario(&id))
                        .key(format!("scenario-{}", scene.id)),
                )
                .child(shell::file_actions(
                    k,
                    s,
                    &scene.title,
                    archived,
                    format!("archive-library-{}", scene.id),
                    format!("delete-library-{}", scene.id),
                    &pending,
                    move |s| s.archive_scenario(&restore_file),
                    move |s| s.delete_scenario(&delete_file),
                )),
        );
    }
    shell::scrolling(
        col()
            .w_full()
            .padding(16.0)
            .pb(32.0)
            .pl(shell::PAGE_INSET)
            .gap(16.0)
            .child(
                row()
                    .w_full()
                    .items_center()
                    .child(rune::el().grow(1.0))
                    .child(shell::archived_pill(k, s.archived_view)),
            )
            .child(join_table(s, k))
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

fn join_table(s: &Studio, k: &Kit) -> El {
    let panel = col().max_w(640.0).gap(6.0).key("join-table");
    if s.desk.is_some() {
        return panel.child(Button::new("Return to current table")
            .variant(ButtonVariant::Outline).on_press(|s: &mut Studio| s.reveal_desk())
            .build(k).key("return-table"));
    }
    panel
        .child(shell::stack_title(k, "Join an existing table"))
        .child(shell::prose(k, "Paste a guest invite from a Studio host on this computer or the same Wi‑Fi."))
        .child(TextInput::new(&s.desk_invite).label("Guest invite").width(None)
            .on_edit(|s: &mut Studio| &mut s.desk_invite).on_change(|_: &mut Studio, _| {}).build(k))
        .child(Button::new("Join table").variant(ButtonVariant::Outline)
            .disabled(s.desk_invite.text.trim().is_empty())
            .help("Paste a guest invite URL first")
            .on_press(|s: &mut Studio| s.join_desk()).build(k).key("join-table-button"))
        .child(status_line(k, &s.status))
}

fn status_line(k: &Kit, status: &str) -> El {
    text(status.to_owned())
        .font(k.ty.small)
        .color(shell::status_color(status))
        .wrap()
        .key("library-status")
}


fn panel(s: &Studio, k: &Kit) -> El {
    let Some(scene) = s.open_scenario() else {
        return col()
            .padding(16.0)
            .child(shell::prose(k, "Pick a scenario. Launch starts a new game."));
    };
    col()
        .key("table-panel")
        .w_full()
        .h_full()
        .min_h(0.0)
        .padding(16.0)
        .gap(12.0)
        .child(shell::stack_title(k, &scene.title))
        .child(shell::kicker(k, &scene.ruleset))
        .child(if s.desk.as_ref().is_some_and(|desk| desk.scenario_id == scene.id) {
            shell::kicker(k, "On the table")
        } else {
            shell::prose(k, "Launch starts a new game and replaces whatever is on the table.")
        })
        .child(
            Button::new("Edit this scenario")
                .variant(ButtonVariant::Outline)
                .on_press(|s: &mut Studio| s.open_board())
                .build(k)
                .key("continue-board"),
        )
        .child({
            let list_id = format!("scenario:{}", scene.id);
            let list_title = scene.title.clone();
            let listed = s.is_listed(&list_id);
            Button::new(if listed {
                "Listed in the shop"
            } else {
                "List in the shop"
            })
            .variant(ButtonVariant::Outline)
            .on_press(move |s: &mut Studio| s.toggle_list(&list_id, &list_title))
            .build(k)
            .key(format!("list-{}", scene.id))
        })
        .child(
            row()
                .w_full()
                .gap(6.0)
                .child(cream(
                    k,
                    "Play",
                    "as player",
                    "play-solo",
                    |s| {
                        s.stage_picked();
                        s.set_company(Company::Solo);
                        s.play_table();
                    },
                ))
                .child(cream(
                    k,
                    "Host",
                    "as GM",
                    "play-gm",
                    |s| {
                        s.stage_picked();
                        s.set_company(Company::Group);
                        s.set_guide(crate::model::Guide::Human);
                        s.play_table();
                    },
                )),
        )
        .child(
            shell::scrolling(col().w_full().gap(12.0).child(shell::prose(k, &scene.description)))
                .grow(1.0)
                .min_h(0.0),
        )
        .child(
            status_line(k, &s.status),
        )
}

fn cream(
    k: &Kit,
    label: &str,
    sub: &str,
    key: &str,
    press: impl Fn(&mut Studio) + 'static,
) -> El {
    col()
        .grow(1.0)
        .padding(12.0)
        .gap(2.0)
        .radius(4.0)
        .fill(shell::cream())
        .on_press(press)
        .child(
            text(label.to_owned())
                .font(k.ty.body_medium)
                .color(shell::ink()),
        )
        .child(
            text(sub.to_owned())
                .font(k.ty.small)
                .color(shell::color("#5c5146")),
        )
        .key(key)
}
