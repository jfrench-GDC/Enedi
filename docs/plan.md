# Enedi — Full Rust platform migration and product roadmap

**Human-authored. System-driven. Player-shaped.**

The destination is a Rust implementation of every Enedi-owned executable path. That includes the engine, Studio, multiplayer server, persistence, platform services, browser behaviour, imports, integrations, tests, development tools and release pipeline. A creator must be able to install Enedi, write a game, host it, play it with friends, save it and recover it without Python. A contributor must be able to build, verify and package it without Python too.

Use native Rust for applications, services and tools, and Rust compiled to WebAssembly for browser behaviour. HTML, CSS, SQL schemas, authored data, art, configuration and declarative workflows remain in their appropriate formats. Limit generated bindings and platform launchers to unavoidable interoperation. Record each exception, its owner and why it is needed. Keep business logic out of those boundaries. Third-party tools or libraries do not justify bundling an interpreter or maintaining a second implementation.

## Where we are

Baseline [main at a7ed53e](https://github.com/jfrench-GDC/Enedi/tree/a7ed53e5200d9e74448c622c5fc916c239c1de5e). Recheck the inventory on each migration PR. `0947708` fixed the Studio import collision named in M0 item 4. Redistributable PDF fixtures are on main. The engine suite and Studio rerun are recorded on item 4.

- Of 27 catalogue profiles, 19 select builtins, three select authored families, two select declarative kernels, one selects procedures and two have no runnable engine. Only ash-ledger selects the procedure route. These counts describe dispatch, not the percentage of code complete.
- Both executors matched 461 reference tapes. The Rust core passed 39 tests. The installed wheel passed 109 focused tests with one skip. The tapes exercise start and resume. Live seats, transactions, authoring and packaging require separate proof.
- Native Studio had one failing Search authoring test. A malformed binding also raised a Python exception before Rust received the command. See the first changes below.
- The [acceptance register](acceptance/requirements.yaml) contains 60 requirements, 19 partial and 41 open. One of 64 required evidence entries is populated. Unchecked requirements include implemented work awaiting verification. The earlier roadmap marked P0-A, P0-B, 01–08 and R1–R6 as implemented. Reuse passing tests and close the remaining gaps before signing them off.
- The baseline includes 255 tracked Python files across engine, Studio, core tests, site, design, tools and CI. Count first-party JavaScript and TypeScript separately, including shop, social sync and the browser desks. Track callers and shipped dependencies alongside file counts.

## Delivery order

The M milestones below sequence the original P phases and numbered requirements. M labels are planning references. They do not replace the locked IDs or change their acceptance text. Track work by both milestone and requirement. M0 is signed off at eb0747607157c80852b5fdb6aeef80ebc04960de. M1 is signed off at 25f84b7e71181c6072c38861f51ef8e59469d6a1. M3 was signed off again at 8838b00de9fe274133be57e5400684bd3db15d78. Requirement 25 was reopened and then accepted against 1b5b811. M5 was signed off again at 704de0d26c79cb603b5ca7421147fa9ac535fbc3. M2 was signed off at e003c5f765ab32fda3b7164dbc8f5097af3f3b99. M4 and M6 were signed off at b0859409012c9863fc3f9b79f1f711ae630c7fac. M7 was signed off at fcaa68751743d0ef9f64848ca60176d1752a9bc3. M8 remains unsigned.

| Order | Deliverable | Existing work it advances |
|---|---|---|
| M0 | Repair current failures and establish reproducible evidence | P0, R1–R6, 22, 31 |
| M1 | One Rust compiler and gameplay path from a blank Studio project | P1A, 09–12, 23, 25, 29 |
| M2.0 | Mechanical neutrality and explicit authoring prerequisite | P1C, 13–21, 24, 50 |
| M2 | General mechanics and every supported catalogue family in Rust | P1C, 13–21, 24, 50 |
| M3 | Native storage, transaction boundaries, history and compatibility | 03, 08, 22, 26, 28 |
| M4 | Rust session host, multiplayer and platform services | 02, 22, 26, 53 |
| M5 | Native integrations, content pipeline, Studio and browser clients | 10, 21, 23, 27, 29 |
| M6 | Safe campaign transition and retirement of the Python runtime | R1–R6, 24, 28, 30 |
| M7 | Rust test, build, asset, quality and release tools | 01, 25–31, 50 |
| M8 | Independently verify the complete Rust distribution | 01, 50–54 |
| M9–M23 | Rules editor, Studio design, the blank-book procedures, complete games and release. See [the order](#order-and-what-can-run-together) | 32–54 and the blank-book queue |

Start measurement, compatibility fixtures and Rust test replacements in M0. Extract modules as their boundaries become testable. Storage and host work can proceed against stable command fixtures while catalogue migration continues. M0 to M7 are finished. On 2 January 2027 Justin asked for M9 to M23 to start while M8 waits for final checks. Preserve functional authoring, keyboard access, error recovery and regression testing throughout. Repeat release gates after the visual pass.

## Verification

Three levels. A local Mac run does not replace a release build, and a queued GitHub job does not replace the local milestone gate.

- **Development.** Every meaningful change runs the relevant local regression tests, compilation, and diagnostics.
- **Milestone acceptance.** Completing M0, M1, or a later milestone runs the full local `cargo enedi gate` (`python tools/agent_ci.py` up to M6) and collects the applicable acceptance evidence, with no unexplained failures. Record the exact commit SHA, the Rust and Python versions, the commands, the passed, failed, skipped, and ignored counts, and the outstanding limitations. Up to M5 that run also built and installed a Python wheel of the Rust core, which M6 removed. Recording that run does not by itself sign the milestone off. The 17 Dec 2026 run is under M0 item 5. M0 is signed off in the record after item 5. M1 is signed off in the record under M1. M3 is signed off in the record under M3. M2 is signed off in the record under M2. M5 is signed off in the record under M5. M4 and M6 are signed off in the records under M4 and M6. M7 is signed off in the record under M7. M8 is not.
- **Release acceptance.** A release candidate is built and installed independently on macOS and Windows, including packaging and cross-platform regression tests. GitHub CI keeps running asynchronously. A genuine CI failure reopens the affected requirement. Windows and macOS remain a release requirement, not a milestone gate.

The gate for requirements 01, R5, and 22 stays a local run of `cargo enedi gate` on this Mac.

## M0 — First changes for Cursor

1. **Missing input.** Add an unbound numeric input to the mark action in the Rust authority fixture before campaign construction. Confirm the offer is blocked. Submit it through session.execute_action. Today procedure_play._inputs can raise KeyError before apply_command. Make Rust return a stable refusal with the responsible field. Repeat and replay it with no spend or state change.
2. **Page 109 Search.** Studio emits a sum roll, adds Insight and compares separately against the target. The Rust importer rejects mode=sum, then rejects a roll without an inline difficulty when other steps follow. Preserve that sequence. Split the valid Search fixture from the deliberately invalid prose-cost fixture. Test a tie, a one-point miss and insufficient Light from the real editor through save, install, play and reload. The headless Studio test `tests::a_paper_search_is_built_from_the_rules_pages_and_a_new_target_changes_play` does that with the book the editor built: face 3 plus Insight 1 ties target 4 and gains the clue, target 5 is a one-point miss, and Light 0 is refused before the roll. Reload keeps each result. `mode: sum` stays.
3. **Retry identity.** Public seated retries currently succeed through host deduplication. A direct adapter retry can conflict because it rebuilds a changing view. Define stable request identity separately from execution context. Preserve atomic success and refusal storage, changed-payload conflicts, outstanding browser IDs, reconnects and replay. Result: the direct adapter retry is the stored result when the host refills an input from a resource, profile value, or track the command just changed. `RustAuthority::test_a_resource_input_refilled_after_a_spend_is_still_the_same_request` starts Light at 2, reads that balance, spends 1, and retries the same command id without spending again. A different procedure still conflicts. `a_refilled_resource_input_is_the_same_request` also rejects a different player stake. Outstanding browser ids, reconnects, and replay stay on the tests that already cover them.
4. **Test entry points.** Remove the import collision between repository and engine tools. Replace absolute-path PDF fixtures with redistributable inputs. Verify the full engine suite from its CI working directory and rerun Studio. Record failures and skips explicitly. Local run on 17 Dec 2026, macOS, from `7eb0d35`, because the Actions macOS runners were stalled. `enedi-core` was rebuilt with `maturin build --locked --manifest-path core/Cargo.toml --features python` and installed before pytest. From `engine/`, `PYTHONDONTWRITEBYTECODE=1 python -m pytest -q -p no:cacheprovider`: 1444 passed, 0 failed, 1 skipped (`tests/test_core_bridge.py::ExecutorChoiceTests::test_a_missing_core_is_an_error_not_a_fallback`, skipped because the Rust core is installed). From `studio/`, `RUNE_PERF_WARN=0 cargo test`: 336 passed, 0 failed, 8 ignored (`table::live_tests::dicebound_transport_switch_and_resume` needs the Python engine; `store::tests::live_submit_review_and_install` and `platform::tests::live_feed_reads_anonymously` need a live service; `tests::shoot_builder_screens`, `tests::shoot_ruleset_nav`, `tests::shoot_engine_values`, `tests::shoot_every_rules_page`, and `dice::appearance::tests::dump_dice_sheet` are manual captures). From the worktree root, `cargo test --locked --manifest-path core/Cargo.toml`: 46 passed, 0 failed, 0 ignored. `cargo clippy --locked --manifest-path core/Cargo.toml --all-targets --features python -- -D warnings` passed. From `engine/`, `python tools/record_procedure_tapes.py --check --executor rust`: 461/461 tapes match. The first pytest failed `tests/test_field_consumers.py::FieldConsumerTests::test_every_collection_and_step_is_consumed` (`AssertionError: Items in the second set but not the first`: schema steps `add`, `margin`, `pass`, `remember`, and `sum`). Those steps were added to the fixture so the existing set-equality assertion covers the compiler consumers; the assertion was not weakened. The first Studio run failed `tests::a_paper_search_is_built_from_the_rules_pages_and_a_new_target_changes_play` (`an invalid procedure is a compiler field error`: the prose-cost page key was `error` instead of diagnostic code `INVALID`). The availability page now uses that code. No failures left open. M0 sign-off stays open. Studio wasm check and macOS packaging were not run.
5. **Evidence.** Start with turn transactions, missing-profile recovery, pinning, seated projection, installed builds and command persistence. Bind exact test identities to requirement IDs. Require independent behavioural, negative-control and persistence cases where specified. Verify partial links too. A green lock check alone cannot close a requirement. Installed builds, and any clause that waited on a green GitHub macOS and Windows run, are proved by `python tools/agent_ci.py` on this Mac. That run does not bind a second test to one evidence category, and it does not close P1A-12. Result, local Mac, 17 Dec 2026: `rustc 1.99.1 (58cf8f9c3 2026-10-13)`, Python 3.13.2, HEAD `14358a5dbc0482b363a08d8c3f8cdc0d41c5ae55`. The working tree has uncommitted fixes, so that SHA is not the whole result. `python tools/agent_ci.py` compiled `enedi-core` (`Compiling enedi-core`, dev profile, 0.83s) and force-reinstalled `wheels/enedi_core-0.1.0-cp310-abi3-macosx_11_0_arm64.whl`. Engine pytest, cwd `engine/`: 1448 passed, 0 failed, 1 skipped. Rules pytest, cwd repo root, `PYTHONPATH=engine`: 110 passed, 0 failed, 1 skipped. `cargo fmt --manifest-path core/Cargo.toml --check` passed. `cargo test --locked --manifest-path core/Cargo.toml`: 50 passed, 0 failed, 0 ignored across the core targets. `cargo clippy --locked --manifest-path core/Cargo.toml --all-targets --features python -- -D warnings` passed. Studio `cargo test` from `studio/` with `RUNE_PERF_WARN=0`: 337 passed, 0 failed, 8 ignored. Procedure tapes: 461/461 for Python and 461/461 for `--executor rust`. `python -m tools.quality.acceptance` printed `acceptance register holds`. The gate exited 0. M0 is not signed off, and no requirement was marked complete. The checker does not execute evidence while a row is partial, so the named partial tests were run inside that engine pytest and all passed: P1A-12 `engine/tests/test_executable_fields.py`; P0-A `test_a_logged_turn_replays_after_a_condition_expires`; P0-B `test_replay_uses_the_pinned_runtime_when_the_profile_is_gone`; 02 `test_a_suspended_action_survives_restart_and_a_repeated_answer`; 03 `test_an_unknown_executor_is_rejected_and_its_pin_stays`; 05 `test_manual_and_automated_match_python`; R2 `test_a_refused_command_keeps_its_id_when_the_table_changes`; R4 `test_a_new_seat_is_pinned_before_its_first_projection`; 10 `test_the_studio_report_matches_the_host_plan_and_the_seat_offers`. Still unbound, and left unbound: 01 (no test file names it, and a unit test must not invent a historical CI result); 04 (custom faces, a condition modifier, and one-turn expiry are not one test); 06; 07 (a Rust helper return does not cover a manual helper that stays suspended); 08 (both seats, the GM, a reload, and a changed hit-point rejection are not one test); R1; R3; R5; R6. On the rows that already have one test: 03 still lacks the profile-gone replay; R2 still lacks receipt schema, digest, and an unknown schema; R4 still lacks resources, clocks, a missing core, and legacy pins; 10 still lacks a book with no procedures. 22 stays open. P1A-12 stays partial: unrelated consumers and save/reload remain open. A digest, an index, a README, or `test_field_consumers.py` does not close it. Windows and macOS release builds were not run. Follow-up after `10d28f3`, still not an M0 sign-off. 03 persistence is `test_replay_uses_the_pinned_runtime_when_the_profile_is_gone`. R2 negative control is `command_schema_is_required_and_unknown_versions_are_refused`; receipt schema and digest on play, answer, cancel, and end_turn stay unbound. R4 negative control is `test_a_rust_pin_does_not_project_through_python_when_rust_is_missing`; resources, clocks, and legacy pins stay unbound. 04 is `test_custom_faces_a_condition_modifier_and_one_turn_expiry_survive_a_reload`. 07 is `test_a_manual_helper_keeps_its_output_until_someone_continues`. 08 is `test_seated_replay_keeps_both_players_the_gm_and_a_reload`, which also rejects a changed hit-point total. R1 is `test_each_row_names_the_caller_the_owner_the_regression_and_the_removal`. R3 is `test_legacy_runner_methods_raise_while_python_gameplay_is_disabled`. R6 is `test_a_new_campaign_requires_rust_and_legacy_pins_stay`. Still unbound: 01, 06, R5, and a book with no procedures on 10. 22 stays open. P1A-12 stays partial.

**M0 sign-off.** Local Mac, 17 Dec 2026. The gate ran on `eb0747607157c80852b5fdb6aeef80ebc04960de`. `rustc 1.99.1 (58cf8f9c3 2026-10-13)`. Python 3.13.2. `python tools/agent_ci.py` from the repository root exited 0. That command rebuilt the wheel from this checkout with `maturin build --locked --manifest-path core/Cargo.toml --features python -o wheels` (`Compiling enedi-core`, dev profile, 0.86s) and force-reinstalled `wheels/enedi_core-0.1.0-cp310-abi3-macosx_11_0_arm64.whl` into that Python. Engine pytest, cwd `engine/`: 1460 passed, 0 failed, 1 skipped (`tests/test_core_bridge.py::ExecutorChoiceTests::test_a_missing_core_is_an_error_not_a_fallback`, skipped because the Rust core is installed), 5 warnings. Rules pytest, cwd repo root, `PYTHONPATH=engine`: 117 passed, 0 failed, 1 skipped (the same missing-core test). `cargo fmt --manifest-path core/Cargo.toml --check` passed. `cargo test --locked --manifest-path core/Cargo.toml`: 50 passed, 0 failed, 0 ignored (lib 9; `export_schema` and `rehearse` bins 0; `campaign_command` 14, `compare_state` 3, `compiler` 9, `executor_tapes` 1, `import_authoring` 12, `rehearsal` 2; doctests 0). `cargo clippy --locked --manifest-path core/Cargo.toml --all-targets --features python -- -D warnings` passed. Studio `cargo test` from `studio/` with `RUNE_PERF_WARN=0`: 337 passed, 0 failed, 8 ignored (`table::live_tests::dicebound_transport_switch_and_resume`, `store::tests::live_submit_review_and_install`, `platform::tests::live_feed_reads_anonymously`, `tests::shoot_builder_screens`, `tests::shoot_ruleset_nav`, `tests::shoot_engine_values`, `tests::shoot_every_rules_page`, and `dice::appearance::tests::dump_dice_sheet`). Procedure tapes: 461/461 for Python and 461/461 for `--executor rust`. After that install, `python -m tools.quality.acceptance` printed `acceptance register holds` and executed the evidence for every row marked complete. The wheel was built from `eb07476`, not from a later commit. This record is the commit after that SHA.

Complete: 02, 03, 04, 05, 06, 07, 08, 10, 22, R1, R2, R3, R4, R5, R6. 06 compiles the harbour costs, guards, and helpers on the installed wheel. R5 replays with Python gameplay evaluation disabled, takes the fingerprint and verdict from Rust, leaves a rolled-back save out of the log, rejects a stale ticket again, and walks the action log so the roller stream matches. R2's receipt test checks schema 1 and a digest on play, answer, cancel, and end turn, beside the stored-refusal test and the unknown-schema cargo test. R4's first projection takes resources and clocks from Rust, and the legacy pin and GM desk prompt stay on the host. 10's definition test keeps characters, kit, world, an engine value, seats, and book links when the book has no procedures. 22's host test covers the desks, the failed save, the stale ticket, the two seats, and a command with no id. The browser test `the browser reuses a player id, a GM id, and every outstanding id` keeps every outstanding id. It is a Playwright test, not a Python stand-in.

Still partial: 01. The locked sentence says the rules core at 3fc9fdf was green on macOS and Windows. This gate does not re-prove that GitHub run, and no test invents it. The live gate in that sentence is the local `python tools/agent_ci.py`, which passed. P0-A and P0-B stay partial. 31 stays open. Windows and macOS release builds were not run. M1–M8 are not signed off. P1A-12, P1A-09, and P1A-11 closed under M1; see that section.

## M1 — One authored game from edit to replay

M0 is signed off. These four items are the milestone. A sentence stays until the proof under it is on `main`. A test that covers part of a sentence does not close the sentence. 10, P1A-12, P1A-09, P1A-11, 25, and 29 are complete. 23 stays open. M1 is signed off in the record below.

1. **Studio source.** P1A-09 is complete on `main`. `AuthoringRoundTrip::test_the_document_ruleset_and_host_plan_keep_one_play` and `test_reopening_the_document_and_the_campaign_keeps_the_play` save a Studio `authoring_v2` document, compile it through Rust, install it, play search, and reopen the document and campaign with stable identities and the same spend. The earlier report, book-without-procedures, unknown-format, shelved-actions, and procedure-only import proofs stay on the tests named in M0. Rehearsal refusing a player play whose procedure step uses `chapter: book` is not in those evidence tests; see the landed notes and `core/src/document.rs`.
2. **One command path.** P1A-11 is complete on `main`. `TestCommandPath::test_rehearsal_and_live_play_agree_on_guard_call_interrupt_timing_and_progression` and `test_a_refused_guard_leaves_state_and_keeps_an_unrelated_offer` cover the authored scenario through `apply_command`, including expiry, a grant, a cancellation, and the next offers. Margin, payment, and modifier parity stay on the older live-parity tests. 25 is complete. `TestCommandPath::test_compile_evaluate_execute_project_and_replay_stay_separate` compiles, evaluates the sealed guard, executes through `apply_command`, and projects offers. Replay follows the recorded sequence for Search, the timing window, and Brace, including the record the host stores, and a changed event, digest, command, or id diverges. `Host.command` on a rust pin is `apply_command`. A numeric input the command already supplies is bound; a missing one is still refused. 29 is complete. `TestCommandPath::test_this_path_reads_the_rust_index_availability_and_status` reads one Rust index, one Rust offer, and one Rust status, and the rust host command does not start through the procedure runner. A legacy Python pin still projects on the host. That pin is R4, and it is not a second calculation of a rust campaign.
3. **Field coverage.** P1A-12 stays complete on its three play-level tests. `TestSchemaCoverage::test_each_executable_field_has_a_reader_an_outcome_and_a_reload` derives executable collections from the authoring schema. `TestBrokenExecutableLink::test_a_broken_executable_link_refuses_publication_and_names_the_repair` blocks publication and names the broken paths. Guidance prose still publishes nothing.
4. **Blank-project play.** `tests::a_blank_project_plays_two_seats_through_gm_restart_and_replay` builds Blank Table in the editor with Search and a separate Mark procedure, plays two seats, refuses a bad GM answer, approves Mark, reloads, and replays including the refusal. `tests::a_paper_search_is_built_from_the_rules_pages_and_a_new_target_changes_play` still passes. `mode: sum` stays.

**M1 milestone gate.** Local Mac, 17 Dec 2026. The run was HEAD `66adc969cf5669179228b2817778206d7a88d054`. That commit fixes rehearsal deck invoke: `hold_card` only when the document has non-empty decks. Its tree is `d92706b41281957c96ef5ede313492e55f5146da`, now `9b5bc3b`, after the unpushed messages gained `Testing-Change` and `Fixture-Update`. `rustc 1.99.1 (58cf8f9c3 2026-10-13)`. Python 3.13.2. `python tools/agent_ci.py` from the repository root exited 0. It rebuilt `enedi-core` with `maturin build --locked --manifest-path core/Cargo.toml --features python -o wheels` and force-reinstalled `wheels/enedi_core-0.1.0-cp310-abi3-macosx_11_0_arm64.whl`. Engine pytest, cwd `engine/`: 1476 passed, 0 failed, 1 skipped (`tests/test_core_bridge.py::ExecutorChoiceTests::test_a_missing_core_is_an_error_not_a_fallback`), 5 warnings. Rules pytest, cwd repo root, `PYTHONPATH=engine`: 117 passed, 0 failed, 1 skipped. `cargo fmt --manifest-path core/Cargo.toml --check` passed. `cargo test --locked --manifest-path core/Cargo.toml`: 60 passed, 0 failed, 0 ignored (lib 12; `export_schema` and `rehearse` bins 0; `campaign_command` 14; `compare_state` 3; `compiler` 9; `executor_tapes` 1; `import_authoring` 12; `rehearsal` 3; integration 6; doctests 0). `cargo clippy --locked --manifest-path core/Cargo.toml --all-targets --features python -- -D warnings` passed. Studio `cargo test` from `studio/` with `RUNE_PERF_WARN=0`: 338 passed, 0 failed, 8 ignored (`table::live_tests::dicebound_transport_switch_and_resume`; `store::tests::live_submit_review_and_install`; `platform::tests::live_feed_reads_anonymously`; `tests::shoot_builder_screens`; `tests::shoot_ruleset_nav`; `tests::shoot_engine_values`; `tests::shoot_every_rules_page`; `dice::appearance::tests::dump_dice_sheet`). Procedure tapes: 461/461 for Python and 461/461 for `--executor rust`. `python -m tools.quality.acceptance` printed `acceptance register holds` and executed evidence for every row marked complete. The four M1 proofs merged after `b0d3016` are included in this run. M1 is not signed off. This run left 25 and 29 open. 25 closed afterwards on a single refused command, then reopened: that replay did not follow a command sequence. 29 closed afterwards on the supported command path. 23 stays open. `rehearse` still compiles and then executes. `Host.command` on a rust pin is now `apply_command`. A number the command already supplies counts as bound. Python pins still use `_blocked`, `_reaction_choice`, and `procedures.run`, which R4 keeps on the host. Python sample execution remains for a Python pin. P1A-09 bound evidence does not rehearse a `chapter: book` player play. Requirement 22's browser test `the browser reuses a player id, a GM id, and every outstanding id` passed locally against the desk pages. Windows and macOS release builds were not run.

**M1 sign-off.** Local Mac, 17 Dec 2026. The gate ran on `25f84b7e71181c6072c38861f51ef8e59469d6a1`. `rustc 1.99.1 (58cf8f9c3 2026-10-13)`. Python 3.13.2. `python tools/agent_ci.py` from the repository root exited 0. It rebuilt `enedi-core` with `maturin build --locked --manifest-path core/Cargo.toml --features python -o wheels` and force-reinstalled `wheels/enedi_core-0.1.0-cp310-abi3-macosx_11_0_arm64.whl`. Engine pytest, cwd `engine/`: 1476 passed, 0 failed, 1 skipped (`tests/test_core_bridge.py::ExecutorChoiceTests::test_a_missing_core_is_an_error_not_a_fallback`), 5 warnings. Rules pytest, cwd repo root, `PYTHONPATH=engine`: 117 passed, 0 failed, 1 skipped. `cargo fmt --manifest-path core/Cargo.toml --check` passed. `cargo test --locked --manifest-path core/Cargo.toml`: 60 passed, 0 failed, 0 ignored (lib 12; `export_schema` and `rehearse` bins 0; `campaign_command` 14; `compare_state` 3; `compiler` 9; `executor_tapes` 1; `import_authoring` 12; `rehearsal` 3; integration 6; doctests 0). `cargo clippy --locked --manifest-path core/Cargo.toml --all-targets --features python -- -D warnings` passed. Studio `cargo test` from `studio/` with `RUNE_PERF_WARN=0`: 338 passed, 0 failed, 8 ignored (`table::live_tests::dicebound_transport_switch_and_resume`; `store::tests::live_submit_review_and_install`; `platform::tests::live_feed_reads_anonymously`; `tests::shoot_builder_screens`; `tests::shoot_ruleset_nav`; `tests::shoot_engine_values`; `tests::shoot_every_rules_page`; `dice::appearance::tests::dump_dice_sheet`). Procedure tapes: 461/461 for Python and 461/461 for `--executor rust`. `python -m tools.quality.acceptance` printed `acceptance register holds`. The four M1 items are on this tree. 23 stays open: readable rules, explanation updates, and evidence invalidation are not part of these four items. A legacy Python pin still projects on the host, which R4 requires. `rehearse` still compiles and then executes for existing callers. P1A-09 bound evidence does not rehearse a `chapter: book` player play. Windows and macOS release builds were not run. This record is the commit after that SHA.

**Requirement 25 accepted after reopening.** The first replay check covered one refusal and compared only its status. At `1b5b811`, the installed extension replays Search, the timing window and Brace using each preceding session. The host preserves the executor record. Replay checks the id, digest, command, status, events, effects, conditions and receipt. The Rust tests in `core/tests/campaign_command.rs` verify consecutive sequence numbers starting at one, including refused commands, independently of JSON key order. Removing the middle refusal fails replay even when the resulting balances agree. Detecting a truncated suffix would require an independent record of the expected length. The original M1 sign-off stands.

1. P1A-09 is complete. `AuthoringRoundTrip::test_the_document_ruleset_and_host_plan_keep_one_play` and `test_reopening_the_document_and_the_campaign_keeps_the_play` are the two evidence tests. The saved document, the Rust ruleset, and the installed host plan keep owners, actions, seats, book links, resources, fields, procedures, and values. Search spends `actor.light` from 1 to 0, and reopening keeps that spend. An unknown format and a missing format are refused. `import_checks` stays procedure-only. A step the compiler cannot lower is `NOT_EXECUTABLE` and does not publish a host plan. Rehearsal still refuses a player play whose book chapter is `book`.
2. P1A-11 is complete. `TestCommandPath::test_rehearsal_and_live_play_agree_on_guard_call_interrupt_timing_and_progression` and `test_a_refused_guard_leaves_state_and_keeps_an_unrelated_offer` are the two evidence tests. Rehearsal and `apply_command` agree on the sealed guard, the nested Glance, the Brace interruption, the before window, the tide progression, the spark grant, Wet expiry, cancelling the window, and the next offers. The refused guard leaves the opening balances and keeps Note. 25 is complete. `test_compile_evaluate_execute_project_and_replay_stay_separate` still separates compile, evaluate, execute, and project. Its replay now follows the recorded sequence for Search, the timing window, and Brace, including the record the host stores, and it rejects a changed event, digest, command, or id. `rehearse` still compiles and then executes for existing callers. 29 is complete on `test_this_path_reads_the_rust_index_availability_and_status`. It reads the Rust index, offer, and status, and a rust host command is `apply_command`. A legacy Python pin still uses `_blocked`, `_reaction_choice`, and `procedures.run`, which R4 keeps on the host.
3. Field coverage past P1A-12 is on `main`. `TestSchemaCoverage::test_each_executable_field_has_a_reader_an_outcome_and_a_reload` derives the executable collections from the authoring schema, including `conditions` and `values`. Presentation fields leave the play unchanged. A refused play is stored and reopened as that same refusal, including the sides the earlier harness skipped. `TestBrokenExecutableLink::test_a_broken_executable_link_refuses_publication_and_names_the_repair` refuses publication and names `play.procedure.steps.0.procedure`, `ghost.section`, and `check.bands.hit.consumer`. Guidance prose still publishes nothing. P1A-12 stays complete on its existing three tests.
4. Blank-project play is `tests::a_blank_project_plays_two_seats_through_gm_restart_and_replay`. The editor builds Blank Table: Insight, Light, seats Ada and Bo, Search with `mode: sum`, and a separate Mark procedure. Ada's search spends only Ada's Light. A second search at Light 0 is refused. Bo's Mark waits for the GM. `nope` is refused and the table stays unchanged. Approve marks Bo. Reload keeps the open decision, and replay matches, including the refusal. The paper-search test still passes. `mode: sum` stays.

23 stays open. Generating readable rules, updating explanations when mechanics change, and invalidating affected test evidence are not closed by items 1 or 4. 01, P0-A, and P0-B stay partial from M0 and are not part of this milestone.

## M2.0 — Mechanical neutrality and explicit authoring

Required before M2 sign-off. Follow the [TDD amendment](tdd-v1.3-m2-neutrality.md) and [source audit](mechanics-audit.md). Keep the evidence register and M0/M1 proofs intact.

- [x] Classify each implicit mechanic and assign a Rust replacement or versioned compatibility boundary. Guard against new name-based behaviour in CI. The [audit](mechanics-audit.md) classifies them. `core/tests/mechanical_neutrality.rs` fails on a game name in general code unless the file is listed with a reason, and the list can only shrink. The older games stay in `core/src/catalogue_play` as the versioned boundary until M6.
- [x] Replace catalogue-specific dispatch, fixed attributes, implicit sheet reads and fixed consequences with validated data and reusable Rust operations. Preserve old pins and prove refusal safety. All 25 playable books hold their rules as steps an author can edit, and none has code of its own (`no_shipped_book_waits_on_an_older_game`). Older pins keep their recorded results in `core/tests/recorded_tables.rs`. `test_m2_sheet_and_offers.py` and `test_shipped_matrix.py` cover refusals.
- [x] Expose the bindings and consumers in Book, Overview, Engine and Engine values. Prove editing and round-trip publication from a blank project. `an_author_can_add_every_step_and_reach_every_field`, `a_blank_project_authors_sheet_bindings_and_publishes_them` and `every_shipped_game_can_be_copied_renamed_tried_and_saved` in Studio.
- [x] Prove rename invariance, identifier collisions, parameter sensitivity and an original unseen system on the installed runtime. Compare private and public projections through retry and reload. `test_m2_number_sources.py`, `test_m2_neutrality.py`, `test_m2_hidden_outputs.py` and the original books of `test_requirement_50_regression.py`.

## M2 — Port real systems through the seated route

Use [the family inventory](native-dependencies.md). Migrate one complete player decision at a time. Capture the old behaviour, reuse the Rust catalogue where equivalent, connect the compiler, offers, targets, spend, outcomes, private grants and replay, then switch the new-campaign route. Preserve legacy pins. Avoid family-specific branches when a general authored operation can express the rule.

| Wave | Families | First decisive proof |
|---|---|---|
| 1 | Dicebound | Change a die face, roll, spend Vision, inspect the seal, grant one seat knowledge, recall, equip, strike, react and reload. Check the other seat and sealed barrel. |
| 2 | Ember, BRP, Call of Cthulhu, Fate and Contextbound | Sheet modifiers, bonus and penalty dice, opposed degrees, invocations and point costs |
| 3 | d20, Fifth, Fourth, OSR, Tiny, ICRPG, GURPS and ORE | Targeted checks, combat, supplies, injury, recovery and progression |
| 4 | FitD, Gumshoe, Amber, Storyteller, Vampire, World of Darkness and Year Zero | Stress, clue pools, powers, exploding dice, cancellation, pushes and retained results |
| 5 | Quorum, Relay Compact and Lantern Struggle | Frame sealing, drift, win conditions, card commitments, icon cancellation and hand privacy |

- [x] Resolve live offer restrictions on family instruments, repeat rolls, explosions and non-self targets without weakening permission or visibility checks. `test_m2_live_offers.py`, `test_requirement_18_dice.py` and `test_m2_strike.py`.
- [x] For each supported profile prove actual Rust routing, seeded success, miss, refusal, interruption, retry and reload with Python evaluation disabled. Compare legal actions, visible and hidden state, effects and history. Classify non-runnable books explicitly. Add a CI failure for an unclassified profile or fallback. `test_shipped_matrix.py` plays all 25 playable books at a real table with no Python and compares what each seat may see. It names the two books that are only for reading, and a book in neither list fails.
- [x] Run CP-01 through CP-09 on the installed runtime. Verify original dice, deckbuilding and cooperative projects alongside Dicebound.

**Requirements 13 to 20 and 50 signed off.** Signed off by the product owner on 28 Dec 2026, for the version that reached `main` in `960e900`. Each entry in the [acceptance register](acceptance/requirements.yaml) names the tests that prove its clauses. The gate ran on Linux on the files of `eca9da3`, the commit that was merged. `rustc 1.99.1 (58cf8f9c3 2026-10-13)`. Python 3.13.18. Each step of `python tools/agent_ci.py` ran as its own command, several at a time, and each exited 0. The register entries were added after that run. The two journey tests for requirement 14 then moved, unchanged, into `engine/tests/test_requirement_14_resources.py`, so that one file proves all nine clauses.

| Check | Result |
| --- | --- |
| Engine pytest from `engine/` | 2,597 passed, 0 failed, 2 skipped |
| Rules pytest with `PYTHONPATH=engine` | 1,038 passed, 0 failed, 2 skipped |
| Core `cargo test` | 416 passed, 0 failed |
| Studio `cargo test` | 393 passed, 0 failed, 20 ignored |
| `python engine/tools/record_procedure_tapes.py --check` and again with `--executor rust` | 461 of 461 matched on each executor |

That sign-off left M2 itself open. The items above were still unticked, and the built-in games kept rules code of their own.

**M2 signed off on 30 Dec 2026.** The version is `e003c5f765ab32fda3b7164dbc8f5097af3f3b99`, the merge of #71 into `main`. The product owner was told that milestone sign-offs stayed with them, and answered "No, just automate everything" that day. That answer hands over the sign-off itself, so this record is made under it, now that every requirement and check has passed. The acceptance run alone does not sign M2 off. The product owner has not reviewed this version and can reopen M2. On 29 Dec the product owner decided that M2 would also need every shipped game rebuilt as editable data, and #71 finishes that.

On Linux, `python tools/agent_ci.py` from the repository root exited 0 on that commit. `rustc 1.99.1 (58cf8f9c3 2026-10-13)`. Python 3.13.18. The run compiled `enedi-core`, built its wheel and installed it before any test.

| Check | Result |
| --- | --- |
| Engine pytest from `engine/` | 3,147 passed, 0 failed, 4 skipped |
| Pytest files that compile Studio | 5 passed, 0 failed |
| Rules pytest, `core/tests` | 29 passed, 0 failed |
| Core `cargo test`, with rustfmt and clippy clean | 631 passed, 0 failed |
| Browser desk `cargo test` in `web/` | 54 passed, 0 failed |
| Studio `cargo test` | 475 passed, 0 failed, 24 ignored |
| Procedure tapes, on Python and with `--executor rust` | 461 of 461 matched on each |

The four skips are a missing footstep sound, the Studio journey that Studio itself sends, a parity case the native host already covers, and the check for an absent Rust core. The push of the merge commit to `main` ran GitHub's checks on `e003c5f` itself, and all passed, including the browser tables in Chromium, Firefox and WebKit, the Windows jobs, and the macOS rules, engine and Studio runs with the package.

Limits at this sign-off. Campaigns saved on the old rules of these games are refused and left unchanged. `core/src/catalogue_play` stays for the recorded older pins until M6. The rest of the [additional procedure catalogue](blank-book-procedures.md) waits until the other milestones are done. No person reviewed #71. Of the two automatic code reviewers, one found it too large and the other had no quota left.

**Correction, 30 Dec 2026.** The rebuild at `e003c5f` was incomplete in one respect that this record did not say. Playing the rebuilt adventures with real local models, later the same day, showed that the AI GM had lost what the old built-in games gave it. It did not ask the knowledge graph what the scene or a character may know, it was told no foes, health or counters, a typed line changed nothing at the table, and an author's own words after a press never reached the players. The tests used a stand-in model, so they did not show it. The locked wording of requirements 13 to 21, 24 and 50 names none of this, and their evidence still holds, so the sign-off is left in place. The pull request that adds this paragraph restores those parts for every written game. The AI GM's reading of a typed line still depends on the model, and a model can still invent small details.

### After the current M2 routes land

The M2 routes are signed off, so the [blank-book playable games queue](blank-book-playable-games.md) is open. [M9 to M23](#m9-to-m23--after-the-port) give every row in it a milestone, and the [procedure audit](procedure-audit.md) says what each one already has. The queue sequences the remaining Studio procedures, separates named travel from eight forms of board movement, and defines the seated proof for each. The [additional procedure catalogue](blank-book-procedures.md) covers setup through campaign carryover, including hidden decisions, alternative turn structures and author-defined endings. The [32-game stress test](blank-book-stress-test.md) adds decision-level cases and eight workstreams. The [boss campaigns](blank-book-boss-campaigns.md) and [ten further campaign tests](blank-book-campaign-tests.md) extend the review to 44 titles and rulesets. [Solitaire and programmed movement](blank-book-solitaire-and-programs.md) add five comparisons, bringing the total to 49.

The [BGG Top 100 register](blank-book-bgg-top-100.md) adds a dated comparison with overlapping titles and six extensions. The [RPGGeek Top 100 register](blank-book-rpggeek-top-100.md) adds eight extensions and three RPG playthroughs. The [BGG Card Game review](blank-book-card-games.md) adds a separate ranked 100, trading and living card game tests and eight extensions. The [wargames and miniatures review](blank-book-wargames.md) adds 100 ranked decisions, eleven extensions and playable briefs for three miniature systems and a linked campaign. These plans leave milestone sign-offs and locked requirements unchanged.

## M3 — Native persistence and compatibility

- [x] Transfer StateStore, Archive, SQLite migrations, content versions, campaign snapshots, command identities, pending prompts, event logs and replay traversal to Rust. Keep the current database readable. Give each campaign one writer during transition.
- [x] Commit gameplay state, randomness, outstanding choices, receipt and replay entry atomically. A refusal must leave gameplay unchanged and retain its recorded outcome. Simulate a crash at each write boundary, concurrent requests, duplicate receipts and disk failure. A retry must commit once.
- [x] Cover deleted or replaced source profiles, old database schemas, unknown versions, multiple seats and archived histories. Make verified backups and rehearse rollback on copies. Compare old and new recovered state, private knowledge, RNG position, offers and transcripts.
- [x] Move graph mirror and memory integration behind Rust adapters. A missing optional mirror must never change the authoritative result.

**M3 signed off again on 23 Dec 2026.** The M3-only revision is `8838b00de9fe274133be57e5400684bd3db15d78`. It includes the fixes in `26b91b5`. The earlier sign-off missed two cases. A second request could report success inside a transaction that another thread then rolled back. Opening an isolated Archive could create tables in a database whose schema was newer than the engine supported.

The host now serialises requests on the shared store from receipt lookup through settlement. Rust refuses access to a held write from another thread. Store and Archive both check the schema before migration. The regression tests in `engine/tests/test_m3_persistence.py` prove that a successful command survives a competing rollback, reopens with one receipt and replay entry, and retries without a second heal. They also check an unaffected campaign, direct native access from another thread, byte-for-byte preservation of a newer file and successful opening at the supported version. The original two cases failed before the fix. All three tests passed 30 times each on the merged revision.

The full local Mac run on the M3-only revision used an isolated checkout, Python 3.13.2 and `rustc 1.99.1 (58cf8f9c3 2026-10-13)`. From the root, `python tools/agent_ci.py` exited 0. It compiled `enedi-core` with `maturin build --locked --manifest-path core/Cargo.toml --features python -o wheels` and force-reinstalled `enedi_core-0.1.0-cp310-abi3-macosx_11_0_arm64.whl` in the verification environment.

| Check | Result |
| --- | --- |
| Engine pytest from `engine/` | 1,948 passed, 0 failed, 1 skipped, 5 warnings |
| Rules pytest with `PYTHONPATH=engine` | 524 passed, 0 failed, 1 skipped |
| `cargo test --locked --manifest-path core/Cargo.toml` | 130 passed, 0 failed, 0 ignored |
| Core rustfmt and Clippy with `--all-targets --features python -- -D warnings` | Both passed |
| Studio `RUNE_PERF_WARN=0 cargo test` with the gate interpreter | 341 passed, 0 failed, 10 ignored |
| `python engine/tools/record_procedure_tapes.py --check` and again with `--executor rust` | 461 of 461 matched on each executor |
| `python -m tools.quality.acceptance` | Acceptance register holds, including requirement 22 browser evidence |

A separate local run with the M2 integration at `115007d6fa90da33f67b495ebb36d26988245f9c` also passed the gate and acceptance register. It had 2,003 engine, 579 rules and 131 Rust tests passing.

Both pytest suites skip the missing-core case when the Rust extension is installed. Studio ignores seven manual captures and three live integration tests. This was a persistence fix with no UI or authoring changes. Requirements 26 and 28 remain partial for the reasons below. Cross-platform release packaging remains separate.

**Original M3 sign-off.** Local Mac, 21 Dec 2026. The independent re-review ran on `25d8e822cd2b75f767238345420c9e745139bc3a`. `rustc 1.99.1 (58cf8f9c3 2026-10-13)`. Python 3.13.2. `python tools/agent_ci.py` from the repository root exited 0. It rebuilt `enedi-core` (`Compiling enedi-core`, 1.12s) and force-reinstalled `wheels/enedi_core-0.1.0-cp310-abi3-macosx_11_0_arm64.whl`. Engine pytest, cwd `engine/`: 1905 passed, 0 failed, 1 skipped, 5 warnings. Rules pytest: 519 passed, 0 failed, 1 skipped. `cargo fmt --manifest-path core/Cargo.toml --check` passed. `cargo test --locked --manifest-path core/Cargo.toml`: 92 passed, 0 failed, 0 ignored (lib 28; bins 0; `campaign_command` 18; `compare_state` 3; `compiler` 9; `executor_tapes` 1; `import_authoring` 23; `live_timing` 3; `mechanical_neutrality` 1; `rehearsal` 6; doctests 0). `cargo clippy --locked --manifest-path core/Cargo.toml --all-targets --features python -- -D warnings` passed. Studio `RUNE_PERF_WARN=0 cargo test`: 341 passed, 0 failed, 10 ignored. Procedure tapes `--check` and `--executor rust`: 461/461 each. `python -m tools.quality.acceptance` printed `acceptance register holds`. The four M3 items are on this tree. This record is the commit after that SHA.

The live host opens one Rust connection, refuses Python SQL writes on that connection, saves and reopens, migrates older files, imports a campaign document through the Rust store, and walks replay through `replay_traverse` while the host still applies each logged command. Host crash injection uses the same native `commit_receipt` path as live success. A missing native store cannot open a live campaign or archive file. Content revision, campaign evidence, and the graph mirror do not fall back to Python when the native path fails. 03 and 08 persistence evidence runs on a live file. Multi-seat recovery compares the Archive digest.

R5 host apply stays outside M3: locked R5 says the host still walks the action log so the saved roller stream stays intact. M4 session orchestration and prompt delivery stay outside M3: M4 owns “Replace Python CLI, server, session orchestration, GM desk backend and Studio host process management.” Requirement 26 stayed partial at that point: the locked sentence is “Reduce Python gameplay integration to a thin host adapter.” Requirement 28 stayed partial at that point: the locked sentence is “Consolidate saving, loading, importing, migration and version handling.” M5 still owns YAML and JSON import, PDF extraction, and pack conversion.

Limitations as they stood at that sign-off, before M6 removed the Python code they name: `:memory:` Python SQLite remains when the native module is absent. Concurrent retry is two threads on one store. `rewrite_action_state` and `install_abort_trigger` remain named native write APIs for tests. Python `StateStore` and `Archive` SQL writers remain for the missing-native `:memory:` path. Requirement 22 keeps the stale ticket and an HTTP serve reconnect on a live file. A claimed seat stays attached only while it holds `/api/stream`. Claiming a seat does not attach it. The GM desk holds that stream too. Dropping the last GM stream detaches `TABLE_CONNECTION`. Dropping the last stream, or finishing ordinary HTTP with no stream, detaches that connection without releasing the claim. Other R5 host tests still open `:memory:`. Catalogue gameplay and import stay on Python, so requirements 26 and 28 were partial then, and M2 was unsigned. The missing-native `:memory:` path is the M6 adapter retirement, not a live-file write.

| Area | Evidence so far | Remaining work after sign-off |
|---|---|---|
| Storage and replay | The live host keeps one Rust-owned connection. Snapshots, graph deletions, versions, migrations, Archive, and command identity write through that handle. A missing native store refuses a file-backed `StateStore` or `Archive` instead of writing through Python. A live native connection refuses Python SQL writes. Campaign import writes through the Rust store. `:memory:` still opens Python SQLite only when the native module is absent. `replay_playthrough` applies each logged command, then `replay_traverse` returns the verdict. Playtest inspection reads run on the Rust store. | R5 requires the host walk: `docs/acceptance/requirements.yaml` R5 says the host still walks the action log so the saved roller stream stays intact, and `test_replay_keeps_the_roller_stream_while_python_gameplay_is_disabled` applies each logged command before `replay_traverse`. M4 replaces session orchestration and prompt delivery. Do not move that apply loop off the host for M3. M6 owns retiring the Python adapter. |
| Transactions | Native refusals record the outcome and leave gameplay unchanged. The receipt, replay entry, and command identity commit in one native write. Host crash injection uses that same `commit_receipt` path. A crash after the campaign write, the receipt, or the identity row leaves the previous campaign, log, and identity. A crash after a waiting-row update or a `session_host` write leaves the parked command and the previous presence. A live parked command that crashes inside `atomic_play` keeps the waiting row. A killed writer that dies after the campaign, receipt, identity, waiting, or `session_host` write leaves the previous campaign, log, identity, parked roll, or presence. A kill with no crash hold, including an open write and a write loop that holds the native transaction after the in-write marker, leaves the last committed campaign. A killed parked finish retries once after reopen. A transcript or version write failure leaves the other campaign alone. Stale sequences and changed or unknown pins are refused. A real disk write failure restores the live roller and unpublished results. A raced retry of the same command id stores one effect. A retry after a crash commits once. Schema 4 records the `session_host` table. A schema 3 file migrates and keeps the campaign. | Keep this crash evidence on the native writers after any later host move. |
| Recovery | Historical Unicode revisions keep the Python digest. Version timestamps are ISO UTC and older unix stamps are rewritten on open. Backup runs `PRAGMA integrity_check` through the native probe, including the Mnestic sidecar. Restore probes the destination sqlite and sidecar after the copy. Both readers recover the same multi-seat history after the profile is deleted and replaced, including private knowledge, offers, transcript, pending choice, next roll, Archive digest, and continued play. 03 and 08 persistence evidence runs on a live file. | Keep this recovery evidence on the native readers after any later host move. |
| Graph and memory | The live host opens a Rust SQLite graph sidecar. Removals and knowledge sync. Absent, failing, and recovered mirrors leave the same SQLite history. Play evidence walks the committed campaign in Rust. A lagging mirror still does not decide what a person may hear. Native revision, evidence, and mirror failures raise instead of falling back to Python. | Keep the evidence walk on the committed campaign after any later host move. |

**Historical gate run, sign-off withdrawn.** Local Mac, 18 Dec 2026. The gate ran on `82c70d878f499a8d44cf58479efa7aa470f60319`. `rustc 1.99.1 (58cf8f9c3 2026-10-13)`. Python 3.13.2. `python tools/agent_ci.py` from the repository root exited 0. It rebuilt `enedi-core` with `maturin build --locked --manifest-path core/Cargo.toml --features python -o wheels` and force-reinstalled `wheels/enedi_core-0.1.0-cp310-abi3-macosx_11_0_arm64.whl`. Engine pytest, cwd `engine/`: 1487 passed, 0 failed, 1 skipped (`tests/test_core_bridge.py::ExecutorChoiceTests::test_a_missing_core_is_an_error_not_a_fallback`), 5 warnings. Rules pytest, cwd repo root, `PYTHONPATH=engine`: 118 passed, 0 failed, 1 skipped. `cargo fmt --manifest-path core/Cargo.toml --check` passed. `cargo test --locked --manifest-path core/Cargo.toml`: 68 passed, 0 failed, 0 ignored (lib 18; `export_schema` and `rehearse` bins 0; `campaign_command` 16; `compare_state` 3; `compiler` 9; `executor_tapes` 1; `import_authoring` 12; `rehearsal` 3; integration 6). `cargo clippy --locked --manifest-path core/Cargo.toml --all-targets --features python -- -D warnings` passed. Studio `RUNE_PERF_WARN=0 cargo test`: 338 passed, 0 failed, 8 ignored. Procedure tapes `--check` and `--executor rust`: 461/461 each. This run predates the Studio lockfile change in `489fc32`. Repeat the full gate on the implementation submitted for acceptance.

## M4 — Native hosting and platform services

- [x] Replace Python CLI, server, session orchestration, GM desk backend and Studio host process management. Preserve join links, LAN play, authentication, authorisation, lobby, saved sessions, reconnect, streaming, cancellation and shutdown. Keep secrets and unrevealed facts out of player payloads, logs and accessibility output.
- [x] Move accounts, permissions, catalogue publication, package delivery, ownership, entitlement checks, shop and social sync service logic to Rust. Inventory platform/functions/shop and platform/functions/socialsync explicitly. Retain compatible schemas and signed request contracts. Test duplicate callbacks, rejected requests and restoration using test providers.
- [x] Prove a native Studio host and two independent clients can reconnect across a restart with one pending decision and one failed save. Verify transcript, turn order, idempotency and exact per-seat visibility.

**M4 signed off on 31 Dec 2026.** The product owner signed `b0859409012c9863fc3f9b79f1f711ae630c7fac`, the merge of #87 into `main`, together with M6. The gate run is the one recorded under M6. Requirement 53 and the status of 26 are in the [acceptance register](acceptance/requirements.yaml).

- **Hosting.** `enedi_host` is the only table server. It serves the player's and the GM's desks, join links, LAN play, seats, streaming, cancellation and shutdown for every kind of table. Presence is saved with the campaign. Two clients come back after a restart with one pending GM decision and one failed save, and the transcript, turn order, command ids and what each seat may see stay the same. The `live-tables` job plays this in Chromium, Firefox and WebKit.
- **Rules.** Shipped games, people's own books and people's older copies of shipped rulebooks all play in Rust. `core/src/gm_desk.rs` decides the GM's desk for all of them. A save that only the Python rules could play is refused with a plain message, and its file is left unchanged.
- **Requirement 26.** It is complete: M6 took the Python rules, server and connector out in #87. `test_requirement_26_an_attached_rules_table_plays_saves_and_restarts_without_python` puts a trap where the interpreter would be, and nothing touches it. The app for the Mac holds `enedi_host` and no Python.
- **Shop and social sync.** The inventory is [m4-platform-inventory.md](m4-platform-inventory.md). Requirement 53 is complete. It has passed `tools/check-shop.sh` on a temporary copy of the live store, and the new shop and social feed functions went live on 29 December 2026. On 30 December 2026 the product owner took a scenario from submission to an installed copy on the live shop.

## M5 — Integrations, content and clients

M5 is signed off in the record below. An independent review of `b679ccd` and a second look at the fixes found thirteen problems, which are fixed with a test for each behaviour. The reviewer then confirmed the first signed commit. Requirements 21, 23, 27 and 28 each bind one test in `engine/tests/test_m5_requirements.py`, which runs the Rust proofs that name the requirement.

- **AI, voice and media.** Rust builds the GM prompt, applies what a model proposes through the same checks as a person, and transcribes speech. A table with no model plays to its ending. A scenario's ending place now closes the story once no aim that a seat can see is open. The story is lost when none of those aims was met, and an ending that is reached stays. The player who spoke, or the GM, can stop a model's reply: the line stays, and a late reply is dropped. The browser microphone asks for permission, and it can be cancelled, refused and tried again.
- **Content.** One reader and one writer serve the desktop, the browser and `enedi_content` in a terminal. A stale or failed save changes nothing. A PDF import names the text that it could not place.
- **Studio.** The browser build of Studio replaces `app.html`, `rules.html` and `editor.html`. The model is split by subject into `studio/src/model`. A rule written in the Book moves into Engine, and the Book reads it back.
- **Stats.** Replay plays a game again on the engine that ran it. A catalogue game plays again in Rust, and a live table says that its dice were live.

What stays open by design: the table does not play a scene's sound triggers, so Studio refuses to save them and says so. A Book entry whose roll shape Engine cannot express stays in the Book.

- [x] Port AI provider adapters, GM assistance, context assembly, voice transcription, speech, audio and media orchestration. Exercise missing models, offline use, cancelling, retries and provider failure. A complete human-led game must work without AI. Provider output cannot author authoritative state or bypass validation.
- [x] Move scenario and rules authoring, YAML and JSON import/export, PDF extraction, pack conversion, asset handling, publication and validation to Rust. Prove semantic round trips, credits, stable references and actionable diagnostics for unsupported inputs.
- [x] Remove interpreter discovery and Python subprocesses from Studio. Replace browser desk, demo and site application logic with Rust/Wasm where it runs in the browser. Keep semantic markup and styling. Use shared Rust types for client protocols and isolate platform-specific bindings. Test supported browsers, assistive input, offline failure and version mismatch.

The third item was open at the sign-off, because Studio still started an interpreter for catalogue games. It closed when the last of those tables, a save on the Python rules, began to be refused instead.

**M5 signed off again on 29 Dec 2026.** The product owner signed `704de0d26c79cb603b5ca7421147fa9ac535fbc3`, which merged into `main` in #48. It covers what came after the first sign-off: the M2 fixes merged from #49, number sources on native tables and in Try It, tables that slowed down with every action, authored actions and sheet numbers on native tables, and a Studio desk that could lose the reply to an action.

On Linux, `python tools/agent_ci.py` from the repository root exited 0 on `a22e7c0473c92d1b68cbf1fc8aab5618a6089856`. Engine pytest: 2631 passed, 0 failed, 2 skipped. Rules pytest: 1038 passed, 0 failed, 2 skipped. Core: 527 passed, 0 failed. Studio: 431 passed, 0 failed, 19 ignored. Procedure tapes: 461/461 for Python and 461/461 for `--executor rust`. The signed commit is the one after it and changes only Studio, whose tests were run again: 432 passed, 0 failed, 19 ignored. On the signed commit GitHub passed the browser tests in Chromium, Firefox and WebKit, the Windows and macOS rules core jobs, and the macOS Studio run that builds the package. `enedi-check` failed on the pull request for six older commits, which a comment on #48 lists.

The branch moved onto the rewritten history of #49 on 28 Dec 2026. The first signed commit, `2aca611`, is `e4e886a` in `main`, with the same files.

**Original M5 sign-off.** Signed off by the product owner on 28 Dec 2026, on `2aca6116edcf1ba6d18c33111f8458b36af2b8b9`. `rustc 1.99.1 (58cf8f9c3 2026-10-13)`. Python 3.13.18. On Linux, `python tools/agent_ci.py` from the repository root exited 0. Engine pytest: 2605 passed, 0 failed, 2 skipped (`tests/test_core_bridge.py`, skipped because the Rust core is installed, and `tests/test_m2_studio_journeys.py`, where Studio sends the book). Rules pytest: 1017 passed, 0 failed, 2 skipped. Core: 515 passed, 0 failed, with rustfmt and clippy clean. Studio: 429 passed, 0 failed, 19 ignored. Procedure tapes: 461/461 for Python and 461/461 for `--executor rust`. Browser tests in Chromium, Firefox and WebKit: 27 Studio pages, 51 desks and 9 live tables passed. GitHub passed every check on that commit, and its macOS Studio run passed its tests and built the package. This record is the commit after that SHA.

## M6 — Retire the interpreter safely

- [x] List every historical executor and save version. A save that needs the Python rules is refused with a plain message, and its file is left unchanged. Never silently re-pin an existing campaign. Keep recorded results of the Python rules as fixed expected values for the Rust tests.
- [x] Remove Python runtime paths, PyO3 bindings, wheel installation, bundled interpreter, requirements files and fallback launchers after their final consumers migrate. Verify the macOS packaging scripts and all supported distribution targets. A separate legacy executable cannot remain a hidden runtime dependency.

[Save versions](save-versions.md) lists every executor and every form of the save file, and `core/tests/save_versions.rs` tries them all. The recorded results are in `core/tests/recorded*`, `engine/tests/golden` and `engine/tests/fixtures`. The Python rules, the PyO3 bindings, the wheel, the requirements files, the Python server and the older browser desks are gone. The app package holds `enedi_host` and no interpreter, and its build copies only the files named in `packaging/content-allowlist.txt`. [The ownership ledger](ownership.md) names the Rust owner of each part, and [the retired Python tests](python-test-retirement.md) the replacement of each test. `engine/tests/test_nothing_left_over.py` holds R3, R4 and 30.

**M6 signed off on 31 Dec 2026.** The product owner signed `b0859409012c9863fc3f9b79f1f711ae630c7fac`, the merge of #87 into `main`. Every GitHub check passed on that commit on Linux, macOS and Windows, and the Mac app was built from it as `v0.1.0-build.416`.

**M6 gate run, 30 Dec 2026.** On Linux, `python tools/agent_ci.py` from the repository root exited 0 on `8e1a6115b6bd00d4162e49d7934ea026e79496da`. `rustc 1.99.1 (58cf8f9c3 2026-10-13)`. Python 3.13.18, which runs the tests and holds no rules. Website: 6 passed. Engine pytest: 663 passed and 1 skipped, with 8,287 subtests. The skipped one plays a book that Studio's own tests send to it, and it ran inside those. Core: 679 passed. Studio: 504 passed, 27 ignored: 24 draw pictures for a person to look at and 3 ask the live services. Requirement tests of M5: 4 passed. None failed. `main` at `bbbc5e5`, with the live knowledge graph, was merged afterwards in `99a3ebe`. There the core tests, core clippy and `python -m tools.quality.acceptance` passed again.

Limits of this run: it did not build the Mac app. GitHub's Mac machines built and tested it after the merge. The files that go into the app were copied here by the allowlist, held no Python, and started a table.

## M7 — Port the tools that build and verify Enedi

- [x] Port engine scripts, core and host integration tests, tape recording and replay, Studio catalogue generation, design-system generation, site builds, asset checks and vendor synchronisation to Rust. Preserve existing examples, artwork, generated formats and licences.
- [x] Replace Python quality checks, acceptance and lock validation, evidence collection, visual comparison and CI artifact generation. Port first-party browser test logic and remaining Node application scripts. Workflow YAML may invoke Rust commands directly.
- [x] Compare both toolchains on passing and deliberately failing fixtures. Prove missing IDs, skipped tests, reused evidence, altered requirements and broken outputs still fail. Preserve all 461 reference cases and expand the suite. Do not delete a test because its implementation language changed.
- [x] Replace each wheel-era gate with equivalent native and packaged checks through the acceptance process. Archive the last passing comparison before removing the old toolchain. Audit direct, transitive, build-time and packaged dependencies.

**Progress on 31 December 2026.** Everything above is done.

- **Tools.** `cargo enedi` checks quality, acceptance, contrast and pictures, and runs the gate. `cargo enedi-assets` makes the design guide, website art, app icon and packaged content. No Python is left in the repository, and no workflow sets it up.
- **Tests.** `core/tests/play` plays the tables that the pytest files played, and [python-test-retirement.md](python-test-retirement.md) names what checks each retired file now. `e2e/` drives Chromium, Firefox and WebKit from Rust. All 461 reference tapes match in `core/tests/executor_tapes.rs`.
- **Comparison.** [m7-comparison.md](quality/m7-comparison.md) keeps the last run of old and new side by side, on good inputs and on broken ones. It also found three faults that no test noticed, and `core/tests/play/limits.rs` now catches them.
- **Dependencies.** [native-dependencies.md](native-dependencies.md) holds the audit of all seven lock files. No package brings or starts Python or Node.
- **Still JavaScript.** The shop and social functions, under the [approved exception](#m8--definition-of-a-complete-port) in M8.
- **Requirements.** The test of 30 now also covers every tool, program and script, and finds a use for each. The three scripts of the older homepage demo went with its repair, and 30 is complete. 01 stays partial, because its text asks for a gate run on the product owner's Mac.

**M7 gate run, 31 Dec 2026.** On Linux, `cargo enedi gate` from the repository root exited 0 on `8a1b048367005f4e5214975c3d2acc4c05f7ff73` after 15 minutes. `rustc 1.99.1 (58cf8f9c3 2026-10-13)`. No step uses Python. The tests of the shop and sync functions start Node, as Neon does, and ran on a real Postgres. Website: 20 passed. Tables: 577 passed, 2 ignored, which play a book that Studio's own tests send to them and ran inside those. Core: 722 passed. Studio: 506 passed, 28 ignored, which draw pictures for a person to look at or ask the live services. Proofs of M5: 4 passed. None failed. A browser test that plays the homepage's demo to a lost game was added afterwards and passed in the three browsers.

Limits of this run: it did not run on a Mac or on Windows, and it did not build the Mac app.

**M7 sign-off.** Signed off by the product owner on 1 Jan 2027, on `fcaa68751743d0ef9f64848ca60176d1752a9bc3`, the merge of pull request 103. The full gate is the Linux run above. The commits after it changed the homepage's demo and its tests, how the checker reads older commits, the Ubuntu version of the browser jobs and zbus. All 13 of the repository's checks passed on their last commit, `9cdd9ae135b77cccc1c9b90d0f6c173db8e76748`. On main the Mac tests passed as well, and the job that packages the Mac app failed, because GitHub's build cache drops the files of the speech library. The change that carries this record mends that job. The gate has not run on a Mac. Requirement 01 stays partial for that, and it is part of M8.

## M8 — Definition of a complete port

- [ ] From clean macOS and Windows runners with no Python or Node installed, build, test, generate assets and documentation, package and launch. Run the applicable headless server, quality and browser checks on clean Linux CI. Check process launches and release contents for interpreters, scripts, bridges or hidden fallback dependencies.
- [ ] Install on a machine without developer tools. Create a ruleset and scenario, publish and install a package, play solo and with a human GM and two seats, interrupt, restart, replay, export and reopen. Verify optional provider features separately. Restore a legacy campaign and demonstrate rollback.
- [ ] Publish a commit-specific inventory of remaining non-Rust files, allowed interoperation, supported profiles, migrated callers, test results, skipped cases and package manifests. Fail CI on a new unclassified executable path. No first-party gameplay, service, client or tool implementation may depend on a Python or Node runtime, except as the approved exception below allows.
- [ ] Obtain independent acceptance against the original requirements and approved successors. Record release evidence for each platform. Only then declare the Rust port complete.

**Approved exception: the shop's hosting layer.** The `shop` and `socialsync` functions under `platform/functions` may run on Node, because Neon hosts them and cannot run a Rust program there. They may only receive requests, check sign-in tokens, and pass data to and from the database, the file store, the AI review service and the social networks. Every shop and feed decision stays in Rust. The checks that start these functions may use Node too. Nothing under this exception ships in the app, and the clean Mac and Windows builds must still pass with no Node installed. It is reviewed before the public launch, or sooner if Neon adds Rust.

The product owner approved this wording on 1 January 2027. `enedi-check` holds the exception to these functions, their checks and Node.

**Progress on 31 December 2026.** M8 is open. The parts that do not wait for M7 are done.

- **Inventory.** [non-rust-files.toml](non-rust-files.toml) names every file in another language that can run, why it is there, and whether it stays or leaves with M7. `enedi-check` fails on a file that is not in it, on a line whose file is gone, and on an interpreter started by a file that is to stay. The Quality workflow publishes the list for each commit. `enedi-check inventory --complete` also fails while anything still waits for M7, and is for the final acceptance.
- **Installed app.** `core/examples/installed_app.rs` takes a finished `Enedi.app` or the Windows folder, lists its files with their digests, and refuses scripts, interpreters and other programs. It then plays the journey above with the app's own table host, no environment of the checkout, and a trap for every interpreter name. The Studio workflow runs it on the Mac and Windows packages it built and publishes the reports, and `core/tests/installed_app.rs` runs it on the same layout in every core test run. It does not press the app's native window, and GitHub's machines do have developer tools.
- **A fault that the journey found.** Moving a campaign to a newer version of its scenario moved the rules and left the old places, people and text at the table. `packages::upgrade_campaign` now moves both.
- **Windows.** `core/examples/package_windows.rs` lays out one folder with both programs, the browser pages and the shipped games, and refuses a program that needs a C runtime Windows does not bring. It is a folder to unzip, not an installer. It is not signed, its icon is the plain Windows one, and the Release workflow does not publish it.
- **Requirements.** Every row that the register calls complete is ticked below, after its named evidence was run. P0-A and P0-B are complete with them. 01 is complete with the Mac run below. 32 to 49, 51, 52 and 54 have no evidence yet.
- **Optional features.** `installed_app --providers` tries both packages with an AI GM on the computer, one behind a key, one that is slow, one that stops answering and none at all, then with dictation before and after its model is downloaded. [Optional features](native-dependencies.md#optional-features) names each feature, what happens without it and its proof. With the same table host on Linux, a real model in Ollama played two lines and the real speech model heard the spoken one. Not yet tried: a paid service with a real key, Google sign-in and a real Google Drive, which need the owner's accounts.
- **No Python or Node.** Every GitHub job that builds or tests Enedi first runs `cargo enedi bare take`, which deletes both from the machine, and ends with `cargo enedi bare check`. On Linux and macOS a trap under each name also records any attempt to start one. The results are in the table below. The `shop-database` job keeps Node, under the exception above, and `dependency-audit` builds nothing of Enedi.
- **What the first clean run found.** Studio's browser build started Python, in a script of the Rune library. `studio/web/build.sh` now does those steps itself, and the files it makes are identical.
- **The gate on a Mac.** `cargo enedi gate` exited 0 on the product owner's Mac on 1 January 2027, on `196d571c19de1f797039c8c530304dd5d1078777`, in one run of 8 minutes. macOS 27.2.1, Apple M2 Ultra, `rustc 1.99.1 (58cf8f9c3 2026-10-13)`, in a fresh clone. Website: 20 passed. Tables: 577 passed, 2 ignored. Core: 738 passed. Studio: 515 passed, 28 ignored. Proofs: 4 passed. None failed. Two things came first, because the gate leaves them out: `bash studio/web/build.sh`, and a ChromeDriver of Chrome's own version, named in `CHROMEDRIVER`. Three earlier runs that day failed. They found tests of Studio that disturbed each other and a setting that nothing used, both mended in pull request 113, and a ChromeDriver that was too old.
- **Still to do.** The independent acceptance.

These runs were started by hand on 1 January 2027 on `a5d4dcbd`, without any saved build. Every job in the table deleted both languages first and passed its last check.

| System | Work with no Python or Node | Tests |
|---|---|---|
| macOS | Rules core | 725 passed |
| macOS | Engine, Studio | 597 and 515 passed, 2 and 28 ignored |
| Windows | Rules core, Studio's own book | 724 and 7 passed |
| Windows | Engine | 382 passed, 2 ignored, 195 left out |
| Windows | The packaged app: played, its window opened, guide made | passed |
| Linux | Engine, Studio | 597 and 513 passed, 2 and 28 ignored |
| Linux | Browser journeys and live tables in three browsers | 88 passed |
| Linux | The checker's own tests | 111 passed |

- **The Mac package.** At `f295d791` the package was built without either language, and the finished app was played. Opening its window and making the guide there is new in the commit that adds this line.
- **Limits of these runs.** Studio's full tests do not run on Windows, only the book that Studio writes and the finished app. Windows has no traps, so a start that failed quietly there would not be told. macOS keeps an empty `/usr/bin/python3` that cannot be deleted and no longer runs anything.

---

# M9 to M23 — After the port

On 2 January 2027 Justin asked for the rest of the work to be planned as full milestones and started: the [additional procedure catalogue](blank-book-procedures.md), P2, P3 and P4. This section does that. It lifts the block on the [blank-book queue](blank-book-playable-games.md), whose M2 routes are signed off. M8 stays open for Justin's own checks and does not hold any of this back.

The [procedure audit](procedure-audit.md) says what exists for each of the 60 catalogue rows and gives all 51 companion rows a milestone. None of the 60 is finished: 35 are partly there and 25 are missing. P2, P3 and P4 further down keep their numbered checklists, and the milestones below say who finishes each one.

## Order and what can run together

| ID | Milestone | Covers | Needs first | Wave |
|---|---|---|---|---|
| M9 | Rules editor | P2: 32–36, 41, 43, 44 | Part A nothing. Part B the new ruleset pages from M10 | 1 |
| M10 | Studio design and usability | P2: 45–47. P3: 37–40, 42, 48, 49 and the eight workspaces | Nothing. Already being built from the UI review | 1 |
| M11 | Turns, phases and who answers | 0a, 0e | Nothing | 1 |
| M12 | Rule composition and timing | 0b, 0c, 0d, 0f, 0h | M11 part A | 2 |
| M13 | Cards and piles | 1a, 1e–1n, 8k | M11 part A, then the rows below | 2 |
| M14 | Joint decisions and hidden information | 1b, 1c, 1d, 0g | M11 part A, then the rows below | 2 |
| M15 | Boards, pieces and movement | Rows 2, 3, 4, 4a–4d | Part A nothing. Part B M11 part A | 1 |
| M16 | Characters, scenes and investigation | Rows 1 and 5, 5a–5g, 8j | M11 part A, then the rows below | 2 |
| M17 | Opponents and the living world | M2.1, rows 6 and 8, 6a–6d, 8h | M12. Movement cases need M15 part B. Then the rows below | 3 |
| M18 | Production, trade and supply | Row 7, 7a–7c | M12. Routes need M15 part B | 3 |
| M19 | Scoring, endings and campaigns | 8b, 8f, 8g, 8i | M11 part A, then the rows below | 2 |
| M20 | Real time, communication and seat controls | 8a, 8c, 8d, 8e | M14 part A | 3 |
| M21 | Wargames and miniatures | 1o, 4e–4h, 6e–6h, 7d, 8l | M12, M14, M15, M17, M18 and M19 | 4 |
| M22 | Complete games from empty books | Row 9 and every full playthrough | The milestones each game uses | 4 |
| M23 | Release | P4: 50–52, 54 and [release readiness](release-readiness.md) | Part A nothing. Part B everything else | 1 and last |

**Wave 1 starts now:** M9 part A, M10, M11, M15 part A and M23 part A. They do not share files, apart from the small hooks described below. **Wave 2 starts when M11 part A merges,** because that is where a question gets a seat to answer it. Waves 3 and 4 follow the table.

**Rows that wait longer.** A milestone can start before these rows can. Leave them until what they need is merged.

| Row | In | Also needs |
|---|---|---|
| 0g Exchanges and negotiated outcomes | M14 | M12, for opposed checks and interruptions |
| Drafts in 1a, and 1j Card pools | M13 | M14 part A, for private picks |
| 1e Card parts | M13 | M14 part A, for commitments |
| 1f Mixed draws | M13 | M12, for dice and ordered effects |
| 1n Public claims | M13 | M14, for claims and settlement |
| 8k Deck changes between games | M13 | M19, for campaign carryover |
| 5g Investigations and oracles | M16 | M12 for checks, M14 for agreed contributions |
| 8j Identity across sessions | M16 | M19, for campaign carryover |
| 6d Command sequences | M17 | M13 for drafts, M14 part A for locked orders, M15 part B for collisions |
| 8h Hidden hazards and private endings | M17 | M14 for private knowledge, M19 for endings |
| 8f Expeditions | M19 | M17 for boss encounters, M18 for the base |
| 8g Campaign operations | M19 | M18, for supplies and the base |
| 8i Modules | M19 | M11 part B, for setup |

## Rules for working side by side

1. **New behaviour goes in new files.** Each milestone adds its own modules under `core/src/` and its own Studio file for its controls. The table under each milestone names what it owns.
2. **Shared files take hooks only.** `core/src/executor.rs`, `procedure_diagnose.rs`, `offers.rs`, `session_host.rs`, `seat_view.rs` and `model.rs`, and Studio's `procedure_ui.rs` and `procedure_author.rs`, get the few lines that call the new module. Put a hook in its own short pull request, merge it quickly and bring main into the branch often.
3. **M10 holds the Studio pages** until it hands each one over: `rules*.rs`, `shell.rs`, `desk.rs`, `table_designer.rs` and the shared parts. An engine milestone still gives every new field a Studio control, in its own file, built from the shared parts.
4. **Ship by decision, not by layer.** Each pull request delivers one decision that an author can build and a player can use. Start with the first slice named under the milestone.
5. **Use one general step where two would do.** Look for an existing step first. A shipped game's name or words never enter the engine, and `core/tests/mechanical_neutrality.rs` checks that.
6. **Old campaigns keep their pins.** A new field is optional and leaves recorded tapes unchanged. Locked requirement text and sign-offs are not edited.

## What finishes any of these milestones

- [ ] Every row it covers has the [seated proof](blank-book-playable-games.md#seated-proof), recorded with its source revision, including the table test written beside the row.
- [ ] An author can build each decision from an empty book in Studio, by pointer and by keyboard, with no file editing.
- [ ] A refused, stale, repeated or wrong-seat request changes nothing. Play survives a restart in the middle of each new question, and replay gives the same result.
- [ ] Nothing hidden shows through offers, counts, reasons, history or spectator views.
- [ ] A second, unrelated use of each new step works after renaming its labels.
- [ ] At least one shipped or example game uses the new steps, so a designer can open it and learn from it.
- [ ] `cargo enedi gate` passes on the recorded revision, and the limits are written down.
- [ ] `just verify-regression` passes on it, with a line added to [release readiness](release-readiness.md).
- [ ] If the form of the save file changed, a game in the new form is kept. `core/tests/kept_games.rs` fails until one is. See [save forms](save-versions.md).

Sign-off stays with Justin.

## M9 — Rules editor

Studio already has much of P2: the saved and working-copy line, counts, groups, search, typed values, nested steps, calls, and a try-out with a forced die. What is missing is a full answer to "what does this change affect?" and tests an author can keep.

**Part A, in the core. Owns** `core/src/rule_index.rs`, `core/src/rule_cases.rs` and their tests. It changes no Studio screen.

- [x] One index of what each rule, value, item, card, place and control reads, changes, calls, unlocks, offers and is used by, including indirect readers (33, 35, 36).
- [x] An impact answer for a proposed change or removal: what breaks, what changes and where to go (35, 36).
- [x] Saved test cases: starting state, actor, target, forced draws and several answers, kept with the book (43).
- [x] A case result with the before and after, the actions that became available and the reason for each step (43).
- [x] A coverage report: rules with no case, failed cases, results older than the rule, and fields that nothing reads (32, 44).

First slice: change one difficulty and list every rule, item and offer that it reaches, directly and indirectly.

**Part A is built** in [#122](https://github.com/jfrench-GDC/Enedi/pull/122), [#128](https://github.com/jfrench-GDC/Enedi/pull/128) and [#130](https://github.com/jfrench-GDC/Enedi/pull/130). `cargo enedi gate` passed on 114e975. A second book with other names gives the same answers, and Lantern Struggle carries six saved cases to learn from. Its limits:

- A case tests one action, not a run of several.
- A result shows what the rules know, hidden values included, so it is for the book's author and never for a seat.
- Studio's reference list does not hand the cases to the index yet. Part B needs that.

**Part B, in Studio, after M10 finishes the ruleset pages.**

- [ ] Overview shows recent tests, dependencies between systems, and which actions run or are incomplete (32).
- [ ] The catalogue separates player actions from helpers, shows authority and keeps its selection (33).
- [ ] The step outline gets redo, and every decision and target the engine supports has a setting (34).
- [ ] The inspector and Numbers page show impact before a change is saved, and jump to the exact field (35, 36).
- [ ] Rulebook links show stale or broken references with a repair (41).
- [ ] Saved cases can be made, run, compared and repaired from the action they test (43).
- [ ] Check lists coverage, failures and stale results, each with a way to the cause (44).

## M10 — Studio design and usability

Being built now from the UI review. Its own list is the order of work: the defects, the shared parts, the ruleset path, the scenario path, the remaining pages, the play table and GM desk, the Shop and long forms, small windows with keyboard and screen reader use, and last the features that make Enedi feel like a game engine and a store.

**Owns** the Studio pages and shared parts, until each page is handed over.

- [ ] Characters (37), items and cards (38), world (39), Table Designer (40) and scenario board (42), against their lists in P3.
- [ ] Keyboard, focus, recovery, undo and search on every page (48).
- [ ] Try It beside the thing being edited, with an explanation and a way to fix it (49).
- [ ] The eight workspaces: Look harder, Roll the pool, Check a play, Light, React, Boss dice, Omens and Dock clock. Each runs the real engine.
- [ ] Parity with the v1.3 pictures, responsive layouts and editor quality (45, 46, 47), read with Justin's later choices: one frame, paper everywhere except the play table, and the new page names.

## M11 — Turns, phases and who answers

Today one button ends the turn for the whole table, and only the person acting can be asked a question, apart from the GM and one kind of shared choice. Most later milestones need both to change, so this one comes first.

**Owns** `core/src/turns.rs`, `core/src/seats.rs`, `core/src/questions.rs` and `studio/src/procedure_turns.rs`.

**Part A, the foundation. Merge this first.**

- [ ] A question can go to any chosen seat, to several seats, or to seats picked by a rule. It keeps its seat, choices and place through a restart.
- [ ] Authored rounds, phases and turns, with whose turn it is checked by the engine. A book that sets none plays as it does now.

**Part B.**

- [ ] Initiative, reverse order, passes, extra turns, skips and round reset (0a).
- [ ] Action types, mandatory actions, per-unit budgets and exact reset points (0a).
- [ ] Setup: player counts, variants, quantities, first player, and a shortage refused before anything is dealt (0a).
- [ ] Roles and teams, control separate from ownership, several characters per seat, delegation (0a).
- [ ] Nobody can act, surrender, elimination, replacement and takeover of an open question. A lost connection is not an elimination (0a).
- [ ] Shared phases with individual bonuses and timing (0e).

First slice: three seats take turns in order, one asks another a question, the table restarts, and only the asked seat can answer.

## M12 — Rule composition and timing

**Owns** `core/src/selection.rs`, `core/src/contests.rs`, `core/src/responses.rs`, `core/src/modifiers.rs` and `studio/src/procedure_compose.rs`.

- [ ] Filter, group, sort, rank, count, pair and allocate over any collection, with ties and empty results authored (0b).
- [ ] Modifier order, snapshots, suppression, source lifetime and refusal of cycles (0b).
- [ ] Alternative payments, several payers, reservation, refunds and delayed settlement (0b).
- [ ] Weights, spinners, assignment of dice and an authored empty-bag rule (0b). Dice whose role decides the consequence (0f).
- [ ] Opposed, group, assisted and extended checks, wagers and banking a result (0b).
- [ ] Nested responses with priority, passing, countering, prevention and redirection (0b, 0h).
- [ ] Prohibitions, exceptions, precedence and a repair for conflicts (0b).
- [ ] History queries and authored reset windows (0b).
- [ ] Offer a first step only when the whole decision can be completed (0c). Pay now and choose later, and forced changes before responses (0d).

First slice: split five points between two different targets, remove one target while the question is open, and ask again with what is still legal.

## M13 — Cards and piles

**Owns** `core/src/card_play.rs`, `core/src/card_lists.rs`, `core/src/card_layouts.rs` and `studio/src/procedure_cards.rs`. It builds on `core/src/piles.rs`.

- [ ] Each copy keeps its identity across zones, apart from who owns or controls it (1a, 1k).
- [ ] Player-built lists with limits, legality, printings, shared pools and linked decks (1a, 1i, 1j).
- [ ] Mulligans, drafts and unequal deals (1a).
- [ ] Private peek, ordered return, partial search, ordered hands and deck cycles (1a, 1m).
- [ ] Attach, stack, copy, transform and layers that expose symbols (1a, 1l).
- [ ] Tricks: follow duty, trump, winner and next leader. Climbing and shedding plays (1a).
- [ ] Sets, runs, lay-offs and private layouts (1a). Piles and runs that move together (1g).
- [ ] Tableau engines, trashing and costs that read the tableau (1a). Offers that change as they are taken (1h).
- [ ] Card parts and slot sequences (1e), mixed draws with the origin of each result (1f).
- [ ] Public claims about a private hand (1n) and deck changes between games (8k).

First slice: three seats play one trick with follow duty and trump, restart after two cards, and the winner leads.

## M14 — Joint decisions and hidden information

**Owns** `core/src/commitments.rs`, `core/src/auctions.rs`, `core/src/agreements.rs` and `studio/src/procedure_joint.rs`.

**Part A.**

- [ ] Private choices by several seats with an authored lock and reveal. Another seat learns only that an answer is in, if the author allows that (1b).

**Part B.**

- [ ] Auctions: open, sealed, fixed rounds, passing, reserves and ties (1b).
- [ ] Votes: ballots, weights, quorum, abstention and ties (1b).
- [ ] Trades and contracts with counter-offers, conditions, lasting promises and settlement (1b, 0g).
- [ ] Claims, challenges and proof that shows no more than it must (1b).
- [ ] Playing a hand its owner can see and the player cannot, and clues that reveal one fact (1c).
- [ ] Orders that depend on each other, unequal contributions and obligations (1d).

First slice: three sealed bids arrive in different orders, the table restarts between lock and reveal, and the result is the same.

## M15 — Boards, pieces and movement

**Owns** `core/src/boards/` and `studio/src/procedure_boards.rs`. The GM desk's battle map stays as it is until the new board can replace it.

**Part A, a self-contained module with no change to the executor.**

- [ ] One description for node, square, hex, section, track, lane, measured, modular and layered boards (2, 3, 4).
- [ ] Positions, paths with typed costs, reach, adjacency, distance, regions and sight, answered from that description and tested on their own.
- [ ] Sensible limits on size and search, with a clear refusal.

**Part B, in play.**

- [ ] Choose a route or a stop, see the cost first, pay and arrive. Triggers on leaving, crossing and entering (2, 3, 4).
- [ ] Placing, rotating, matching edges, stacking, support and removal. Worker slots and displacement (4a).
- [ ] Range, arcs, cover and templates. Jumps, pushes, collisions, capture and promotion (4a).
- [ ] Regions, networks, majority, patterns and private grids (4a). Route awards and constrained manoeuvres (4b).
- [ ] Sight per seat, remembered places and concealed trails (4a).
- [ ] Layouts that change or move with pieces on them (4c, 4d).
- [ ] A board editor in Studio, and the board on the play table with a list that does the same by keyboard.

First slice: choose a route across a small square board, change one crossing, and the reachable stops change.

## M16 — Characters, scenes and investigation

**Owns** `core/src/scenes.rs`, `core/src/bonds.rs`, `core/src/careers.rs` and `studio/src/procedure_scenes.rs`. It builds on the creation plans, the knowledge graph and the travel and talk families.

- [ ] Learning a fact opens a route, and arriving changes the next choice, with the full proof (1). Advancement and talk that change a later offer (5).
- [ ] Life paths, templates, factions and joint creation (5a). Careers and advancement records (5d).
- [ ] Preparation, sustained and combined powers (5a), and powers an author or player designs within limits (5e).
- [ ] Injuries by place, recovery, dying and a successor (5a, 5b).
- [ ] An attempt nobody wrote a rule for: agreed stakes, a check, and a ruling that is remembered (5a).
- [ ] Who frames, narrates and agrees to a scene, and scenes set earlier (5a, 5b, 5f).
- [ ] Clues, theories and oracles (5a, 5g). Leverage, bonds and obligations (5c).
- [ ] Chases, social and mass conflicts with a way to leave (5a). Projects and time away (5a).
- [ ] Identity and memory that change between sessions (8j).

What characters can know and say stays tied to the knowledge graph. First slice: a player tries something unwritten, the stakes are agreed, and the outcome changes the next scene.

## M17 — Opponents and the living world

**Owns** `core/src/opponents.rs`, `core/src/world_turn.rs` and `studio/src/procedure_world.rs`.

- [ ] Finish the proof of M2.1 combat from an empty book: limb, defence by another seat, statuses and the enemy deck.
- [ ] Opponents that choose by authored priorities and ties, and factions with goals, with no AI model (6a).
- [ ] Spawning, reinforcement and scaling (6a). Spread, outbreaks and standing orders (6a).
- [ ] Random scenarios with constraints and hidden objectives (6a).
- [ ] Clocks, tables and climate that change a later cost (6). Rest, stealth and crafting (8).
- [ ] Boss encounters whose behaviour changes with wounds (6b). Initiative and arrivals in the middle of a round (6c).
- [ ] Lasting command sequences that can be damaged and repaired (6d). Hidden hazards and private endings (8h).

First slice: an opponent takes a full turn by authored rules, explains its choice, and does the same on replay.

## M18 — Production, trade and supply

**Owns** `core/src/economy.rs` and `studio/src/procedure_economy.rs`.

- [ ] Finish equip, stow, markets and in-game shops from an empty book: buy the last one, ready it, and lose its action on stowing it (7).
- [ ] Production, shared supply, upkeep and who goes short (7a).
- [ ] Rates that move, loans, interest, shares and payouts (7a).
- [ ] Buildings, chains and development trees (7a).
- [ ] Routing resources and repricing the next unit (7b). Workers with skills, capacity and availability (7c).

First slice: production and upkeep run when supply cannot meet demand, and the author's order decides who goes short.

## M19 — Scoring, endings and campaigns

**Owns** `core/src/scoring.rs`, `core/src/campaign_path.rs` and `studio/src/procedure_endings.rs`.

- [ ] Scoring by comparison, hidden objectives, tie-breaks and a score sheet players can follow (8b).
- [ ] Final rounds, several winners, shared losses and ends that happen together (8b).
- [ ] Hands, matches, series and dealer rotation (8b).
- [ ] Branches between scenarios, lasting changes, retirement and carried secrets (8b).
- [ ] Authored checkpoints and rewind with consent, including what people still know (8b).
- [ ] Modules and player counts that are checked before dealing (8i).
- [ ] A base, calendar, supplies and discovery between missions (8g). Expeditions, losses and a changed rematch (8f).

First slice: finish a tied round, break the tie as authored, and carry one chosen value into the next scenario.

## M20 — Real time, communication and seat controls

**Owns** `core/src/timers.rs`, `core/src/table_talk.rs`, `core/src/linked_tables.rs` and `studio/src/procedure_seats.rs`.

- [ ] Timers that the host owns, with pause, late answers, reconnects and races (8a).
- [ ] Clues and talk limited by the rules (8a).
- [ ] Judging by other seats, disputes and physical results (8a).
- [ ] An on-screen skill test with an equal alternative for players who cannot use it (8a).
- [ ] Every required question has a control on the published table, and one device can pass between players without showing a secret (8c).
- [ ] Proposals, agreement and taking back a ruling (8c).
- [ ] A shared drawing or map that is kept, and a physical challenge that can stop and resume (8d).
- [ ] Two tables that play the same deal and compare results without leaking them (8e).

First slice: a timed answer races its own deadline, the player reconnects, and replay settles it the same way.

## M21 — Wargames and miniatures

**Owns** `core/src/forces/` and `studio/src/procedure_forces.rs`.

- [ ] Force lists, deployment and reserves (1o).
- [ ] Formations, engagement and coherency (4e). Model facing, arcs and line of sight (4f).
- [ ] Contacts and uncertain positions (4g). Movement interrupted and resumed (4h).
- [ ] Command and activation (6e). Attack groups and losses (6f). Results and retreat (6g). Component damage and heat (6h).
- [ ] Supply and mobilisation (7d). Battles linked to a larger campaign (8l).

First slice: lock a legal force, deploy it, and delay one reserve.

## M22 — Complete games from empty books

This is where the pieces are proved together. Each game is original, built in Studio from an empty book and played to its end with at least two seats where the game allows it. Every rule that cannot be built goes back to its milestone.

- [ ] An RPG, a board game and a card game (row 9).
- [ ] The six [cross-family games](blank-book-procedures.md#cross-family-games).
- [ ] The four [card playthroughs](blank-book-card-games.md#complete-playthroughs) and the three [miniature playthroughs](blank-book-wargames.md#miniature-playthroughs).
- [ ] The full-session briefs in the [campaign tests](blank-book-campaign-tests.md) and the three RPG playthroughs in the [RPGGeek register](blank-book-rpggeek-top-100.md).
- [ ] Two example games Justin asked for, in the spirit of Escape the Dark Castle and Dice Throne, with original names, words and art.

Example games can start as soon as their parts exist. A dungeon card crawl needs M11, M12 and M17. A dice duel needs M11 and M12.

## M23 — Release

**Part A, now. Owns** the release tools, `packaging/`, the release workflow and `docs/release-readiness.md`. It changes no feature.

- [x] Build the unfinished stages of `just verify-release`. [PR 123](https://github.com/jfrench-GDC/Enedi/pull/123).
- [x] A Windows installer and a repeatable release build for both systems. Downloads stay unsigned for now, as Justin chose. [PR 127](https://github.com/jfrench-GDC/Enedi/pull/127).
- [x] A way to keep requirement 50 green as milestones land: the nine CP cases run on every pull request and with `just verify-regression`. [PR 133](https://github.com/jfrench-GDC/Enedi/pull/133).
- [x] Logs a person can find, a crash report they choose to send, and a way to report a problem. [PR 133](https://github.com/jfrench-GDC/Enedi/pull/133).
- [x] Automatic checks that older books and campaigns still open. [PR 133](https://github.com/jfrench-GDC/Enedi/pull/133).

Limit: `just verify-release` has not been run from end to end. It fails on purpose until Studio's pictures are approved, which waits for the redesign in M10. M23 is not signed off.

**Part B, last.**

- [ ] The authoring benchmarks (51–52), including the cold sessions with someone who has never used Enedi.
- [ ] Joining from real phones, a microphone test, and a purchase, update and rollback by a second person in the live shop.
- [ ] Every milestone's proof run again on one release candidate, installed on macOS and Windows.
- [ ] Final release approval (54).

**Only Justin can do or decide:** the cold sessions' people, content rights, the mnestic licence, app signing, paid services and keys, changes to the live shop, charging money, and the final approval. Payments stay out until Justin says otherwise.

---

# P0 — Correctness and stability

## Historical fixes to reverify

- [x] **P0-A** — Make turn advancement transactional, logged and replayable. Implemented in 49a7a88. `test_a_logged_turn_replays_after_a_condition_expires` fails a turn's log, sees the turn undone, records it and replays it on the native host.
- [x] **P0-B** — Restore campaigns and replays independently of the original authoring profile. Implemented in 49a7a88. `test_a_campaign_outlives_the_book_it_began_from` rewrites and then deletes the book, and the campaign still reopens, plays and replays.

## Existing regression requirements

- [x] **01** — Cross-platform builds, CI and installed Rust verification. Rules core at 3fc9fdf was green on macOS and Windows. The installed wheel ran the bridge tests, and 461 reference tapes matched. The gate for this requirement is a local run of `cargo enedi gate` on this Mac. A queued GitHub macOS or Windows job is not required.
- [x] **02** — Live seated Rust execution and resumption. A pinned campaign plays on the installed Rust core, and a paused procedure resumes.
- [x] **03** — Executor pinning, save compatibility and content versioning. A saved pin stays put, an unknown pin is refused, and replay uses the pinned runtime when the authoring profile is gone.
- [x] **04** — Custom dice, conditions, modifiers and expiry. Custom faces, a condition modifier, and one-turn expiry survive a reload.
- [x] **05** — Automated, Assisted, Manual and Adjudicated interaction modes. All four modes run on the Rust table.
- [x] **06** — Compilation of authored rules, costs, guards and helpers. Valid costs, guards, and helpers compile, and the installed job runs that suite.
- [x] **07** — Nested procedures, scoped results and suspended execution. A helper returns its own result, and a manual helper stays suspended until continue.
- [x] **08** — Deterministic multiplayer replay and complete state verification. Seated replay keeps both players, the GM, and a reload, and a changed hit-point total is rejected.

**Historical checkpoint.** The original fixes were reported green at 3fc9fdf. Keep those regressions and close M0 against current main.

---

# P1A — Rust gameplay authority and compiler parity

The following IDs describe the transitional engine contract. R6 applies to supported new procedure campaigns. Item 24 records the pre-migration family routing. M2 replaces each family and M6 retires the legacy path after compatibility approval.

## Engine authority

- [x] **R1** — The ownership ledger is [ownership.md](ownership.md). Each row names the Python caller, the Rust owner, the regression, and the condition for deleting the Python path.
- [x] **R2** — Command schema is 1. `play`, `answer`, `cancel`, and `end_turn` return one receipt carrying `schema`, `digest`, and, when the caller sent one, `id`. The same id with the same payload returns the stored result, including a rules refusal. A different payload is a conflict. A later change to the campaign does not reopen a stored refusal. Any other schema is refused.
- [x] **R3** — Rust alone decides eligibility, affordability, and resolution for every campaign. The repository holds no other rules engine that a table could call. A save pinned to Python is refused with a plain message, and its file is left unchanged.
- [x] **R4** — The executor is recorded before the first seat projection. That projection's actions, blocked reasons, resources, and clocks come from Rust. The host contains the Rust core, so no table opens without it. The GM desk prompt stays on the host. A legacy pin is refused before the first seat projection.
- [x] **R5** — Replay of the supported lifecycle passes in Rust alone. Rust builds the fingerprint and returns the verdict. A rolled-back save is not a replay step, and a stale decision ticket is rejected again on replay. The host still walks the action log so the saved roller stream stays intact. The gate is a local run of `cargo enedi gate` on this Mac. A queued GitHub macOS or Windows job is not required.
- [x] **R6** — Make Rust mandatory for every campaign. A campaign requires the Rust core. A save pinned to Python, including played progress that never recorded an executor, is refused with a plain message and its file is left unchanged. An unknown pin is refused.

## Compiler and runtime architecture

- [x] **09** — One canonical authoring document, with a lossless conversion for supported mechanics. `authoring_v2` is the saved format and an unknown format is refused. A Studio document, the Rust ruleset and the installed host plan round-trip with stable identities and the same executable result. Procedure documents remain the play-plan IR.
- [x] **10** — Compile the complete editable Studio document. `document::compile_bundle` is the editor path and keeps characters, kit, world, engine values, seats, and book links when the book has no procedures. The host plan publishes owned resources (`ada.nerve`, `lamp.light`, `fog.severity`) and lowers a versioned play to a procedure. Table layouts are played as seats, and a recorded comparison shows that the Studio report and the host plan agree. `import_checks` stays the procedure-only importer.
- [x] **11** — Rehearsal and live play share execution semantics, not only the check formula. Margin, success, a payment bound, and a modifier addition go through `resolution`. One authored scenario runs guards, nested calls, interruptions, timing and progression the same in rehearsal and at the table.
- [x] **12** — An executable edit has to change later play. The locked wording is `P1A-12` in `docs/acceptance/requirements.yaml`. `engine/tests/test_executable_play.py` changes owners, fields, facts, tracks, resources, dice, zones, decks, object types, templates, places, connections, climates, clocks, tables, procedures, actions, seats, book entries, and book links. An unrelated glance stays put, and save and reopen keep the result. A digest or index change does not close this item.
- [x] **22** — A seated command that carries an id is stored once, including a rules refusal, and that refusal commits with its replay entry. The player desk, GM desk, and browser reuse the id, and the browser keeps every outstanding id. A save that fails restores the campaign and leaves no replay entry, so the retry is the only step replay runs. A stale decision ticket is rejected on replay. Two seats keep their own ids across a reconnect. A command that arrives with no id is a separate submission and is not idempotent. The same suite is a local run of `cargo enedi gate` on this Mac. A queued GitHub job is not required for that clause. `test_a_seated_id_is_stored_once_across_desks_seats_and_a_failed_save` and the browser test `the browser reuses a player id, a GM id, and every outstanding id` assert each of these.
- [x] **24** — The native dependency ledger is [docs/native-dependencies.md](native-dependencies.md). Supported blank procedure games, every shipped catalogue game including Dicebound, Ember and BRP / Call of Cthulhu, and rulebooks edited or copied from them run on Rust. A campaign starts, plays, saves and replays without Python. Each native decision that moved has a replacement test, and before-and-after play against the Python rules is kept as recorded results.

### Target architecture

| Responsibility | Owner |
|---|---|
| Rules schema and validation | Rust |
| Compilation | Rust |
| Procedure execution | Rust |
| Expressions and calculations | Rust |
| Dice and randomness interpretation | Rust |
| Costs and eligibility | Rust |
| Conditions and modifiers | Rust |
| Turn progression | Rust |
| Reactions and interrupts | Rust |
| Legal action generation | Rust |
| Gameplay state transitions | Rust |
| Seat-specific gameplay projections | Rust |
| Deterministic replay | Rust |
| Campaign persistence, upgrades and history | Rust storage and session services |
| Authentication, multiplayer and networking | Rust session host |
| AI, voice, assets and imports | Rust adapters |
| Authoring interface | Native Rust Studio |
| Web application behaviour | Rust compiled to WebAssembly |
| Platform services | Rust services |
| Tests, content builds and release tooling | Rust tools |

**Exit requirement.** Demonstrate a blank project through the installed compiler, live seats, restart and replay. Close the relevant requirements with evidence. A successful wheel remains an intermediate comparison point until M6 and M7 replace its consumers and gates. The platform exit is M8.

---

# P1B — Major architecture refactor and cleanup

Refactor in tested increments alongside M0–M7. Item 26 is an intermediate checkpoint. Move the remaining adapter responsibilities into Rust before retiring the bridge.

- [x] **25** — Separate Rust compiler, evaluator, execution, projection and replay responsibilities. The command-path test and the replay tests above cover the separate calls and stored sequence. `rehearse` still compiles and then executes for existing callers.
- [x] **26** — Reduce Python gameplay integration to a thin host adapter.
- [x] **27** — Break up Studio's large application model into focused modules.
- [x] **28** — Consolidate saving, loading, importing, migration and version handling.
- [x] **29** — Remove duplicated indexing, compilation, availability and status calculations. The supported command path reads Rust once. A legacy Python pin still projects on the host, which R4 requires.
- [x] **30** — Remove obsolete code, redundant adapters, disconnected controls and unused flags.
- [x] **31** — Standardise diagnostics, instrumentation and performance measurements. Every check names a problem as one `Diagnostic`, and Studio, the table host and `enedi_measure` time the same work and give one report. [Measurements](quality/measurements.md) says how to read it. The product owner has not signed this off.

### Specific cleanup objectives

- Eliminate duplicated gameplay calculations across languages.
- Eliminate independent rehearsal and live-play interpretations.
- Establish one source of truth for executable definitions.
- Separate document editing from compilation and runtime state.
- Consolidate undo and redo handling.
- Remove obsolete fallback paths once compatibility is proven.
- Preserve historical campaigns and regression fixtures.
- Prevent state leaking between documents.
- Establish consistent module boundaries and naming conventions.
- Measure compilation, loading, saving and preview performance. `core/tests/measurements.rs` holds them to `core/data/performance-limits.json`.

**Exit requirement:** Every supported gameplay command follows one authoritative execution path, with no duplicated interpretation in Studio or the host.

---

# P1C — Complete the rules engine's system capabilities

This is where we ensure Enedi can genuinely support original rulesets created from scratch.

## 13 — Procedures and expressions

- [x] Typed inputs and outputs.
- [x] Arithmetic and derived values.
- [x] Comparisons and logical conditions.
- [x] Target selection.
- [x] Result bands and degrees of success.
- [x] Branches and nested effects.
- [x] Bounded loops.
- [x] Reusable helper procedures.
- [x] Explicit return values.
- [x] Circular dependency detection.

## 14 — Resources, costs and ownership

- [x] Personal resources.
- [x] Shared resources.
- [x] Object-owned resources.
- [x] Location-owned resources.
- [x] Multiple simultaneous costs.
- [x] Conditional payments.
- [x] Refunds and refusal handling.
- [x] Minimum and maximum bounds.
- [x] Independent instance ownership.

## 15 — Timing, reactions and interrupts

- [x] Before and after execution windows.
- [x] Simultaneous decisions.
- [x] Reaction allowances.
- [x] Priority resolution.
- [x] Protected execution steps.
- [x] Nested interruptions.
- [x] Pass and decline handling.
- [x] Suspended execution across restarts.

## 16 — Characters and progression

- [x] Custom character schemas.
- [x] Fields and attributes.
- [x] Tracks and face grids.
- [x] Proficiencies.
- [x] Character creation budgets.
- [x] Progression thresholds.
- [x] Loadout limitations.
- [x] Injuries and permanent losses.
- [x] Reversible conditions and cures.
- [x] Character validation.

## 17 — Kit and abilities

- [x] Object templates.
- [x] Independent object instances.
- [x] Equipment and inventory.
- [x] Equip, stow and swap.
- [x] Granted actions.
- [x] Passive and active abilities.
- [x] Costs, targeting and timing.
- [x] Tags and conditional interactions.
- [x] Ability removal and revocation.
- [x] Versioned ability definitions.

## 18 — Dice and pools

- [x] Standard and custom dice.
- [x] Weighted faces.
- [x] Symbols and blanks.
- [x] Multiple dice and pools.
- [x] Rerolls.
- [x] Keep and discard.
- [x] Symbol cancellation.
- [x] Derived readings.
- [x] Tie resolution.
- [x] Probability verification.

## 19 — Cards, decks, zones and tokens

- [x] Deck construction.
- [x] Hands and private information.
- [x] Draw and discard.
- [x] Shuffle and reshuffle.
- [x] Markets and purchasing.
- [x] Zone capacity.
- [x] Transfers and ownership.
- [x] Reveal and conceal.
- [x] Token placement and movement.
- [x] Card-triggered procedures.

## 20 — World and time

- [x] Places and connections.
- [x] Travel requirements.
- [x] Environmental modifiers.
- [x] Climate and weather.
- [x] Conditions and durations.
- [x] Clocks and thresholds.
- [x] Preparatory and counted actions.
- [x] Scheduled events.
- [x] Random tables.
- [x] Table result consumers.

## 21 — Scenario, knowledge and GM integration

- [x] Scenario state.
- [x] Facts and knowledge.
- [x] Objectives and progression.
- [x] Graph relationships.
- [x] Discovery and revelation.
- [x] Narrative event triggers.
- [x] Human GM decisions.
- [x] AI GM permissions.
- [x] Player and spectator visibility.
- [x] Prevention of unauthorised information grants.

## 23 — Book and Engine integration

- [x] Migrate existing executable Book mechanics.
- [x] Maintain one executable identity per rule.
- [x] Generate readable rules from executable definitions.
- [x] Preserve editable guidance and advice.
- [x] Maintain source references.
- [x] Update generated explanations when mechanics change.
- [x] Invalidate affected test evidence.

**Exit requirement:** Every executable field can be demonstrated changing an actual outcome, decision, state, timing window or available action.

An executable reference must have an observable mechanical consequence. Label explanatory references separately.

---

# P2 — Rules editor and v1.3 mockup parity

This is the dedicated Rules editor pass. [M9](#m9--rules-editor) finishes 32–36, 41, 43 and 44. [M10](#m10--studio-design-and-usability) finishes 45–47.

## 32 — Overview

- [ ] Working-copy status.
- [ ] Compiled system counts.
- [ ] Runnable and incomplete procedures.
- [ ] Outstanding issues.
- [ ] Recent tests.
- [ ] Cross-system dependencies.
- [ ] Clickable summaries.
- [ ] Guided empty states.

## 33 — Engine catalogue

- [ ] Procedure groups and categories.
- [ ] Search and filtering.
- [ ] Player actions and internal helpers.
- [ ] Actor selection.
- [ ] Requirements.
- [ ] Authority and visibility.
- [ ] Inputs and outputs.
- [ ] Callers and consumers.
- [ ] Persistent selection.

## 34 — Engine procedure authoring

- [ ] Structured step creation.
- [ ] Typed operand editors.
- [ ] Calculations and comparisons.
- [ ] Result routing.
- [ ] Nested branches.
- [ ] Procedure call mapping.
- [ ] Decision configuration.
- [ ] Target selection.
- [ ] Copy, move, extract and delete steps.
- [ ] Undo and redo.
- [ ] Complete authoring without JSON.

## 35 — Connections and sources

- [ ] What this procedure reads.
- [ ] What it changes.
- [ ] What it calls.
- [ ] What it unlocks.
- [ ] What it offers.
- [ ] Where it is used.
- [ ] Broken dependency detection.
- [ ] Impact previews.
- [ ] Navigation to exact source fields.

## 36 — Engine values

- [ ] Numbers and constants.
- [ ] Switches.
- [ ] Lists.
- [ ] Dice definitions.
- [ ] Tables.
- [ ] Resources and tracks.
- [ ] Scope and ownership.
- [ ] Bounds and defaults.
- [ ] Inheritance and overrides.
- [ ] Reset behaviour.
- [ ] Direct and indirect consumers.
- [ ] Live impact previews.

## 41 — Book

- [ ] Generated readable rules.
- [ ] Editable guidance.
- [ ] Chapter navigation.
- [ ] Create linked Engine procedures.
- [ ] Navigate between prose and mechanics.
- [ ] Stale content indicators.
- [ ] Single-source executable ownership.

## 43 — Try It

- [ ] Selected procedure testing.
- [ ] Reusable test cases.
- [ ] Actor and seat selection.
- [ ] Starting-state configuration.
- [ ] Forced dice and inputs.
- [ ] Decision responses.
- [ ] Repeat and reset.
- [ ] Before-and-after comparison.
- [ ] Execution traces.
- [ ] Plain-language explanations.
- [ ] Newly available actions.

## 44 — Review

- [ ] Compilation diagnostics.
- [ ] Broken references.
- [ ] Missing consumers.
- [ ] Failed test cases.
- [ ] Coverage reporting.
- [ ] Native dependencies.
- [ ] Stale evidence.
- [ ] Direct navigation to problems.
- [ ] Publishing readiness.

## 45–47 — Visual and interaction design

- [ ] Match the v1.3 mockup's visual hierarchy.
- [ ] Illustrated paper workspace.
- [ ] Dark navigation and contextual inspector. Done for rulesets and scenarios (D-040, D-041); the Play and Shop shelves follow.
- [ ] Consistent typography and spacing.
- [ ] Replace the retired navy fills left on the GM desk (`#101720`, `#0E141C` and `#3A5068` in `studio/src/gm.rs`) with the shared Studio tokens.
- [ ] Clear icons, medals and status treatments.
- [ ] Reusable components.
- [ ] Context-sensitive editing.
- [ ] Human-readable rule construction.
- [ ] Guided first-rule creation.
- [ ] Editable starting patterns for common mechanics.

**Exit requirement:** A new author can create a working ruleset from a blank project without entering internal IDs, editing JSON or requiring developer assistance.

---

# P3 — Wider Studio UI and usability

[M10](#m10--studio-design-and-usability) finishes this phase.

| ID | Area | Remaining work |
|---|---|---|
| 37 | Characters | Sheet designer, tracks, face grids, budgets, character creation and loadouts |
| 38 | Kit | Items, cards, tokens, dice, abilities, effects and instance editing |
| 39 | World | Places, connections, environmental rules, conditions, clocks and tables |
| 40 | Table Designer | Components, zones, prompts, seat-specific previews and live bindings |
| 42 | Scenario and board | Locations, objectives, facts, participants, triggers and GM rulings |
| 48 | General usability | Keyboard navigation, accessibility, focus, recovery, undo and search |
| 49 | Contextual testing | Embedded Try It, explanations and error recovery |

### Required v1.3 test workspaces

- [ ] Look harder.
- [ ] Roll the pool.
- [ ] Check a play.
- [ ] Light.
- [ ] React.
- [ ] Boss dice.
- [ ] Omens.
- [ ] Dock clock.

Each workspace must demonstrate real engine behaviour, reproducible inputs, a clear result and a route back to the relevant authoring control.

---

# P4 — Release readiness and marketplace

[M23](#m23--release) finishes this phase.

## 50 — Cross-system regression testing

| Case | Behaviour to demonstrate |
|---|---|
| CP-01 | Changing difficulty changes outcomes, rewards and subsequent actions |
| CP-02 | Editing a character face changes proficiency and spend eligibility |
| CP-03 | Changing reaction allowance changes available responses |
| CP-04 | Equipment changes environmental and character interactions |
| CP-05 | Action timing changes clocks and scheduled events |
| CP-06 | Injury and cure change subsequent checks correctly |
| CP-07 | Knowledge grants propagate through authorised systems |
| CP-08 | Shared procedures work across equipment, symbols and cooperative play |
| CP-09 | Broken dependencies and missing consumers prevent invalid execution |

## 51–52 — Independent authoring benchmarks

- [ ] Recreate the page 109 Search mechanic.
- [ ] Create an original dice game.
- [ ] Create an original deckbuilder.
- [ ] Create an original cooperative game.
- [ ] Author the selected Dicebound scenario.
- [ ] Author Nightmare Dock.
- [ ] Complete GM-led scenario testing.
- [ ] Complete multiplayer restart testing.
- [ ] Demonstrate non-Dicebound uses of each general-purpose operation.

## 53 — Marketplace and packages

- [x] Ruleset packaging.
- [x] Scenario packaging.
- [x] Dependency declarations.
- [x] Compatibility checking.
- [x] Package validation.
- [x] Import and installation.
- [x] Listings and ownership.
- [x] Version updates.
- [x] Campaign version pinning.
- [x] Rollback.
- [x] Intentional campaign upgrades.

## 54 — Final release approval

- [ ] Independent blank-project authoring.
- [ ] Two real multiplayer seats.
- [ ] Existing game compatibility.
- [ ] GM-led scenario.
- [ ] Complete cross-system propagation.
- [ ] Independent marketplace package installation.

---

# Standing instructions for Cursor

Apply these throughout the migration and subsequent product work.

1. **Rust owns gameplay mechanics.**
2. Every executable field requires a functioning consumer.
3. Every supported mechanic requires an authoring interface.
4. Every gameplay mutation passes through the common command interface.
5. Rehearsal, simulation, live play and replay must agree.
6. What the Python gameplay logic answered is kept as recorded results. The logic itself left in M6.
7. Preserve the 461 golden cases and version intentional changes.
8. Never silently substitute unsupported functionality.
9. Remove duplicated code only after identifying its callers and proving replacement behaviour.
10. Close tasks against observable acceptance tests.
11. Preserve existing campaigns throughout migration.
12. Complete the dedicated visual overhaul after the underlying architecture stabilises.

**Next change.** Start the first wave of [M9 to M23](#order-and-what-can-run-together) and keep M8 open for its final checks. M0 to M7 stay signed off. Keep production changes separate from evidence registration. For each PR record the milestone, original IDs, source caller, Rust replacement, retained legacy paths, test commands, results, remaining gaps and rollback route. Update the ownership ledger with each transfer. Never claim a full port from passing procedure tapes or a successful wheel alone.

## Development quality enforcement

`enedi-check` and `.githooks` are the development-level checks: the staged snapshot for Rust formatting and acceptance, secrets, conflict markers, JSON/YAML/TOML parse, protected fixtures, and the migration heuristics in `quality.toml`. `just check` is that fast check. `just verify` remains the broader acceptance, contrast, Rust, and browser bundle. Neither is milestone acceptance, and neither is a release. The Linux `enedi-check` job runs the same checker on the pull-request range.

Milestone acceptance stays `cargo enedi gate` (`just verify-milestone`). A green hook does not sign a milestone off. M0 to M6 are signed off. Requirement 25 was accepted against `1b5b811`.

Release acceptance stays an independent macOS and Windows install, including packaging and cross-platform regression tests. `just verify-release` runs every check that one computer can, and fails until Studio's pictures are approved. See [release readiness](release-readiness.md). That command is not the packaging run. A skipped check is not a pass. Hooks can be bypassed; CI keeps the milestone script and the Quality workflow.
