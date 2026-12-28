//! Play lists scenarios you can sit down at.

use rune::{El, col, row, text};
use rune_kit::{Button, ButtonVariant, Kit, SegmentedControl, TextInput};

use crate::model::{Book, Company, Guide, Scenario, Studio};
use crate::shell;

pub fn panes(s: &Studio, k: &Kit) -> (El, El, El) {
    (col().w(0.0), shelf(s, k), setup(s, k))
}

fn shelf(s: &Studio, k: &Kit) -> El {
    let playable = |scene: &&Scenario| !scene.file.is_empty() && !s.scenario_archived(&scene.file);
    let yours: Vec<&Scenario> = s
        .scenarios
        .iter()
        .filter(playable)
        .filter(|scene| !scene.built_in)
        .collect();
    let included: Vec<&Scenario> = s
        .scenarios
        .iter()
        .filter(playable)
        .filter(|scene| scene.built_in)
        .collect();
    let mut list = col()
        .w_full()
        .gap(16.0)
        .padding(16.0)
        .pb(32.0)
        .pl(shell::PAGE_INSET)
        .child(shell::kicker(k, "Your scenarios"));
    if yours.is_empty() {
        list = list.child(shell::prose(
            k,
            "Nothing of your own yet. Make one in Custom Scenarios, or copy one below.",
        ));
    } else {
        list = list.child(poster_grid(s, k, &yours, true));
    }
    if !included.is_empty() {
        list = list.child(shell::kicker(k, "Included")).child(poster_grid(
            s,
            k,
            &included,
            yours.is_empty(),
        ));
    }
    col()
        .key("play")
        .w_full()
        .h_full()
        .min_w(0.0)
        .min_h(0.0)
        .child(shell::scrolling(list).grow(1.0).min_h(0.0))
        .child(join_bar(s, k))
}

/// Only the first shelf on the page is measured, so the column count stays stable.
fn poster_grid(s: &Studio, k: &Kit, scenes: &[&Scenario], measured: bool) -> El {
    let cards = scenes.iter().map(|scene| poster(s, k, scene)).collect();
    if measured {
        shell::cover_rows(s, cards)
    } else {
        shell::card_rows(s, cards, shell::COVER_CARD_W)
    }
}

fn poster(s: &Studio, k: &Kit, scene: &Scenario) -> El {
    let id = scene.id.clone();
    let on = s.table.scenario.as_deref() == Some(scene.id.as_str());
    let book = ruleset(s, &scene.ruleset);
    let ruleset_name = book
        .map(|book| book.name.clone())
        .unwrap_or_else(|| scene.ruleset.clone());
    let foot = if s
        .desk
        .as_ref()
        .is_some_and(|desk| desk.scenario_id == scene.id)
    {
        format!("{ruleset_name} · On the table")
    } else {
        ruleset_name
    };
    let art = crate::pictures::open_scenario_art(&scene.art);
    shell::cover_with_art(k, &scene.title, &foot, on, art.as_ref())
        .on_press(move |s: &mut Studio| s.pick_table_scenario(&id))
        .key(format!("play-card-{}", scene.id))
}

fn setup(s: &Studio, k: &Kit) -> El {
    let scene = s
        .table
        .scenario
        .as_deref()
        .and_then(|id| s.scenarios.iter().find(|scene| scene.id == id));
    let mut head = col()
        .key("play-setup")
        .w_full()
        .min_w(0.0)
        .padding(16.0)
        .gap(12.0)
        .child(shell::kicker(k, "Setup"));
    if let Some(scene) = scene {
        let book = ruleset(s, &scene.ruleset);
        let ruleset_name = book
            .map(|book| book.name.clone())
            .unwrap_or_else(|| scene.ruleset.clone());
        let start = scene
            .places
            .iter()
            .find(|place| place.id == scene.starting)
            .map(|place| place.name.clone())
            .unwrap_or_else(|| scene.starting.clone());
        let runs = if book.is_some_and(|book| book.runs) {
            "Runs on this table"
        } else {
            "The engine does not roll it yet"
        };
        head = head
            .child(shell::stack_title(k, &scene.title))
            .child(shell::kicker(k, &format!("{ruleset_name} · {runs}")))
            .child(shell::prose(k, &format!("Starts at {start}.")));
        if let Some(pin) = crate::store::campaign_pin_for(scene) {
            head = head.child(shell::prose(
                k,
                &format!(
                    "This campaign is pinned to scenario version {} and rule set version {}.",
                    pin.scenario.version, pin.ruleset.version
                ),
            ));
            let installed = s
                .platform
                .store
                .installed
                .iter()
                .find(|row| row.kind == "scenario" && row.local_id == scene.id);
            if installed.is_some_and(|row| row.version > pin.scenario.version) {
                head = head.child(
                    Button::new("Upgrade this campaign")
                        .variant(ButtonVariant::Outline)
                        .help("Move this campaign to the copies now in your library")
                        .on_press(|s: &mut Studio| s.upgrade_open_campaign())
                        .build(k)
                        .key("campaign-upgrade"),
                );
            }
            head = head.child(
                Button::new("Restore earlier campaign versions")
                    .variant(ButtonVariant::Ghost)
                    .help("Put this campaign back on the package versions it used before the last upgrade")
                    .on_press(|s: &mut Studio| s.rollback_open_campaign())
                    .build(k)
                    .key("campaign-restore"),
            );
        }
    } else {
        head = head.child(shell::prose(k, "Choose a scenario."));
    }
    let detail = detail(s, k, scene);
    let foot = col()
        .w_full()
        .min_w(0.0)
        .padding(16.0)
        .gap(14.0)
        .child(table_options(s, k))
        .child(start_button(s, k).w_full())
        .child(status(s, k))
        .child(new_campaign_button(s, k).w_full())
        .child(desk_actions(s, k));
    col()
        .key("play-inspector")
        .w_full()
        .h_full()
        .min_h(0.0)
        .min_w(0.0)
        .child(head)
        .child(shell::scrolling(detail).grow(1.0).min_h(0.0))
        .child(foot)
}

fn detail(s: &Studio, k: &Kit, scene: Option<&Scenario>) -> El {
    let Some(scene) = scene else {
        return col().padding(16.0);
    };
    let book = ruleset(s, &scene.ruleset);
    let mut body = col().w_full().padding(16.0).gap(12.0);
    if !scene.description.trim().is_empty() {
        body = body
            .child(shell::kicker(k, "Premise"))
            .child(shell::prose(k, &shell::reflow(scene.description.trim())));
    }
    if !scene.setup.trim().is_empty() {
        body = body
            .child(shell::kicker(k, "How it begins"))
            .child(shell::prose(k, &shell::reflow(scene.setup.trim())));
    }
    if book.is_some_and(|book| !book.runs) {
        body = body.child(shell::prose(k, "Engine doesn't run this yet."));
    }
    body
}

fn start_button(s: &Studio, k: &Kit) -> El {
    let scene = s
        .table
        .scenario
        .as_deref()
        .and_then(|id| s.scenarios.iter().find(|scene| scene.id == id));
    let missing_file = scene.is_some_and(|scene| scene.file.is_empty());
    let starting = s.starting_table.is_some();
    let label = if starting {
        "Starting…"
    } else if missing_file {
        "Preview only"
    } else if s
        .desk
        .as_ref()
        .is_some_and(|desk| Some(desk.scenario_id.as_str()) != s.table.scenario.as_deref())
    {
        "Switch table"
    } else if s.desk.is_some() {
        "Continue"
    } else {
        "Play"
    };
    Button::new(label)
        .variant(ButtonVariant::Submit)
        .disabled(scene.is_none() || missing_file || starting)
        .help(if missing_file {
            "No scenario file"
        } else if scene.is_none() {
            "Choose a scenario first"
        } else {
            "Start or resume"
        })
        .on_press(|s: &mut Studio| s.play_table())
        .build(k)
        .key("set-table")
}

fn table_options(s: &Studio, k: &Kit) -> El {
    if crate::net::IN_BROWSER {
        let on_gm = s.desk.as_ref().is_some_and(|desk| desk.is_gm_page());
        let mut options = col()
            .w_full()
            .gap(10.0)
            .key("table-options")
            .child(shell::kicker(k, "This table"))
            .child(shell::prose(
                k,
                if on_gm {
                    "You're on the GM desk. Play switches this table's scenario. Company, guide \
                     and model were set when the host started it."
                } else {
                    "You're at the table that served this page. Its company, guide and model were \
                     set when the host started it. Play switches the scenario when this browser \
                     is the host; a shared party invite needs the GM desk."
                },
            ));
        if !on_gm {
            options = options.child(
                Button::new("Open GM desk")
                    .variant(ButtonVariant::Outline)
                    .help("Party tables switch scenarios from /gm")
                    .on_press(|s: &mut Studio| s.open_gm_desk())
                    .build(k)
                    .w_full()
                    .key("play-open-gm"),
            );
        }
        return options;
    }
    let company = match s.table.company {
        Some(Company::Group) => Some(1),
        Some(Company::Solo) => Some(0),
        None => None,
    };
    let guide = match s.table.guide {
        Guide::Human => 1,
        Guide::Ai => 0,
    };
    col()
        .w_full()
        .gap(10.0)
        .key("table-options")
        .child(shell::kicker(k, "Company"))
        .child(
            SegmentedControl::new(&["Solo", "Group"], company)
                .label("Company")
                .width(None)
                .on_pick(|s: &mut Studio, i, _| {
                    s.set_company(if i == 1 {
                        Company::Group
                    } else {
                        Company::Solo
                    });
                })
                .build(k)
                .key("table-company"),
        )
        .child(shell::kicker(k, "Guide"))
        .child(
            SegmentedControl::new(&["AI GM", "Human GM"], Some(guide))
                .label("Guide")
                .width(None)
                .on_pick(|s: &mut Studio, i, _| {
                    s.set_guide(if i == 1 { Guide::Human } else { Guide::Ai });
                })
                .build(k)
                .key("table-guide"),
        )
}

/// Joining someone else's table is not a scenario pick, so it sits under the shelf.
fn join_bar(s: &Studio, k: &Kit) -> El {
    let ready = !s.desk_invite.text.trim().is_empty();
    col()
        .w_full()
        .gap(8.0)
        .padding(16.0)
        .pl(shell::PAGE_INSET)
        .border_sides([1.0, 0.0, 0.0, 0.0], shell::color("#E8DCC8").alpha(0.12))
        .key("play-join")
        .child(shell::kicker(k, "Join a table"))
        .child(
            row()
                .w_full()
                .gap(8.0)
                .items_center()
                .child(
                    TextInput::new(&s.desk_invite)
                        .label("Invite link")
                        .placeholder("Paste an invite link from the host")
                        .spellcheck(false)
                        .width(None)
                        .on_edit(|s: &mut Studio| &mut s.desk_invite)
                        .on_change(|_: &mut Studio, _| {})
                        .build(k)
                        .grow(1.0)
                        .min_w(0.0),
                )
                .child(
                    Button::new("Join")
                        .variant(if ready {
                            ButtonVariant::Outline
                        } else {
                            ButtonVariant::Ghost
                        })
                        .disabled(!ready)
                        .help("Paste a guest invite URL first")
                        .on_press(|s: &mut Studio| s.join_desk())
                        .build(k)
                        .key("play-join-table"),
                ),
        )
}

fn new_campaign_button(s: &Studio, k: &Kit) -> El {
    let confirm = s.confirm_new_for.is_some() && s.confirm_new_for == s.table.scenario;
    Button::new(if confirm {
        "Confirm new campaign"
    } else {
        "New campaign"
    })
    .variant(ButtonVariant::Ghost)
    .on_press(|s: &mut Studio| s.new_campaign())
    .build(k)
    .key("new-campaign")
}

fn desk_actions(s: &Studio, k: &Kit) -> El {
    let Some(_) = s.desk.as_ref() else {
        return col().key("desk-actions");
    };
    let actions = row().key("desk-actions").w_full().gap(8.0).child(
        Button::new("Player desk")
            .variant(ButtonVariant::Outline)
            .on_press(|s: &mut Studio| s.open_player_desk())
            .build(k)
            .grow(1.0)
            .key("open-player"),
    );
    if s.gm_screen_hidden() {
        return actions;
    }
    actions.child(
        Button::new("GM desk")
            .variant(ButtonVariant::Outline)
            .on_press(|s: &mut Studio| s.open_gm_desk())
            .build(k)
            .grow(1.0)
            .key("open-gm"),
    )
}

fn ruleset<'a>(s: &'a Studio, id: &str) -> Option<&'a Book> {
    s.books.iter().find(|book| book.id == id)
}

fn status(s: &Studio, k: &Kit) -> El {
    let status = s.page_status();
    if status.is_empty() {
        return col().key("status-line");
    }
    text(status.to_string())
        .key("status-line")
        .font(k.ty.small)
        .color(shell::status_color(status))
        .wrap()
        .w_full()
        .min_w(0.0)
}
