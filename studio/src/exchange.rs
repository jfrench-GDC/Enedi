//! The shop: scenarios, rule sets, and assets from other tables.
//!
//! Adding a work copies it into this window. No price is taken.
//! Audio is sold as packs: a pack cover opens the same Audio Asset cards
//! used in the library, so a listing can hold many clips.

use std::collections::BTreeMap;

use rune::{El, col, row, text};
use rune_kit::{Button, ButtonVariant, Kit, SegmentedControl};

use crate::assets::{self, Filed};
use crate::model::{AssetKind, ShopSection, Studio};
use crate::shell;

pub fn panes(s: &Studio, k: &Kit) -> (El, El, El) {
    (col().w(0.0), main(s, k), inspector(s, k))
}

fn main(s: &Studio, k: &Kit) -> El {
    let section = match s.shop {
        ShopSection::Scenarios => 0,
        ShopSection::Rules => 1,
        ShopSection::Assets => 2,
    };
    let mut page = col()
        .key("exchange")
        .w_full()
        .grow(1.0)
        .min_h(0.0)
        .pt(8.0)
        .pb(24.0)
        .pl(shell::PAGE_INSET)
        .pr(16.0)
        .gap(12.0)
        .scroll(rune::ScrollSpec { stick_bottom: false })
        .child(
            SegmentedControl::new(&["Scenarios", "Rule Sets", "Assets"], Some(section))
                .label("Shop section")
                .fit()
                .on_pick(|studio: &mut Studio, i, _| {
                    let section = match i {
                        1 => ShopSection::Rules,
                        2 => ShopSection::Assets,
                        _ => ShopSection::Scenarios,
                    };
                    studio.show_shop(section);
                })
                .build(k)
                .key("shop-section"),
        );

    page = match s.shop {
        ShopSection::Scenarios => page.child(shell::cover_rows(s, scenario_cards(s, k))),
        ShopSection::Rules => page.child(shell::cover_rows(s, rule_cards(s, k))),
        ShopSection::Assets => page.child(asset_filters(s, k)).child(assets_body(s, k)),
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
            shell::cover_with_art(k, &scene.title, "", selected, art.as_ref())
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

fn assets_body(s: &Studio, k: &Kit) -> El {
    if assets::shop_audio_filter(s.shop_asset) {
        audio_packs_body(s, k)
    } else {
        let cards = image_cards(s, k);
        if cards.is_empty() {
            shell::prose(k, "Nothing here. Import in Assets.")
                .key("shop-assets-empty")
        } else {
            shell::cover_rows(s, cards)
        }
    }
}

fn audio_packs_body(s: &Studio, k: &Kit) -> El {
    let packs = audio_packs(s);
    if packs.is_empty() {
        return shell::prose(k, "Nothing here. Import in Assets.").key("shop-assets-empty");
    }

    if let Some(key) = open_pack_key(s) {
        if let Some(pack) = packs.iter().find(|pack| pack.key == key) {
            return pack_contents(s, k, pack);
        }
    }

    let mut covers = Vec::new();
    for pack in &packs {
        let pick = format!("pack:{}", pack.key);
        let selected = s.shop_pick.as_deref() == Some(pick.as_str());
        let foot = if pack.sounds.len() == 1 {
            "1 sound".into()
        } else {
            format!("{} sounds", pack.sounds.len())
        };
        let open = pick.clone();
        covers.push(
            shell::cover(k, &pack.title, &foot, selected)
                .on_press(move |studio: &mut Studio| studio.pick_shop(&open))
                .key(format!("shop-pack-{}", pack.key)),
        );
    }
    shell::cover_rows(s, covers)
}

fn pack_contents(s: &Studio, k: &Kit, pack: &AudioPack) -> El {
    let mut cards = Vec::new();
    for file in &pack.sounds {
        let pick = format!("asset:{}:{}", file.file, file.name);
        let selected = s.shop_pick.as_deref() == Some(pick.as_str());
        let open = pick.clone();
        cards.push(
            crate::pages::audio_card(k, s, file)
                .border(
                    1.0,
                    if selected {
                        shell::color("#C6A15A")
                    } else {
                        shell::color("#243447")
                    },
                )
                .on_press(move |studio: &mut Studio| studio.pick_shop(&open))
                .key(format!("shop-sound-{}-{}", file.file, file.name)),
        );
    }
    let pack_pick = format!("pack:{}", pack.key);
    col()
        .w_full()
        .gap(12.0)
        .child(
            row()
                .w_full()
                .gap(10.0)
                .items_center()
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(shell::stack_title(k, &pack.title))
                        .child(shell::kicker(
                            k,
                            &if pack.sounds.len() == 1 {
                                "Audio Pack · 1 sound".into()
                            } else {
                                format!("Audio Pack · {} sounds", pack.sounds.len())
                            },
                        )),
                )
                .child(
                    Button::new("Back")
                        .variant(ButtonVariant::Ghost)
                        .on_press(|studio: &mut Studio| {
                            studio.shop_pick = None;
                        })
                        .build(k)
                        .key("shop-packs-back"),
                )
                .child(
                    Button::new("Select pack")
                        .variant(if s.shop_pick.as_deref() == Some(pack_pick.as_str()) {
                            ButtonVariant::Submit
                        } else {
                            ButtonVariant::Outline
                        })
                        .on_press(move |studio: &mut Studio| studio.pick_shop(&pack_pick))
                        .build(k)
                        .key("shop-pack-select"),
                ),
        )
        .child(shell::cover_rows(s, cards))
}

struct AudioPack {
    key: String,
    title: String,
    sounds: Vec<Filed>,
}

fn audio_packs(s: &Studio) -> Vec<AudioPack> {
    let mut by_source: BTreeMap<String, AudioPack> = BTreeMap::new();
    for file in assets::on_machine(&s.scenarios) {
        if !assets::shows(s.shop_asset, &file) || !assets::is_sound(&file) {
            continue;
        }
        let entry = by_source.entry(file.file.clone()).or_insert_with(|| AudioPack {
            key: file.file.clone(),
            title: file.scenario.clone(),
            sounds: Vec::new(),
        });
        if entry.title.is_empty() {
            entry.title = file.scenario.clone();
        }
        entry.sounds.push(file);
    }
    by_source.into_values().collect()
}

fn open_pack_key(s: &Studio) -> Option<String> {
    let pick = s.shop_pick.as_deref()?;
    if let Some(key) = pick.strip_prefix("pack:") {
        return Some(key.to_string());
    }
    if let Some(rest) = pick.strip_prefix("asset:") {
        let (file, _) = rest.split_once(':').unwrap_or((rest, ""));
        if !file.is_empty() {
            return Some(file.to_string());
        }
    }
    None
}

fn image_cards(s: &Studio, k: &Kit) -> Vec<El> {
    let mut cards = Vec::new();
    for file in assets::on_machine(&s.scenarios) {
        if !assets::shows(s.shop_asset, &file) || assets::is_sound(&file) {
            continue;
        }
        if cards.len() >= 48 {
            break;
        }
        let pick = format!("asset:{}:{}", file.file, file.name);
        let selected = s.shop_pick.as_deref() == Some(pick.as_str());
        let folder = if file.portrait {
            "portraits"
        } else if file.art {
            "art"
        } else if file.location {
            "locations"
        } else {
            "docs"
        };
        let path = if file.art || file.portrait {
            crate::audio::picture_path(&file.file, &file.name)
        } else {
            crate::audio::beside_kind(&file.file, folder).map(|dir| dir.join(&file.name))
        };
        let pixels = path.as_ref().and_then(|path| crate::pictures::open(path));
        let open = pick.clone();
        if file.doc {
            cards.push(
                offer(k, &file.name, &format!("shop-doc-{}", cards.len()), selected, move |studio| {
                    studio.pick_shop(&open);
                }),
            );
        } else {
            cards.push(
                shell::picture(k, &file.name, &file.scenario, pixels.as_ref())
                    .on_press(move |studio: &mut Studio| studio.pick_shop(&open))
                    .border(
                        1.0,
                        if selected {
                            shell::color("#C6A15A")
                        } else {
                            shell::color("#243447")
                        },
                    )
                    .key(format!("shop-image-{}", cards.len())),
            );
        }
    }
    cards
}

fn asset_filters(s: &Studio, k: &Kit) -> El {
    let kinds = [
        ("Packs", AssetKind::Shelf),
        ("SFX", AssetKind::Sfx),
        ("Music", AssetKind::Music),
        ("Amb", AssetKind::Amb),
        ("Art", AssetKind::Art),
        ("Portraits", AssetKind::Portraits),
        ("Locations", AssetKind::Locations),
    ];
    let selected = kinds
        .iter()
        .position(|(_, kind)| *kind == s.shop_asset);
    let labels: Vec<&str> = kinds.iter().map(|(label, _)| *label).collect();
    let pick_kinds: Vec<AssetKind> = kinds.iter().map(|(_, kind)| *kind).collect();
    SegmentedControl::new(&labels, selected)
        .label("Asset kind")
        .fit()
        .on_pick(move |studio: &mut Studio, i, _| {
            studio.shop_asset = pick_kinds.get(i).copied().unwrap_or(AssetKind::Shelf);
            studio.shop_pick = None;
        })
        .build(k)
        .key("shop-asset-kind")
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
        pick if pick.starts_with("pack:") => {
            let key = pick.trim_start_matches("pack:");
            let packs = audio_packs(s);
            if let Some(pack) = packs.iter().find(|pack| pack.key == key) {
                let kinds = pack_kind_line(pack);
                column = column
                    .child(shell::stack_title(k, &pack.title))
                    .child(shell::kicker(k, "Audio Pack"))
                    .child(shell::prose(
                        k,
                        &format!(
                            "{}{}. Edit in Assets.",
                            if pack.sounds.len() == 1 {
                                "1 sound".into()
                            } else {
                                format!("{} sounds", pack.sounds.len())
                            },
                            if kinds.is_empty() {
                                String::new()
                            } else {
                                format!(" ({kinds})")
                            }
                        ),
                    ))
                    .child(
                        text(
                            pack.sounds
                                .iter()
                                .map(|file| file.name.as_str())
                                .take(12)
                                .collect::<Vec<_>>()
                                .join("\n"),
                        )
                        .font(k.ty.small)
                        .color(shell::color("#C4B7A4"))
                        .wrap()
                        .w_full()
                        .min_w(0.0),
                    );
            }
        }
        pick if pick.starts_with("asset:") => {
            let rest = pick.trim_start_matches("asset:");
            let (scenario, name) = rest.split_once(':').unwrap_or(("", rest));
            column = column
                .child(shell::stack_title(k, name))
                .child(shell::kicker(k, "Preview"))
                .child(shell::prose(k, &format!("From {scenario}. Edit in Assets.")));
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
                .child(shell::prose(k, "Preview only — no file to run."))
                .child(purchase(
                    k,
                    owned,
                    "In library",
                    "Add preview",
                    "add-vestry-lamp",
                    |studio| {
                        studio.add_from_shelf("vestry-lamp");
                    },
                ));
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
    let status = shell::visible_status(s.surface, &s.status);
    if !status.is_empty() {
        column = column.child(
            text(status.to_string())
                .key("status-line")
                .font(k.ty.small)
                .color(shell::status_color(status))
                .wrap()
                .w_full()
                .min_w(0.0),
        );
    }
    column
}

fn pack_kind_line(pack: &AudioPack) -> String {
    let mut parts = Vec::new();
    if pack.sounds.iter().any(|file| file.sfx) {
        parts.push("SFX");
    }
    if pack.sounds.iter().any(|file| file.music) {
        parts.push("Music");
    }
    if pack.sounds.iter().any(|file| file.amb) {
        parts.push("Amb");
    }
    parts.join(" · ")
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
            "Already added"
        } else {
            "Add a local preview"
        })
        .on_press(on_press)
        .build(k)
        .key(key)
}
