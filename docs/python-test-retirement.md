# Where each retired Python test went

M6 removes the Python rules. A test that could only run those rules leaves with
them, and this list says what checks the same promise now. A test that played
the app moved to the Rust table under its own name and is not listed.

"Gone" means that the app no longer does the thing at all.

## The table over HTTP

| Retired file | What checks it now |
| --- | --- |
| `test_seats.py` | `engine/tests/test_table_seats.py`; `join_url_*` in `core/src/table_host.rs`; private hands in `core/src/session_host.rs`. Gone: a host that takes back its own seat with `resume` (the GM frees the seat), commands inside a GM's narration (the GM's screen has a button for each), and a table that refuses the GM while no live stream is open. |
| `test_remote_auth.py` | `engine/tests/test_table_seats.py` and `test_a_freed_seat_and_a_new_invite` in `engine/tests/test_native_desk_parity.py`. Gone: an unchanged `/api/state` answered with 304. |
| `test_gm_desk.py` | `engine/tests/test_gm_screen.py`, `engine/tests/test_gm_hand.py`, and `requirement_26_*` in `core/tests/scenario_play.rs` |
