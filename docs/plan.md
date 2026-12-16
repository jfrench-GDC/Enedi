I've consolidated the full roadmap into a single engineering handoff for Cursor, retaining all 54 original tasks, adding six explicit Rust migration requirements and preserving the nine cross-system regression scenarios.

**[Enedi-Studio-Cursor-Backlog.md](https://chatgpt.com/library?file_id=libfile_d393a629b27c8191963b7f18bb1f5033&account_id=479bc1a2-6a29-4ba8-8dcf-2cd6908af46b)**

The document includes individual acceptance criteria for every task.

# Enedi Studio — Full development roadmap

Based on [`enedi/rust-core` at 2b9a4b9](https://github.com/jfrench-GDC/Enedi/tree/2b9a4b9).

| Phase | Focus | Status |
|---|---|---|
| P0 | Correctness and stability | Complete at 3fc9fdf. Rules core is green on macOS and Windows. |
| P1A | Rust engine migration | In progress. R1–R4 and R6 are in place. R5, 09, 10, 11, 12, 22, and 24 stay open against the original acceptance criteria. |
| P1B | Architecture and refactoring | Selective structural work that supports the open P1A items. Do not remove the Python executors or the compatibility adapters. |
| P1C | Complete executable rules systems | Partially implemented |
| P2 | Rules editor and v1.3 parity | Outstanding pass |
| P3 | Wider Studio UI and usability | Outstanding pass |
| P4 | Release readiness and marketplace | Later |

Some items below already have partial implementations. They should be assessed against their acceptance criteria before Cursor changes them.

---

# P0 — Correctness and stability

## Remaining confirmed defects

- [x] **P0-A** — Make turn advancement transactional, logged and replayable. Done in 49a7a88.
- [x] **P0-B** — Restore campaigns and replays independently of the original authoring profile. Done in 49a7a88.

## Existing regression requirements

- [x] **01** — Cross-platform builds, CI and installed Rust verification. Rules core at 3fc9fdf is green on macOS and Windows. The installed wheel ran the bridge tests, and 461 reference tapes matched.
- [x] **02** — Live seated Rust execution and resumption. A pinned campaign plays on the installed Rust core, and a paused procedure resumes.
- [x] **03** — Executor pinning, save compatibility and content versioning. A saved pin stays put, an unknown pin is refused, and replay uses the pinned runtime when the authoring profile is gone.
- [x] **04** — Custom dice, conditions, modifiers and expiry. Custom faces, a condition modifier, and one-turn expiry survive a reload.
- [x] **05** — Automated, Assisted, Manual and Adjudicated interaction modes. All four modes run on the installed bridge.
- [x] **06** — Compilation of authored rules, costs, guards and helpers. Valid costs, guards, and helpers compile, and the installed job runs that suite.
- [x] **07** — Nested procedures, scoped results and suspended execution. A helper returns its own result, and a manual helper stays suspended until continue.
- [x] **08** — Deterministic multiplayer replay and complete state verification. Seated replay keeps both players, the GM, and a reload, and a changed hit-point total is rejected.

**Exit requirement:** Met at 3fc9fdf. Both confirmed defects are resolved, the regressions above passed on the installed wheel, and the macOS and Windows rules-core builds are green.

---

# P1A — Complete the Rust migration

This is the highest priority after P0.

## Engine authority

- [x] **R1** — The ownership ledger is [docs/ownership.md](ownership.md). Each row names the Python caller, the Rust owner, the regression, and the condition for deleting the Python path.
- [x] **R2** — Command schema is 1. `play`, `answer`, `cancel`, and `end_turn` return one receipt carrying `schema`, `digest`, and, when the caller sent one, `id`. The same id with the same payload returns the stored result, including a rules refusal. A different payload is a conflict. A later change to the campaign does not reopen a stored refusal. Any other schema is refused.
- [x] **R3** — A Rust-pinned campaign does not consult Python for eligibility, affordability, or resolution. `Runner.start`, `Runner.tick`, and `Runner._truth` raise if called while Python gameplay evaluation is disabled. A Python pin still uses that legacy path.
- [x] **R4** — The executor is recorded before the first seat projection. That projection's actions, blocked reasons, resources, and clocks come from Rust. A Rust pin whose core is missing raises `EXECUTOR_UNAVAILABLE` instead of listing Python actions. Legacy pins and the GM desk prompt stay on the host.
- [x] **R5** — Replay of the supported lifecycle passes while Python gameplay evaluation is disabled. Rust builds the fingerprint and returns the verdict. A rolled-back save is not a replay step, and a stale decision ticket is rejected again on replay. The host still walks the action log so the saved roller stream stays intact. The latest native Windows and macOS jobs were red with no logs, so this still needs a green installed-wheel run.
- [x] **R6** — Make Rust mandatory for supported new campaigns, with explicit legacy compatibility. A new campaign requires the Rust core. A save already pinned to Python, including played progress that never recorded an executor, stays on Python. An unknown pin is refused.

## Compiler and runtime architecture

- [ ] **09** — One canonical authoring document, with a lossless conversion for supported mechanics. `authoring_v2` is the saved format and an unknown format is refused. Still open: a Studio document, the Rust ruleset, and the installed host plan round-trip with stable identities and the same executable result. Procedure documents remain the play-plan IR.
- [ ] **10** — Compile the complete editable Studio document. `document::compile_bundle` is the editor path and keeps characters, kit, world, engine values, seats, and book links when the book has no procedures. The host plan publishes owned resources (`ada.nerve`, `lamp.light`, `fog.severity`) and lowers a versioned play to a procedure. Still open: table layouts as played seats, and a recorded comparison of the Studio report and the host plan on the installed wheel. `import_checks` stays the procedure-only importer.
- [ ] **11** — Rehearsal and live play share execution semantics, not only the check formula. Margin, success, a payment bound, and a modifier addition go through `resolution`. A parity test runs one check, one condition shift, and one cost through the Python runner, the Rust executor, and rehearsal. Still open: guards, nested calls, interruptions, timing, and progression on one authored scenario.
- [ ] **12** — An executable edit has to change later play. The locked wording is `P1A-12` in `docs/acceptance/requirements.yaml`. `engine/tests/test_executable_fields.py` mutates difficulty, item cost, a condition, a reaction allowance, a card effect, visibility, a clock threshold, and a shared engine value, and each one changes an outcome. Advice is classified as presentation and does not change the digest. A digest or index change, including `engine/tests/test_field_consumers.py`, does not close this item. Unrelated consumers and save/reload are still open.
- [ ] **22** — A seated command that carries an id is stored once, including a rules refusal, and that refusal commits with its replay entry. The player desk, GM desk, and browser reuse the id, and the browser keeps every outstanding id. A save that fails restores the campaign and leaves no replay entry, so the retry is the only step replay runs. A stale decision ticket is rejected on replay. Two seats keep their own ids across a reconnect. A command that arrives with no id is a separate submission and is not idempotent. Still open: the same suite on the installed Rust extension after CI is green.
- [ ] **24** — The native dependency ledger is [docs/native-dependencies.md](native-dependencies.md). Supported blank procedure games run on Rust. Dicebound, Ember, BRP / Call of Cthulhu, and the other catalogue families stay on their Python builtins. Still open: replacement tests and before-and-after play for each native decision that moves.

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
| Campaign persistence | Python host |
| Authentication and networking | Python host |
| AI and voice integrations | Python host |
| Authoring interface | Studio |

**Exit requirement:** Not met. R1–R4 and R6 hold, and the transaction fixes for a failed save, a duplicate retry, a stale decision, a non-atomic refusal, and an intervening command are in place. Items 09, 10, 11, 12, 22, and 24 stay open until a blank project compiles every authored mechanic into play, rehearsal and live play agree beyond the check formula, each executable field shows a gameplay consequence, and the installed wheel is green on macOS and Windows. Keep all 461 golden cases.

The table above is that campaign's ownership. The host persists the campaign, draws the faces Rust names, and walks the replay log. A save already pinned to Python stays on Python. A catalog family stays on its Python kernel. P1B is the phase that removes the second walk and the Python gameplay path, once a pinned campaign no longer needs them.

A rules-core pull request publishes that run as a **Rules core** artifact: the installed-bridge pytest output and the reference-tape result, tied to the commit. Enable Pull Request Artifacts in GitHub Feature Preview to see the Artifacts tab.

---

# P1B — Major architecture refactor and cleanup

Once Rust authority is established, consolidate the codebase.

- [ ] **25** — Separate Rust compiler, evaluator, execution, projection and replay responsibilities.
- [ ] **26** — Reduce Python gameplay integration to a thin host adapter.
- [ ] **27** — Break up Studio's large application model into focused modules.
- [ ] **28** — Consolidate saving, loading, importing, migration and version handling.
- [ ] **29** — Remove duplicated indexing, compilation, availability and status calculations.
- [ ] **30** — Remove obsolete code, redundant adapters, disconnected controls and unused flags.
- [ ] **31** — Standardise diagnostics, instrumentation and performance measurements.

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
- Measure compilation, loading, saving and preview performance.

**Exit requirement:** Every supported gameplay command follows one authoritative execution path, with no duplicated interpretation in Studio or the host.

---

# P1C — Complete the rules engine's system capabilities

This is where we ensure Enedi can genuinely support original rulesets created from scratch.

## 13 — Procedures and expressions

- [ ] Typed inputs and outputs.
- [ ] Arithmetic and derived values.
- [ ] Comparisons and logical conditions.
- [ ] Target selection.
- [ ] Result bands and degrees of success.
- [ ] Branches and nested effects.
- [ ] Bounded loops.
- [ ] Reusable helper procedures.
- [ ] Explicit return values.
- [ ] Circular dependency detection.

## 14 — Resources, costs and ownership

- [ ] Personal resources.
- [ ] Shared resources.
- [ ] Object-owned resources.
- [ ] Location-owned resources.
- [ ] Multiple simultaneous costs.
- [ ] Conditional payments.
- [ ] Refunds and refusal handling.
- [ ] Minimum and maximum bounds.
- [ ] Independent instance ownership.

## 15 — Timing, reactions and interrupts

- [ ] Before and after execution windows.
- [ ] Simultaneous decisions.
- [ ] Reaction allowances.
- [ ] Priority resolution.
- [ ] Protected execution steps.
- [ ] Nested interruptions.
- [ ] Pass and decline handling.
- [ ] Suspended execution across restarts.

## 16 — Characters and progression

- [ ] Custom character schemas.
- [ ] Fields and attributes.
- [ ] Tracks and face grids.
- [ ] Proficiencies.
- [ ] Character creation budgets.
- [ ] Progression thresholds.
- [ ] Loadout limitations.
- [ ] Injuries and permanent losses.
- [ ] Reversible conditions and cures.
- [ ] Character validation.

## 17 — Kit and abilities

- [ ] Object templates.
- [ ] Independent object instances.
- [ ] Equipment and inventory.
- [ ] Equip, stow and swap.
- [ ] Granted actions.
- [ ] Passive and active abilities.
- [ ] Costs, targeting and timing.
- [ ] Tags and conditional interactions.
- [ ] Ability removal and revocation.
- [ ] Versioned ability definitions.

## 18 — Dice and pools

- [ ] Standard and custom dice.
- [ ] Weighted faces.
- [ ] Symbols and blanks.
- [ ] Multiple dice and pools.
- [ ] Rerolls.
- [ ] Keep and discard.
- [ ] Symbol cancellation.
- [ ] Derived readings.
- [ ] Tie resolution.
- [ ] Probability verification.

## 19 — Cards, decks, zones and tokens

- [ ] Deck construction.
- [ ] Hands and private information.
- [ ] Draw and discard.
- [ ] Shuffle and reshuffle.
- [ ] Markets and purchasing.
- [ ] Zone capacity.
- [ ] Transfers and ownership.
- [ ] Reveal and conceal.
- [ ] Token placement and movement.
- [ ] Card-triggered procedures.

## 20 — World and time

- [ ] Places and connections.
- [ ] Travel requirements.
- [ ] Environmental modifiers.
- [ ] Climate and weather.
- [ ] Conditions and durations.
- [ ] Clocks and thresholds.
- [ ] Preparatory and counted actions.
- [ ] Scheduled events.
- [ ] Random tables.
- [ ] Table result consumers.

## 21 — Scenario, knowledge and GM integration

- [ ] Scenario state.
- [ ] Facts and knowledge.
- [ ] Objectives and progression.
- [ ] Graph relationships.
- [ ] Discovery and revelation.
- [ ] Narrative event triggers.
- [ ] Human GM decisions.
- [ ] AI GM permissions.
- [ ] Player and spectator visibility.
- [ ] Prevention of unauthorised information grants.

## 23 — Book and Engine integration

- [ ] Migrate existing executable Book mechanics.
- [ ] Maintain one executable identity per rule.
- [ ] Generate readable rules from executable definitions.
- [ ] Preserve editable guidance and advice.
- [ ] Maintain source references.
- [ ] Update generated explanations when mechanics change.
- [ ] Invalidate affected test evidence.

**Exit requirement:** Every executable field can be demonstrated changing an actual outcome, decision, state, timing window or available action.

This is the original **Reference problem** we discussed. A binding intended to drive gameplay must have an observable mechanical consequence.

---

# P2 — Rules editor and v1.3 mockup parity

This is the dedicated Rules editor pass.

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
- [ ] Dark navigation and contextual inspector.
- [ ] Consistent typography and spacing.
- [ ] Clear icons, medals and status treatments.
- [ ] Reusable components.
- [ ] Context-sensitive editing.
- [ ] Human-readable rule construction.
- [ ] Guided first-rule creation.
- [ ] Editable starting patterns for common mechanics.

**Exit requirement:** A new author can create a working ruleset from a blank project without entering internal IDs, editing JSON or requiring developer assistance.

---

# P3 — Wider Studio UI and usability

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

- [ ] Ruleset packaging.
- [ ] Scenario packaging.
- [ ] Dependency declarations.
- [ ] Compatibility checking.
- [ ] Package validation.
- [ ] Import and installation.
- [ ] Listings and ownership.
- [ ] Version updates.
- [ ] Campaign version pinning.
- [ ] Rollback.
- [ ] Intentional campaign upgrades.

## 54 — Final release approval

- [ ] Independent blank-project authoring.
- [ ] Two real multiplayer seats.
- [ ] Existing game compatibility.
- [ ] GM-led scenario.
- [ ] Complete cross-system propagation.
- [ ] Independent marketplace package installation.

---

# Standing instructions for Cursor

I'd apply these throughout development.

1. **Rust owns gameplay mechanics.**
2. Every executable field requires a functioning consumer.
3. Every supported mechanic requires an authoring interface.
4. Every gameplay mutation passes through the common command interface.
5. Rehearsal, simulation, live play and replay must agree.
6. Python gameplay logic remains available for compatibility and comparison during migration.
7. Preserve the 461 golden cases and version intentional changes.
8. Never silently substitute unsupported functionality.
9. Remove duplicated code only after identifying its callers and proving replacement behaviour.
10. Close tasks against observable acceptance tests.
11. Preserve existing campaigns throughout migration.
12. Complete the dedicated visual overhaul after the underlying architecture stabilises.

**The current instruction is to keep P1A open and to limit P1B to structural work that supports it.** Separate compiler responsibilities, consolidate duplicated execution, clarify Rust module boundaries, separate the Studio document from editor state, consolidate diagnostics, and remove code that is already proven dead. Leave the legacy Python executors and the compatibility adapters in place. Do not start a Rules editor visual overhaul. A saved Python pin still has to be able to run.