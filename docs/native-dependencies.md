# Native dependencies

What a campaign needs besides Rust, and what in this repository still uses another language's runtime.

A campaign needs no Python to start, play, save or replay. That holds for procedure games made from a blank book, for all 23 shipped rulebooks, and for rulebooks edited or copied from them. `enedi_host` runs the table, and Studio and its Playtest page call the same Rust code. A save that was made on the Python rules is refused with a plain message, and its file is left as it was.

## Decisions that moved to Rust

Each row was played side by side with the Python rules until both gave the same answers. The answers are kept in `core/tests/recorded` and `core/tests/recorded_tables`, and the tests in the last column ask Rust the same questions again with no Python on the computer.

| Decision | Rust owner | Kept results | Test |
|---|---|---|---|
| Checks, blows, answers and each family's own actions, for every shipped rulebook | `core/src/checks.rs`, `core/src/executor.rs`, `core/src/catalogue_play` | 175 games, action by action | `core/tests/recorded_play.rs` |
| Scenes, travel, gear, talk, clocks, foes' turns, damage dice and hit points | `core/src/catalogue_play` | The same 175 games | `core/tests/recorded_play.rs` |
| Dicebound's pools, omens, light and marks | `core/src/catalogue_play` | Every place of Nightmare Dicebound, and a yard fight | `core/tests/recorded_play.rs`, `core/tests/recorded_tables.rs` |
| A whole table: what each screen shows, characters, the GM's powers, typed turns, commands sent twice, restarts, an edited scenario, the save and the play log | `core/src/catalogue_play/live.rs`, `core/src/native_host.rs` | 65 tables of all 23 shipped rulebooks | `core/tests/recorded_tables.rs` |
| Rulebooks edited or copied from a shipped one | `core/src/catalogue_play` | 52 tables | `core/tests/recorded_tables.rs` |
| Games that the Playtest page plays by itself, and their replay | `core/src/stats` | 21 games, each played twice and replayed | `core/tests/recorded_tables.rs` |
| Procedure games | `core/src/executor.rs`, `core/src/session_host.rs` | 461 tapes | `core/tests/executor_tapes.rs` |

The recordings were made while the Python rules were still here, and each game was kept only when both gave the same answers. They are fixed expected values now. Nothing in the repository can make them again.

## What still uses Python or Node

Nothing uses Python. [M6](plan.md#m6--retire-the-interpreter-safely) took it out of play and [M7](plan.md#m7--port-the-tools-that-build-and-verify-enedi) out of the tools and tests. [non-rust-files.toml](non-rust-files.toml) lists every file in another language that can run, and `enedi-check` refuses a new one.

Node runs one thing: the `shop` and `socialsync` functions, because Neon hosts only JavaScript. They ask the Rust module for every decision. The `shop-database` job and `tools/check-shop.sh` start them, so both need Node. [M8](plan.md#m8--definition-of-a-complete-port) has the choice between another host and an approved exception.

## What the Rust packages bring

Checked on 31 December 2026, over all seven `Cargo.lock` files and for every system they name.

- The 768 packages hold no binding to Python or Node, and none that runs JavaScript.
- No package's build script starts Python, Node or a shell in another language. `ring` can start Perl to make its assembly again, and the published package holds that assembly ready made.
- The packaged app is checked by `core/examples/installed_app.rs`, which refuses scripts, interpreters and other programs, and plays with a trap for every interpreter's name.

## Libraries outside Rust

| Library | Used for | Without it |
|---|---|---|
| `ffmpeg` | Turning a recorded clip into sound that speech to text can read, in `core/src/voice.rs` | Dictation says that it cannot run. Play goes on |
| A model server, when the author chooses one | An AI GM, in `core/src/provider.rs` | A person runs the table |

## Related

[The ownership ledger](ownership.md) says what each part of the Python rules did, which Rust code does it now, and the regression for it. [The retired Python tests](python-test-retirement.md) names the replacement of each test that left with them.
