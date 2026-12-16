# Python to Rust ownership ledger

Maintained record of who decides gameplay. A row is removable only when its regression still passes with the Python caller deleted and no campaign still pins `executor: python`.

The host may assemble a snapshot, draw the faces Rust requests, and persist the campaign. It does not decide whether a Rust-pinned action is legal.

| Responsibility | Python today | Rust today | Remaining Python callers | Status | Regression | Removal criteria |
|---|---|---|---|---|---|---|
| Executor pin | `ensure_executor` records `procedure_state.executor` before the first projection | New campaigns resolve to `rust` | `procedure_play.ensure_executor` | Rust for new campaigns. Played progress with no pin stays `python` | `test_a_new_seat_is_pinned_before_its_first_projection` | No save still needs the legacy pin |
| Seat projection | `_panel_actions` for a Python pin | `offers::offers` for a Rust pin | `procedure_play.panel` | Rust once the pin is rust | `test_rust_authority.py` | Delete `_panel_actions` when no Python pin remains |
| Actor eligibility, guards, affordability, targeting | `_blocked` and `Runner._truth` for a Python pin | `offers::action_blocked` before `play` runs | `procedure_play._blocked`, `Runner.start` | Rust refuses a pinned action. Python is not called | `test_python_evaluation_stays_out_of_the_supported_lifecycle` | Delete `_blocked` when no Python pin remains |
| Procedure resolution | `Runner.start` / `resume` | `executor::apply_command` `play`, `answer`, `cancel` | `core_bridge._python_command` | Rust for a rust pin. Python for a python pin | `test_procedure_play.py`, golden tapes | Tapes and legacy saves run on Rust |
| Turn progression | `Runner.tick` | `end_turn` | `core_bridge.tick` for a Python pin | Rust for a rust pin | `test_a_logged_turn_replays_after_a_condition_expires` | Same as procedure resolution |
| Dice faces | Host draws when Rust returns `waiting_roll` | Rust names the count and sides and refuses an illegal die | `core_bridge._supply_faces` | Host supplies faces. Rust interprets them | `a_finished_roll_keeps_its_faces_on_the_receipt` | Keep the host draw. It is not a second rules engine |
| Command schema | Bridge sends schema 1 | Receipt carries `schema`, `digest`, and `id` | `core_bridge.apply_command` | Schema 1 is required. Any other schema is refused | `command_schema_is_required_and_unknown_versions_are_refused` | A new schema is an explicit version, not a silent field |
| Command identity | `procedure_commands` stores the seated spec | `command_log` on the session refuses a second tick | `session.execute_action` when `command_id` is set | Same id and payload returns the stored result. A different payload conflicts | `a_repeated_command_does_not_tick_again_and_a_changed_payload_conflicts` | P1A-22 still owns commands that carry no id, and a crash between the roll and the commit |
| Replay comparison | Host walks the action log | `replay::fingerprint`, `replay_step`, `replay_close` | `playtest_stats.replay_playthrough` | Rust returns the verdict. The lifecycle replay runs with Python evaluation disabled | `test_python_evaluation_stays_out_of_the_supported_lifecycle` | The host loop can stay. Python must not evaluate the rules inside it |
| GM prompt | `gm_prompt` reads the pending pause | Rust reports the waiting label on the receipt | `procedure_play.gm_prompt`, `gm_desk` | Host presentation | `test_automation_waits_for_a_person_then_resolves` | Move only if the prompt becomes a rules decision |
| Campaign persistence | `StateStore` | None | `engine._save`, `session.execute_action` | Host | `test_no_partial_writes_on_store_failure` | Stays on the host |
| Legacy kernel actions | `engine.kernel_action` for non-procedure rulesets | Not in this command interface | `session._execute_action_body` | Out of scope for the procedure lifecycle | Existing kernel tests | A separate migration, not this ledger's removal |

## What the independent test proves

`engine/tests/test_rust_authority.py` is on the rules-core job. With Python gameplay evaluation disabled it:

1. Pins the executor before the first projection and reads offers from Rust.
2. Refuses an unaffordable action in Rust.
3. Plays a condition, ends the turn, and ignores a second submit of the same command id.
4. Rejects the same id with a different payload.
5. Replays the log successfully.

`Runner.start`, `Runner.tick`, and `Runner._truth` raise `PYTHON_GAMEPLAY_DISABLED` while that block is active. A Python-pinned save does not enter that block and still uses the legacy executor.
