# TDD v1.3 baseline

> The Python files named here were removed in M6. [The ownership ledger](ownership.md) says which Rust code does each job now.

Recorded for T0.1 on 15 December 2026, on `enedi/dicebound-engine-studio-pass` after `2dc54f0`.

## What this commit adds

- `engine/dmcore/blank_play.py` and `engine/tests/test_blank_authoring.py`: publish a complete book and pin a campaign to that digest.
- `engine/dmcore/book_plan.py`: copy authored zones onto the procedure document, and attach a procedure digest to each book entry.
- `engine/dmcore/examples.py`: the Tidal Archive payment, the fragment award, and the prism spend live in the procedure. The table reads those pools back from the host session.
- `engine/dmcore/scenario.py`: a procedures-runtime campaign pins that published digest.
- `engine/rulesets/ash-ledger.json`: one saved blank ruleset already on disk.

## Left untracked

`engine/rulesets/dicebound.json` is a Studio overlay of catalog Dicebound. With it present, `open_pool` returns `waiting_choice` and these fail:

- `test_procedure_sets.py::TestEveryRuleset::test_try_it_can_run_every_procedure`
- `test_procedure_sets.py::TestDicebound::test_opening_the_pool_counts_the_shown_faces`

The counts below were taken with that file moved aside. It is not part of the baseline.

Also left untracked: `engine/data/platform-feed.json`, `engine/data/platform-images/`, `site/assets/enedi/slipway-studio.mp4`, `studio/assets/art/`.

## Suite

246 passed, 0 failed. `PYTHONPATH=engine python3 -m pytest` on the files below.

| File | Collected |
| --- | --- |
| test_procedure_operand.py | 5 |
| test_book_plan.py | 11 |
| test_blank_authoring.py | 13 |
| test_contract.py | 33 |
| test_runtime.py | 18 |
| test_workbench.py | 6 |
| test_procedures.py | 23 |
| test_speech_grounding.py | 8 |
| test_graph.py | 9 |
| test_book.py | 15 |
| test_procedure_sets.py | 17 |
| test_reaction_limit.py | 29 |
| test_mnestic_incremental.py | 3 |
| test_mnestic_parity.py | 4 |
| test_examples.py | 13 |
| test_scenario.py | 14 |
| studio/test_build_catalog.py | 25 |

The 15 December note of one skipped speech-grounding test did not appear in this run.

## T0.2

Local `main` fast-forwarded from `488d400` to `8312fe7`. `origin/main` was not pushed. This branch already has `engine/` and no `prototype/` imports. The only remaining "prototype" hit is prose in `docs/decision-log.md`.

Reopened on this base, with the catalog Dicebound overlay moved aside:

- Authored book `ash-ledger`: family `blank`, runtime `procedures`, book present, same revision on the second read (`d4f88c51f27c5354c16d7c14cccbaddde1765895b328aeb842430027c0f9bef3`).
- Generated book `dicebound`: family `dicebound`, runtime `builtin`, engine true, book present. The second read is still `Dicebound` / `builtin`.

## M2.0 — Mechanical neutrality

Follow the [TDD amendment](tdd-v1.3-m2-neutrality.md). It governs new work and supersedes conflicting implementation assumptions in this historical record.
