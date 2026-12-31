# Shipped content and table tests

`engine/` holds the shipped rulebooks (`rulesets/`), scenarios (`scenarios/`), and the Python tests that play them. The rules, the table host and the saves are Rust, in `core/`. Nothing here runs in the app.

## Rules that bind this tree

- Do not add Python outside `tests/`. [M7](../docs/plan.md) ports the tests to Rust. Do not delete a test because its language changed.
- The tests play a table through the Rust host. `tests/rust_table.py` starts `core/examples/test_table.rs` for a table in one process, and `tests/native_table.py` starts `enedi_host` for a table over HTTP. Do not write a second rules engine to compare with.
- The answers of the retired Python rules are fixed values in `tests/python_games/`, `tests/fixtures/` and `core/tests/recorded*`. Do not change one to make a test pass.
- Catalog rulesets (`book.built_in`) and scenarios (`scenario.built_in`) are read-only. Edits go through a copy. Credits stay structured: see `.cursor/rules/shop-metadata-ui.mdc`.
- Unsupported mechanics produce an actionable diagnostic. They do not fail open into a partial write.

## Authoring content

Ship playable behaviour in `engine/rulesets/` and `engine/scenarios/` when that is what the table runs. Studio must be able to produce the same shape. A YAML or JSON edit that the editor cannot round-trip is unfinished.

`tests/golden/procedure_tapes.json` is replayed by `core/tests/executor_tapes.rs`.

## M2.0 host boundary

Follow the [neutrality amendment](../docs/tdd-v1.3-m2-neutrality.md). Send trusted scene facts and typed inputs. Never derive costs, skill defaults or effects from an identifier. Test a fabricated target, a target hidden since projection, and unrelated games sharing resource keys. Never repin old saves.
