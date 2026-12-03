//! The platform home: play, author, and the exchange. The scenario list is one door off this.

use rune::{El, col};
use rune_kit::{Button, ButtonVariant, Kit};

use crate::model::{Company, Studio};
use crate::shell;

pub fn panes(s: &Studio, k: &Kit) -> (El, El, El) {
    (col().w(0.0), main(s, k), inspector(s, k))
}

fn main(s: &Studio, k: &Kit) -> El {
    let mut page = col()
        .key("home")
        .w_full()
        .padding(24.0)
        .pl(shell::PAGE_INSET)
        .gap(14.0)
        .child(shell::kicker(k, "DungeonMaster"))
        .child(shell::stack_title(k, "Your table"))
        .child(shell::prose(
            k,
            "Play solo or with a group, with an AI GM or a human one. Author scenarios and rulesets. List them, or bring someone else's work to your table.",
        ))
        .child(shell::kicker(k, "Play"));
    page = page
        .child(action(
            k,
            "Solo with the AI GM",
            "play-solo",
            ButtonVariant::Submit,
            |s| {
                s.set_company(Company::Solo);
                s.play_table();
            },
        ))
        .child(action(
            k,
            "A group with the AI GM",
            "play-group-ai",
            ButtonVariant::Outline,
            |s| {
                s.set_company(Company::Group);
                s.set_guide(crate::model::Guide::Ai);
                s.play_table();
            },
        ))
        .child(action(
            k,
            "A group with a human GM",
            "play-group-human",
            ButtonVariant::Outline,
            |s| {
                s.set_company(Company::Group);
                s.set_guide(crate::model::Guide::Human);
                s.play_table();
            },
        ))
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
        .child(shell::prose(
            k,
            "List a scenario or a ruleset you wrote, or bring one home from the shelf.",
        ))
        .child(action(
            k,
            "Open the exchange",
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
        None => "No table set yet.".to_string(),
        Some(company) => {
            let who = match company {
                Company::Solo => "Solo",
                Company::Group => "A group in the room",
            };
            let guide = match s.table.guide {
                crate::model::Guide::Ai => "the AI GM",
                crate::model::Guide::Human => "a human GM",
            };
            format!("{who}, with {guide}.")
        }
    };
    col()
        .key("home-inspector")
        .w_full()
        .padding(16.0)
        .gap(14.0)
        .child(shell::stack_title(k, "This table"))
        .child(shell::prose(k, &plan))
        .child(shell::prose(
            k,
            "Phones hold each player's sheet. A human GM keeps the private facts. Remote play is not this table.",
        ))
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
    rune::text(s.status.clone())
        .key("status-line")
        .font(k.ty.small)
        .color(k.c.text_muted)
        .wrap()
        .w_full()
        .min_w(0.0)
}
