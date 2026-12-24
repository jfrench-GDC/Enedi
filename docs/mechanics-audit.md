# M2.0 mechanics audit

M2 command migration against main 01cd750. [Design contract](tdd-v1.3-m2-neutrality.md) · [Migration gates](plan.md) · [Ownership and rollback](ownership.md) · [File inventory](mechanics-inventory.tsv)

## Scope and method

The Rust scanner examines tracked and non-ignored new source, web, SQL, data and configuration files across the repository. It inventories files with zero hits too. It omits binary assets, Markdown, lockfiles and build outputs. Run from the root of a clean checkout.

```sh
rustc --edition=2021 tools/mechanics_audit.rs -o /tmp/enedi-audit
/tmp/enedi-audit > /tmp/mechanics-inventory.tsv
diff -u docs/mechanics-inventory.tsv /tmp/mechanics-inventory.tsv
```

| Scope | Scanned | With candidates |
|---|---:|---:|
| Rust core | 28 | 22 |
| Engine and host | 107 | 96 |
| Native Studio | 81 | 62 |
| Browser | 36 | 28 |
| Site, design, platform and other files | 42 | 27 |
| Data and configuration | 118 | 68 |
| Tools and workflows | 34 | 11 |
| Tests and fixtures | 224 | 198 |
| Total | 670 | 512 |

Columns count lines containing game vocabulary, possible dispatch, state lookups and policy terms. A line can belong to several columns. The final column samples the first six matching lines. The scan includes comments and embedded tests. A hit is a prompt for review. It cannot detect every numeric constant, indirect lookup, generated branch or implicit default. The findings below come from tracing selected high-risk consumers. The inventory does not certify every line reviewed.

## Priority and disposition

Paths are relative to the repository. P0 blocks claiming a neutral or safe live route. P1 blocks broad authoring and family sign-off. P2 is cleanup after parity.

| Priority | Evidence and current behaviour | Replacement and proof |
|---|---|---|
| P0 | core/src/catalogues.rs resolves by family and call. It contains d20 thresholds, Fourth healing, Fate shifts, Quorum roles and other policy. core/src/executor.rs family_roll and storyteller_roll call named implementations. | Confine to historical plans. Compile editable counts, bands, comparison, cancellation and effects. Run the same graph without the catalogue present. |
| P0 | engine/dmcore/systems.py resolves builtin, authored and declarative routes. engine/dmcore/engine.py, engines/, kernels.py and procedure_sets.py still judge catalogue play. An example with family blank proves a different route. | Move each profile to validated authored content, compare the live seat and persisted command log with Python disabled, then change routing. Keep old pins readable. |
| P0 | Rust sheet projection now supports explicit one-time balances and read-only live values. Studio offers separate field and track choices, required and optional policies, an opening preview and a way to detach. The written sheet adapter forwards declared numbers. Scalar adapters still read legacy sheets. | Retire scalar adapters only after equivalent authored expressions, saved pins and redacted results agree. Verify every affected consumer during interruption and resumption. |
| P0 | Documents with `binding_version` 2 bind numeric player inputs to declared values or resources in Rust before import and pinning. Older documents can still resolve a slot or initialise a sheet balance by matching IDs. | Keep old published pins intact. Retire inference after migrating each source explicitly and demonstrating identical offers, outcomes and reload with the old lookup removed. |
| P0 | Rust strike and reaction now share authored payment, die size and exceptional faces across offers, execution and rehearsal. The damage model and named operations remain coupled to combat. | Replace fixed consequences with independent effects. Demonstrate a contest producing a non-damage consequence and keep historical pins readable. |
| P0 | Live procedures support an explicit other-seat adjustment on opted-in personal resources. The core rechecks the living, visible, co-located seat at submission and on answer. Studio edits the permission and target separately. Typed import, rehearsal and host publication preserve both. A helper can supply the target requirement. | Prove the complete saved Studio project through installation and redacted replay. Preserve refusal for unsupported target forms. Family instruments still need a general policy. |
| P0 | core/src/executor.rs live_explosion requests each extra numeric face and records the combined total. Historical non-live rolls use a separate guard. Weighted numeric instruments now use the same bounded live loop. Typed checks share the 80 extra face limit in rehearsal. Catalogue recursion remains separate. | The installed test accepts exactly 80 extra weighted faces and replays them. Requesting an 81st restores the cost and log. Verify interrupted expansion through Studio publication. Preserve existing seeded tapes. |
| P1 | The generated opening reset now reads a declared value. The catalogue supplies legacy setting bounds. Studio follows references and ignores literal text. The versioned Dicebound preview can still report a baked reset on older documents. | Remove the legacy source adapter once old previews are explicitly migrated and their reset, zero, rename, stale-source and unrelated-reader tests pass without it. |
| P1 | studio/src/odds.rs has a separate Storyteller sampler. rules_engine.rs, desk.rs, model.rs, chargen.rs and procedure_author.rs contain family controls, defaults and presentation. | Inspect each consumer. Retain labelled templates. Replace inferred editor constraints and probability calculations with a typed schema and compiled rehearsal. Verify blank authoring, copy, edits and reopen. |
| P1 | engine/dmcore/creation/, dice.py, attacks.py, rulings.py and scenario.py contain prerequisites, attribute conventions, combat phases and scenario defaults. | Move legal choices, progression, setup, timing and consequences to declared graphs. Keep factual location, identity, persistence and access checks in the platform. |
| P1 | engine/dmcore/web/index.html, editor.html, ui.js and panels/ select game-specific controls. serve.py and theater.py translate actions and outcomes. | Drive buttons, eligibility, targets and explanations from the seat projection. Compare browser, GM and native output for the same command. Presentation labels can remain. |
| P2 | engine/dmcore/blank_play.py mixes generated examples and host adapters. The site Minster demo, design references, sample books, kits, tests and golden tapes also name games. | Extract editable examples as data once authors can reproduce them. Keep test oracles independent. Separate demo behaviour from the installed engine. No authority transfer inferred from a string in art, copy, shop or account code. |

## Route register

The installed host test in engine/tests/test_m2_neutrality.py runs in both the Rules and Engine gates. It compares the discovered profile set and statuses with the reviewed set. A new file, unexpected route or missing entry fails. It checks the runtime resolver and constructs and reloads all 25 playable campaigns. Both book-only entries must refuse resolution and campaign creation. New campaigns pin the versioned programs in engine/dmcore/checks through an explicit check_program reference. Relay Compact embeds its check in a declarative snapshot. Lantern Struggle pins the pool executor. Older snapshots retain their original route.

The 23 check profiles compare fixed faces, results, remaining draws and history against historical tables. Each profile has seeded success and miss cases, refusal, interruption before dice, retry, reload, replay and missing executor checks. A deterministic rank comparison varies the opposing rank. Quorum and Relay consume pinned retrieval rolls and move terms. The terms bind the sheet balance, role, default and per-pulse discount markers. Relay retains its own move list and stable priority. The host still controls pulse timing, frame changes, seals and end conditions. A draw request is not a persisted player interruption. Lantern tests compare eight action and face combinations including two card commitments. Seeded strikes also exercise success, miss, interrupted payment, retry, replay, reload and refusal when the executor is missing. Host eligibility, protocol costs and effects, custom formulae, combat and other downstream consumers still need migration. The host now submits standard checks and card actions through Rust apply_command. The command reads its program, sheet and eligible actor from the campaign binding. Command replay verifies physical draw groups and outcomes. The host still owns storage of the public result and retry identity. Studio does not yet author the expression programs.

| Observed route | Profiles | Sign-off status |
|---|---|---|
| procedures | ash-ledger | Revision 2 exposes the existing check. Seeded success and miss, forbidden target, serialised roll continuation, retry, reload, two projections, replay and missing-core refusal pass. No persisted player interrupt or private effect in this check. |
| book_only | deathtodice, ui-smoke-rites | No executable procedure in the shipped document. Keep non-runnable. |
| authored | vampire-masquerade, world-of-darkness, year-zero | Rust for new standard checks. Other decisions remain under review. |
| declarative | lantern-struggle, relay-compact | Rust pool and card actions for Lantern. Rust checks for Relay. Protocol costs and ledger writes remain in Python. |
| builtin | amber, brp, coc7, contextbound, d20, dicebound, ember-lite, fate, fifth, fitd, fourth, gumshoe, gurps, icrpg, ore, osr, quorum, storyteller, tiny | Rust for new standard checks. Other catalogue decisions remain. |

## Verification and rollback

The Rust literal guard recursively covers Rust core source files except the existing catalogue, with explicit transitional exceptions for the Storyteller instrument and three legacy sheet selectors. It is a narrow regression check. Extend behavioural coverage whenever a binding moves. Audit tests use unrelated names, a zero seed, changed authority between offer and command, repeated rolls, hidden steps and retries.

Still required are seeded success, miss, refusal, interruption, retry and reload per supported profile, comparison of private and public state, and CP-01 through CP-09 on installed original dice, deckbuilding, cooperative and Dicebound projects. See section 50 of the plan for the exact cases. No acceptance evidence is registered by this inventory. Revert the integration before rollout if a compatibility check fails. Never change a saved executor pin to bypass a failure. Experimental pre-merge face steps must now provide an explicit personal resource. The main baseline did not ship that operation.

### Binding evidence and compatibility

- `blank_book_spends_a_selected_track_once_after_installation` creates a blank Soundings book in native Studio, adds Beacons and two people, edits Ada from one to two, selects a separate resource source, requires it and adds a cost. Try It reports two to one. Two saves, installed play, reload and retry leave both actors at one with Python gameplay disabled.
- `a_personal_balance_can_change_source_and_detach` switches a selected field to a track, checks four and two become three and two after play, then exercises policy edits, detach and shared ownership. `choose_and_clear_a_numeric_input_source` exercises the Engine picker independently.
- `test_live_required_field_blocks_only_its_readers_and_refreshes_after_reload` compares missing, changed and zero values using three resource IDs, including a slot named for a different balance. A missing source blocks its reader. An unrelated action succeeds. A refused command stays refused on retry.
- `test_a_missing_target_binding_does_not_disclose_the_other_sheet` compares the acting seat’s offer before and after a private source appears. A missing value returns the generic unavailable-target refusal. A supplied zero allows a single change that survives reload without giving the actor a balance.
- `test_removing_a_selected_track_refuses_save_without_changing_the_book` checks missing, shared and non-numeric definitions against the last saved bytes. Procedure-only imports without a local character schema rely on the external seat provider. The check does not establish coverage for every provider.
- Existing family rolls, catalogue consequences, implicit settings and the legacy Python executor remain migration work. Keep the prior host and matching Rust module together for rollback. Preserve versioned books and campaigns for a compatible reader. Never strip policy flags or repin a campaign to force a downgrade.

### Installed runtime probes added here

- CP-01 partial. The original Shoals dice probe holds the drawn face at four. Difficulty four grants one mark and unlocks crossing. Difficulty five grants nothing and leaves crossing blocked. The same behaviour holds with tide, reaction and spot as the resource key. A duplicate command takes no further draw.
- CP-02 partial. The face-edit test binds the printed symbol and the affected personal balance independently. The other seat remains unchanged. A complete follow-on proficiency and spend test is still required.
- CP-08 partial. In the original Shoals deck, buying a crew card consumes one shared store, reshuffles the discard into the empty stack and enables surveying. After reload, retry and a refused second purchase, playing the card produces a chart. Rust offers now recognise typed literal card IDs. Dynamic card expressions remain restricted.
- CP-08 partial. In the original bridge project, two actions call the same contribution procedure. Exhausting one seat’s personal effort leaves the other seat free to complete the shared span. The crossing becomes available to both after reload and retry. Crossing consumes the span for both. The seeded mast test also moves equipment, rolls calm then lift and has a partner contribute to the same procedure. It checks both seats’ next offers through retry, reload and replay.
- CP-09 partial. Removing the explicit resource from a face step produces a path-specific import error. Deleting a value, die, procedure, seat or panel action from the Ash Ledger draft blocks host publication with a specific field path. Restoring the reference restores the original plan. Studio repair and the remaining consumer classes are open.

The full cross-project matrix remains open, including Dicebound. The rules schema fixture now carries a separate helper so the existing tally procedure retains its behaviour.

### Authoring and live checks on 18 December

- Studio now exposes a threshold on numeric single-die checks. The authoring compiler carries it through a saved draft, rehearsal, the host procedure and its result branch. A threshold with no stopping face or no possible extra roll prevents compilation. The installed check test changes only the difficulty from 20 to 21 and observes opposite outcomes on the same total.
- The campaign roller supplies tickets. Rust maps them to authored weighted faces and rejects missing, ambiguous, malformed and nonterminating instruments. A replay probe observes 9, 9 and 1 across reload and duplicate submission. Dynamic card expressions and family evaluator calls remain outside this route.
- The Studio interaction test adds and removes the setting. The CPU-rendered desktop, narrow and invalid views exposed overlapping document actions and clipped draft identifiers. The document toolbar now spans the inspector. The full digest is retained in state and abbreviated on screen.

### Additional installed checks on 18 December

- The custom sheet test in engine/tests/test_m2_neutrality.py disables Python gameplay and replaces its sheet resolver with a failing stub. A field with a different key from the balance seeds once. Retry and reload retain the payment.
- The two-seat test in engine/tests/test_m2_strike.py checks permission diagnostics, self and invented targets, a hidden seat with an invalid private field, a target hidden after interruption, successful resumption and duplicate commands. Only the selected seat gains a point. This exercises live procedure documents. The typed importer still rejects the new permission.
- The full engine run at 757947d reported 1,783 passes, one skip and one failure. Requirement 22 could not start Chromium on this Mac because the operating system denied bootstrap_check_in. The full gate remains unresolved. No acceptance locks or golden tapes changed.

### Targeted actions and propagation checks

An adjustment can write another character’s personal resource only with explicit permission. Rust walks helper calls to find the target requirement. The host requests the other sheet only after a legal offer. A hidden seat with an invalid private field is refused before any sheet error can surface. A persisted choice survives a database reload. The other seat cannot see or submit the answer, and hiding the target after the pause blocks completion. Rehearsal takes a scenario view and keeps the target balances separate from the actor. Live decisions use the host view.

The installed tests in engine/tests/test_m2_strike.py exercise these transitions with Python gameplay disabled.

| Probe | Observable result |
|---|---|
| CP-02 | Rolling the same face before and after an edit changes one character’s proficiency, spend and next offer. |
| CP-03 | Changing the available pool from one to two changes the affordable reactions after a retry and reload. A second test holds funding at three, varies a personal response allowance from one to two and proves exhaustion, refusal, seat isolation, retry and replay. Reset windows remain open. |
| CP-04 | Moving a lantern from a pack to a hand and then to a beacon lights the scene. Another seat can read a signal until the light goes out. |
| CP-05 | Changing the duration of weaving changes when sunset fires. Retry does not advance the day. |
| CP-06 | A sprain affects only the bound action and owner. A cure restores the result on the same die face. |

These are procedure campaigns. The shipped Dicebound profile remains on its recorded route. The checks do not certify the complete project matrix, private history or the remaining family migrations.

### Installed propagation probes on 20 December

Running `python -m pytest -q tests/test_m2*.py -k test_cp0` from engine with the installed wheel exercised ten cases and seven subtests. CP-07 in test_m2_recall_mark.py reloads after the first grant. Only the actor knows the fact, sees the journal page and pays. The other seat retains its offer and balance. Replaying the same command does not duplicate the entry. This fills the single-grant reload case alongside CP-01, CP-08 and CP-09 in test_m2_neutrality.py and CP-02 through CP-06 and cooperative CP-08 in test_m2_strike.py. The complete installed project matrix, player interruptions and remaining authoring workflows are open.


## Dicebound on new check pins

The two-seat test in test_m2_open_pool.py gives the starting actor one face point in a copy of the installed scenario. Seed 19 shows the edited face. Both historical and new routes expose the same round, study, recall and equipment results. The new route reopens the database between commands and retries. A second seat cannot pay for study and never acquires the first seat’s mark or journal page. This verifies stored seat state. The same game continues through the dock clock, strike and reaction. Reload uses the acting seat’s round token even when another player sorts first in SQLite. The two player payloads and GM world view show who can recall the mark and who owns the resulting fact. The test checks the complete second player payload for the private passage. Browser journeys, combat migration and authoring the complete sequence are still open.

The graded check program selects the lower die when requested, applies the environment, resistance, spend and omen terms, and grades the margin. The host still assembles those terms and applies consequences. An executor outage leaves the command available for retry. A rules refusal keeps its identity. See the [ownership ledger](ownership.md) for the compatibility boundaries.

## Seated costs

The installed Fate and Contextbound profiles bind their own field and cost expression. Checks use that declaration only for a seated play. Historical pins and direct grading retain their existing behaviour. The test changes the field key between tide, reaction and spot, changes the price, removes the binding and supplies a false balance in the input. Rust reads the seat snapshot, refuses an invalid price or missing funds before a draw and leaves an unrelated field unchanged. The installed route exercises a failed native store commit, retry, duplicate and replay. An editor for this declaration remains open.

Dicebound reaction, ability and place affordability now use the same pool calculation as their payments. The pinned paid attack program handles the normal and exceptional faces and base damage. The host still supplies the chosen target, circumstances and enemy armour. Moving those guards, injury scaling and subsequent world changes into authored rules remains necessary.
