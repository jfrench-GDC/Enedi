# M2.0 mechanics audit

20 December 2026. Check and card migration against main 306f4f4. [Design contract](tdd-v1.3-m2-neutrality.md) · [Migration gates](plan.md) · [Ownership and rollback](ownership.md) · [File inventory](mechanics-inventory.tsv)

## Scope and method

The Rust scanner examines tracked and non-ignored new source, web, SQL, data and configuration files across the repository. It inventories files with zero hits too. It omits binary assets, Markdown, lockfiles and build outputs. Run from the root of a clean checkout.

```sh
rustc --edition=2021 tools/mechanics_audit.rs -o /tmp/enedi-audit
/tmp/enedi-audit > /tmp/mechanics-inventory.tsv
diff -u docs/mechanics-inventory.tsv /tmp/mechanics-inventory.tsv
```

| Scope | Scanned | With candidates |
|---|---:|---:|
| Rust core | 19 | 14 |
| Engine and host | 105 | 95 |
| Native Studio | 80 | 62 |
| Browser | 36 | 28 |
| Site, design, platform and other files | 42 | 27 |
| Data and configuration | 116 | 66 |
| Tools and workflows | 33 | 11 |
| Tests and fixtures | 217 | 192 |
| Total | 648 | 495 |

Columns count lines containing game vocabulary, possible dispatch, state lookups and policy terms. A line can belong to several columns. The final column samples the first six matching lines. The scan includes comments and embedded tests. A hit is a prompt for review. It cannot detect every numeric constant, indirect lookup, generated branch or implicit default. The findings below come from tracing selected high-risk consumers. The inventory does not certify every line reviewed.

## Priority and disposition

Paths are relative to the repository. P0 blocks claiming a neutral or safe live route. P1 blocks broad authoring and family sign-off. P2 is cleanup after parity.

| Priority | Evidence and current behaviour | Replacement and proof |
|---|---|---|
| P0 | core/src/catalogues.rs resolves by family and call. It contains d20 thresholds, Fourth healing, Fate shifts, Quorum roles and other policy. core/src/executor.rs family_roll and storyteller_roll call named implementations. | Confine to historical plans. Compile editable counts, bands, comparison, cancellation and effects. Run the same graph without the catalogue present. |
| P0 | engine/dmcore/systems.py resolves builtin, authored and declarative routes. engine/dmcore/engine.py, engines/, kernels.py and procedure_sets.py still judge catalogue play. An example with family blank proves a different route. | Move each profile to validated authored content, compare the live seat and persisted command log with Python disabled, then change routing. Keep old pins readable. |
| P0 | Rust-pinned seats now seed missing balances through core/src/sheet.rs. Custom fields and tracks use exact keys. Studio previews read the selected character only and retain template defaults on save. Python acting_* helpers remain on the legacy path and core/src/catalogues.rs retains historical scalar policy. | Replace legacy arithmetic with authored projections. Add a typed Studio picker and compare fresh-seat initialisation with rehearsal. Test missing required sources and import diagnostics. |
| P0 | Rust strike and reaction now share authored payment, die size and exceptional faces across offers, execution and rehearsal. A strike now names the balance that lowers its roll, and a book that names its number sources reads no balance its steps do not name. An older book keeps the `omen` balance. The damage model and named operations remain coupled to combat. | Replace fixed consequences with independent effects. Demonstrate a contest producing a non-damage consequence and keep historical pins readable. |
| P0 | Live procedures support an explicit other-seat adjustment on opted-in personal resources. The core rechecks the living, visible, co-located seat at submission and on answer. Studio edits the permission and target separately. Typed import, rehearsal and host publication preserve both. A helper can supply the target requirement. A Rust seat offers a known family call and a Storyteller roll. Repeat thresholds and exploding numeric dice stay offered. A condition can reach another seat when its row sets `other_write`, under the same visibility and location checks. A book that names its number sources can no longer publish a family or Storyteller roll. Older books keep both. | Prove the complete saved Studio project through installation and redacted replay. Preserve refusal for unsupported target forms. Catalogue family dispatch remains until each family is an authored graph. |
| P0 | core/src/executor.rs live_explosion requests each extra numeric face and records the combined total. Historical non-live rolls use a separate guard. Weighted numeric instruments now use the same bounded live loop. Typed checks share the 80 extra face limit in rehearsal. Catalogue recursion remains separate. | Test exhaustion, interruptions, custom faces and logged replay against one bounded expansion operation. Preserve existing seeded tapes. |
| P1 | The save path compares the previous and regenerated documents in full. Editing a resource or reset named reaction no longer loses the change. The legacy template in procedure_sets.py still bakes in the allowance. Studio engine_values.rs still assigns legacy ranges by identifier. contract.py previously reported a reader solely because a resource was named reaction. | Reader inference has been removed from the host report. Bind the reset to the declared setting in the template, move bounds to metadata and prove zero, rename and unrelated reuse. |
| P1 | studio/src/odds.rs has a separate Storyteller sampler. rules_engine.rs, desk.rs, model.rs, chargen.rs and procedure_author.rs contain family controls, defaults and presentation. | Inspect each consumer. Retain labelled templates. Replace inferred editor constraints and probability calculations with a typed schema and compiled rehearsal. Verify blank authoring, copy, edits and reopen. |
| P1 | engine/dmcore/creation/, dice.py, attacks.py, rulings.py and scenario.py contain prerequisites, attribute conventions, combat phases and scenario defaults. | Move legal choices, progression, setup, timing and consequences to declared graphs. Keep factual location, identity, persistence and access checks in the platform. |
| P1 | engine/dmcore/web/index.html, ui.js and panels/ select game-specific controls. serve.py and theater.py translate actions and outcomes. | Drive buttons, eligibility, targets and explanations from the seat projection. Compare browser, GM and native output for the same command. Presentation labels can remain. |
| P2 | engine/dmcore/blank_play.py mixes generated examples and host adapters. The site Minster demo, design references, sample books, kits, tests and golden tapes also name games. | Extract editable examples as data once authors can reproduce them. Keep test oracles independent. Separate demo behaviour from the installed engine. No authority transfer inferred from a string in art, copy, shop or account code. |

## Game names in general code

`core/tests/mechanical_neutrality.rs` reads every file under `core/src` and `studio/src`. A shipped game's name, family or balance in one of them fails, unless the file is listed there with a reason. A listed name that is gone also fails, so the list can only shrink. Each file has one of four reasons.

| Reason | Meaning |
|---|---|
| Pinned | Keeps an older save or file reading as it did. A new book cannot reach it. |
| Plain | An ordinary word there, such as the name of a die. |
| Sample | Example content or tests. It decides no rule. |
| Replace | One game's rule still in code. It goes when that game is rebuilt as editable steps. |

In `core/src`, only `catalogue_play` holds `Replace` files. A second test keeps it that way. The `Replace` files in Studio are the editors and desk rows written for one family. On 29 December 2026 the product owner chose to rebuild every shipped game from the same editable steps an author's own book uses. M2 stays open until the last `Replace` row is gone.

## Step editors

Studio's Engine page draws a control for each step and field that `procedure_diagnose::step_keys` lists. The test `an_author_can_add_every_step_and_reach_every_field` in `studio/src/procedure_fields.rs` fails when the rules gain a field with no control. It names the few fields left out and the reason for each. `every_step_draws_every_field_it_lists` in `studio/src/tests/step_editor.rs` opens each step and looks for each control on screen.

## Route register

The installed host test in engine/tests/test_m2_neutrality.py runs in both the Rules and Engine gates. It compares the discovered profile set and statuses with the reviewed set. A new file, unexpected route or missing entry fails. It checks the runtime resolver and constructs and reloads all 25 playable campaigns. Both book-only entries must refuse resolution and campaign creation. New campaigns pin the versioned programs in engine/dmcore/checks through an explicit check_program reference. Relay Compact embeds its check in a declarative snapshot. Lantern Struggle pins the pool executor. Older snapshots retain their original route.

The 23 check profiles compare fixed faces, results, remaining draws and history against historical tables. Each profile has seeded success and miss cases, refusal, interruption before dice, retry, reload, replay and missing executor checks. A deterministic rank comparison varies the opposing rank. The protocol retrieve move also consumes the pinned roll in both Quorum and Relay. A draw request now commits as a waiting_roll pause before faces are supplied, and retry, reload and replay continue from that pause, including a seated retrieve. Lantern tests compare eight action and face combinations including two card commitments. Seeded strikes also exercise success, miss, interrupted payment, retry, replay, reload and refusal when the executor is missing. Host eligibility, protocol costs and effects, custom formulae, combat and other downstream consumers still need migration. These direct endpoints are outside the shared procedure command path. Studio does not yet author the expression programs.

| Observed route | Profiles | Sign-off status |
|---|---|---|
| procedures | ash-ledger | Revision 2 exposes the existing check. Seeded success and miss, forbidden target, persisted roll interruption, retry, reload, two projections, replay and missing-core refusal pass. No private effect in this check. |
| book_only | deathtodice, ui-smoke-rites | No executable procedure in the shipped document. Keep non-runnable. |
| authored | vampire-masquerade, world-of-darkness, year-zero | Rust for new standard checks. Other decisions remain under review. |
| declarative | lantern-struggle, relay-compact | Rust pool and card actions for Lantern. New Relay Compact and custom protocol overlays pin Frame play and retrieve checks to Rust. Older declarative pins without a nested Frame program stay on the Python overlay host. |
| builtin | amber, brp, coc7, contextbound, d20, dicebound, ember-lite, fate, fifth, fitd, fourth, gumshoe, gurps, icrpg, ore, osr, quorum, storyteller, tiny | Rust for new standard checks. New Quorum campaigns also pin Frame play to Rust. Other catalogue decisions remain. |

## Verification and rollback

The Rust literal guard covers top-level core source files except the existing catalogue, with explicit transitional exceptions for the Storyteller instrument and three legacy sheet selectors. It is a narrow regression check. Extend behavioural coverage whenever a binding moves. Audit tests use unrelated names, a zero seed, changed authority between offer and command, repeated rolls, hidden steps and retries.

Still required are seeded success, miss, refusal, interruption, retry and reload per supported profile, comparison of private and public state, and CP-01 through CP-09 on installed original dice, deckbuilding, cooperative and Dicebound projects. See section 50 of the plan for the exact cases. No acceptance evidence is registered by this inventory. Revert the integration before rollout if a compatibility check fails. Never change a saved executor pin to bypass a failure. Experimental pre-merge face steps must now provide an explicit personal resource. The main baseline did not ship that operation.

### Installed runtime probes added here

- CP-01 partial. The original Shoals dice probe holds the drawn face at four. Difficulty four grants one mark and unlocks crossing. Difficulty five grants nothing and leaves crossing blocked. The same behaviour holds with tide, reaction and spot as the resource key. A duplicate command takes no further draw.
- CP-02 partial. The face-edit test binds the printed symbol and the affected personal balance independently. The other seat remains unchanged. A complete follow-on proficiency and spend test is still required.
- CP-08 partial. In the original Shoals deck, buying a crew card consumes one shared store, reshuffles the discard into the empty stack and enables surveying. After reload, retry and a refused second purchase, playing the card produces a chart. Rust offers now recognise typed literal card IDs. Dynamic card expressions remain restricted.
- CP-08 partial. In the original bridge project, two actions call the same contribution procedure. Exhausting one seat’s personal effort leaves the other seat free to complete the shared span. The crossing becomes available to both after reload and retry. Crossing consumes the span for both. Equipment and symbol callers still need equivalent evidence.
- CP-09 partial. Removing the explicit resource from a face step produces a path-specific import error. Continue through Studio publication and each missing consumer class.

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
| CP-03 | Changing the available pool from one to two changes the affordable reactions after a retry and reload. This does not cover every reset window. |
| CP-04 | Moving a lantern from a pack to a hand and then to a beacon lights the scene. Another seat can read a signal until the light goes out. |
| CP-05 | Changing the duration of weaving changes when sunset fires. Retry does not advance the day. |
| CP-06 | A sprain affects only the bound action and owner. A cure restores the result on the same die face. |

These are procedure campaigns. The shipped Dicebound profile remains on its recorded route. The checks do not certify the complete project matrix, private history or the remaining family migrations.

### Installed propagation probes on 20 December

Running `python -m pytest -q tests/test_m2*.py -k test_cp0` from engine with the installed wheel exercised ten cases and seven subtests. CP-07 in test_m2_recall_mark.py reloads after the first grant. Only the actor knows the fact, sees the journal page and pays. The other seat retains its offer and balance. Replaying the same command does not duplicate the entry. This fills the single-grant reload case alongside CP-01, CP-08 and CP-09 in test_m2_neutrality.py and CP-02 through CP-06 and cooperative CP-08 in test_m2_strike.py. The complete installed project matrix, player interruptions and remaining authoring workflows are open.

### Installed projects and before-and-after play on 28 December

- test_requirement_50_regression.py runs CP-01 to CP-09 on three original books (a dice game, a deckbuilder and a cooperative crossing) and on the shipped Dicebound dock. Each book is published, installed with Python gameplay off, reloaded and retried. The original books are also replayed.
- test_requirement_24_before_and_after.py plays every Wave 3 decision that Python once decided on two different sheets and compares it with the catalogue function on the same faces. A decision added to an overlay without a row fails the test. Eight decisions are listed as new because Python left them to the table.
- The comparison changed three rules. A Fifth death save reports two failures on a 1 and a revival on a 20. ICRPG keeps effort up to 24. A new d20, Fifth, Fourth or OSR campaign can attack an enemy, which it refused before.
- The Wave 3 hit points, surges and hit dice are the sheet's own numbers. A published action reads them before it starts and writes them back when it finishes. A character at no hit points may take only an action whose requirement asks about them, such as a death save. An attack procedure on another seat wounds by one, and the d20 and Fifth damage procedures add to that wound.

### Blows, answers, sheets and offers on 28 December

- `checks/standing_blow.json` decides an enemy's answer and its armour bands on every family. `checks/storyteller_pool.json` decides Storyteller to-hit, damage and soak pools with the wound penalty and exploding tens. `test_requirement_24_a_new_table_never_asks_the_python_rules` plays eleven commands on all 25 playable profiles and fails if any function in `engine/dmcore/engines` is asked.
- `test_m2_sheet_and_offers.py` covers sheet bindings on published books: zero, missing optional and required, out of bounds, malformed, a renamed field, a same-named field, a paid balance that is never filled again, and a live read that follows the sheet. A sheet the book cannot read no longer stops the page. Each action is greyed out with the reason.
- The same file covers two seats: who pays and who is moved, a refused, missing, own or fallen target, a hidden balance that no refusal names, and who may answer during a pause. A requirement that reads another seat's number is refused at publication, because the offer is drawn before the target is chosen.
- `test_m2_theater_queue.py` drives a real browser. Continue steps from the roll to the enemy's answer to the omen. Text on the table keeps a contrast of 4.5 to 1 at 1280 and 390 pixels wide.

## What stays in Python after M2

A new campaign asks none of these to decide a check, a blow, an answer or an offer. Each row names what has to be true before it can be deleted.

Since M4 a live table of a built-in game keeps its scene and its people in Rust (`core/src/catalogue_play`). The omen penalty, light tiers, glance flags, mark numbers, damage dice, hit points and the enemy's staged answer are all worked out there, with no Python process. `test_catalogue_live_table.py`, `test_catalogue_live_gm.py` and `test_catalogue_stats.py` run with no Python to start and compare every save and log row with the Python game. A rulebook that someone edited or copied plays there too, by its author's numbers, which `test_catalogue_own_book.py` compares with Python. A rules file with no places is refused with a reason. A save on the Python rules is refused with a plain message, and its file is left unchanged.

| Kept | Why | Remove when |
|---|---|---|
| `engine/dmcore/engines/` and the Python branch of `system_check`, `attack`, `opposed_check`, `defence` and the action programs | Saves from before check pins resolve through them, and requirement 24 keeps them as the comparison baseline. `require_python_gameplay` guards each branch | No unpinned save is supported, and requirement 24 no longer names them |
| `engine/dmcore/procedures.py` runner and `kernels.py` | Campaigns pinned to the Python executor, and the 461 tapes on both executors | No Python pin is supported |
| Host inputs for Dicebound: the omen penalty summed from authored ailments, light tiers from places and carried lamps, glance flags and mark numbers | They are facts about the scene. The pinned procedures decide what the facts do | Built-in tables no longer use them. The Python code goes when the three kinds of table above no longer open in Python |
| `Engine.attack` damage dice, writing sheet hit points and staging the enemy's answer | The host owns entities and storage. Rust decides hit, critical, fumble, soak and defence | Built-in tables no longer use them. The Python code goes when the three kinds of table above no longer open in Python |
| Quorum role bonus on the desk (`Engine._quorum_state`) | Display only. The Frame program decides the roll | The desk reads the bonus from the offer |
| Rests, spell slots, level choices, pool refresh, the Amber auction and ORE between-session buying | No command plays them on any host. The module notes leave them to the table | Someone authors them. A blank Book can already author levelling, clocks and supplies |
