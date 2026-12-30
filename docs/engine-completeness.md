# Engine completeness contract (D-022)

> The Python files named here were removed in M6. [The ownership ledger](ownership.md) says which Rust code does each job now.

Each studied family must be a **full, scenario-ready engine**: exact to the family's
published dice procedures (as already stated in `engine/dmcore/book.py`), usable
to author scenarios, with a customized RHSP.

## Done means all of these

1. **Book coverage** — every `resolution`, `reading` table, `price` track/rule, and
   `turn` rule in that family's `book.py` entry has a pure function (or explicit
   `runs=False` deferral with a one-line reason in the module docstring). Prefer
   implementing over deferring.
2. **Engine module** — `engine/dmcore/engines/<family>.py` (BRP may keep using
   `coc.py` via `brp.py`). Public functions; no campaign mutation.
3. **Dispatch** — `Engine.system_check` (and attack/damage helpers if the family
   needs them) can exercise the procedures. Extend only your family's branch.
4. **Party schema** — module docstring lists the YAML keys a party member needs
   (`skills`, `actions`, `ranks`, …). `scenario.build_campaign` already copies the
   common maps; add a field there only if yours is missing.
5. **RHSP** — `systems.PROFILES[<id>]` has correct caps, labels, `rail`, and sheet.
   Customize further if the You/Pack/Journal/Hands labels are still generic.
5b. **Play/run help** — `guides.GUIDES[<family>]` has full How to play / How to run
   chapters (also injected into the book and `profile["help"]`).
6. **Tests** — `engine/tests/test_engine_<id>.py` covers every public procedure
   (pure) and at least one live `Engine.system_check` (or attack) path with
   `FakeRoller`.
7. **Fixture** — `engine/scenarios/fixtures/<id>_minimal.yaml` is a tiny valid
   scenario (`ruleset`, one room, one PC with a real sheet, one objective) that
   `Scenario.validate()` accepts and can roll one check.
8. **Status file** — when finished, write
   `engine/dmcore/engines/status/<id>.md` with:
   - `status: complete | blocked`
   - checklist of book entries → function names
   - deferred items (if any) with reason
   - test command that passes

## File ownership (avoid collisions)

| Agent | May edit |
|-------|----------|
| Family agent `<id>` | `engines/<id>.py`, `tests/test_engine_<id>.py`, `scenarios/fixtures/<id>_minimal.yaml`, `engines/status/<id>.md`, and **only** that family's branch inside `engine.py` / row in `systems.py` |
| Checker | Read everything; may fix wiring bugs; updates `engines/status/CHECKER.md`; must not rewrite a family's procedures without noting it |

Do **not** edit: git remotes, D-021 canvases, Downloads md, ports 8043/8055, or restart 8010 with `--reset`.

## Profile ids

`ore`, `fitd`, `gumshoe`, `osr`, `tiny`, `icrpg`, `gurps`, `d20`, `fourth`,
`fifth`, `fate`, `storyteller`, `amber`, `brp` (also keep `coc7` working).

Dicebound and Ember-Lite are already deep; checker only spot-checks them.

## Rights

Implement **procedures**, not copyrighted rulebook prose, adventures, or trademarks
in UI chrome beyond the family name already used in `book.py` / `PROFILES`.
