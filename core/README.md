# Enedi authoring core

This branch starts the compiler-first rollout from 18a8d47. It can compile a document in the explicit `authoring_v2` format in Rust and through the installed Python extension. Existing Studio profiles, including Dicebound, keep their existing save and execution paths. A successful authoring report carries no permission to launch a campaign.

## Run the checks

From the repository root with a virtual environment active, run the following commands.

```sh
cargo test --locked --manifest-path core/Cargo.toml
cargo clippy --locked --manifest-path core/Cargo.toml --all-targets --features python -- -D warnings
python -m pip install "maturin>=1.7,<2" pytest jsonschema PyYAML
maturin develop --locked --manifest-path core/Cargo.toml --features python
PYTHONPATH=engine python -m pytest -q core/tests/test_authoring.py engine/tests/test_core_bridge.py
python engine/tools/record_procedure_tapes.py --check
```

The dedicated workflow builds a wheel on macOS and Windows and imports it in a fresh Python process. The extension exposes compile_authoring, round_trip and authoring_schema. The separate Rust executor comparison is expected to skip until start and resume are implemented. Selecting Rust explicitly with `--check --executor rust` must fail with EXECUTOR_UNAVAILABLE while those functions are absent.

## Source and results

The Rust definitions in src/model.rs generate ruleset.schema.json. Regenerate it with `cargo run --locked --manifest-path core/Cargo.toml --bin export_schema > core/ruleset.schema.json`. Changing a saved field requires updating the fixture so the generated coverage check can reach it. The test walks all property declarations, including tagged variants, and verifies the checked-in schema against the module.

The Harbour fixture uses separate owners for Ada, Bo, a lamp and the port. A reference names its owner, kind and local ID. For example, `lamp.field.light` and `ada.track.light` have independent storage identities. The only resource is explicitly declared. Changing the price of lighting the lamp reaches the ability, procedure and action through the dependency graph.

- The index maps qualified IDs to source paths. Readers list direct consumers. Affected lists downstream dependants, including actions.
- Actions list candidate entries by seat. Dynamic affordability, privacy and current campaign state still belong to the future executor.
- The plan retains every typed rule and excludes the presentation block. The SHA-256 digest covers canonical UTF-8 JSON with sorted keys. This digest is specific to this draft format.
- Semantic errors retain the index and diagnostics and suppress the plan, digest and actions. Invalid JSON, unknown fields and structurally invalid variants fail deserialization.
- Conditions, abilities, dice, tables, clocks and connections are data in this plan. No evaluator runs them yet. The schema test confirms preservation and classification. It cannot certify that a field changes play.

## Next acceptance work

1. Extend the model against real saved Studio documents. Add a reversible importer that maps owner identities, preserves source paths and separates guidance from mechanical obligations. Refuse ambiguous prose and unsupported operations with a repair path. Protect original profiles and do not migrate native family rules implicitly.
2. Compare the equivalent legacy subset with the Python compiler on shared fixtures. Record any deliberate differences in semantics. Keep the original compiler and Book save path until coverage and migration are proven.
3. Execute typed plans directly. Prove each executable field in play. Verify starts and resumes against the recorded digests and add scenario and host command coverage outside the runner tapes. The existing tapes cover individual runner calls and do not certify full GM sessions.
4. Connect Studio to this crate and replace duplicate calculations only after equivalence tests pass. Require a recorded native authoring run and human review before closing a task.

The audit in docs/audit-t05-t1.md identifies outstanding integration checks. No release gate is closed by this branch.
