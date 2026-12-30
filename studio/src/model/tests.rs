use super::*;
use std::collections::BTreeMap;

#[test]
fn blocked_by_picks_a_scenario_item_and_keeps_a_missing_one_visible() {
    let _older = crate::hold::older_games();
    let mut studio = Studio::sample();
    studio.scenario = Some("minster-requiem".into());
    studio.select_feature("the-dock", "barrel");
    assert_eq!(
        studio.drafts.get("blocked_by").map(|e| e.text.as_str()),
        Some("lantern")
    );
    let choices = studio.item_id_choices("lantern");
    assert_eq!(choices[0], ("".to_string(), "None".to_string()));
    assert!(
        choices
            .iter()
            .any(|(id, label)| id == "lantern" && label.contains("Dock Lantern"))
    );
    assert!(!choices.iter().any(|(_, label)| label.contains("missing")));

    studio.set_draft("blocked_by", "crowbar");
    studio.commit_selection();
    let barrel = |s: &Studio| {
        s.open_scenario()
            .unwrap()
            .places
            .iter()
            .find(|p| p.id == "the-dock")
            .unwrap()
            .features
            .iter()
            .find(|f| f.id == "barrel")
            .unwrap()
            .blocked_by
            .clone()
    };
    assert_eq!(barrel(&studio), "crowbar");

    let ghost = studio.item_id_choices("ghost-lamp");
    assert!(
        ghost
            .iter()
            .any(|(id, label)| id == "ghost-lamp" && label == "ghost-lamp (missing item)")
    );
    studio.set_draft("blocked_by", "");
    studio.commit_selection();
    assert_eq!(barrel(&studio), "");
}

#[test]
fn a_light_source_item_gets_a_starts_lit_toggle_that_saves_lit_false() {
    let _older = crate::hold::older_games();
    let mut studio = Studio::sample();
    studio.scenario = Some("minster-requiem".into());
    studio.select_item("lantern");
    assert_eq!(
        studio.drafts.get("light").map(|e| e.text.as_str()),
        Some("2")
    );
    assert_eq!(
        studio.drafts.get("lit").map(|e| e.text.as_str()),
        Some("true")
    );
    assert_eq!(studio.selected_item_light(), 2);
    let lantern = |s: &Studio| {
        s.open_scenario()
            .unwrap()
            .items
            .iter()
            .find(|i| i.id == "lantern")
            .unwrap()
            .clone()
    };
    studio.set_draft("lit", "false");
    studio.commit_selection();
    assert_eq!(lantern(&studio).lit, Some(false));
    assert_eq!(
        serde_json::to_value(lantern(&studio)).unwrap()["lit"],
        serde_json::json!(false)
    );
    studio.set_draft("lit", "true");
    studio.commit_selection();
    assert_eq!(lantern(&studio).lit, None);
    let row = serde_json::to_value(lantern(&studio)).unwrap();
    assert!(row.get("lit").is_none());
    assert_eq!(row["light"], serde_json::json!(2));

    studio.select_item("crowbar");
    assert_eq!(studio.selected_item_light(), 0);
}

#[test]
fn the_matchbook_kindles_and_the_toggle_saves_it() {
    let _older = crate::hold::older_games();
    let mut studio = Studio::sample();
    studio.scenario = Some("minster-requiem".into());
    studio.select_item("inn-matchbook");
    assert_eq!(
        studio.drafts.get("kindles").map(|e| e.text.as_str()),
        Some("true")
    );
    let matchbook = |s: &Studio| {
        s.open_scenario()
            .unwrap()
            .items
            .iter()
            .find(|i| i.id == "inn-matchbook")
            .unwrap()
            .clone()
    };
    studio.set_draft("kindles", "false");
    studio.commit_selection();
    assert!(!matchbook(&studio).kindles);
    assert!(
        serde_json::to_value(matchbook(&studio))
            .unwrap()
            .get("kindles")
            .is_none()
    );
    studio.set_draft("kindles", "true");
    studio.commit_selection();
    assert_eq!(
        serde_json::to_value(matchbook(&studio)).unwrap()["kindles"],
        serde_json::json!(true)
    );
}

#[test]
fn credit_from_fork_keeps_designer_and_seeds_account() {
    let source = Credits::dicebound();
    let forked = Credits::from_fork(&source, "Ada");
    assert_eq!(forked.designer, source.designer);
    assert_eq!(forked.publisher, source.publisher);
    assert_eq!(forked.author, "Ada");
    assert_eq!(forked.developer, "Ada");
    let owned = Credits::owned_by("Ada");
    assert!(owned.designer.is_empty());
    assert_eq!(owned.author, "Ada");
    assert_eq!(owned.developer, "Ada");
}

#[test]
fn stats_section_index_and_replay_flag_gate() {
    assert_eq!(Section::from_index(6), Section::Stats);
    assert_eq!(Section::Stats.index(), 6);
    let mut studio = Studio::sample();
    studio.stats_n_det = 2;
    studio.stats_n_live = 2;
    studio.stats_use_llm = false;
    studio.select_stats_overview();
    assert_eq!(studio.section, Section::Stats);
    assert!(matches!(studio.selection, Selection::StatsOverview));
}

#[test]
fn stats_focus_and_board_inspector_chrome() {
    let mut studio = Studio::sample();
    studio.surface = Surface::Board;
    studio.inspector.set_open(true);
    studio.select_stats_overview();
    assert!(!studio.shows_board_inspector());
    assert!(!studio.inspector.is_open());
    studio.focus_stats_campaign("camp-1");
    assert_eq!(studio.stats_focus_campaign.as_deref(), Some("camp-1"));
    assert!(matches!(studio.selection, Selection::StatsOverview));
    studio.focus_stats_campaign("camp-1");
    assert!(studio.stats_focus_campaign.is_none());
    studio.select_playthrough("camp-2");
    assert!(matches!(
        studio.selection,
        Selection::Playthrough(ref id) if id == "camp-2"
    ));
    assert!(!studio.shows_board_inspector());
    studio.set_section(Section::Locations.index());
    assert!(studio.shows_board_inspector());
    assert!(studio.inspector.is_open());
}

#[test]
fn duplicate_ruleset_unlocks_and_retains_designer() {
    let mut studio = Studio::sample();
    studio.account.name = "Ada".into();
    let source = studio
        .books
        .iter()
        .find(|book| book.built_in)
        .cloned()
        .expect("built-in book");
    let source_id = source.id.clone();
    let designer = source.credit.designer.clone();
    studio.duplicate_ruleset(&source_id);
    let copy = studio.open_book_doc().expect("copy open");
    assert!(!copy.built_in);
    assert!(studio.book_editable());
    assert_eq!(copy.credit.designer, designer);
    assert_eq!(copy.credit.author, "Ada");
    assert_ne!(copy.id, source_id);
    assert!(copy.name.contains("copy"));
}

#[test]
fn duplicate_scenario_unlocks_and_retains_designer() {
    let mut studio = Studio::sample();
    studio.account.name = "Ada".into();
    let Some(source_id) = studio.scenarios.first().map(|scene| scene.id.clone()) else {
        return;
    };
    studio.scenarios[0].built_in = true;
    studio.scenarios[0].credit.designer = "Original Designer".into();
    studio.duplicate_scenario(&source_id);
    let copy = studio.open_scenario().expect("copy open");
    assert!(!copy.built_in);
    assert!(studio.scenario_editable());
    assert_eq!(copy.credit.designer, "Original Designer");
    assert_eq!(copy.credit.author, "Ada");
    assert_ne!(copy.id, source_id);
}

#[test]
fn engine_draft_validates_and_previews_without_changing_the_book() {
    let mut studio = Studio::sample();
    studio.draft_name = TextEdit::new("Studio Engine Preview Fixture");
    studio.write_ruleset();
    studio.show_engine();
    assert!(studio.can_start_engine());
    studio.start_engine();
    assert!(studio.engine_draft().unwrap().dirty());
    studio.engine_edit().select("strike");
    studio.engine_edit().face.set_value(Some(10.0));
    studio.preview_engine();
    let preview = studio.engine_draft().unwrap().preview.as_ref().unwrap();
    assert_eq!(preview.roll, Some(10));
    assert_eq!(preview.hit, Some(true));
    assert_eq!(preview.before["player"]["effort"], 2);
    assert_eq!(preview.balances["player"]["effort"], 1);
    assert_eq!(preview.balances["sample_target"]["guard"], 3);
    assert!(studio.open_book_doc().unwrap().kernels.is_none());

    studio.engine_edit().resources[0]
        .maximum
        .set_value(Some(1.0));
    studio.check();
    assert!(
        studio
            .engine_draft()
            .unwrap()
            .note
            .contains("resources[0].initial")
    );
    studio.preview_engine();
    assert!(studio.engine_draft().unwrap().preview.is_none());

    studio.show_screens();
    assert!(studio.screens && !studio.engine);
    studio.show_engine();
    assert!(studio.engine && !studio.screens);
    assert!(studio.engine_draft().unwrap().dirty());
    studio.discard_engine();
    assert!(studio.engine_draft().is_none());
}

#[test]
fn a_die_kind_pattern_is_chosen_from_the_known_engravings() {
    let mut studio = Studio::sample();
    let mut book = card_struggle();
    book.mechanics.insert(
        "die_kinds".into(),
        serde_json::json!({"pool": {"sides": 4, "fill": "#E8DCC8", "pattern": "solid"}}),
    );
    studio.books.push(book);
    studio.open_rules_book("card-struggle");
    let pattern = |s: &Studio| {
        s.books
            .iter()
            .find(|b| b.id == "card-struggle")
            .and_then(|b| b.mechanics.get("die_kinds"))
            .and_then(|k| k.pointer("/pool/pattern"))
            .and_then(|v| v.as_str())
            .map(str::to_owned)
    };
    assert_eq!(pattern(&studio).as_deref(), Some("solid"));
    studio.set_die_kind_pattern("pool", crate::dice::Pattern::Obsidian);
    assert_eq!(pattern(&studio).as_deref(), Some("obsidian"));
    // A typed word that isn't an engraving is refused rather than stored.
    studio.rules_value_drafts.insert(
        (false, "die_kinds.pool.pattern".into()),
        TextEdit::new("sparkles"),
    );
    studio.write_die_kind_field("pool", "pattern");
    assert_eq!(pattern(&studio).as_deref(), Some("obsidian"));
}

#[test]
fn engine_discard_restores_saved_order_and_blocks_referenced_resource_removal() {
    let mut studio = Studio::sample();
    let spec = studio.engine_template_named(KernelSpec::HOST).unwrap();
    let mut book = card_struggle();
    book.kernels = Some(serde_json::to_value(&spec).unwrap());
    studio.books.push(book);
    studio.open_rules_book("card-struggle");
    studio.show_engine();
    let draft = studio.engine_edit();
    assert!(!draft.dirty());
    draft.remove_resource(0);
    assert_eq!(draft.resources.len(), 2);
    assert!(draft.note.contains("uses effort"));
    draft.add_resource();
    draft.resources.swap(0, 2);
    draft.add_action();
    draft.remove_action(1);
    let EngineSpec::Pool(edited) = crate::catalog::check_kernel(&draft.spec().unwrap()).unwrap()
    else {
        panic!("expected pool draft")
    };
    assert_eq!(edited.resources[0].id, "resource_1");
    assert_eq!(edited.actions[1].id, "action_1");
    studio.discard_engine();
    let draft = studio.engine_draft().unwrap();
    assert_eq!(draft.spec().unwrap(), spec);
    assert!(!draft.dirty());
}

#[test]
fn quorum_draft_round_trips_order_cost_discounts_and_predicates() {
    let mut studio = Studio::sample();
    let template = studio.kernel_catalog.templates[EngineSpec::QUORUM].clone();
    assert!(
        template["protocol"]["moves"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["op"].is_string())
    );
    studio.open_rules_book("quorum");
    studio.show_engine();
    assert!(studio.engine_draft().is_none());
    assert!(!studio.can_start_engine_named(EngineSpec::QUORUM));

    let mut book = card_struggle();
    book.kernels = Some(template.clone());
    studio.books.push(book);
    studio.open_rules_book("card-struggle");
    studio.show_engine();
    let draft = studio.engine_edit();
    assert!(!draft.dirty());
    assert_eq!(
        serde_json::to_value(draft.spec().unwrap()).unwrap(),
        template
    );

    let quorum = draft.quorum.as_mut().unwrap();
    let propose = quorum
        .moves
        .iter()
        .position(|row| row.id == "propose")
        .unwrap();
    quorum.moves.rotate_left(propose);
    quorum.moves[0].attention.set_value(Some(3.0));
    quorum.moves[0]
        .discounts
        .as_mut()
        .unwrap()
        .insert("scout".into(), number_edit(2));
    quorum.min_seals = Some(number_edit(1));
    quorum.max_open_challenges = Some(number_edit(0));
    quorum.ticks_lte = number_edit(2);
    quorum.drift_gte = number_edit(2);
    draft.changed();
    assert!(draft.dirty());
    let spec = draft.spec().unwrap();
    assert_eq!(crate::catalog::check_kernel(&spec).unwrap(), spec);
    let edited = serde_json::to_value(spec).unwrap();
    assert_eq!(
        edited["protocol"]["moves"][0],
        serde_json::json!({
            "id": "propose", "cost": {"Attention": 3}, "discounts": {"composer": 1, "scout": 2},
            "op": "insert_warrant",
        })
    );
    assert_eq!(
        edited["protocol"]["win"],
        serde_json::json!({"min_seals": 1, "max_open_challenges": 0})
    );
    assert_eq!(
        edited["protocol"]["lose"],
        serde_json::json!({"ticks_lte": 2, "drift_gte": 2})
    );

    draft.select("propose");
    draft.quorum.as_mut().unwrap().sample_role = "scout".into();
    studio.preview_engine();
    let draft = studio.engine_edit();
    let preview = draft
        .quorum
        .as_ref()
        .unwrap()
        .preview
        .as_ref()
        .unwrap_or_else(|| panic!("{}", draft.note));
    assert_eq!(preview.before.attention - preview.after.attention, 1);
    assert_eq!(preview.before.ticks - preview.after.ticks, 1);
    assert!(preview.blocked.is_none());
    assert_eq!(
        studio.open_book_doc().unwrap().kernels.as_ref(),
        Some(&template)
    );

    studio.engine_edit().select("seal");
    studio.preview_engine();
    let draft = studio.engine_edit();
    let preview = draft.quorum.as_ref().unwrap().preview.as_ref().unwrap();
    assert_eq!(preview.after.status, "won");
    assert_eq!(preview.after.seals, 1);

    let draft = studio.engine_edit();
    draft.quorum.as_mut().unwrap().moves[0]
        .attention
        .set_value(Some(1.0));
    studio.check();
    assert!(
        studio
            .engine_draft()
            .unwrap()
            .note
            .contains("discounts.scout")
    );
    studio.discard_engine();
    let draft = studio.engine_draft().unwrap();
    assert_eq!(
        serde_json::to_value(draft.spec().unwrap()).unwrap(),
        template
    );
    assert!(!draft.dirty());

    let mut unsupported = template;
    unsupported["protocol"]["win"]["future"] = true.into();
    assert!(serde_json::from_value::<EngineSpec>(unsupported).is_err());
}

#[test]
fn quorum_draft_keeps_a_renamed_move_and_its_operation() {
    let mut studio = Studio::sample();
    let mut renamed = studio.kernel_catalog.templates[EngineSpec::QUORUM].clone();
    for row in renamed["protocol"]["moves"].as_array_mut().unwrap() {
        if row["id"] == "propose" {
            row["id"] = "lodge".into();
        }
    }
    let spec: EngineSpec = serde_json::from_value(renamed.clone()).unwrap();
    assert!(spec.supported(&studio.kernel_catalog));
    let mut book = card_struggle();
    book.kernels = Some(renamed);
    studio.books.push(book);
    studio.open_rules_book("card-struggle");
    studio.show_engine();
    let kept = serde_json::to_value(studio.engine_draft().unwrap().spec().unwrap()).unwrap();
    assert_eq!(kept["protocol"]["moves"][3]["id"], "lodge");
    assert_eq!(kept["protocol"]["moves"][3]["op"], "insert_warrant");
}

#[test]
fn quorum_draft_renames_a_move_and_keeps_its_operation() {
    let mut studio = Studio::sample();
    let template = studio.kernel_catalog.templates[EngineSpec::QUORUM].clone();
    let mut book = card_struggle();
    book.kernels = Some(template);
    studio.books.push(book);
    studio.open_rules_book("card-struggle");
    studio.show_engine();
    studio.engine_edit().select("propose");
    studio
        .engine_edit()
        .quorum
        .as_mut()
        .unwrap()
        .moves
        .iter_mut()
        .find(|row| row.id == "propose")
        .unwrap()
        .id_edit = rune::TextEdit::new("lodge");
    let draft = studio.engine_edit();
    let mut action = draft.action.clone();
    let index = draft
        .quorum
        .as_ref()
        .unwrap()
        .moves
        .iter()
        .position(|row| row.id == "propose")
        .unwrap();
    draft
        .quorum
        .as_mut()
        .unwrap()
        .rename_move(index, &mut action)
        .unwrap();
    draft.action = action;
    let kept = serde_json::to_value(draft.spec().unwrap()).unwrap();
    let lodge = kept["protocol"]["moves"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["id"] == "lodge")
        .unwrap();
    assert_eq!(lodge["op"], "insert_warrant");
    assert!(
        kept["protocol"]["moves"]
            .as_array()
            .unwrap()
            .iter()
            .all(|row| row["op"].is_string())
    );
    studio.engine_edit().select("lodge");
    studio.preview_engine();
    let draft = studio.engine_edit();
    let preview = draft
        .quorum
        .as_ref()
        .unwrap()
        .preview
        .as_ref()
        .unwrap_or_else(|| panic!("{}", draft.note));
    assert!(preview.blocked.is_none());

    let draft = studio.engine_edit();
    draft
        .quorum
        .as_mut()
        .unwrap()
        .moves
        .iter_mut()
        .find(|row| row.id == "lodge")
        .unwrap()
        .id_edit = rune::TextEdit::new("Lodge Move");
    let mut action = draft.action.clone();
    let index = draft
        .quorum
        .as_ref()
        .unwrap()
        .moves
        .iter()
        .position(|row| row.id == "lodge")
        .unwrap();
    let refused = draft
        .quorum
        .as_mut()
        .unwrap()
        .rename_move(index, &mut action)
        .unwrap_err();
    assert!(refused.contains("short lowercase key"));
    assert_eq!(
        draft
            .quorum
            .as_ref()
            .unwrap()
            .moves
            .iter()
            .find(|row| row.id == "lodge")
            .unwrap()
            .id,
        "lodge"
    );
    assert!(draft.spec().unwrap_err().contains("Lodge Move"));
}

#[test]
fn card_starter_round_trips_and_previews_new_outcomes() {
    let mut studio = Studio::sample();
    let template = studio.kernel_catalog.templates[KernelSpec::CARD_TEMPLATE].clone();
    let mut book = card_struggle();
    book.kernels = Some(template.clone());
    studio.books.push(book);
    studio.open_rules_book("card-struggle");
    studio.show_engine();
    let draft = studio.engine_edit();
    assert!(!draft.dirty());
    assert_eq!(
        serde_json::to_value(draft.spec().unwrap()).unwrap(),
        template
    );

    draft.remove_track(1);
    assert!(draft.note.contains("survey uses alarm"));
    draft.select("survey");
    draft.face.set_value(Some(2.0));
    studio.preview_engine();
    let draft = studio.engine_edit();
    let preview = draft.preview.as_ref().unwrap();
    assert_eq!(preview.roll, Some(2));
    assert_eq!(preview.hit, None);
    assert_eq!(preview.outcome.as_ref().unwrap().label, "Setback");
    assert_eq!(preview.before_tracks["player"]["alarm"], 0);
    assert_eq!(preview.tracks["player"]["alarm"], 2);

    draft.select("interpret");
    studio.preview_engine();
    let draft = studio.engine_edit();
    let preview = draft.preview.as_ref().unwrap();
    assert_eq!(preview.roll, None);
    assert_eq!(preview.outcome.as_ref().unwrap().label, "Win");
    assert_eq!(preview.struggle.as_ref().unwrap().strength, 2);
    assert_eq!(preview.before_hands["player"], ["lantern_notes"]);
    assert!(preview.hands["player"].is_empty());
    assert_eq!(preview.hands["sample_target"], ["tangled_mark"]);

    draft.struggle.as_mut().unwrap().opposition_hand = Some(vec![]);
    let empty = serde_json::to_value(draft.spec().unwrap()).unwrap();
    assert_eq!(
        empty["card_struggle"]["opposition_hand"],
        serde_json::json!([])
    );
    draft.struggle.as_mut().unwrap().opposition_hand = None;
    let mirrored = serde_json::to_value(draft.spec().unwrap()).unwrap();
    assert!(mirrored["card_struggle"].get("opposition_hand").is_none());
    studio.discard_engine();
    assert_eq!(
        serde_json::to_value(studio.engine_edit().spec().unwrap()).unwrap(),
        template
    );
}

#[test]
fn typed_draft_can_add_extensions_without_a_card_template() {
    let studio = Studio::sample();
    let base = studio.engine_template_named(KernelSpec::HOST).unwrap();
    let mut draft = EngineDraft::new(base, true);
    draft.add_track("clock");
    draft.use_outcome_table(0);
    draft.add_band(0);
    let bands = draft.actions[0]
        .roll
        .as_mut()
        .unwrap()
        .outcomes
        .as_mut()
        .unwrap();
    assert_eq!(bands.len(), 2);
    bands[1].effect = DraftEffect::adjust_track("clock_1".into());
    draft.enable_struggle("scroll");
    let play = &mut draft.struggle.as_mut().unwrap().cards[0].plays[0];
    play.effects[0] = DraftEffect::adjust_track("clock_1".into());
    let EngineSpec::Pool(checked) = crate::catalog::check_kernel(&draft.spec().unwrap()).unwrap()
    else {
        panic!("expected pool draft")
    };
    assert!(checked.actions[0].hit.is_none());
    assert_eq!(checked.tracks.unwrap()[0].kind, "clock");
    assert_eq!(checked.card_struggle.unwrap().hand, ["card_1"]);
    let mut unknown = serde_json::to_value(draft.spec().unwrap()).unwrap();
    unknown["actions"][0]["roll"]["future"] = true.into();
    assert!(serde_json::from_value::<KernelSpec>(unknown).is_err());
}

#[test]
fn card_only_draft_allows_empty_resources_and_actions() {
    let studio = Studio::sample();
    let base = studio
        .engine_template_named(KernelSpec::CARD_TEMPLATE)
        .unwrap();
    let mut draft = EngineDraft::new(base, true);
    for _ in 0..draft.actions.len() {
        draft.remove_action(0);
    }
    for play in &mut draft.struggle.as_mut().unwrap().cards[0].plays {
        play.costs.clear();
    }
    for _ in 0..draft.resources.len() {
        draft.remove_resource(0);
    }
    draft.remove_play(0, 1);
    draft.remove_play(0, 0); // The only remaining action must stay.
    let EngineSpec::Pool(spec) = crate::catalog::check_kernel(&draft.spec().unwrap()).unwrap()
    else {
        panic!("expected pool draft")
    };
    assert!(spec.actions.is_empty() && spec.resources.is_empty());
    assert_eq!(draft.action, "interpret");
    assert_eq!(spec.card_struggle.unwrap().cards[0].plays.len(), 1);
}

use super::*;

#[test]
fn muted_table_consumes_cues_and_distinguishes_repeated_sounds() {
    let mut studio = Studio::sample();
    studio.toggle_scene_mute();
    let cue = serde_json::json!({"meta":{"sfx":"bell.wav"}});
    let mut state = serde_json::json!({"campaign_id":"dicebound","transcript":[cue]});
    studio.sync_sfx(&state);
    let first = studio.scene_sfx.clone();
    assert!(!first.is_empty());
    assert!(studio.scene_shot_source.is_empty());
    state["transcript"]
        .as_array_mut()
        .unwrap()
        .push(serde_json::json!({"meta":{"sfx":"bell.wav"}}));
    studio.sync_sfx(&state);
    assert_ne!(studio.scene_sfx, first);
    assert!(studio.scene_shot_source.is_empty());
    // A long game sends its latest lines only. A line that moved up is the same line.
    let second = studio.scene_sfx.clone();
    state["transcript"].as_array_mut().unwrap().remove(0);
    state["transcript_before"] = serde_json::json!(1);
    studio.sync_sfx(&state);
    assert_eq!(studio.scene_sfx, second);
}

#[test]
fn theater_prefers_outcome_band_cues_over_transcript() {
    let mut studio = Studio::sample();
    let state = serde_json::json!({
        "campaign_id": "dicebound",
        "last_theater": {
            "event_id": "gate-1",
            "outcome": "partial",
            "band_sfx": {
                "success": "win.wav",
                "partial": {"file": "partial.wav", "gain": 0.4},
                "fail": "lose.wav"
            },
            "sfx": "fallback.wav"
        },
        "transcript": [{"meta": {"sfx": "transcript.wav"}}]
    });
    studio.sync_sfx(&state);
    assert!(studio.scene_sfx.contains("gate-1"));
    assert!(studio.scene_sfx.contains("partial"));
    assert_eq!(studio.scene_shot_source, "partial.wav");
    studio.sync_sfx(&state);
    assert_eq!(studio.scene_shot_source, "partial.wav");
}

#[test]
fn rules_value_drafts_preserve_types_and_report_invalid_input() {
    let mut studio = Studio::sample();
    let id = studio.books[0].id.clone();
    studio.books[0]
        .mechanics
        .insert("prof_divisor".into(), 3.into());
    studio.open_rules_book(&id);
    *studio.edit_rules_value(false, "prof_divisor") = TextEdit::new("4.5");
    assert!(
        studio
            .rules_with_drafts(studio.open_book_doc().unwrap())
            .is_err()
    );
    *studio.edit_rules_value(false, "prof_divisor") = TextEdit::new("4");
    assert_eq!(
        studio
            .rules_with_drafts(studio.open_book_doc().unwrap())
            .unwrap()
            .mechanics["prof_divisor"],
        4
    );
}

#[test]
fn hands_toggle_zeros_hand_slots_so_reload_stays_off() {
    let mut studio = Studio::sample();
    let mut book = studio
        .books
        .iter()
        .find(|book| book.id == "dicebound")
        .cloned()
        .expect("dicebound");
    book.id = "dicebound-hands".into();
    book.built_in = false;
    book.flags.insert("hands".into(), true);
    book.mechanics.insert("hand_slots".into(), 2.into());
    studio.books.push(book);
    let id = "dicebound-hands".to_string();
    studio.open_rules_book(&id);
    studio.toggle_rules_flag("hands");
    let book = studio.open_book_doc().expect("open");
    assert_eq!(book.flags.get("hands"), Some(&false));
    assert_eq!(
        book.mechanics.get("hand_slots").and_then(|v| v.as_i64()),
        Some(0)
    );
    studio.toggle_rules_flag("hands");
    let book = studio.open_book_doc().expect("open");
    assert_eq!(book.flags.get("hands"), Some(&true));
    assert_eq!(
        book.mechanics.get("hand_slots").and_then(|v| v.as_i64()),
        Some(2)
    );
}

#[test]
fn bound_editor_opens_engine_not_table_designer() {
    let mut studio = Studio::sample();
    let id = studio.books[0].id.clone();
    studio.open_rules_book(&id);
    studio.show_screens();
    assert!(studio.screens);
    studio.open_bound_editor("Engine");
    assert!(studio.engine);
    assert!(!studio.screens);
    studio.open_bound_editor("Dice");
    assert!(studio.screens);
    assert!(!studio.engine);
    assert_eq!(
        studio
            .drafts
            .get("@screens.settings_tab")
            .map(|e| e.text.as_str()),
        Some("Dice")
    );
}

#[test]
fn board_reorders_rows_and_keeps_the_starting_place() {
    let mut studio = Studio::sample();
    studio.open_board();
    let start = studio.open_scenario().unwrap().starting.clone();
    let original = studio.open_scenario().unwrap().places.len();
    studio.select_place(&start);
    studio.edit_entity_order(None);
    assert_eq!(studio.open_scenario().unwrap().places.len(), original);
    studio.add_place();
    let added = studio
        .open_scenario()
        .unwrap()
        .places
        .last()
        .unwrap()
        .id
        .clone();
    studio.edit_entity_order(Some(-1));
    assert_eq!(
        studio.open_scenario().unwrap().places[original - 1].id,
        added
    );
    studio.edit_entity_order(None);
    assert_eq!(studio.selection, Selection::None);
    assert_eq!(studio.open_scenario().unwrap().places.len(), original);
}

#[test]
fn scenario_and_book_documents_stay_in_their_modules() {
    let studio = Studio::sample();
    let scene = studio.open_scenario().expect("scenario");
    assert!(!scene.places.is_empty());
    assert!(!studio.books.is_empty());
    let book = &studio.books[0];
    assert!(!book.id.is_empty());
    assert!(!book.chapters.is_empty() || book.family == "blank");
}

#[test]
fn a_missing_door_is_refused_and_a_sound_board_names_its_start() {
    let studio = Studio::sample();
    let report = studio.check_report();
    assert!(report.contains("Starting place is The Square"), "{report}");
    assert!(
        report.contains("player view hides"),
        "check names the knowledge the player does not see: {report}"
    );
    let scene = studio.open_scenario().expect("scenario");
    let knowledge = scenario_knowledge(scene);
    let who = scene
        .sheets
        .first()
        .map(|sheet| sheet.id.as_str())
        .unwrap_or("");
    let player = enedi_core::knowledge::project(&knowledge, "player", who);
    assert!(
        player["facts"]
            .as_array()
            .into_iter()
            .flatten()
            .all(|fact| fact.get("kind").and_then(|value| value.as_str()) != Some("gm_secret")),
        "{player}"
    );

    let mut broken = Studio::sample();
    broken.open_board();
    broken.connect("the-square", "nowhere");
    let report = broken.check_report();
    assert!(report.contains("nowhere"), "{report}");
}

#[test]
fn a_player_grant_of_a_secret_leaves_the_scenario_unchanged() {
    let mut studio = Studio::sample();
    let scene = studio.open_scenario_mut().expect("scenario");
    if scene.sheets.is_empty() {
        scene.sheets.push(Sheet {
            id: "ada".into(),
            name: "Ada".into(),
            ..Default::default()
        });
    }
    let who = scene.sheets[0].id.clone();
    scene.facts.push(Fact {
        id: "cellar-key".into(),
        text: "The key is under the stair.".into(),
        gm_only: true,
        known_by: String::new(),
    });
    let before = studio
        .open_scenario()
        .unwrap()
        .facts
        .iter()
        .find(|fact| fact.id == "cellar-key")
        .unwrap()
        .known_by
        .clone();
    let refused = studio
        .grant_fact("cellar-key", &who, "player", &who)
        .unwrap_err();
    assert!(refused.contains("GM secret"), "{refused}");
    let after = studio
        .open_scenario()
        .unwrap()
        .facts
        .iter()
        .find(|fact| fact.id == "cellar-key")
        .unwrap();
    assert_eq!(after.known_by, before);
    studio
        .grant_fact("cellar-key", &who, "gm", "gm")
        .expect("the GM can grant the secret");
    let granted = studio
        .open_scenario()
        .unwrap()
        .facts
        .iter()
        .find(|fact| fact.id == "cellar-key")
        .unwrap();
    assert!(granted.known_by.split(',').any(|part| part.trim() == who));
    let knowledge = scenario_knowledge(studio.open_scenario().unwrap());
    let player = enedi_core::knowledge::project(&knowledge, "player", &who);
    assert!(
        player["facts"]
            .as_array()
            .into_iter()
            .flatten()
            .all(|fact| fact.get("id").and_then(|value| value.as_str()) != Some("cellar-key")),
        "{player}"
    );
}

#[test]
fn a_new_ruleset_is_written_and_does_not_run() {
    let mut studio = Studio::sample();
    studio.draft_name = TextEdit::new("Hollow rites");
    studio.draft_family = "ember".into();
    studio.write_ruleset();
    assert!(
        studio
            .status
            .contains("Choose what this ruleset starts from")
    );
    studio.draft_family = "blank".into();
    studio.write_ruleset();
    let book = studio
        .books
        .iter()
        .find(|b| b.id == "hollow-rites")
        .expect("book");
    assert!(!book.runs);
    assert_eq!(book.family, "blank");
    assert!(studio.status.contains("does not roll"));
}

#[test]
fn the_disk_library_is_on_the_shelf() {
    let studio = Studio::sample();
    let ids: Vec<&str> = studio
        .scenarios
        .iter()
        .map(|scene| scene.id.as_str())
        .collect();
    for id in [
        "ember-hollow",
        "signal-accord",
        "the-haunting",
        "minster-requiem",
        "lattice-handshake",
    ] {
        assert!(ids.contains(&id), "{ids:?}");
    }
    let haunting = studio
        .scenarios
        .iter()
        .find(|scene| scene.id == "the-haunting")
        .expect("haunting");
    assert!(haunting.items.iter().any(|item| item.is_gear()));
    assert!(haunting.sheets.len() >= 2);
    assert!(!haunting.threats.is_empty());
    assert!(
        studio
            .books
            .iter()
            .any(|book| book.id == "coc7" && book.runs)
    );
    let dicebound = studio
        .books
        .iter()
        .find(|book| book.id == "dicebound")
        .expect("dicebound");
    assert!(
        dicebound.screens.player.iter().any(|zone| {
            zone.blocks.iter().any(|block| block.id == "hands") || zone.id == "hands"
        }),
        "dicebound should expose a Hands rail"
    );
    let ember = studio
        .books
        .iter()
        .find(|book| book.id == "ember-lite")
        .expect("ember-lite");
    assert!(
        ember
            .screens
            .player
            .iter()
            .any(|zone| { zone.id == "hands" && zone.blocks.is_empty() })
    );
    assert!(studio.books.len() > 3, "{}", studio.books.len());
}

#[test]
fn bed_triggers_round_trip_on_off_and_fade() {
    let mut studio = Studio::sample();
    let file = studio.open_scenario().expect("scenario").file.clone();
    let path = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../engine/scenarios")
        .join(&file);
    let before = std::fs::read(&path).expect("scenario file");

    studio.select_place("the-square");
    {
        let place = studio
            .open_scenario_mut()
            .unwrap()
            .places
            .iter_mut()
            .find(|place| place.id == "the-square")
            .unwrap();
        place.clock.push(ClockBeat {
            after_round: "1".into(),
            verb: "note".into(),
            text: "The mist thickens.".into(),
            ..Default::default()
        });
        place.features.push(Feature {
            id: "hearth".into(),
            name: "Hearth".into(),
            ..Default::default()
        });
    }
    studio.select_place("the-square");

    let events = scenario_events(studio.open_scenario().unwrap());
    let clock = events
        .iter()
        .find(|(id, _)| id == "clock:the-square:0")
        .expect("clock event")
        .0
        .clone();
    let exit = events
        .iter()
        .find(|(id, _)| id == "exit:the-square:the-cottage")
        .expect("exit event")
        .0
        .clone();
    let open = events
        .iter()
        .find(|(id, _)| id == "feature:the-square:hearth:open")
        .expect("feature result")
        .0
        .clone();
    assert!(
        events
            .iter()
            .any(|(id, _)| id == "feature:the-square:hearth:fail")
    );
    assert!(
        events
            .iter()
            .any(|(id, _)| id == "feature:the-square:hearth:partial")
    );

    studio.add_layer();
    studio.add_bed_trigger("ambience");
    studio.add_bed_trigger("ambience");
    studio.add_bed_trigger("ambience");
    studio.add_bed_trigger("layer.0");
    studio.add_bed_trigger("layer.0");
    studio.add_bed_trigger("layer.0");

    studio.set_draft("ambience.trigger.0.event", &clock);
    studio.set_draft("ambience.trigger.0.state", "on");
    studio.set_draft("ambience.trigger.0.fade", "in");
    studio.set_draft("ambience.trigger.1.event", &exit);
    studio.set_draft("ambience.trigger.1.state", "off");
    studio.set_draft("ambience.trigger.1.fade", "out");
    studio.set_draft("ambience.trigger.2.event", &open);
    studio.set_draft("ambience.trigger.2.state", "on");
    studio.set_draft("ambience.trigger.2.fade", "instant");

    studio.set_draft("layer.0.trigger.0.event", &exit);
    studio.set_draft("layer.0.trigger.0.state", "off");
    studio.set_draft("layer.0.trigger.0.fade", "instant");
    studio.set_draft("layer.0.trigger.1.event", &clock);
    studio.set_draft("layer.0.trigger.1.state", "on");
    studio.set_draft("layer.0.trigger.1.fade", "out");
    studio.set_draft("layer.0.trigger.2.event", &open);
    studio.set_draft("layer.0.trigger.2.state", "off");
    studio.set_draft("layer.0.trigger.2.fade", "in");

    studio.select_place("the-square");
    let place = studio
        .open_scenario()
        .unwrap()
        .places
        .iter()
        .find(|place| place.id == "the-square")
        .unwrap();
    assert_eq!(
        place.ambience_triggers,
        vec![
            BedTrigger {
                event: clock.clone(),
                state: "on".into(),
                fade: "in".into(),
            },
            BedTrigger {
                event: exit.clone(),
                state: "off".into(),
                fade: "out".into(),
            },
            BedTrigger {
                event: open.clone(),
                state: "on".into(),
                fade: "instant".into(),
            },
        ]
    );
    assert_eq!(
        place.layers[0].triggers,
        vec![
            BedTrigger {
                event: exit,
                state: "off".into(),
                fade: "instant".into(),
            },
            BedTrigger {
                event: clock,
                state: "on".into(),
                fade: "out".into(),
            },
            BedTrigger {
                event: open,
                state: "off".into(),
                fade: "in".into(),
            },
        ]
    );
    assert_eq!(
        studio.drafts.get("ambience.trigger.1.fade").unwrap().text,
        "out"
    );
    assert_eq!(
        studio.drafts.get("layer.0.trigger.0.state").unwrap().text,
        "off"
    );

    studio.save();
    assert!(
        studio.status.starts_with("Not written."),
        "{}",
        studio.status
    );
    assert_eq!(std::fs::read(&path).unwrap(), before);
}

#[test]
fn kit_stamp_and_explicit_promote_link_template_id() {
    let mut studio = Studio::sample();
    let ruleset = studio.scenarios[0].ruleset.clone();
    let book = studio
        .books
        .iter_mut()
        .find(|book| book.id == ruleset)
        .expect("scenario ruleset on shelf");
    book.kit.items.insert(
        "torch".into(),
        serde_json::json!({"id": "torch", "name": "Torch", "kind": "tool", "effect": "light"}),
    );
    studio.scenario = Some(studio.scenarios[0].id.clone());
    let before = studio.open_scenario().unwrap().items.len();
    studio.stamp_from_kit("items", "torch");
    let scene = studio.open_scenario().unwrap();
    assert_eq!(scene.items.len(), before + 1);
    let stamped = scene.items.last().unwrap();
    assert_eq!(stamped.template_id, "torch");
    assert_eq!(stamped.name, "Torch");
    assert_eq!(stamped.kind, "tool");
    studio.selection = Selection::Item(stamped.id.clone());
    studio.promote_selection_to_kit();
    let kit = studio.scenario_kit().unwrap();
    assert_eq!(
        kit.items
            .get("torch")
            .and_then(|row| row.get("name"))
            .and_then(|v| v.as_str()),
        Some("Torch")
    );
}

#[test]
fn kit_structured_abilities_promote_and_stamp_round_trip() {
    let mut studio = Studio::sample();
    studio.scenario = Some(studio.scenarios[0].id.clone());
    let ability = serde_json::json!({
        "name": "quick_slash",
        "cost": {"Finesse": 1},
        "effect": {"damage": "1d4", "status": "Bleeding", "status_rounds": 2},
    });
    let abilities_text = serde_json::to_string_pretty(&serde_json::json!([ability])).unwrap();
    let id: String = "field-knife".into();
    {
        let scene = studio.open_scenario_mut().unwrap();
        scene.items.push(Item {
            id: id.clone(),
            name: "Fisher's Knife".into(),
            kind: "weapon".into(),
            abilities: abilities_text,
            ..Default::default()
        });
    }
    studio.selection = Selection::Item(id);
    studio.promote_selection_to_kit();
    let template_id = studio
        .open_scenario()
        .unwrap()
        .items
        .iter()
        .find(|item| item.id == "field-knife")
        .unwrap()
        .template_id
        .clone();
    let kit_row = studio
        .scenario_kit()
        .unwrap()
        .items
        .get(&template_id)
        .expect("promoted kit row");
    let kit_abilities = kit_row.get("abilities").expect("abilities array");
    assert_eq!(
        kit_abilities.as_array().unwrap()[0]
            .get("name")
            .and_then(|v| v.as_str()),
        Some("quick_slash")
    );
    assert_eq!(
        kit_abilities.as_array().unwrap()[0]
            .get("cost")
            .and_then(|v| v.get("Finesse"))
            .and_then(|v| v.as_i64()),
        Some(1)
    );

    studio.stamp_from_kit("items", &template_id);
    let stamped = studio.open_scenario().unwrap().items.last().unwrap();
    let round_trip: Vec<serde_json::Value> =
        serde_json::from_str(&stamped.abilities).expect("abilities json");
    assert_eq!(round_trip[0]["name"], "quick_slash");
    assert_eq!(round_trip[0]["effect"]["damage"], "1d4");
}

#[test]
fn kit_entry_duplicate_and_rename_id() {
    let mut studio = Studio::sample();
    let mut book = card_struggle();
    book.kit.items.insert(
        "torch".into(),
        serde_json::json!({"id": "torch", "name": "Torch"}),
    );
    studio.books.push(book);
    studio.open_rules_book("card-struggle");
    studio.show_kit();
    studio.select_kit_entry("items", "torch");
    studio.duplicate_kit_entry();
    let kit = &studio.open_book_doc().unwrap().kit;
    assert!(kit.items.contains_key("torch-copy"));
    studio.select_kit_entry("items", "torch-copy");
    studio
        .drafts
        .insert("kit-entry-id".into(), TextEdit::new("lantern"));
    studio.rename_kit_entry_id();
    assert!(
        studio
            .open_book_doc()
            .unwrap()
            .kit
            .items
            .contains_key("lantern")
    );
    assert!(
        !studio
            .open_book_doc()
            .unwrap()
            .kit
            .items
            .contains_key("torch-copy")
    );
}

#[test]
fn kit_npc_relationships_json_round_trip() {
    let mut studio = Studio::sample();
    studio.scenario = Some(studio.scenarios[0].id.clone());
    let relationships = serde_json::to_string_pretty(&serde_json::json!([
        {"id": "keeper", "stance": "wary"},
        {"id": "party", "stance": "curious"},
    ]))
    .unwrap();
    let id: String = "mira".into();
    {
        let scene = studio.open_scenario_mut().unwrap();
        scene.people.push(Person {
            id: id.clone(),
            name: "Mira".into(),
            relationships,
            ..Default::default()
        });
    }
    studio.selection = Selection::Person(id);
    studio.promote_selection_to_kit();
    let template_id = studio
        .open_scenario()
        .unwrap()
        .people
        .iter()
        .find(|person| person.id == "mira")
        .unwrap()
        .template_id
        .clone();
    let row = studio
        .scenario_kit()
        .unwrap()
        .npcs
        .get(&template_id)
        .expect("npc kit row");
    assert!(row.get("relationships").unwrap().is_array());

    studio.stamp_from_kit("npcs", &template_id);
    let stamped = studio.open_scenario().unwrap().people.last().unwrap();
    let parsed: Vec<serde_json::Value> =
        serde_json::from_str(&stamped.relationships).expect("relationships json");
    assert_eq!(parsed[0]["stance"], "wary");
}

#[test]
fn kit_custom_kind_fields_and_ability_effect_helpers() {
    let mut studio = Studio::sample();
    let Some(book) = studio.books.iter_mut().find(|book| book.id == "dicebound") else {
        return;
    };
    book.kit.kinds = book.kit.kind_specs();
    book.kit.kinds.push(KitKindSpec {
        id: "spells".into(),
        label: "Spells".into(),
        editor: "generic".into(),
        fields: vec![
            "level".into(),
            "school".into(),
            "summary".into(),
            "notes".into(),
            "art".into(),
        ],
        builtin: false,
    });
    book.kit.tables.insert(
        "spells".into(),
        BTreeMap::from([(
            "fire-bolt".into(),
            serde_json::json!({
                "id": "fire-bolt",
                "name": "Fire Bolt",
                "level": "cantrip",
                "school": "evocation",
                "summary": "1d10 fire",
            }),
        )]),
    );
    book.kit.items.insert(
        "knife".into(),
        serde_json::json!({
            "id": "knife",
            "name": "Knife",
            "kind": "weapon",
            "abilities": [{
                "name": "slash",
                "cost": {"Finesse": 1},
                "effect": {"damage": "1d4"},
            }],
        }),
    );
    studio.open_rules_book("dicebound");
    studio.show_kit();
    assert!(studio.open_book_doc().unwrap().kit.has_kind("spells"));
    assert_eq!(
        studio.open_book_doc().unwrap().kit.kind_fields("spells"),
        vec!["level", "school", "summary", "notes", "art"]
    );
    studio.open_kit_kind("spells");
    assert_eq!(studio.kit_kind, "spells");
    studio.select_kit_entry("spells", "fire-bolt");
    studio.load_fields();
    assert_eq!(
        studio.drafts.get("level").map(|e| e.text.as_str()),
        Some("cantrip")
    );

    studio.open_kit_kind("items");
    studio.select_kit_entry("items", "knife");
    studio.load_fields();
    studio.set_kit_ability_field(0, "grant", "coins, dock-lantern");
    studio.set_kit_ability_field(0, "learn", "sigil-true");
    studio.set_kit_ability_field(0, "partial_journal", "A nick.");
    let ability = studio.kit_abilities()[0].clone();
    assert_eq!(
        ability["effect"]["grant"],
        serde_json::json!(["coins", "dock-lantern"])
    );
    assert_eq!(
        ability["effect"]["learn"],
        serde_json::json!(["sigil-true"])
    );
    assert_eq!(ability["partial_effect"]["journal"], "A nick.");

    let binds = card_slot_bind_options(&["level".into(), "school".into()]);
    assert!(binds.iter().any(|(_, bind)| bind == "abilities.1.cost"));
    assert!(binds.iter().any(|(_, bind)| bind == "level"));
}
