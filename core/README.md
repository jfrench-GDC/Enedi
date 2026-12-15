# Enedi authoring core

This branch starts the compiler-first rollout from 18a8d47. It can compile a document in the explicit `authoring_v2` format in Rust and through the installed Python extension. Existing Studio profiles, including Dicebound, keep their existing save and execution paths. A successful authoring report carries no permission to launch a campaign.

## Run the checks

From the repository root with a virtual environment active, run the following commands.

```sh
cargo test --locked --manifest-path core/Cargo.toml
cargo clippy --locked --manifest-path core/Cargo.toml --all-targets --features python -- -D warnings
python -m pip install "maturin>=1.7,<2" pytest jsonschema PyYAML
maturin develop --locked --manifest-path core/Cargo.toml --features python
PYTHONPATH=engine python -m pytest -q core/tests engine/tests/test_core_bridge.py
python engine/tools/record_procedure_tapes.py --check
```

The dedicated workflow builds a wheel on macOS and Windows and imports it in a fresh Python process. The extension exposes compile_authoring, round_trip, authoring_schema, import_checks and rehearse_authoring. The separate Rust executor comparison is expected to skip until start and resume are implemented. Selecting Rust explicitly with `--check --executor rust` must fail with EXECUTOR_UNAVAILABLE while those functions are absent.

## Source and results

The Rust definitions in src/model.rs generate ruleset.schema.json. Regenerate it with `cargo run --locked --manifest-path core/Cargo.toml --bin export_schema > core/ruleset.schema.json`. Changing a saved field requires updating the fixture so the generated coverage check can reach it. The test walks all property declarations, including tagged variants, and verifies the checked-in schema against the module.

The Harbour fixture uses separate owners for Ada, Bo, a lamp and the port. A reference names its owner, kind and local ID. For example, `lamp.field.light` and `ada.track.light` have independent storage identities. The only resource is explicitly declared. Changing the price of lighting the lamp reaches the ability, procedure and action through the dependency graph.

- The index maps qualified IDs to source paths. Readers list direct consumers. Affected lists downstream dependants, including actions.
- Actions list candidate entries by seat. Rehearsal checks costs against case balances. Campaign permissions and privacy still depend on the live host.
- The plan retains every typed rule and excludes the presentation block. The SHA-256 digest covers canonical UTF-8 JSON with sorted keys. This digest is specific to this draft format.
- Semantic errors retain the index and diagnostics and suppress the plan, digest and actions. Invalid JSON, unknown fields and structurally invalid variants fail deserialization.

## Rehearse an authored action

Run from the repository root. Use a new filename for the import. The CLI reads the source and prints JSON on stdout.

```sh
cargo run -q --locked --manifest-path core/Cargo.toml --bin rehearse -- import-checks engine/rulesets/ash-ledger.json > bell-draft.json
cargo run -q --locked --manifest-path core/Cargo.toml --bin rehearse -- run bell-draft.json core/tests/bell-case.json
cargo run -q --locked --manifest-path core/Cargo.toml --bin rehearse -- run core/tests/harbour.json core/tests/harbour-case.json
```

The importer accepts the v1 procedure section of written blank profiles with single numeric character checks and a boolean margin comparison. It preserves the original JSON data, identifies source paths and lists profile sections outside the import. Unsupported steps reject the entire import. There is no write-back. Native family rules, prose, character binding and full profile conversion remain outside this importer.

In bell-draft.json change `draft.rules.values[0].initial.number` from 15 to 14 and repeat the second command. The two forced rolls initially miss and pass. Both now pass. The bridge test checks every d20 face and compares the initial margins and outputs with Python. The CLI also accepts `run-checks PROFILE CASE` to import and run in memory.

The runner recompiles each draft and executes its typed plan. Each case starts fresh. A play command supplies a seat and action. Optional positions select one-based face slots in draw order. Unforced draws use the case seed and authored weights. A blank, a symbol and a numeric zero are distinct. Numeric checks require numeric faces. Harbour exercises an ability, payments, movement, modifiers, helper calls, a clock and condition expiry. Zone and deck declarations have no draw mechanics here.

A receipt records the state after each command. A missed check is accepted with a false output. Only successful commands publish root check captures and outputs. A refusal discards tentative writes and random draws. Its attempted_trace is private debugging data. Never expose the case API or its trace as a campaign endpoint. Non-automated procedures require an external decision and are refused in this version.

## Next acceptance work

1. Extend import coverage against saved Studio documents. Preserve owner identities and separate guidance from mechanical obligations. Keep native profiles on their existing path.
2. Compare more shared fixtures and prove each executable field changes play. Test live starts, resumes and campaign commands separately. The Python reference tapes cover individual runner calls.
3. Connect Studio to the crate after equivalence checks. Require a recorded native authoring run and human review before closing a task.

The audit in docs/audit-t05-t1.md identifies outstanding integration checks. No release gate is closed by this branch.
