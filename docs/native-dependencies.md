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

Node runs one thing: the `shop` and `socialsync` functions, because Neon hosts only JavaScript. They ask the Rust module for every decision. The `shop-database` job and `tools/check-shop.sh` start them, so both need Node. [M8](plan.md#m8--definition-of-a-complete-port) has the approved exception that allows this, and says when it is reviewed.

## What the Rust packages bring

Checked on 31 December 2026, over all seven `Cargo.lock` files and for every system they name.

- The 768 packages hold no binding to Python or Node, and none that runs JavaScript.
- No package's build script starts Python, Node or a shell in another language. `ring` can start Perl to make its assembly again, and the published package holds that assembly ready made.
- The packaged app is checked by `core/examples/installed_app.rs`, which refuses scripts, interpreters and other programs, and plays with a trap for every interpreter's name.

## Optional features

None of these is needed to make, install or play a game. `installed_app --providers` tries the ones that belong to the table in the finished Mac and Windows apps, and in every core test run on the same layout. The rest belong to Studio's window.

| Feature | What it needs | Without it | Proof |
|---|---|---|---|
| An AI GM on this computer, `core/src/provider.rs` | A model server that speaks Ollama's form | The line is kept, and a person runs the table | `installed_app --providers` with a stand-in. With `DM_PROVIDER` and the other settings in its environment it also plays two lines with that real model |
| An AI GM from a service, `core/src/provider.rs` | An address, a model name and a key, in the form OpenAI uses | The player is told that it did not answer, the line is kept and the buttons work | The same, with a stand-in. The key goes to that service alone, and is in no page, prompt or file |
| Dictation, `core/src/desk_voice.rs` | The Parakeet model, a download of about 500 MB that the host of the table starts | A player is told that the model is missing | `installed_app --providers --download` fetches it with the app and has it hear a spoken line |
| Dictation from a chosen M4A, Ogg, WebM, FLAC or MP3 file, `core/src/voice.rs` | `ffmpeg`. The microphone and WAV files do not need it | That file is refused | Core tests |
| Prices in the reader's currency, `studio/src/money.rs` | The Frankfurter exchange rates | The seller's own price is shown alone | Studio tests, and `live_rates` against the service |
| News and posts, `studio/src/platform.rs` | The Enedi service | The page says that it cannot reach Enedi | Studio tests, and `live_feed` against the service |
| Google sign-in, `studio/src/google.rs` | A Google client id and secret in the build | The button is off and says why, and email works | Studio tests of the parts. Nobody has signed in with it, because no build has an id yet |
| Import from Google Drive, `studio/src/catalog.rs` | A Google Drive token | Files are imported from this computer | Studio tests of the parts, not a real Drive |

## Related

[The ownership ledger](ownership.md) says what each part of the Python rules did, which Rust code does it now, and the regression for it. [The retired Python tests](python-test-retirement.md) names the replacement of each test that left with them.
