//! News, the scenarios you keep, and the asset library.

use rune::{El, Phase, col, row, text};
use rune_kit::{Button, ButtonVariant, ControlSize, SegmentedControl, Slider};

use crate::model::{AssetKind, Studio};
use crate::shell;

pub fn news(s: &Studio, k: &rune_kit::Kit) -> (El, El, El) {
    let mut page = col()
        .w_full()
        .padding(24.0)
        .pl(shell::PAGE_INSET)
        .gap(14.0);
    let mut any = false;

    if let Some(desk) = &s.desk {
        any = true;
        let title = s
            .scenarios
            .iter()
            .find(|scene| scene.id == desk.scenario_id)
            .map(|scene| scene.title.clone())
            .unwrap_or_else(|| {
                if desk.is_guest() {
                    "Guest table".into()
                } else {
                    desk.scenario_id.clone()
                }
            });
        let line = if desk.is_guest() {
            format!("{title} (guest)")
        } else {
            title
        };
        page = page
            .child(shell::kicker(k, "Table"))
            .child(shell::prose(k, &line))
            .child(
                Button::new("Open")
                    .variant(ButtonVariant::Submit)
                    .on_press(|s: &mut Studio| s.show_play())
                    .build(k)
                    .key("activity-open-table"),
            );
    }

    if !s.listed.is_empty() {
        any = true;
        page = page.child(shell::kicker(k, "Shop"));
        for id in &s.listed {
            let label = listed_label(s, id);
            let unlist = id.clone();
            let title = label.clone();
            page = page.child(
                row()
                    .w_full()
                    .gap(10.0)
                    .items_center()
                    .child(shell::prose(k, &label).grow(1.0).min_w(0.0))
                    .child(
                        Button::new("Unlist")
                            .variant(ButtonVariant::Ghost)
                            .on_press(move |s: &mut Studio| s.toggle_list(&unlist, &title))
                            .build(k)
                            .key(format!("activity-unlist-{id}")),
                    ),
            );
        }
    }

    if !any {
        page = page
            .child(shell::prose(k, "No table. No shop listings."))
            .child(
                Button::new("Play")
                    .variant(ButtonVariant::Submit)
                    .on_press(|s: &mut Studio| s.show_play())
                    .build(k)
                    .key("activity-open-play"),
            )
            .child(
                Button::new("Shop")
                    .variant(ButtonVariant::Outline)
                    .on_press(|s: &mut Studio| s.show_exchange())
                    .build(k)
                    .key("activity-open-shop"),
            );
    }

    (col().w(0.0), shell::scrolling(page), col().w(0.0))
}

fn listed_label(s: &Studio, id: &str) -> String {
    if let Some(rest) = id.strip_prefix("scenario:") {
        return s
            .scenarios
            .iter()
            .find(|scene| scene.id == rest)
            .map(|scene| scene.title.clone())
            .unwrap_or_else(|| rest.to_string());
    }
    if let Some(rest) = id.strip_prefix("ruleset:") {
        return s
            .books
            .iter()
            .find(|book| book.id == rest)
            .map(|book| book.name.clone())
            .unwrap_or_else(|| rest.to_string());
    }
    id.to_string()
}

pub fn custom(s: &Studio, k: &rune_kit::Kit) -> (El, El, El) {
    let mut covers = Vec::new();
    for scene in s.scenarios.iter().filter(|scene| {
        s.scenario_archived(&scene.file) == s.archived_view && !scene.file.is_empty()
    }) {
        let id = scene.id.clone();
        let file = scene.file.clone();
        let on = s.scenario.as_deref() == Some(scene.id.as_str());
        let foot = if s.is_listed(&format!("scenario:{}", scene.id)) {
            format!("{} · In the shop", scene.ruleset)
        } else {
            scene.ruleset.clone()
        };
        let archived = s.archived_view;
        let restore_file = file.clone();
        let delete_file = file.clone();
        let pending = format!("scenario:{file}");
        let list_id = format!("scenario:{}", scene.id);
        let list_title = scene.title.clone();
        let listed = s.is_listed(&list_id);
        let owned = !scene.built_in;
        let art = crate::pictures::open_scenario_art(&scene.art);
        let mut card = col()
            .w(shell::COVER_CARD_W)
            .gap(8.0)
            .child(
                shell::cover_with_art(k, &scene.title, &foot, on, art.as_ref())
                    .on_press(move |s: &mut Studio| s.open_scenario_board(&id))
                    .key(format!("custom-{}", scene.id)),
            );
        if owned {
            card = card.child(
                row()
                    .gap(6.0)
                    .child(shell::icon_action(
                        k,
                        &crate::icons::CREST,
                        if listed {
                            "Listed in the shop"
                        } else {
                            "List in the shop"
                        },
                        format!("list-{}", scene.id),
                        move |s: &mut Studio| s.toggle_list(&list_id, &list_title),
                    ))
                    .child(shell::file_actions(
                        k,
                        s,
                        &scene.title,
                        archived,
                        format!("archive-scenario-{}", scene.id),
                        format!("delete-scenario-{}", scene.id),
                        &pending,
                        move |s| s.archive_scenario(&restore_file),
                        move |s| s.delete_scenario(&delete_file),
                    )),
            );
        } else {
            let copy_id = scene.id.clone();
            card = card.child(
                Button::new("Make a copy")
                    .variant(ButtonVariant::Outline)
                    .on_press(move |s: &mut Studio| s.duplicate_scenario(&copy_id))
                    .build(k)
                    .key(format!("custom-copy-{}", scene.id)),
            );
        }
        covers.push(card);
    }
    let empty = covers.is_empty();
    let list = if empty {
        shell::prose(
            k,
            if s.archived_view {
                "Nothing archived."
            } else {
                "No custom scenarios."
            },
        )
    } else {
        shell::cover_rows(s, covers)
    };
    (
        col().w(0.0),
        shell::scrolling(
            col()
                .w_full()
                .padding(24.0)
                .pb(40.0)
                .pl(shell::PAGE_INSET)
                .gap(12.0)
                .child(list)
                .child({
                    let status = shell::visible_status(s.surface, &s.status);
                    if status.is_empty() {
                        text(String::new()).key("custom-status")
                    } else {
                        text(status.to_string())
                            .font(k.ty.small)
                            .color(shell::status_color(status))
                            .wrap()
                            .w_full()
                            .min_w(0.0)
                            .key("custom-status")
                    }
                }),
        ),
        col().w(0.0),
    )
}

pub fn assets(s: &Studio, k: &rune_kit::Kit) -> (El, El, El) {
    let place = if s.assets_mine { "Your library" } else { "Shop" };
    let mine = s.assets_mine;
    let kinds: Vec<(&str, AssetKind)> = if mine {
        vec![
            ("SFX", AssetKind::Sfx),
            ("Music", AssetKind::Music),
            ("Amb", AssetKind::Amb),
            ("Art", AssetKind::Art),
            ("Portraits", AssetKind::Portraits),
            ("Locations", AssetKind::Locations),
            ("Icons", AssetKind::Icons),
            ("Docs", AssetKind::Docs),
        ]
    } else {
        vec![
            ("SFX", AssetKind::Sfx),
            ("Music", AssetKind::Music),
            ("Amb", AssetKind::Amb),
            ("Art", AssetKind::Art),
            ("Portraits", AssetKind::Portraits),
            ("Locations", AssetKind::Locations),
            ("Icons", AssetKind::Icons),
        ]
    };
    let selected = kinds
        .iter()
        .position(|(_, kind)| *kind == s.asset && !s.archived_view);
    let labels: Vec<&str> = kinds.iter().map(|(label, _)| *label).collect();
    let pick_kinds: Vec<AssetKind> = kinds.iter().map(|(_, kind)| *kind).collect();
    let mut filters = row()
        .w_full()
        .gap(8.0)
        .min_w(0.0)
        .child(
            SegmentedControl::new(&labels, selected)
                .label("Asset kind")
                .width(None)
                .on_pick(move |s: &mut Studio, i, _| {
                    let kind = pick_kinds.get(i).copied().unwrap_or(AssetKind::Sfx);
                    s.archived_view = false;
                    s.show_assets(mine, kind);
                })
                .build(k)
                .grow(1.0)
                .min_w(0.0)
                .key("asset-kind"),
        );
    if mine && !s.archived_view {
        filters = filters.child(
            Button::new("Add")
                .variant(ButtonVariant::Submit)
                .help("Add a file to this shelf")
                .on_press_tx(|s: &mut Studio, tx| s.pick_asset(tx))
                .build(k)
                .key("add-asset"),
        );
    }
    let mut page = col()
        .w_full()
        .padding(24.0)
        .pl(shell::PAGE_INSET)
        .gap(12.0)
        .child(shell::kicker(k, place))
        .child(filters);
    if mine {
        let filed = crate::assets::on_machine(&s.scenarios);
        let mut sounds = Vec::new();
        let mut pictures = Vec::new();
        for file in filed
            .iter()
            .filter(|file| crate::assets::shows(s.asset, file))
            .filter(|file| s.asset_archived(&file.file, &file.name) == s.archived_view)
        {
            let archived = s.archived_view;
            let scenario_file = file.file.clone();
            let asset_name = file.name.clone();
            let restore_file = scenario_file.clone();
            let restore_name = asset_name.clone();
            let delete_file = scenario_file.clone();
            let delete_name = asset_name.clone();
            let folder = if file.portrait {
                "portraits"
            } else if file.art {
                "art"
            } else if file.location {
                "locations"
            } else if file.icon {
                "icons"
            } else if file.doc {
                "docs"
            } else {
                "audio"
            };
            let pending = format!("asset:{}|{}", file.file, file.name);
            let actions = shell::file_actions(
                k,
                s,
                &file.name,
                archived,
                format!("archive-asset-{}-{}", file.file, file.name),
                format!("delete-asset-{}-{}", file.file, file.name),
                &pending,
                move |s| s.archive_asset(&restore_file, &restore_name),
                move |s| s.delete_asset(&delete_file, &delete_name, folder),
            );
            if file.portrait || file.art || file.location || file.icon {
                let path = if file.art || file.portrait || file.icon {
                    crate::audio::picture_path(&file.file, &file.name)
                } else {
                    crate::audio::beside_kind(&file.file, folder).map(|dir| dir.join(&file.name))
                };
                let pixels = path.as_ref().and_then(|path| crate::pictures::open(path));
                pictures.push(
                    col()
                        .w(shell::COVER_CARD_W)
                        .gap(8.0)
                        .child(
                            shell::picture(k, &file.name, &file.scenario, pixels.as_ref())
                                .key(format!("filed-{}-{}", file.file, file.name)),
                        )
                        .child(actions),
                );
            } else if file.doc {
                pictures.push(
                    col()
                        .w(shell::COVER_CARD_W)
                        .gap(8.0)
                        .padding(14.0)
                        .radius(2.0)
                        .fill(shell::color("#121A24"))
                        .border(1.0, shell::color("#243447"))
                        .key(format!("filed-{}-{}", file.file, file.name))
                        .child(shell::stack_title(k, &file.name))
                        .child(shell::kicker(k, &file.scenario))
                        .child(actions),
                );
            } else {
                sounds.push(audio_card(k, s, file).child(actions));
            }
        }
        if sounds.is_empty() && pictures.is_empty() {
            page = page.child(shell::prose(k, "Nothing here. Add one."));
        } else {
            if !sounds.is_empty() {
                page = page.child(shell::cover_rows(s, sounds));
            }
            if !pictures.is_empty() {
                page = page.child(shell::cover_rows(s, pictures));
            }
        }
        {
            let status = shell::visible_status(s.surface, &s.status);
            if !status.is_empty() {
                page = page.child(
                    text(status.to_string())
                        .font(k.ty.small)
                        .color(shell::status_color(status))
                        .wrap()
                        .w_full()
                        .min_w(0.0)
                        .key("assets-status"),
                );
            }
        }
    } else {
        // Shop → Assets lands on Exchange; keep a way back if this surface is opened.
        page = page
            .child(shell::prose(
                k,
                "Browse shop assets from Shop → Assets. Clicks open the storefront panel.",
            ))
            .child(
                Button::new("Open Shop Assets")
                    .variant(ButtonVariant::Submit)
                    .on_press(|s: &mut Studio| {
                        s.show_shop(crate::model::ShopSection::Assets);
                    })
                    .build(k)
                    .key("assets-open-shop"),
            );
    }
    (
        col().w(0.0),
        shell::scrolling(page),
        col().w(0.0),
    )
}

/// Waveform / play / loop card used by the Asset Library and Shop Audio Packs.
pub(crate) fn audio_card(k: &rune_kit::Kit, s: &Studio, file: &crate::assets::Filed) -> El {
    let scenario_file = file.file.clone();
    let name = file.name.clone();
    let playing = s.playing_clip(&file.file, &file.name);
    let head = if playing { s.playhead() } else { 0.0 };
    let (at, duration) = if playing {
        s.clip_clock()
    } else {
        (0.0, 0.0)
    };
    let folder = crate::audio::folder(&file.file);
    let path = folder.as_ref().map(|dir| dir.join(&file.name));
    let wave_name = if file.playlist {
        if playing {
            let take = s.playing_take();
            if take.is_empty() {
                file.takes.first().cloned().unwrap_or_default()
            } else {
                take.to_string()
            }
        } else {
            file.takes.first().cloned().unwrap_or_default()
        }
    } else {
        file.name.clone()
    };
    let wave_path = folder.as_ref().map(|dir| dir.join(&wave_name));
    let span = path
        .as_ref()
        .map(|path| crate::audio::shown_asset(path))
        .unwrap_or_else(crate::audio::LoopSpan::full);
    let peaks = wave_path
        .as_ref()
        .map(|path| crate::wave::peaks(path))
        .unwrap_or_else(|| vec![0.12; crate::wave::BARS]);
    let title = if file.playlist {
        file.name.trim_end_matches(".playlist.json").to_string()
    } else {
        file.name.clone()
    };
    let wave_peaks = peaks.clone();
    let scrub_file = scenario_file.clone();
    let scrub_name = name.clone();
    let play_file = scenario_file.clone();
    let play_name = name.clone();
    let loop_path = path.clone();
    let fade_path = path.clone();
    let loop_start = span.start;
    let loop_end = span.end;
    let crossfade = span.crossfade;
    let label = if playing { "Stop" } else { "Play" };
    let gain = span.gain;
    let fade_in = span.fade_in;
    let fade_out = span.fade_out;
    let looping = span.looping;
    let gain_path = path.clone();
    let fade_in_path = path.clone();
    let fade_out_path = path.clone();
    let filter_path = path.clone();
    let cutoff_path = path.clone();
    let resonance_path = path.clone();
    let filter = span.filter;
    let cutoff = span.cutoff;
    let resonance = span.resonance;
    let loop_flag = path.clone();
    let pitch_min = span.pitch_min;
    let pitch_max = span.pitch_max;
    let volume_min = span.volume_min;
    let volume_max = span.volume_max;
    let pitch_path = path.clone();
    let volume_path = path.clone();
    let takes_file = scenario_file.clone();
    let takes_card = name.clone();
    let one_shot = file.sfx || file.playlist || !looping;
    let editing = s.audio_edit == format!("{}-{}", file.file, file.name);
    let edit_marks = editing;
    let edit_file = scenario_file.clone();
    let edit_name = name.clone();
    let mut card = col()
        .w(420.0)
        .min_w(0.0)
        .padding(14.0)
        .gap(8.0)
        .radius(2.0)
        .fill(shell::color("#121A24"))
        .border(1.0, shell::color("#243447"))
        .key(format!("filed-{}-{}", file.file, file.name))
        .child(
            row()
                .w_full()
                .min_w(0.0)
                .gap(10.0)
                .items_center()
                .child(
                    Button::new(label)
                        .variant(if playing {
                            ButtonVariant::Submit
                        } else {
                            ButtonVariant::Outline
                        })
                        .on_press(move |s: &mut Studio| s.play_clip(&play_file, &play_name))
                        .build(k)
                        .key(format!("play-asset-{}-{}", file.file, file.name)),
                )
                .child(
                    col()
                        .grow(1.0)
                        .min_w(0.0)
                        .gap(2.0)
                        .child(
                            text(title)
                                .font(k.ty.body_medium)
                                .color(shell::cream())
                                .wrap()
                                .w_full()
                                .min_w(0.0),
                        )
                        .child(shell::kicker(k, &file.scenario)),
                )
                .child(
                    Button::new(if editing { "Done" } else { "Edit" })
                        .variant(if editing {
                            ButtonVariant::Submit
                        } else {
                            ButtonVariant::Outline
                        })
                        .on_press(move |s: &mut Studio| s.toggle_audio_edit(&edit_file, &edit_name))
                        .build(k)
                        .key(format!("edit-asset-{}-{}", file.file, file.name)),
                )
                .child(
                    text(clock(at, duration))
                        .font(k.ty.small)
                        .color(shell::color("#C4B7A4")),
                ),
        )
        .child(
            rune::el()
                .w_full()
                .h(64.0)
                .shape_with(move |size, _| {
                    crate::wave::shape(&wave_peaks, size, head, loop_start, loop_end)
                })
                .on_drag(move |s: &mut Studio, drag: &mut rune::Drag, tx: &mut rune::Tx| {
                    let fraction = if drag.w > 1.0 {
                        (drag.x / drag.w).clamp(0.0, 1.0)
                    } else {
                        0.0
                    };
                    if edit_marks {
                        if let Some(path) = loop_path.clone() {
                        if drag.phase == Phase::Down {
                            let current = crate::audio::shown_asset(&path);
                            let start_x = crate::wave::mark_x(current.start, drag.w);
                            let end_x = crate::wave::mark_x(current.end, drag.w);
                            let start_d = (drag.start_x - start_x).abs();
                            let end_d = (drag.start_x - end_x).abs();
                            let hit = 10.0;
                            drag.data = if start_d <= hit && start_d <= end_d {
                                1.0
                            } else if end_d <= hit {
                                2.0
                            } else {
                                0.0
                            };
                        }
                        if drag.data == 1.0 || drag.data == 2.0 {
                            tx.instant();
                            let current = crate::audio::shown_asset(&path);
                            let next = if drag.data == 1.0 {
                                current.with_start(fraction)
                            } else {
                                current.with_end(fraction)
                            };
                            if drag.phase == Phase::Up {
                                if drag.cancelled() {
                                    crate::audio::clear_stage(&path);
                                } else if let Err(err) = crate::audio::commit_asset(&path, next) {
                                    s.status = err;
                                }
                            } else {
                                crate::audio::stage(&path, next);
                            }
                            return;
                        }
                        }
                    }
                    s.scrub_clip(
                        &scrub_file,
                        &scrub_name,
                        fraction,
                        drag.phase == Phase::Up,
                    );
                })
                .key(format!("wave-{}-{}", file.file, file.name)),
        );
    if file.playlist && !editing {
        let count = file.takes.len();
        let label = if count == 1 {
            "1 take".to_string()
        } else {
            format!("{count} takes")
        };
        card = card.child(shell::kicker(k, &label));
    }
    if editing {
        card = card.child(
            row()
                .w_full()
                .gap(10.0)
                .items_center()
                .child(
                    text("Crossfade")
                        .font(k.ty.small)
                        .color(shell::color("#C4B7A4")),
                )
                .child(
                    Slider::new(
                        format!("crossfade-{}-{}", file.file, file.name),
                        crossfade,
                    )
                    .label("Crossfade")
                    .hide_label()
                    .range(0.0..=8.0)
                    .step(0.1)
                    .width(200.0)
                    .control_size(ControlSize::Small)
                    .value_text(format!("{crossfade:.1} s"))
                    .on_change(move |s: &mut Studio, value, done| {
                        let Some(path) = fade_path.clone() else {
                            return;
                        };
                        let next = crate::audio::shown_asset(&path).with_crossfade(value);
                        if done {
                            if let Err(err) = crate::audio::commit_asset(&path, next) {
                                s.status = err;
                            }
                        } else {
                            crate::audio::stage(&path, next);
                        }
                    })
                    .build(k),
                )
                .child(
                    text(format!("{crossfade:.1} s"))
                        .font(k.ty.small)
                        .color(shell::cream()),
                ),
        )
        .child(
            row()
                .w_full()
                .gap(10.0)
                .items_center()
                .child(
                    Button::new(if looping { "Looping" } else { "Once" })
                        .variant(if looping {
                            ButtonVariant::Submit
                        } else {
                            ButtonVariant::Outline
                        })
                        .on_press(move |s: &mut Studio| {
                            let Some(path) = loop_flag.clone() else {
                                return;
                            };
                            let next = crate::audio::shown_asset(&path).with_looping(!looping);
                            if let Err(err) = crate::audio::commit_asset(&path, next) {
                                s.status = err;
                            }
                        })
                        .build(k)
                        .key(format!("loop-asset-{}-{}", file.file, file.name)),
                )
                .child(span_slider(
                    k,
                    "Gain",
                    format!("gain-{}-{}", file.file, file.name),
                    gain,
                    gain_path,
                    0.0,
                    crate::audio::GAIN_MAX,
                    0.05,
                    two_places,
                    crate::audio::LoopSpan::with_gain,
                )),
        )
        .child(span_slider(
            k,
            "Fade in",
            format!("fade-in-{}-{}", file.file, file.name),
            fade_in,
            fade_in_path,
            0.0,
            8.0,
            0.1,
            seconds,
            crate::audio::LoopSpan::with_fade_in,
        ))
        .child(span_slider(
            k,
            "Fade out",
            format!("fade-out-{}-{}", file.file, file.name),
            fade_out,
            fade_out_path,
            0.0,
            8.0,
            0.1,
            seconds,
            crate::audio::LoopSpan::with_fade_out,
        ))
        .child(filter_controls(
            k,
            file,
            filter,
            cutoff,
            resonance,
            filter_path,
            cutoff_path,
            resonance_path,
        ));
    if file.playlist {
        let listed = if file.takes.is_empty() {
            "No takes yet".to_string()
        } else {
            format!("{} takes · {}", file.takes.len(), file.takes.join(", "))
        };
        card = card.child(
            text(listed)
                .font(k.ty.small)
                .color(shell::color("#C4B7A4"))
                .wrap()
                .w_full()
                .min_w(0.0),
        );
    }
    if one_shot {
        card = card
            .child(
                Button::new("Add takes")
                    .variant(ButtonVariant::Outline)
                    .on_press_tx(move |s: &mut Studio, tx| {
                        s.pick_takes(&takes_file, &takes_card, tx);
                    })
                    .build(k)
                    .key(format!("takes-{}-{}", file.file, file.name)),
            )
            .child(span_slider(
                k,
                "Pitch from",
                format!("pitch-min-{}-{}", file.file, file.name),
                pitch_min,
                pitch_path.clone(),
                -12.0,
                12.0,
                0.5,
                signed_semitone,
                crate::audio::LoopSpan::with_pitch_min,
            ))
            .child(span_slider(
                k,
                "Pitch to",
                format!("pitch-max-{}-{}", file.file, file.name),
                pitch_max,
                pitch_path,
                -12.0,
                12.0,
                0.5,
                signed_semitone,
                crate::audio::LoopSpan::with_pitch_max,
            ))
            .child(span_slider(
                k,
                "Volume from",
                format!("volume-min-{}-{}", file.file, file.name),
                volume_min,
                volume_path.clone(),
                0.0,
                1.0,
                0.05,
                percent,
                crate::audio::LoopSpan::with_volume_min,
            ))
            .child(span_slider(
                k,
                "Volume to",
                format!("volume-max-{}-{}", file.file, file.name),
                volume_max,
                volume_path,
                0.0,
                1.0,
                0.05,
                percent,
                crate::audio::LoopSpan::with_volume_max,
            ));
    }
    }
    card
}

fn two_places(value: f32) -> String {
    format!("{value:.2}")
}

fn seconds(value: f32) -> String {
    format!("{value:.1} s")
}

fn signed_semitone(value: f32) -> String {
    format!("{value:+.1} st")
}

fn percent(value: f32) -> String {
    format!("{}%", (value * 100.0).round())
}

fn filter_controls(
    k: &rune_kit::Kit,
    file: &crate::assets::Filed,
    filter: crate::audio::ToneFilter,
    cutoff: f32,
    resonance: f32,
    filter_path: Option<std::path::PathBuf>,
    cutoff_path: Option<std::path::PathBuf>,
    resonance_path: Option<std::path::PathBuf>,
) -> El {
    let choices = [
        (crate::audio::ToneFilter::Off, "Off", "off"),
        (crate::audio::ToneFilter::Low, "Low pass", "low"),
        (crate::audio::ToneFilter::High, "High pass", "high"),
        (crate::audio::ToneFilter::Band, "Band", "band"),
    ];
    let mut choices_row = row().gap(8.0).items_center().child(
        text("Filter")
            .font(k.ty.small)
            .color(shell::color("#C4B7A4")),
    );
    for (tone, label, slug) in choices {
        let path = filter_path.clone();
        let selected = filter == tone;
        choices_row = choices_row.child(
            Button::new(label)
                .variant(if selected {
                    ButtonVariant::Submit
                } else {
                    ButtonVariant::Outline
                })
                .on_press(move |s: &mut Studio| {
                    let Some(path) = path.clone() else {
                        return;
                    };
                    let next = crate::audio::shown_asset(&path).with_filter(tone);
                    if let Err(err) = crate::audio::commit_asset(&path, next) {
                        s.status = err;
                    }
                })
                .build(k)
                .key(format!("filter-{slug}-{}-{}", file.file, file.name)),
        );
    }
    let mut block = col().gap(8.0).w_full().child(choices_row);
    if filter != crate::audio::ToneFilter::Off {
        block = block
            .child(span_slider(
                k,
                "Cutoff",
                format!("cutoff-{}-{}", file.file, file.name),
                crate::audio::cutoff_unit(cutoff),
                cutoff_path,
                0.0,
                1.0,
                0.01,
                hertz,
                with_cutoff_unit,
            ))
            .child(span_slider(
                k,
                "Resonance",
                format!("resonance-{}-{}", file.file, file.name),
                resonance,
                resonance_path,
                0.2,
                8.0,
                0.1,
                one_place,
                crate::audio::LoopSpan::with_resonance,
            ));
    }
    block
}

fn with_cutoff_unit(span: crate::audio::LoopSpan, unit: f32) -> crate::audio::LoopSpan {
    span.with_cutoff(crate::audio::cutoff_hz(unit))
}

fn hertz(unit: f32) -> String {
    let hz = crate::audio::cutoff_hz(unit);
    if hz >= 1000.0 {
        format!("{:.1} kHz", hz / 1000.0)
    } else {
        format!("{hz:.0} Hz")
    }
}

fn one_place(value: f32) -> String {
    format!("{value:.1}")
}

fn span_slider(
    k: &rune_kit::Kit,
    label: &str,
    key: String,
    value: f32,
    path: Option<std::path::PathBuf>,
    min: f32,
    max: f32,
    step: f32,
    paint: fn(f32) -> String,
    apply: fn(crate::audio::LoopSpan, f32) -> crate::audio::LoopSpan,
) -> El {
    let shown = paint(value);
    row()
        .gap(10.0)
        .items_center()
        .child(
            text(label)
                .font(k.ty.small)
                .color(shell::color("#C4B7A4")),
        )
        .child(
            Slider::new(key, value)
                .label(label)
                .hide_label()
                .range(min..=max)
                .step(step)
                .width(160.0)
                .control_size(ControlSize::Small)
                .value_text(shown.clone())
                .on_change(move |s: &mut Studio, value, done| {
                    let Some(path) = path.clone() else {
                        return;
                    };
                    let next = apply(crate::audio::shown_asset(&path), value);
                    if done {
                        if let Err(err) = crate::audio::commit_asset(&path, next) {
                            s.status = err;
                        }
                    } else {
                        crate::audio::stage(&path, next);
                    }
                })
                .build(k),
        )
        .child(text(shown).font(k.ty.small).color(shell::cream()))
}

fn clock(at: f64, duration: f64) -> String {
    if duration <= 0.0 {
        return stamp(at);
    }
    format!("{} / {}", stamp(at), stamp(duration))
}

fn stamp(seconds: f64) -> String {
    let whole = seconds.max(0.0).round() as u64;
    format!("{}:{:02}", whole / 60, whole % 60)
}
