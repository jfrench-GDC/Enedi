# Native dependencies

What a campaign needs besides Rust, and what in this repository still uses Python.

A campaign needs no Python to start, play, save or replay. That holds for procedure games made from a blank book, for all 23 shipped rulebooks, and for rulebooks edited or copied from them. `enedi_host` runs the table, and Studio and Stats call the same Rust code. A save that was made on the Python rules is refused with a plain message, and its file is left as it was.

## Decisions that moved to Rust

Each row was played side by side with the Python rules until both gave the same answers. The answers are kept in `core/tests/recorded` and `core/tests/recorded_tables`, and the tests in the last column ask Rust the same questions again with no Python on the computer.

| Decision | Rust owner | Kept results | Test |
|---|---|---|---|
| Checks, blows, answers and each family's own actions, for every shipped rulebook | `core/src/checks.rs`, `core/src/executor.rs`, `core/src/catalogue_play` | 175 games, action by action | `core/tests/recorded_play.rs` |
| Scenes, travel, gear, talk, clocks, foes' turns, damage dice and hit points | `core/src/catalogue_play` | The same 175 games | `core/tests/recorded_play.rs` |
| Dicebound's pools, omens, light and marks | `core/src/catalogue_play` | Every place of Nightmare Dicebound, and a yard fight | `core/tests/recorded_play.rs`, `core/tests/recorded_tables.rs` |
| A whole table: what each screen shows, characters, the GM's powers, typed turns, commands sent twice, restarts, an edited scenario, the save and the play log | `core/src/catalogue_play/live.rs`, `core/src/native_host.rs` | 65 tables of all 23 shipped rulebooks | `core/tests/recorded_tables.rs` |
| Rulebooks edited or copied from a shipped one | `core/src/catalogue_play` | 49 tables | `core/tests/recorded_tables.rs` |
| Games that Stats plays by itself, and their replay | `core/src/stats` | 21 games, each played twice and replayed | `core/tests/recorded_tables.rs` |
| Procedure games | `core/src/executor.rs`, `core/src/session_host.rs` | 461 tapes | `core/tests/executor_tapes.rs` |

`engine/tests/record_play.py` and `engine/tests/record_table.py` made the recordings. Each keeps a game only when the comparison with the Python rules passed.

## What still uses Python

None of these is part of playing. [M6](plan.md#m6--retire-the-interpreter-safely) and [M7](plan.md#m7--port-the-tools-that-build-and-verify-enedi) remove them.

| Use | Where | Removed in |
|---|---|---|
| The Python rules, which the engine tests still run and compare with | `engine/dmcore`, `engine/tests` | M6 |
| The Python bindings of the Rust core, which those tests call | `core/src/lib.rs`, feature `python` | M6 |
| The Python that the Mac app carries and no longer starts | `packaging/macos/build-app.sh` | M6 |
| Making the shipped rules and Studio's catalogue from the Python rules | `studio/build_catalog.py` | M7 |
| Quality checks, the acceptance register and the test runner | `tools`, `engine/scripts` | M7 |

## Libraries outside Rust

| Library | Used for | Without it |
|---|---|---|
| `ffmpeg` | Turning a recorded clip into sound that speech to text can read, in `core/src/voice.rs` | Dictation says that it cannot run. Play goes on |
| A model server, when the author chooses one | An AI GM, in `core/src/provider.rs` | A person runs the table |

## Related

[What stays in Python after M2](mechanics-audit.md#what-stays-in-python-after-m2) lists the parts of the Python rules and what lets each one go. [The ownership ledger](ownership.md) names the caller, the Rust owner and the regression for each responsibility.
