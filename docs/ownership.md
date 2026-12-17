# Python to Rust ownership ledger

This ledger records current callers. [The full Rust roadmap](plan.md) moves the host, persistence, services, clients and tooling into Rust as well as gameplay. Record the replacement, parity evidence and rollback route here before switching each responsibility. Follow M6 for legacy compatibility and approved changes to pin semantics. A row is removable only when its regression still passes with the Python caller deleted and no campaign still pins `executor: python`.

The host may assemble a snapshot, draw the faces Rust requests, and persist the campaign. It does not decide whether a Rust-pinned action is legal.

| Responsibility | Python today | Rust today | Remaining Python callers | Status | Regression | Removal criteria |
|---|---|---|---|---|---|---|
| Executor pin | `ensure_executor` records `procedure_state.executor` before the first projection | New campaigns resolve to `rust` | `procedure_play.ensure_executor` | Rust for new campaigns. Played progress with no pin stays `python` | `test_a_new_seat_is_pinned_before_its_first_projection` | No save still needs the legacy pin |
| Seat projection | `_panel_actions` for a Python pin | `offers::offers` for a Rust pin. A saved player layout that shelves both Actions and Authored actions does not offer player procedures. End turn, an open choice, and a reaction stay. The GM layout does not grant those procedures | `procedure_play.panel` passes the seat's zones and does not filter them | Rust once the pin is rust. A rust pin with no Rust core raises `EXECUTOR_UNAVAILABLE`. Playing a shelved procedure is refused and leaves state unchanged | `test_a_rust_pin_does_not_project_through_python_when_rust_is_missing`, `test_a_shelved_actions_control_is_not_offered_and_changes_nothing` | Delete `_panel_actions` when no Python pin remains |
| Actor eligibility, guards, affordability, targeting | `_blocked` and `Runner._truth` for a Python pin. A Python pin also refuses a procedure aimed at another actor | `offers::action_blocked` before `play` runs. A play command whose target is someone else is refused before the procedure starts. An unbound numeric input is refused by name before the procedure starts. A player procedure whose screen shelves Actions and Authored actions is refused before it starts | `procedure_play._blocked`, `Runner.start`. `kernel_action` still refuses that target for a Python pin. The rust path omits an unbound input instead of raising before the command | Rust refuses a pinned action, including a target other than the actor, a missing numeric input, and a shelved Actions control. Python is not called | `test_python_evaluation_stays_out_of_the_supported_lifecycle`, `test_a_procedure_aimed_at_someone_else_is_refused_by_rust`, `test_an_unbound_number_is_refused_by_rust_before_it_can_spend`, `test_a_shelved_actions_control_is_not_offered_and_changes_nothing` | Delete `_blocked` when no Python pin remains |
| Procedure resolution | `Runner.start` / `resume` | `executor::apply_command` `play`, `answer`, `cancel` | `core_bridge._python_command` | Rust for a rust pin. Python for a python pin | `test_procedure_play.py`, golden tapes | Tapes and legacy saves run on Rust |
| Turn progression | `Runner.tick` | `end_turn` | `core_bridge.tick` for a Python pin | Rust for a rust pin | `test_a_logged_turn_replays_after_a_condition_expires` | Same as procedure resolution |
| Dice faces | Host draws when Rust returns `waiting_roll` | Rust names the count and sides and refuses an illegal die | `core_bridge._supply_faces` | Host supplies faces. Rust interprets them | `a_finished_roll_keeps_its_faces_on_the_receipt` | Keep the host draw. It is not a second rules engine |
| Command schema | Bridge sends schema 1 | Receipt carries `schema`, `digest`, and `id` | `core_bridge.apply_command` | Schema 1 is required. Any other schema is refused | `command_schema_is_required_and_unknown_versions_are_refused` | A new schema is an explicit version, not a silent field |
| Command identity | `procedure_commands` stores the seated outcome, including a rules refusal, in the same transaction as the replay entry | `command_log` on the session refuses a second tick | Player desk `run_act`, GM desk `act`, and `session.execute_action` when `command_id` is set. The browser keeps one id per outstanding request in `commands.js` | Same id and payload returns the stored success or the stored refusal. A different payload conflicts. A later change to the campaign does not reopen a stored refusal. A crash before the outcome is stored leaves the id free and writes no replay entry. A rules refusal and its replay entry commit together | `test_player_and_gm_desks_keep_a_repeated_command_id`, `test_a_refused_command_keeps_its_id_when_the_table_changes`, `test_a_refused_command_and_its_replay_entry_commit_together`, `test_two_seats_keep_their_command_ids_across_a_reconnect` | A command that arrives with no id is a separate submission and is not idempotent |
| Replay comparison | Host walks the action log | `replay::fingerprint`, `replay_step`, `replay_close` | `playtest_stats.replay_playthrough` | Rust returns the verdict. A rolled-back save is absent from the log. A stale decision ticket is rejected again. The lifecycle replay runs with Python evaluation disabled | `test_python_evaluation_stays_out_of_the_supported_lifecycle`, `test_a_failed_save_is_absent_from_replay_until_the_retry`, `test_a_stale_gm_decision_is_rejected_again_on_replay` | M3 moves traversal to Rust after equivalent replay verdicts and recovery tests |
| GM prompt | `gm_prompt` reads the pending pause. A Python pin still accepts the approve words and the integer domain before resume | Rust reports the waiting label. On a rust pin, `accept_answer` accepts approve / proceed / continue and refuses any other word, and refuses a GM number outside its domain | `procedure_play.gm_prompt`, `gm_desk`. `answer` still checks those words for a Python pin | The host shows the prompt. Rust accepts or refuses the answer | `test_automation_waits_for_a_person_then_resolves`, `test_a_gm_word_and_a_gm_number_are_refused_by_rust` | M4 moves prompt delivery to Rust after private-seat and reconnect checks |
| Campaign persistence | `StateStore` | None | `engine._save`, `session.execute_action` | Host | `test_no_partial_writes_on_store_failure` | M3 requires Rust transaction, recovery, historical save and rollback tests |
| Legacy kernel actions | `engine.kernel_action` for non-procedure rulesets | Not in this command interface | `session._execute_action_body` | Out of scope for the procedure lifecycle | Existing kernel tests | M2 requires each family to pass seated parity and M6 protects old saves |

## What the independent test proves

`engine/tests/test_rust_authority.py` is on the rules-core job. With Python gameplay evaluation disabled it:

1. Pins the executor before the first projection and reads offers from Rust.
2. Refuses an unaffordable action in Rust, and keeps that refusal when the same command id is submitted again after the table can afford it.
3. Plays a condition, ends the turn, and ignores a second submit of the same command id from the session, the player desk, and the GM desk.
4. Rejects the same id with a different payload, including a refused id reused for a legal action.
5. Replays the log successfully.
6. Rolls on the campaign's stream, restores that stream when a save fails, and continues it after a reload.
7. Uses a helper's returned number, suspends a manual action across a restart, and answers a GM decision with a stable id.
8. Keeps a learned fact on the seat that learned it.
9. Moves a card and then offers the action that card grants.
10. Raises `EXECUTOR_UNAVAILABLE` for a Rust pin when the Rust core is missing, instead of listing Python actions.
11. Leaves a failed save out of the action log, then replays the successful retry.
12. Rejects a stale GM decision and a stale cancellation on replay, then applies the decision that is still open.
13. Rolls back a rules refusal when its replay entry cannot be written, and commits both when the write succeeds.
14. Keeps two seats' command ids across a reload. An intervening command does not replace the first id.
15. Refuses a procedure aimed at another actor inside the Rust command, and refuses a GM word or a GM number inside that same command.
16. Refuses an unbound numeric input by name inside the Rust command. The offer stays blocked. A repeat and a replay spend nothing and leave the condition unset.
17. Plays one blank book through a refused cost, a fact guard, a nested call, a clock, and a reaction, then reloads and replays it.
18. Omits player procedures when the saved player screen shelves Actions and Authored actions, refuses a repeat of that play with no state change, and offers the procedure again when the control is put back. A reload keeps the shelved screen.

`Runner.start`, `Runner.tick`, and `Runner._truth` raise `PYTHON_GAMEPLAY_DISABLED` while that block is active. A Python-pinned save does not enter that block and still uses the legacy executor.

A command that arrives without an id is applied once per submission and replayed as its own step. The player and GM browsers attach an id before the request. Each unanswered request keeps its id when another command is sent.

## Tools

| Responsibility | Python today | Rust today | Remaining Python callers | Status | Regression | Removal criteria |
|---|---|---|---|---|---|---|
| Site asset check | `site/check_assets.py` still reads pages, styles, and the demo, and fails when a named file is missing, empty, or outside `site/`. It also warns on vendor staleness and untracked git files | `site/asset-check` (`check-assets`) reports those same missing and outside references. `site/build_minster.py` runs it before writing the excerpt. It does not copy artwork, rewrite generated files, or compare vendor bytes | No build caller. Vendor staleness and untracked git notes stay on `site/check_assets.py`. `site/sync_vendor.py` still refreshes vendor copies | The site build runs `check-assets`. The Python checker remains. Vendor comparison has not moved | `the_published_site_matches_the_python_checker`, `a_missing_picture_is_named_with_its_page`, `a_path_that_leaves_the_site_is_reported`, `the_check_does_not_write`, `the_site_build_invokes_the_rust_checker` | Delete `check_assets.py` only after vendor synchronisation has a Rust owner and the last passing comparison is archived, including a deleted picture and a `../` reference. Keep `sync_vendor.py` until that move |
