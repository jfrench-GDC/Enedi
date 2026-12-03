//! Play lists the scenarios you can sit down at.
//!
//! Personal scenarios are the files on this machine. Purchased ones were added from the shop
//! in this window. Nothing is charged. Choosing a card shows its setup; Start opens the desk.

use rune::{El, col, row, text};
use rune_kit::{Button, ButtonVariant, Kit};

use crate::model::{Book, Company, Guide, Scenario, Studio};
use crate::shell;

pub fn panes(s: &Studio, k: &Kit) -> (El, El, El) {
    (col().w(0.0), shelf(s, k), setup(s, k))
}

fn shelf(s: &Studio, k: &Kit) -> El {
    let personal: Vec<&Scenario> = s
        .scenarios
        .iter()
        .filter(|scene| !scene.file.is_empty() && !s.scenario_archived(&scene.file))
        .collect();
    let purchased: Vec<&Scenario> = s
        .scenarios
        .iter()
        .filter(|scene| scene.file.is_empty())
        .collect();
    let mut list = col()
        .w_full()
        .gap(16.0)
        .padding(16.0)
        .pb(32.0)
        .pl(shell::PAGE_INSET)
        .child(shell::kicker(k, "Personal"));
    if personal.is_empty() {
        list = list.child(shell::prose(k, "No scenario files on this machine."));
    } else {
        list = list.child(poster_grid(s, k, &personal));
    }
    list = list.child(shell::kicker(k, "Purchased"));
    if purchased.is_empty() {
        list = list.child(shell::prose(
            k,
            "Nothing purchased in this window. Adding one from the shop does not charge you.",
        ));
    } else {
        list = list.child(poster_grid(s, k, &purchased));
    }
    col()
        .key("play")
        .w_full()
        .h_full()
        .min_w(0.0)
        .min_h(0.0)
        .child(shell::scrolling(list))
}

fn poster_grid(s: &Studio, k: &Kit, scenes: &[&Scenario]) -> El {
    let cards = scenes
        .iter()
        .map(|scene| poster(s, k, scene))
        .collect();
    shell::cover_rows(s, cards)
}

fn poster(s: &Studio, k: &Kit, scene: &Scenario) -> El {
    let id = scene.id.clone();
    let on = s.table.scenario.as_deref() == Some(scene.id.as_str());
    let book = ruleset(s, &scene.ruleset);
    let ruleset_name = book
        .map(|book| book.name.clone())
        .unwrap_or_else(|| scene.ruleset.clone());
    let foot = if s.desk.as_ref().is_some_and(|desk| desk.scenario_id == scene.id) {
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
    let scene = s.table.scenario.as_deref().and_then(|id| {
        s.scenarios.iter().find(|scene| scene.id == id)
    });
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
    } else {
        head = head.child(shell::prose(k, "Choose a scenario."));
    }
    head = head
        .child(
            col()
                .w_full()
                .min_w(0.0)
                .gap(8.0)
                .padding(12.0)
                .radius(4.0)
                .fill(shell::color("#211e1b"))
                .border(1.0, shell::cream().alpha(0.12))
                .child(shell::kicker(k, "Table"))
                .child(start_button(s, k))
                .child(new_campaign_button(s, k))
                .child(company_row(s, k))
                .child(guide_row(s, k)),
        )
        .child(join_panel(s, k))
        .child(status(s, k));
    let detail = detail(s, k, scene);
    col()
        .key("play-inspector")
        .w_full()
        .h_full()
        .min_h(0.0)
        .min_w(0.0)
        .child(head)
        .child(shell::scrolling(detail).grow(1.0).min_h(0.0))
}

fn detail(s: &Studio, k: &Kit, scene: Option<&Scenario>) -> El {
    let Some(scene) = scene else {
        return col().padding(16.0);
    };
    let book = ruleset(s, &scene.ruleset);
    let mut body = col().w_full().padding(16.0).gap(12.0);
    if let Some(book) = book {
        let says = book.says.trim();
        if !says.is_empty() {
            body = body.child(shell::prose(k, says));
        }
        let rail = book
            .screens
            .rail
            .iter()
            .map(|tab| tab.label.clone())
            .collect::<Vec<_>>()
            .join("  ·  ");
        if !rail.is_empty() {
            body = body.child(shell::kicker(k, &format!("This desk  {rail}")));
        }
        if book.runs {
            body = body.child(shell::prose(k, "This ruleset runs on the table."));
        } else {
            body = body.child(shell::prose(
                k,
                "This ruleset is written here. The engine does not roll it yet.",
            ));
        }
    }
    body = body.child(shell::kicker(k, "How it begins"));
    if scene.setup.trim().is_empty() {
        body = body.child(shell::prose(k, "No setup is written for this scenario."));
    } else {
        body = body.child(shell::prose(k, scene.setup.trim()));
    }
    if !scene.description.trim().is_empty() {
        body = body
            .child(shell::kicker(k, "The premise"))
            .child(shell::prose(k, scene.description.trim()));
    }
    body.child(desk_actions(s, k))
        .child(shell::prose(k, "Remote play is not this table."))
}

fn start_button(s: &Studio, k: &Kit) -> El {
    let scene = s.table.scenario.as_deref().and_then(|id| {
        s.scenarios.iter().find(|scene| scene.id == id)
    });
    let missing_file = scene.is_some_and(|scene| scene.file.is_empty());
    let label = if missing_file {
        "Preview only"
    } else if s.desk.as_ref().is_some_and(|desk| {
        Some(desk.scenario_id.as_str()) != s.table.scenario.as_deref()
    }) {
        "Switch table"
    } else {
        "Play or continue"
    };
    Button::new(label)
        .variant(ButtonVariant::Submit)
        .disabled(scene.is_none() || missing_file)
        .help(if missing_file {
            "Shop previews in this window have no scenario file to run"
        } else if scene.is_none() {
            "Choose a scenario first"
        } else {
            "Start or resume this table"
        })
        .on_press(|s: &mut Studio| s.play_table())
        .build(k)
        .key("set-table")
}

fn join_panel(s: &Studio, k: &Kit) -> El {
    use rune_kit::TextInput;
    col()
        .w_full()
        .gap(6.0)
        .key("play-join")
        .child(shell::kicker(k, "Join a table"))
        .child(shell::prose(
            k,
            "Paste a guest invite from a Studio host on this computer or the same Wi‑Fi.",
        ))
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
                .variant(ButtonVariant::Outline)
                .disabled(s.desk_invite.text.trim().is_empty())
                .help("Paste a guest invite URL first")
                .on_press(|s: &mut Studio| s.join_desk())
                .build(k)
                .key("play-join-table"),
        )
}

fn new_campaign_button(s: &Studio, k: &Kit) -> El {
    let confirm = s.confirm_new_for.is_some() && s.confirm_new_for == s.table.scenario;
    Button::new(if confirm { "Confirm new campaign" } else { "New campaign" })
        .variant(ButtonVariant::Outline)
        .on_press(|s: &mut Studio| s.new_campaign())
        .build(k)
        .key("new-campaign")
}

fn company_row(s: &Studio, k: &Kit) -> El {
    row()
        .w_full()
        .gap(6.0)
        .child(choice(
            k,
            "Solo",
            "table-solo",
            s.table.company == Some(Company::Solo),
            |s| s.set_company(Company::Solo),
        ))
        .child(choice(
            k,
            "Group",
            "table-group",
            s.table.company == Some(Company::Group),
            |s| s.set_company(Company::Group),
        ))
}

fn guide_row(s: &Studio, k: &Kit) -> El {
    row()
        .w_full()
        .gap(6.0)
        .child(choice(k, "AI GM", "guide-ai", s.table.guide == Guide::Ai, |s| {
            s.set_guide(Guide::Ai);
        }))
        .child(choice(
            k,
            "Human GM",
            "guide-human",
            s.table.guide == Guide::Human,
            |s| s.set_guide(Guide::Human),
        ))
}

fn desk_actions(s: &Studio, k: &Kit) -> El {
    let Some(_) = s.desk.as_ref() else {
        return col().key("desk-actions");
    };
    col()
        .key("desk-actions")
        .w_full()
        .gap(8.0)
        .child(
            Button::new("Player desk")
                .variant(ButtonVariant::Outline)
                .on_press(|s: &mut Studio| s.open_player_desk())
                .build(k)
                .key("open-player"),
        )
        .child(
            Button::new("GM desk")
                .variant(ButtonVariant::Outline)
                .on_press(|s: &mut Studio| s.open_gm_desk())
                .build(k)
                .key("open-gm"),
        )
        .child(shell::prose(
            k,
            "The player and GM desks open in this window. This table is private to this computer.",
        ))
}

fn choice(k: &Kit, label: &str, key: &str, on: bool, press: impl Fn(&mut Studio) + 'static) -> El {
    Button::new(label)
        .variant(if on {
            ButtonVariant::Submit
        } else {
            ButtonVariant::Outline
        })
        .on_press(press)
        .build(k)
        .key(key)
}

fn ruleset<'a>(s: &'a Studio, id: &str) -> Option<&'a Book> {
    s.books.iter().find(|book| book.id == id)
}

fn status(s: &Studio, k: &Kit) -> El {
    if s.status.starts_with("Playing ") || s.status.starts_with("Stopped") {
        return col().key("status-line");
    }
    text(s.status.clone())
        .key("status-line")
        .font(k.ty.small)
        .color(shell::status_color(&s.status))
        .wrap()
        .w_full()
        .min_w(0.0)
}
