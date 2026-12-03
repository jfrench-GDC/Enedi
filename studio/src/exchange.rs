//! The shop: scenarios, rule sets, and assets from other tables.
//!
//! Adding a work copies it into this window. No price is taken.

use rune::{El, col, row};
use rune_kit::{Button, ButtonVariant, Kit};

use crate::model::{AssetKind, ShopSection, Studio};
use crate::shell;

pub fn panes(s: &Studio, k: &Kit) -> (El, El, El) {
    (col().w(0.0), main(s, k), inspector(s, k))
}

fn main(s: &Studio, k: &Kit) -> El {
    let mut filters = row().w_full().gap(6.0);
    for (label, section, key) in [
        ("Scenarios", ShopSection::Scenarios, "shop-scenarios"),
        ("Rule Sets", ShopSection::Rules, "shop-rules"),
        ("Assets", ShopSection::Assets, "shop-assets"),
    ] {
        let on = s.shop == section;
        filters = filters.child(
            Button::new(label)
                .variant(if on {
                    ButtonVariant::Submit
                } else {
                    ButtonVariant::Outline
                })
                .on_press(move |studio: &mut Studio| studio.show_shop(section))
                .build(k)
                .key(key),
        );
    }

    let mut page = col()
        .key("exchange")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .padding(24.0)
        .pl(shell::PAGE_INSET)
        .gap(14.0)
        .scroll(rune::ScrollSpec { stick_bottom: false })
        .child(shell::stack_title(k, "Shop preview"))
        .child(shell::prose(k, "Sample content and local listings only. There is no checkout or publishing."))
        .child(filters);

    page = match s.shop {
        ShopSection::Scenarios => page.child(shell::cover_rows(s, scenario_cards(s, k))),
        ShopSection::Rules => page.child(shell::cover_rows(s, rule_cards(s, k))),
        ShopSection::Assets => page.child(asset_filters(s, k)).child(shell::cover_rows(s, asset_cards(s, k))),
    };

    col()
        .w_full()
        .h_full()
        .min_h(0.0)
        .child(page)
}

fn scenario_cards(s: &Studio, k: &Kit) -> Vec<El> {
    let mut cards = vec![offer(
        k,
        "Vestry Lamp",
        "shelf-vestry-lamp",
        s.shop_pick.as_deref() == Some("vestry-lamp"),
        |studio| studio.pick_shop("vestry-lamp"),
    )];
    for id in &s.listed {
        let Some(scene_id) = id.strip_prefix("scenario:") else {
            continue;
        };
        let Some(scene) = s.scenarios.iter().find(|scene| scene.id == scene_id) else {
            continue;
        };
        let pick = id.clone();
        let selected = s.shop_pick.as_deref() == Some(id.as_str());
        let art = crate::pictures::open_scenario_art(&scene.art);
        cards.push(
            shell::cover_with_art(
                k,
                &scene.title,
                "",
                selected,
                art.as_ref(),
            )
            .on_press(move |studio: &mut Studio| studio.pick_shop(&pick))
            .key(format!("listed-{}", scene.id)),
        );
    }
    cards
}

fn rule_cards(s: &Studio, k: &Kit) -> Vec<El> {
    let mut cards = vec![offer(
        k,
        "Card struggle",
        "shelf-card-struggle",
        s.shop_pick.as_deref() == Some("card-struggle"),
        |studio| studio.pick_shop("card-struggle"),
    )];
    for id in &s.listed {
        let Some(book_id) = id.strip_prefix("ruleset:") else {
            continue;
        };
        let Some(book) = s.books.iter().find(|book| book.id == book_id) else {
            continue;
        };
        let pick = id.clone();
        let selected = s.shop_pick.as_deref() == Some(id.as_str());
        cards.push(offer(
            k,
            &book.name,
            &format!("listed-{}", book.id),
            selected,
            move |studio| studio.pick_shop(&pick),
        ));
    }
    cards
}

fn asset_cards(s: &Studio, k: &Kit) -> Vec<El> {
    let mut cards = Vec::new();
    for file in crate::assets::on_machine(&s.scenarios) {
        if !crate::assets::shows(s.shop_asset, &file) {
            continue;
        }
        if cards.len() >= 24 {
            break;
        }
        let pick = format!("asset:{}:{}", file.scenario, file.name);
        let selected = s.shop_pick.as_deref() == Some(pick.as_str());
        let title = file.name.clone();
        let key = format!("shop-asset-{}", cards.len());
        cards.push(offer(k, &title, &key, selected, move |studio| {
            studio.pick_shop(&pick);
        }));
    }
    if cards.is_empty() {
        cards.push(
            shell::prose(k, "No local files match this filter yet. Import into the asset library first.")
                .key("shop-assets-empty"),
        );
    }
    cards
}

fn asset_filters(s: &Studio, k: &Kit) -> El {
    let mut filters = row().w_full().gap(6.0);
    for (label, kind, key) in [
        ("SFX", AssetKind::Sfx, "shop-sfx"),
        ("Music", AssetKind::Music, "shop-music"),
        ("Amb", AssetKind::Amb, "shop-amb"),
        ("Art", AssetKind::Art, "shop-art"),
        ("Portraits", AssetKind::Portraits, "shop-portraits"),
        ("Locations", AssetKind::Locations, "shop-locations"),
    ] {
        let on = s.shop_asset == kind;
        filters = filters.child(
            Button::new(label)
                .variant(if on {
                    ButtonVariant::Submit
                } else {
                    ButtonVariant::Outline
                })
                .on_press(move |studio: &mut Studio| {
                    studio.shop_asset = kind;
                    studio.shop_pick = None;
                })
                .build(k)
                .key(key),
        );
    }
    filters
}

fn offer(
    k: &Kit,
    title: &str,
    key: &str,
    selected: bool,
    on_press: impl Fn(&mut Studio) + 'static,
) -> El {
    shell::cover(k, title, "", selected)
        .on_press(on_press)
        .key(key)
}

fn inspector(s: &Studio, k: &Kit) -> El {
    let mut column = col()
        .key("exchange-inspector")
        .w_full()
        .padding(16.0)
        .gap(12.0);
    let Some(pick) = s.shop_pick.as_deref() else {
        return column;
    };
    match pick {
        pick if pick.starts_with("asset:") => {
            let rest = pick.trim_start_matches("asset:");
            let (scenario, name) = rest.split_once(':').unwrap_or(("", rest));
            column = column
                .child(shell::stack_title(k, name))
                .child(shell::kicker(k, "Local preview"))
                .child(shell::prose(
                    k,
                    &format!("From {scenario}. Shop preview only — use the asset library to attach or edit."),
                ));
        }
        "vestry-lamp" => {
            let owned = s.scenarios.iter().any(|scene| scene.id == "vestry-lamp");
            column = column
                .child(shell::stack_title(k, "Vestry Lamp"))
                .child(shell::kicker(k, "Ember-Lite"))
                .child(shell::prose(
                    k,
                    "A sealed letter lies in the vestry, known to one person.",
                ))
                .child(shell::prose(
                    k,
                    "The vestry is a quiet room off the nave. The keeper knows who the letter names.",
                ))
                .child(shell::prose(
                    k,
                    "Shop preview only in this window — it cannot launch a table until it has a scenario file.",
                ))
                .child(purchase(k, owned, "In your library", "Add preview", "add-vestry-lamp", |studio| {
                    studio.add_from_shelf("vestry-lamp");
                }));
        }
        "card-struggle" => {
            let owned = s.books.iter().any(|book| book.id == "card-struggle");
            column = column
                .child(shell::stack_title(k, "Card struggle"))
                .child(shell::kicker(k, "Ruleset"))
                .child(shell::prose(k, "Icons on cards, spent in a struggle."))
                .child(shell::prose(
                    k,
                    "Written only — the engine does not roll this ruleset yet.",
                ))
                .child(purchase(
                    k,
                    owned,
                    "On your shelf",
                    "Add to shelf",
                    "add-card-struggle",
                    |studio| studio.add_from_shelf("card-struggle"),
                ));
        }
        other => {
            if let Some(scene_id) = other.strip_prefix("scenario:") {
                if let Some(scene) = s.scenarios.iter().find(|scene| scene.id == scene_id) {
                    let title = scene.title.clone();
                    let id = other.to_string();
                    column = column
                        .child(shell::stack_title(k, &scene.title))
                        .child(shell::kicker(k, "Listed"))
                        .child(shell::prose(k, &scene.description))
                        .child(
                            Button::new("Take down")
                                .variant(ButtonVariant::Outline)
                                .on_press(move |studio: &mut Studio| {
                                    studio.toggle_list(&id, &title);
                                    studio.shop_pick = None;
                                })
                                .build(k)
                                .key(format!("unlist-{scene_id}")),
                        );
                }
            } else if let Some(book_id) = other.strip_prefix("ruleset:") {
                if let Some(book) = s.books.iter().find(|book| book.id == book_id) {
                    let title = book.name.clone();
                    let id = other.to_string();
                    column = column
                        .child(shell::stack_title(k, &book.name))
                        .child(shell::kicker(k, "Listed"))
                        .child(shell::prose(k, &book.says))
                        .child(
                            Button::new("Take down")
                                .variant(ButtonVariant::Outline)
                                .on_press(move |studio: &mut Studio| {
                                    studio.toggle_list(&id, &title);
                                    studio.shop_pick = None;
                                })
                                .build(k)
                                .key(format!("unlist-{book_id}")),
                        );
                }
            }
        }
    }
    if !s.status.is_empty() {
        column = column.child(
            rune::text(s.status.clone())
                .key("status-line")
                .font(k.ty.small)
                .color(shell::status_color(&s.status))
                .wrap(),
        );
    }
    column
}

fn purchase(
    k: &Kit,
    owned: bool,
    owned_label: &str,
    label: &str,
    key: &str,
    on_press: impl Fn(&mut Studio) + 'static,
) -> El {
    Button::new(if owned { owned_label } else { label })
        .variant(if owned {
            ButtonVariant::Outline
        } else {
            ButtonVariant::Submit
        })
        .disabled(owned)
        .help(if owned {
            "Already added in this window"
        } else {
            "Adds a local preview. Nothing is charged."
        })
        .on_press(on_press)
        .build(k)
        .key(key)
}
