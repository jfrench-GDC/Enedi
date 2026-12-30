# Where each retired Python test went

M6 removes the Python rules. A test that could only run those rules leaves with
them, and this list says what checks the same promise now. A test that played
the app moved to the Rust table under its own name and is not listed.

"Gone" means that the app no longer does the thing at all.

## The table over HTTP

| Retired file | What checks it now |
| --- | --- |
| `test_seats.py` | `engine/tests/test_table_seats.py`; `join_url_*` in `core/src/table_host.rs`; private hands in `core/src/session_host.rs`. Gone: a host that takes back its own seat with `resume` (the GM frees the seat), commands inside a GM's narration (the GM's screen has a button for each), and a table that refuses the GM while no live stream is open. |
| `test_remote_auth.py` | `engine/tests/test_table_seats.py` and `test_a_freed_seat_and_a_new_invite` in `engine/tests/test_table_desk.py`. Gone: an unchanged `/api/state` answered with 304. |
| `test_gm_desk.py` | `engine/tests/test_gm_screen.py`, `engine/tests/test_gm_hand.py`, and `requirement_26_*` in `core/tests/scenario_play.rs` |
| `test_native_desk_parity.py` | `engine/tests/test_table_desk.py`, which keeps every answer the two servers agreed on. |
| `test_native_live.py` | `engine/tests/test_table_cli.py`; the refused saves are in `core/tests/old_saves.rs` and `core/tests/save_versions.rs`. Gone: the Python launchers and what they said without the table program. |
| `test_table_host.py` | `core/src/table_host.rs` and `engine/tests/test_table_studio.py` |
| `test_studio_web.py` | `engine/tests/test_table_studio.py`; the shop relay's sign-in and uploads in `core/src/host_http.rs`. Gone: the older pages under `/classic`, and a shop inside the table's own program (it passes each call on). |
| `test_browser_theme.py` | `design/DESIGN.md` and the design check hold Studio's colours; `core/src/pack_launch.rs` reads a pack folder. Gone: the older pages these colours painted. |
| `test_journal_codex.py` | `test_the_journal_files_*` and `test_a_foe_is_filed_*` in `engine/tests/test_table_desk.py` |
| `test_seat_privacy.py` | The seat and hidden hand tests in `core/src/session_host.rs`, and `engine/tests/test_table_seats.py` |
| `test_session_host.py` | `core/src/session_host.rs`, `core/tests/session_host.rs` and `engine/tests/test_m2_host_recovery.py` |
| `test_signal_accord_desk_smoke.py` | Signal Accord in `engine/tests/test_shipped_adventures.py`, and `core/tests/recorded_tables.rs` |
| `test_design_mode.py` | `test_the_gm_edits_*`, `test_sounds_*` and `test_a_table_changes_scenario_*` in `engine/tests/test_table_desk.py`; `core/src/scenario_edit.rs` |
| `test_audio.py` | `core/src/media.rs` and `test_sounds_reach_the_place_that_names_them` in `engine/tests/test_table_desk.py` |
| `test_ai_media.py` | `core/src/provider.rs`, `core/tests/table_ai.rs`, `core/src/desk_voice.rs` and `core/src/media.rs` |

## Rulebooks written before procedures

A copy that somebody made of a shipped rulebook before procedures still plays by
it, in `core/src/catalogue_play`. These tests played each game on both tables. The
answers both gave are kept, and `core/tests/recorded_play.rs` and
`core/tests/recorded_tables.rs` ask Rust for them again.

| Retired file | What checks it now |
| --- | --- |
| `test_catalogue_play_parity.py` | `core/tests/recorded_play.rs` |
| `test_catalogue_gm_parity.py` | `core/tests/recorded_play.rs` and `engine/tests/test_older_rulebooks.py` |
| `test_catalogue_live_table.py` | `core/tests/recorded_tables.rs`, `engine/tests/test_older_rulebooks.py`, and the saves that waited on the Python table in `core/tests/old_saves.rs` |
| `test_catalogue_live_gm.py` | `engine/tests/test_older_rulebooks.py`; the scripted GM in `core/tests/recorded_tables.rs` |
| `test_catalogue_long_game.py` | `engine/tests/test_older_rulebooks.py`; replays in `core/tests/recorded_tables.rs` |
| `test_catalogue_own_book.py` | `core/tests/recorded_tables.rs`; the refused rulebooks in `engine/tests/test_older_rulebooks.py` |
| `test_catalogue_stats.py` | `core/tests/recorded_tables.rs` |
| `test_character_creation_parity.py` | The characters in `core/tests/recorded_tables.rs`, and `engine/tests/test_rebuilt_creation.py` |
| `record_play.py`, `record_table.py` | Nothing: they made the recordings by asking the Python rules. |
