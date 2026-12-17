# M2.0 mechanics audit

17 December 2026. Integration of main b190b54 and the local M2 work at 698aeb3. [Design contract](tdd-v1.3-m2-neutrality.md) · [Migration gates](plan.md) · [Ownership and rollback](ownership.md) · [File inventory](mechanics-inventory.tsv)

## Scope and method

The Rust scanner examines tracked and non-ignored new source, web, SQL, data and configuration files across the repository. It inventories files with zero hits too. It omits binary assets, Markdown, lockfiles and build outputs. Run from the root of a clean checkout.

```sh
rustc --edition=2021 tools/mechanics_audit.rs -o /tmp/enedi-audit
/tmp/enedi-audit > /tmp/mechanics-inventory.tsv
diff -u docs/mechanics-inventory.tsv /tmp/mechanics-inventory.tsv
```

| Scope | Scanned | With candidates |
|---|---:|---:|
| Rust core | 16 | 11 |
| Engine and host | 105 | 95 |
| Native Studio | 80 | 62 |
| Browser | 36 | 28 |
| Site, design, platform and other files | 42 | 27 |
| Data and configuration | 99 | 49 |
| Tools and workflows | 33 | 11 |
| Tests and fixtures | 216 | 191 |
| Total | 627 | 474 |

Columns count lines containing game vocabulary, possible dispatch, state lookups and policy terms. A line can belong to several columns. The final column samples the first six matching lines. The scan includes comments and embedded tests. A hit is a prompt for review. It cannot detect every numeric constant, indirect lookup, generated branch or implicit default. The findings below come from tracing selected high-risk consumers. The inventory does not certify every line reviewed.

## Priority and disposition

Paths are relative to the repository. P0 blocks claiming a neutral or safe live route. P1 blocks broad authoring and family sign-off. P2 is cleanup after parity.

| Priority | Evidence and current behaviour | Replacement and proof |
|---|---|---|
| P0 | core/src/catalogues.rs resolves by family and call. It contains d20 thresholds, Fourth healing, Fate shifts, Quorum roles and other policy. core/src/executor.rs family_roll and storyteller_roll call named implementations. | Confine to historical plans. Compile editable counts, bands, comparison, cancellation and effects. Run the same graph without the catalogue present. |
| P0 | engine/dmcore/systems.py resolves builtin, authored and declarative routes. engine/dmcore/engine.py, engines/, kernels.py and procedure_sets.py still judge catalogue play. An example with family blank proves a different route. | Move each profile to validated authored content, compare the live seat and persisted command log with Python disabled, then change routing. Keep old pins readable. |
| P0 | engine/dmcore/procedure_play.py TableRunner.ensure_actor still seeds through blank_play.py acting_* functions. Some derive modifiers and Quorum bonuses in Python. core/src/migration.rs now retains explicit sheet selectors. Rehearsal consumes owner-scoped numbers. | Move field projection and arithmetic to Rust. Give the author a typed field picker and missing-value policy. Reject cross-owner, invalid and out-of-bounds values before writes. Demonstrate the same initial state on a fresh seat and in rehearsal. |
| P0 | core/src/executor.rs op_strike, op_react and core/src/rehearsal.rs still embed a one-point spend, attack die, automatic extremes and wound model. The previous attribute allowlist and inferred lowercase face account have been removed. | Decompose into declared payment, draw, predicate, target and effect. Test a six-sided contest with no automatic extremes and a non-damage consequence. |
| P0 | core/src/offers.rs and executor.rs now share the visible living other-seat check for strike and opposed actions. Recognition still inspects operations and aim references. Arbitrary non-self adjustments and family instruments remain restricted. | Author a target policy, validate capability and ownership on submission and after interruption, and compare private projections. Never whitelist a family or publish a hidden seat to make a test pass. |
| P0 | core/src/executor.rs live_explosion requests each extra numeric face and records the combined total. Historical non-live rolls use a separate guard. Custom weighted instruments and catalogue recursion still need one policy. | Test exhaustion, interruptions, custom faces and logged replay against one bounded expansion operation. Preserve existing seeded tapes. |
| P1 | engine/dmcore/systems.py _blank_allowance and procedure_sets.py bake a reaction counter into generated rules. Studio engine_values.rs assigns ranges by identifier. contract.py previously reported a reader solely because a resource was named reaction. | Reader inference has been removed from the host report. Bind the reset to the declared setting in the template, move bounds to metadata and prove zero, rename and unrelated reuse. |
| P1 | studio/src/odds.rs has a separate Storyteller sampler. rules_engine.rs, desk.rs, model.rs, chargen.rs and procedure_author.rs contain family controls, defaults and presentation. | Inspect each consumer. Retain labelled templates. Replace inferred editor constraints and probability calculations with a typed schema and compiled rehearsal. Verify blank authoring, copy, edits and reopen. |
| P1 | engine/dmcore/creation/, dice.py, attacks.py, rulings.py and scenario.py contain prerequisites, attribute conventions, combat phases and scenario defaults. | Move legal choices, progression, setup, timing and consequences to declared graphs. Keep factual location, identity, persistence and access checks in the platform. |
| P1 | engine/dmcore/web/index.html, editor.html, ui.js and panels/ select game-specific controls. serve.py and theater.py translate actions and outcomes. | Drive buttons, eligibility, targets and explanations from the seat projection. Compare browser, GM and native output for the same command. Presentation labels can remain. |
| P2 | engine/dmcore/blank_play.py mixes generated examples and host adapters. The site Minster demo, design references, sample books, kits, tests and golden tapes also name games. | Extract editable examples as data once authors can reproduce them. Keep test oracles independent. Separate demo behaviour from the installed engine. No authority transfer inferred from a string in art, copy, shop or account code. |

## Route register

The installed host test in engine/tests/test_m2_neutrality.py compares the discovered profile set and statuses with the reviewed set. A new file, unexpected route or missing entry fails. It projects and reloads the Rust pin for procedure profiles. It does not exercise a six-outcome matrix for every entry.

| Observed route | Profiles | Sign-off status |
|---|---|---|
| procedures | ash-ledger | Rust pin on first projection and reload. No complete live decision matrix. |
| book_only | deathtodice, ui-smoke-rites | No executable procedure in the shipped document. Keep non-runnable. |
| authored | vampire-masquerade, world-of-darkness, year-zero | Legacy evaluator remains. |
| declarative | lantern-struggle, relay-compact | Legacy kernel remains. |
| builtin | amber, brp, coc7, contextbound, d20, dicebound, ember-lite, fate, fifth, fitd, fourth, gumshoe, gurps, icrpg, ore, osr, quorum, storyteller, tiny | Catalogue decisions remain. |

## Verification and rollback

The Rust literal guard covers top-level core source files except the existing catalogue, with explicit transitional exceptions for the Storyteller instrument and three legacy sheet selectors. It is a narrow regression check. Extend behavioural coverage whenever a binding moves. Audit tests use unrelated names, a zero seed, changed authority between offer and command, repeated rolls, hidden steps and retries.

Still required are seeded success, miss, refusal, interruption, retry and reload per supported profile, comparison of private and public state, and CP-01 through CP-09 on installed original dice, deckbuilding, cooperative and Dicebound projects. See section 50 of the plan for the exact cases. No acceptance evidence is registered by this inventory. Revert the integration before rollout if a compatibility check fails. Never change a saved executor pin to bypass a failure. Experimental pre-merge face steps must now provide an explicit personal resource. The main baseline did not ship that operation.

### Installed runtime probes added here

- CP-01 partial. The original Shoals dice probe holds the drawn face at four. Difficulty four grants one mark and unlocks crossing. Difficulty five grants nothing and leaves crossing blocked. The same behaviour holds with tide, reaction and spot as the resource key. A duplicate command takes no further draw.
- CP-02 partial. The face-edit test binds the printed symbol and the affected personal balance independently. The other seat remains unchanged. A complete follow-on proficiency and spend test is still required.
- CP-09 partial. Removing the explicit resource from a face step produces a path-specific import error. Continue through Studio publication and each missing consumer class.

The original deckbuilding and cooperative projects and the full Dicebound matrix remain open. The rules schema fixture now carries a separate helper so the existing tally procedure retains its behaviour.
