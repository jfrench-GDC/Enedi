# Enedi authoring core

The rules, the table host and the saves of every game, and the compiler for the `authoring_v2` format. A successful authoring report carries no permission to launch a campaign.

## Run the checks

The agent gate is `python tools/agent_ci.py` from the repository root. It runs the cargo commands below, and the tests that play whole tables.

From the repository root, the Rust checks are:

```sh
cargo test --locked --manifest-path core/Cargo.toml
cargo clippy --locked --manifest-path core/Cargo.toml --all-targets -- -D warnings
```

All 461 golden procedure tapes, recorded with the retired Python runner, replay in `tests/executor_tapes.rs`. A save that a Python table made is refused, and its file is left unchanged.

## Source and results

The Rust definitions in src/model.rs generate ruleset.schema.json. Regenerate it with `cargo run --locked --manifest-path core/Cargo.toml --bin export_schema > core/ruleset.schema.json`. Changing a saved field requires updating the fixture so the generated coverage check can reach it. The test walks all property declarations, including tagged variants, and verifies the checked-in schema against the module.

The Harbour fixture uses separate owners for Ada, Bo, a lamp and the port. A reference names its owner, kind and local ID. For example, `lamp.field.light` and `ada.track.light` have independent storage identities. The only resource is explicitly declared. Changing the price of lighting the lamp reaches the ability, procedure and action through the dependency graph.

- The index maps qualified IDs to source paths. Readers list direct consumers. Affected lists downstream dependants, including actions.
- Actions list candidate entries by seat. Rehearsal checks costs against case balances. Campaign permissions and privacy still depend on the live host.
- The plan retains every typed rule and excludes the presentation block. The SHA-256 digest covers canonical UTF-8 JSON with sorted keys. This digest is specific to this draft format.
- Semantic errors retain the index and diagnostics and suppress the plan, digest and actions. Invalid JSON, unknown fields and structurally invalid variants fail deserialization.

## Check an Engine Value in native Studio

The Studio crate links this crate directly. Its **Native check** section appears in the Engine and Try It inspectors for single numeric rolls in eligible blank rulesets. **Test in Rust** compiles the working copy on demand. The normal Run command and campaigns keep their existing execution paths. Native rehearsal never writes back a converted document.

1. Start a blank ruleset. In Engine Values, add a number called Target with a value of 15.
2. In Engine, add a check, select its roll step and choose Target as the difficulty source.
3. In Try It, set the fixed d20 face to 14 and choose **Test in Rust**. Expect failure by one.
4. Choose **Edit shared value** and change Target to 14. Follow **Read by** back to the check. The previous result is stale. Run again to see a pass with margin zero.
5. Add an unsupported operation to the check. Native testing must explain the refusal. The regular procedure editor and runner remain available.

A named integer appears once in the plan as `settings.value.<id>`. The compiler follows it to every dependent check and action. Literal difficulties retain their actor-scoped identities. The importer checks the entire v1 procedure document, so an unsupported sibling procedure also prevents this preview.

The same panel now accepts a named instrument, a player choice and conditional effects on that draft.

- **Custom faces.** In the roll step, choose **Use a custom die**. Each face is a number, a symbol or blank, with a weight. **Test in Rust** reads those faces. Position 1 is the first face. The table runner still rolls `sides` and does not read the instrument.
- **Instrument.** Pick a saved instrument on the roll. Changing **Die sides** returns the roll to numbered faces.
- **Choice.** **Player choice** adds Accept and Refuse. Choose an answer in the native panel, then test. Leaving the answer empty reports the prompt and does not commit the branch.
- **Conditional effects.** A branch on the check's success, or the branch after a choice, can change a resource or track, or apply a condition for a number of turns. A symbol face on a numeric check is refused, and the previous pass is not reused.

It still cannot reopen a pending SQLite choice, execute a Dicebound pool or run a family instrument. Live campaigns keep their existing executor.

From the repository root, run the Rune interaction test with checkout content even when Cargo builds outside the tree.

```sh
DM_ENGINE_DIR="$PWD/engine" DM_CONTENT="$PWD/engine" cargo test --locked --manifest-path studio/Cargo.toml native_bound_check
```

## Rehearse an authored action

Run from the repository root. Use a new filename for the import. The CLI reads the source and prints JSON on stdout.

```sh
cargo run -q --locked --manifest-path core/Cargo.toml --bin rehearse -- import-checks engine/rulesets/ash-ledger.json > bell-draft.json
cargo run -q --locked --manifest-path core/Cargo.toml --bin rehearse -- run bell-draft.json core/tests/bell-case.json
cargo run -q --locked --manifest-path core/Cargo.toml --bin rehearse -- run core/tests/harbour.json core/tests/harbour-case.json
```

The importer accepts the v1 procedure section of written blank profiles: single numeric character checks, named instruments, boolean player choices and branches whose effects adjust a resource or track or apply a condition. It preserves the original JSON data, identifies source paths and lists profile sections outside the import. Unsupported steps reject the entire import. There is no write-back. Native family rules, prose, character binding and full profile conversion remain outside this importer. A named instrument does not change the live runner, which still rolls `sides`.

In bell-draft.json change `draft.rules.values[0].initial.number` from 15 to 14 and repeat the second command. The two forced rolls initially miss and pass. Both now pass. The CLI also accepts `run-checks PROFILE CASE` to import and run in memory.

The runner recompiles each draft and executes its typed plan. Each case starts fresh. A play command supplies a seat and action. Optional positions select one-based face slots in draw order. Unforced draws use the case seed and authored weights. A blank, a symbol and a numeric zero are distinct. Numeric checks require numeric faces. Harbour exercises an ability, payments, movement, modifiers, helper calls, a clock and condition expiry. Zone and deck declarations have no draw mechanics here.

A receipt records the state after each command. A missed check is accepted with a false output. Only successful commands publish root check captures and outputs. A refusal discards tentative writes and random draws. Its attempted_trace is private debugging data. Never expose the case API or its trace as a campaign endpoint. Non-automated procedures require an external decision and are refused in this version.

## Pause a helper and resume it

To run the recorded case use the Rust CLI with `run core/tests/harbour.json core/tests/signal-case.json`. Ada pays one oil and rolls a coin provisionally. A helper asks Bo how to signal. At the prompt the committed balances remain two oil and one light. Flash calls another helper and ends with one oil, two light and one tide segment. Cancellation and failed branches restore the original state, including the random stream.

Automated procedures can ask explicit player questions. This does not give the runner authority to make a GM ruling. Each choice names one seat, a prompt and distinct option IDs with ordered effects. Within a case, an open choice blocks other actions and end-turn. Its ticket is the one-based command number that opened it. Invalid answers preserve the offer. Valid answers consume it, even if resolving the branch fails. A pending receipt accepts the command but publishes no tentative captures, effects or outputs.

The Rust stack holds the remaining steps and effects within a run. `rehearsal` replays the input history to rebuild the stack, and checks the plan digest and prior receipts. It handles short author tests with one active action. It provides no network authentication, parallel root actions or live campaign recovery.

## Next acceptance work

1. Extend import coverage against saved Studio documents. Preserve owner identities and separate guidance from mechanical obligations. Keep native profiles on their existing path.
The audit in docs/audit-t05-t1.md identifies outstanding integration checks. No release gate is closed by this branch.
