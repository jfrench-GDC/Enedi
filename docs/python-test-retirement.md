# Where each retired Python test went

M6 removed the Python rules. A test that could only run those rules left with
them, and the tables below say what checks the same promise now. A test that played
the app moved to the Rust table under its own name.

M7 rewrote those moved tests in Rust, one for one. `engine/tests/test_X.py` is now
`core/tests/play/X.rs`, without the `m2_` that some names had, and each test keeps its
name without `test_`. Three files went elsewhere:

| Python file | Rust file |
| --- | --- |
| `test_m5_requirements.py` | `core/tests/proofs.rs` |
| `test_ownership_ledger.py` | `each_row_names_*` in `core/tests/play/nothing_left_over.rs` |
| `test_rebuilt_games.py` | `rebuilt_light.rs`, `rebuilt_swords.rs`, `rebuilt_percentile.rs`, `rebuilt_points.rs`, `rebuilt_fate.rs`, `rebuilt_quorum.rs`, `rebuilt_pools.rs` and `rebuilt_others.rs` in `core/tests/play` |

"Gone" means that the app no longer does the thing at all.

## The table over HTTP

| Retired file | What checks it now |
| --- | --- |
| `test_seats.py` | `core/tests/play/table_seats.rs`; `join_url_*` in `core/src/table_host.rs`; private hands in `core/src/session_host.rs`. Gone: a host that takes back its own seat with `resume` (the GM frees the seat), commands inside a GM's narration (the GM's screen has a button for each), and a table that refuses the GM while no live stream is open. |
| `test_remote_auth.py` | `core/tests/play/table_seats.rs` and `a_freed_seat_and_a_new_invite` in `core/tests/play/table_desk.rs`. Gone: an unchanged `/api/state` answered with 304. |
| `test_gm_desk.py` | `core/tests/play/gm_screen.rs`, `core/tests/play/gm_hand.rs`, and `requirement_26_*` in `core/tests/scenario_play.rs` |
| `test_native_desk_parity.py` | `core/tests/play/table_desk.rs`, which keeps every answer the two servers agreed on. |
| `test_native_live.py` | `core/tests/play/table_cli.rs`; the refused saves are in `core/tests/old_saves.rs` and `core/tests/save_versions.rs`. Gone: the Python launchers and what they said without the table program. |
| `test_table_host.py` | `core/src/table_host.rs` and `core/tests/play/table_studio.rs` |
| `test_studio_web.py` | `core/tests/play/table_studio.rs`; the shop relay's sign-in and uploads in `core/src/host_http.rs`. Gone: the older pages under `/classic`, and a shop inside the table's own program (it passes each call on). |
| `test_browser_theme.py` | `design/DESIGN.md` and the design check hold Studio's colours; `core/src/pack_launch.rs` reads a pack folder. Gone: the older pages these colours painted. |
| `test_journal_codex.py` | `the_journal_files_*` and `a_foe_is_filed_*` in `core/tests/play/table_desk.rs` |
| `test_seat_privacy.py` | The seat and hidden hand tests in `core/src/session_host.rs`, and `core/tests/play/table_seats.rs` |
| `test_session_host.py` | `core/src/session_host.rs`, `core/tests/session_host.rs` and `core/tests/play/table_authority.rs` |
| `test_signal_accord_desk_smoke.py` | Signal Accord in `core/tests/play/shipped_adventures.rs`, and `core/tests/recorded_tables.rs` |
| `test_design_mode.py` | `the_gm_edits_*`, `sounds_*` and `a_table_changes_scenario_*` in `core/tests/play/table_desk.rs`; `core/src/scenario_edit.rs` |
| `test_audio.py` | `core/src/media.rs` and `sounds_reach_the_place_that_names_them` in `core/tests/play/table_desk.rs` |
| `test_ai_media.py` | `core/src/provider.rs`, `core/tests/table_ai.rs`, `core/src/desk_voice.rs` and `core/src/media.rs` |

## Rulebooks written before procedures

A copy that somebody made of a shipped rulebook before procedures still plays by
it, in `core/src/catalogue_play`. These tests played each game on both tables. The
answers both gave are kept, and `core/tests/recorded_play.rs` and
`core/tests/recorded_tables.rs` ask Rust for them again.

| Retired file | What checks it now |
| --- | --- |
| `test_catalogue_play_parity.py` | `core/tests/recorded_play.rs` |
| `test_catalogue_gm_parity.py` | `core/tests/recorded_play.rs` and `core/tests/play/older_rulebooks.rs` |
| `test_catalogue_live_table.py` | `core/tests/recorded_tables.rs`, `core/tests/play/older_rulebooks.rs`, and the saves that waited on the Python table in `core/tests/old_saves.rs` |
| `test_catalogue_live_gm.py` | `core/tests/play/older_rulebooks.rs`; the scripted GM in `core/tests/recorded_tables.rs` |
| `test_catalogue_long_game.py` | `core/tests/play/older_rulebooks.rs`; replays in `core/tests/recorded_tables.rs` |
| `test_catalogue_own_book.py` | `core/tests/recorded_tables.rs`; the refused rulebooks in `core/tests/play/older_rulebooks.rs` |
| `test_catalogue_stats.py` | `core/tests/recorded_tables.rs` |
| `test_character_creation_parity.py` | The characters in `core/tests/recorded_tables.rs`, and `core/tests/play/rebuilt_creation.rs` |
| `record_play.py`, `record_table.py` | Nothing: they made the recordings by asking the Python rules. |

## The Python rules

These tests loaded the Python package itself. What the rules decide is held by
recordings that Python and Rust agreed on: 461 procedure tapes
(`core/tests/executor_tapes.rs`), 175 games (`core/tests/recorded_play.rs`), 142
tables (`core/tests/recorded_tables.rs`) and 7,000 characters
(`engine/tests/fixtures/creation_checked.json`). The shipped rulebooks are played by
`core/tests/play/rebuilt_*.rs`, whose expected numbers in `python_games/answers.json` also
came from the Python rules.

| Retired file | What checks it now |
| --- | --- |
| `test_engine_amber.py`, `_brp`, `_d20`, `_fate`, `_fifth`, `_fitd`, `_fourth`, `_gumshoe`, `_gurps`, `_icrpg`, `_ore`, `_osr`, `_quorum`, `_storyteller`, `_tiny`, `test_engines.py`, `test_coc.py`, `test_rules.py`, `test_requirement_24_before_and_after.py` | Each game's own class in `core/tests/play/rebuilt_*.rs`, `core/tests/play/shipped_matrix.rs`, and `core/tests/recorded_play.rs` for the older rulebooks |
| `test_dicebound.py`, `test_reaction_limit.py`, `test_enemy_attacks.py`, `test_abilities.py`, `test_m2_dicebound_routes.py`, `test_m2_dicebound_continue.py`, `test_m2_dicebound_catalogue_parity.py` | Dicebound in `core/tests/play/rebuilt_*.rs`, the `Dock` class in `core/tests/play/requirement_50_regression.rs`, `core/tests/journeys.rs`, `core/tests/recorded_play.rs`; the attack editor in `studio/src/enemy_attacks.rs` |
| `test_knife_routes.py`, `test_objective_updates.py`, `test_townsman_journal.py`, `test_the_haunting.py`, `test_world_clocks.py`, `test_lantern_vision.py`, `test_kit.py` | `core/tests/play/shipped_adventures.rs`, which plays both adventures to their endings; journal files in `core/tests/play/table_desk.rs`; light and clocks in `core/tests/play/requirement_50_regression.rs` and `core/src/clocks.rs`; the aim and knife editors in `studio/src/inspect.rs` |
| `test_combat_lock.py` | `core/tests/recorded_play.rs` for the older rulebook, and the lock's editor in `studio/src/main.rs`. The rebuilt Dicebound has no such lock (see "Not carried over"). |
| `test_engine.py`, `test_dice.py`, `test_state.py`, `test_scenario.py`, `test_sheet_editors.py`, `test_rulings.py`, `test_theater.py`, `test_desk_frame_ledger_find.py` | `core/src/catalogue_play`, `core/src/store.rs`, `core/tests/scenario_file.rs`, `core/src/scenario_check.rs`, `core/tests/play/table_cli.rs`, and the roll tests in `studio/src/desk.rs` |
| `test_server.py`, `test_session.py`, `test_m2_live_table.py`, `test_table_ai.py` | `core/tests/play/table_seats.rs`, `core/tests/play/table_desk.rs`, `core/tests/play/older_rulebooks.rs`, `core/tests/table_ai.rs`, `core/src/provider.rs`, `core/tests/session_host.rs` (a long game adds the same amount to the save) |
| `test_protocol_variant.py`, `test_authored_quorum.py`, `test_m2_frame_routes.py`, `test_m2_relay_drift.py`, `test_m2_relay_retrieve.py`, `test_m2_relay_seal.py`, `test_m2_relay_win.py` | Quorum and Relay Compact in `core/tests/play/rebuilt_*.rs`, `core/tests/play/wave5_live.rs`, `core/tests/frame_routes.rs` |
| `test_composed_kernels.py`, `test_kernels.py`, `test_kernel_document_parity.py`, `test_struggle_schema.py`, `test_overlay_verbs.py`, `test_m2_lantern_catalog.py`, `test_m2_lantern_scene.py` | Lantern Struggle in `core/tests/play/rebuilt_*.rs`, `core/tests/scene_target.rs`, `core/tests/recorded_tables.rs`, `studio/src/catalog.rs` |
| `test_authored_campaign.py`, `test_authored_families.py`, `test_authored_pool.py`, `test_m2_authored_pin.py`, `test_m2_overlay_copies.py`, `test_m2_check_programs.py`, `test_m2_wave2_seated.py`, `test_m2_wave3.py`, `test_m2_wave4_catalog.py` | `core/tests/recorded_tables.rs` plays edited and copied rulebooks; `engine/tests/test_m2_*.py` play each procedure on the Rust table; `core/src/wave3.rs` |
| `test_m2_continue.py`, `test_m2_interruption_gaps.py`, `test_m2_theater_queue.py` | `core/tests/live_timing.rs`, the roll tests in `studio/src/desk.rs`, `core/tests/play/requirement_15_timing.rs` |
| `test_m2_hidden_outputs.py` | `core/src/disclosure.rs` and `core/src/native_desk.rs` |
| `test_m2_host_recovery.py`, `test_campaign_transaction.py` | `a_refused_command_keeps_its_id_when_the_table_changes` in `core/tests/play/table_authority.rs`; `core/src/store.rs`, `core/src/archive.rs` and `core/src/host_store.rs`. Gone: a missing Rust core. |
| `test_contract.py`, `test_procedures.py`, `test_procedure_sets.py`, `test_procedure_operand.py`, `test_procedure_play.py`, `test_runtime.py`, `test_instruments.py`, `test_workbench.py`, `test_examples.py`, `test_release.py`, `test_paper_rule.py`, `test_blank_authoring.py`, `test_execution_parity.py` | `core/tests/executor_tapes.rs`, whose tapes were recorded from these files; `core/tests/campaign_command.rs`, `core/tests/rehearsal.rs`, `core/src/try_it.rs`, `core/tests/play/table_authority.rs`, `core/tests/play/command_path.rs` |
| `test_rust_authority.py`, `test_core_bridge.py`, `test_campaign_executor.py`, `test_campaign_compatibility.py` | `core/tests/play/table_authority.rs`, `core/tests/play/automation_modes.rs`, `core/tests/old_saves.rs`, `core/tests/save_versions.rs`. Gone: a choice between two executors. |
| `test_book.py`, `test_book_plan.py`, `test_book_reading.py`, `test_one_compiler.py`, `test_sources.py`, `test_field_consumers.py`, `test_executable_fields.py`, `test_no_fake_fields.py`, `test_publication_repair.py`, `test_engine_controls.py`, `test_engine_values.py`, `test_table_binding.py` | `core/src/book_plan.rs`, `core/src/rule_words.rs`, `core/src/document.rs`, `core/src/source.rs`, `core/src/offers.rs`, `core/tests/compiler.rs`, `core/tests/play/executable_play.rs`, `core/tests/proofs.rs`, `studio/src/rules_engine.rs` |
| `test_mechanic_index.py`, `test_mechanic_procedures.py` | `core/tests/recorded_play.rs`. Gone: the index of Python mechanics. |
| `test_character_definitions.py`, `test_kit_definitions.py`, `test_world_definitions.py` | `core/tests/play/requirements_16_17_19_20.rs`, `studio/src/rulebook_model.rs`, `studio/src/rules_world.rs` |
| `test_character_creation.py` | `core/tests/play/rebuilt_creation.rs`, `studio/src/creation_check.rs`, `core/src/own_creation.rs`, `core/src/creation_plan.rs` |
| `test_layout.py`, `test_world_catalog.py`, `studio/test_build_catalog.py` | `studio/src/rules_catalog.rs`, `studio/src/table_designer.rs`, `studio/src/catalog.rs`, and the World and Rules tests in `studio/src/main.rs`. Gone: a generated catalogue; Studio reads the rulebooks as it is built. |
| `test_content_import.py`, `test_authoring_schema.py` and `core/tests/test_authoring.py` | `core/src/content.rs`, `core/tests/compiler.rs`, `core/tests/import_authoring.rs`, `core/tests/content_cli.rs` |
| `core/tests/test_interrupt.py`, `core/tests/test_rehearsal.py` | `core/tests/rehearsal.rs`, `core/tests/live_timing.rs`, `studio/src/pinned_checks.rs` |
| `core/tests/test_native_close.py`, `test_m3_persistence.py` | `core/src/store.rs`, `core/src/archive.rs`, `core/src/host_store.rs`, `core/tests/campaign_backup.rs`. Gone: a Python handle on the open file. |
| `test_author.py`, `test_scenario_assist.py`, `test_studio_author.py` | `core/tests/scenario_file.rs`, `core/src/scenario_check.rs`, `core/src/assist.rs`, `studio/src/scenario_author.rs` |
| `test_ruleset_assist.py` | Gone: the older desk's rules assistant. |
| `test_pack_import.py` | `core/tests/pack_harvest.rs`, `core/src/pack.rs`, `core/src/pack_launch.rs`, `studio/src/pack_import.rs`. Gone: importing a choose-your-path book, and taking the pictures out of a PDF. |
| `test_playtest_stats.py` | `core/src/stats.rs`, `core/tests/book_stats.rs`, `core/tests/recorded_tables.rs` |
| `test_voice.py` | `core/src/voice.rs` and `core/src/desk_voice.rs` |
| `test_player_panels.py` | `core/tests/play/shipped_matrix.rs`, and the desk tests in `studio/src/tests` |
| `test_dice_web.py`, `test_commands_js.py`, `test_desk_load.py`, `tests/js/` | `studio/src/dice` is held to `dice-golden.json`; `studio/src/commands.rs` keeps the command ids, and `e2e/tests/tables/ids.rs` checks them in a browser. Gone: the older desk's own scripts. |
| `test_golden_tapes.py` | `core/tests/executor_tapes.rs` replays the same tapes. |
| `test_campaign_backup.py` | `core/tests/campaign_backup.rs`. Gone: the graph copy beside a save. |
| `e2e/tests/desks.spec.ts`, `e2e/tests/desks-voice.spec.ts` | `e2e/tests/tables/` and `e2e/tests/studio_pages.rs` open the pages that players and the GM use now. |

## The knowledge graph

The engine's state stays the authority and the graph follows it. The next version
of the graph is being built in Rust, in work of its own.

| Retired file | What checks it now |
| --- | --- |
| `test_graph.py`, `test_mnestic_parity.py`, `test_mnestic_incremental.py`, `test_ontology.py` | `core/src/evidence_walk.rs` and `core/tests/gm_context.rs` for what the AI GM may say. The live graph's own Rust tests take over: the sealed chart, reading a pack changes nothing, an unreached name is dropped, opening the barrel, the cast-off, what an NPC sees around them (two tests), the ceiling on what the skiffman may say, and keeping the evidence after the file is opened again. |
| `test_graph_quorum_memory.py`, `test_pack_provenance.py` | `core/tests/recorded_tables.rs` plays Quorum through a scripted GM and a restart. Gone: the older Quorum's own warrant rows in the graph. |
| `test_speech_grounding.py` | `ground_speech_drops_a_forbidden_name` in `core/src/provider.rs`, and `a_reply_cannot_name_what_is_still_hidden` in `core/tests/gm_context.rs` |

## Carried over later

- **The combat lock (D-033).** The older Dicebound refused to talk, read or study
  while a foe was on you. The rebuilt adventure first offered them during a fight.
  Since 2026-12-31 it asks for a quiet moment, and
  `test_nobody_talks_or_studies_with_a_foe_on_them` in `engine/tests/test_gm_hand.py`
  checks it.
