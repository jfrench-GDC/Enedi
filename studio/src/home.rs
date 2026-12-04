//! The platform home: play, author, and the exchange. The scenario list is one door off this.

use rune::{El, col};
use rune_kit::{Button, ButtonVariant, Kit, SegmentedControl};

use crate::model::{Company, Guide, Studio};
use crate::shell;

pub fn panes(s: &Studio, k: &Kit) -> (El, El, El) {
    (col().w(0.0), main(s, k), inspector(s, k))
}

fn main(s: &Studio, k: &Kit) -> El {
    let company = match s.table.company {
        Some(Company::Group) => 1,
        _ => 0,
    };
    let guide = match s.table.guide {
        Guide::Human => 1,
        Guide::Ai => 0,
    };
    let mut page = col()
        .key("home")
        .w_full()
        .padding(24.0)
        .pl(shell::PAGE_INSET)
        .gap(14.0)
        .child(shell::kicker(k, "DungeonMaster"))
        .child(shell::stack_title(k, "Your table"))
        .child(shell::kicker(k, "Play"))
        .child(
            SegmentedControl::new(&["Solo", "Group"], Some(company))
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
                .key("home-company"),
        )
        .child(
            SegmentedControl::new(&["AI GM", "Human GM"], Some(guide))
                .label("Guide")
                .width(None)
                .on_pick(|s: &mut Studio, i, _| {
                    s.set_guide(if i == 1 { Guide::Human } else { Guide::Ai });
                })
                .build(k)
                .key("home-guide"),
        )
        .child(action(k, "Play", "home-play", ButtonVariant::Submit, |s| {
            s.play_table();
        }))
        .child(shell::kicker(k, "Author"))
        .child(action(
            k,
            "Edit Ember Hollow",
            "continue-board",
            ButtonVariant::Outline,
            |s| s.open_scenario_board("ember-hollow"),
        ))
        .child(action(
            k,
            "Open Ember-Lite",
            "continue-book",
            ButtonVariant::Outline,
            |s| s.open_rules_book("ember-lite"),
        ))
        .child(action(
            k,
            "All scenarios",
            "home-scenarios",
            ButtonVariant::Ghost,
            |s| s.show_library(),
        ))
        .child(action(
            k,
            "All rulesets",
            "home-rules",
            ButtonVariant::Ghost,
            |s| {
                s.show_rules();
            },
        ))
        .child(shell::kicker(k, "Exchange"))
        .child(action(
            k,
            "Open Shop",
            "open-exchange",
            ButtonVariant::Outline,
            |s| s.show_exchange(),
        ))
        .child(status(s, k));
    col()
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(page.grow(1.0).min_h(0.0).scroll(rune::ScrollSpec {
            stick_bottom: false,
        }))
}

fn inspector(s: &Studio, k: &Kit) -> El {
    let plan = match s.table.company {
        None => "Choose Solo or Group, then Play.".to_string(),
        Some(company) => {
            let who = match company {
                Company::Solo => "Solo",
                Company::Group => "Group",
            };
            let guide = match s.table.guide {
                Guide::Ai => "AI GM",
                Guide::Human => "Human GM",
            };
            format!("{who} · {guide}")
        }
    };
    col()
        .key("home-inspector")
        .w_full()
        .padding(16.0)
        .gap(14.0)
        .child(shell::stack_title(k, "This table"))
        .child(shell::prose(k, &plan))
}

fn action(
    k: &Kit,
    label: &str,
    key: &str,
    variant: ButtonVariant,
    on_press: impl Fn(&mut Studio) + 'static,
) -> El {
    Button::new(label)
        .variant(variant)
        .on_press(on_press)
        .build(k)
        .key(key)
}

fn status(s: &Studio, k: &Kit) -> El {
    let status = shell::visible_status(s.surface, &s.status);
    if status.is_empty() {
        return rune::col().key("status-line");
    }
    rune::text(status.to_string())
        .key("status-line")
        .font(k.ty.small)
        .color(k.c.text_muted)
        .wrap()
        .w_full()
        .min_w(0.0)
}
