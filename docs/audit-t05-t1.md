# Audit of T0.5 and T1 commit claims

> The Python files named here were removed in M6. [The ownership ledger](ownership.md) says which Rust code does each job now.

Reviewed on branch `enedi/rust-core`, based on `main` at `65a8963`, 15 December 2026.
Each row compares the commit message with what the code does. "Reopen" means the task
is not done as described and stays open in the build order.

| Task | Commit | Claim | What the code does | Status |
| --- | --- | --- | --- | --- |
| T0.5.1 | `b1a8a9d` | A saved field is presentation, or the plan reads it and play changes | `test_no_fake_fields.py` checks three hand-picked fields (a character's traits, an item's `light`, a climate's `severity`). It does not enumerate the fields on any page, so a new field that nothing reads cannot fail it | Reopen. Replace with a test generated from the ruleset schema (`core/`) |
| T0.5.2 | `c597b62` | One version-2 plan from the saved ruleset | `compile_profile` builds a version-2 document, then `compile_document` → `_compile_v2` → `lower_v2` keeps only resources, tracks, zones, cards, tokens, conditions, time, ends, events and sheet. Templates, abilities, places, tables, fields, instruments and `automation_level` are dropped before the runner | Reopen. The Rust executor runs version-2 definitions directly |
| T0.5.3 | `bc417d8` | Calls and published entries | `test_engine_controls` verifies missing names, missing arguments, a valid call and the offered action list. The fixture bypasses Studio. A filtered list alone cannot prove dispatcher enforcement. | Keep open for Studio and direct dispatch |
| T0.5.4 | `1b6f848` | Typed values and family separation | `test_engine_values` exercises a numeric value, a switch, typed metadata and the merge of family settings. It does not prove every type is editable through Studio and effective in play. | Keep open for per-type native coverage |
| T0.5.5 | `7b1c941` | A procedure reads and changes the field that person owns | Sheet fields become global resources by field id. A character's trait *count* becomes a resource named after the character. There are no instances or owners, so two characters share one value | Reopen. Namespaced, owned definitions in the Rust compiler |
| T0.5.6 | `3f48aad` | Kit objects compile into definitions | Abilities compile into `templates`, then `lower_v2` drops them. The Kit page still edits costs and effects as free text (`rules_kit.rs`, `token_plays`), which the compiler refuses | Reopen |
| T0.5.7 | `3193be6` | Compile places, climates, conditions, clocks and tables | They compile and are checked, but places and tables are dropped by `lower_v2`. The World page has no editors for places, conditions, clocks or tables | Reopen |
| T0.5.8 | `b946245` | Bind each table component to a plan entry | Python has `project_seats` and `offered_actions`, but the Table Designer computes actions in Rust (`book_compiles`, `published_actions`) without calling the compiler | Reopen for the Studio side |
| T0.5.9 | `2add669` | Count Overview from the compiled index | `RulesIndex` in `model.rs` guesses typed values in Rust. Studio never calls `compile_profile` | Reopen |
| T0.5.10 | `9261da8` | Generate each Book section from its owner | `book_plan.reading` generates reading text, but `systems.save_profile` still runs `book_plan.compile` and writes procedures from Book entries on save, so the Book is still an authoring input | Reopen |
| T0.5.11 | `c372852` | Play the paper search from the rules pages | Passes in Python with fixtures built as dictionaries, not through Studio | Partly done. Needs a Studio-driven run |
| T1.1 | `59dc880` | Atomic SQLite segment | The crash and retry test opens the campaign connection with Archive.on and checks entity, edge, sequence and receipt together. It injects Host.pending by hand. | Transaction tested. Real procedure-to-world changes remain open |
| T1.2 | `cf7a007` | Session seat and projection | Session rejects client seat and role. The serve adapters read request context, but this checkout only defines procedure_command and procedure_projection in serve.py. No HTTP route there calls them. | Session tests only. Verify live delivery |
| T1.3 | `81b9c82` | Host randomness | Live Host.command refuses force and seed. The initial stream uses the campaign seed and root-1, then restores the saved runner. This does not establish independent streams for concurrent roots. | Single-stream tests only |
| T1.4 | `55d7acd` | Seat, epoch, selection | At 18a8d47 accept_offer checked answers but let a different seat pass a waiting reaction or skip a required one. The new regression tests reproduced both failures. The continuation checks the prompt before resolving a fresh answer or pass and binds its identity to retries. | Host regressions pass. Pending end-to-end review |
| T1.5 | `46ddd57` | Public narration | ground_text intersects the intended listeners’ evidence and ignores the mirror. The speech tests cover a private clue. This is a phrase filter, with no guarantee against paraphrases or leaks in model inputs. | Filter tested. Narration and per-audience contexts remain open |

## Continuation from 18a8d47

These findings apply to the source and tests on this branch. No native sign-off has occurred.
The saved request hash for new public answers and passes includes the decision and epoch.
A retry across this change against an older receipt can be refused as a reused command.
Existing runner state and the recorded reference tapes are unchanged.
The trusted Python Host.command interface is still distinct from the seat-facing accept_offer.

## Regression found on `main`

`test_blank_authoring.test_restore_bytes_survive_a_second_room` failed: `book_plan` (since
`887a55e`) writes `player_action: true` on published actions, so the compiled Restore
procedure no longer matched the TA-01 fixture. Fixed on this branch by declaring Restore
as the archivist's action in `examples.restore_document`, which TA-01 already says it is.

## Working rules from here

- A commit message states what was verified, and how.
- A task closes on a test that enumerates its fields from the schema, or replays golden
  tapes, plus one run in the native app checked by a person.
