# Engine completeness — CHECKER

Contract: `docs/engine-completeness.md` (D-022).

Checked: all 14 family status files present with `status: complete`. Each family’s
`test_engine_<id>` module, `scenarios/fixtures/<id>_minimal.yaml`, profile rail,
and book → function checklist were verified. Status-claimed callables exist on the
family module (or are explicit deferrals with reasons). No procedure rewrites were
required; no integration fixes were needed after family agents finished.

## Per-family result

| Family | Status | Fixture | Unit tests | Book→funcs | Profile rail | Verdict |
|--------|--------|---------|------------|------------|--------------|---------|
| ore | complete | pass | pass (14) | mapped | yes | **PASS** |
| fitd | complete | pass | pass (13) | mapped | yes | **PASS** |
| gumshoe | complete | pass | pass (15) | mapped | yes | **PASS** |
| osr | complete | pass | pass (10) | mapped | yes | **PASS** |
| tiny | complete | pass | pass (13) | mapped | yes | **PASS** |
| icrpg | complete | pass | pass (15) | mapped | yes | **PASS** |
| gurps | complete | pass | pass (12) | mapped | yes | **PASS** |
| d20 | complete | pass | pass (17) | mapped | yes | **PASS** |
| fourth | complete | pass | pass (12) | mapped | yes | **PASS** |
| fifth | complete | pass | pass (15) | mapped | yes | **PASS** |
| fate | complete | pass | pass (11) | mapped | yes | **PASS** |
| storyteller | complete | pass | pass (16) | mapped | yes | **PASS** |
| amber | complete | pass | pass (10) | mapped | yes | **PASS** |
| brp | complete | pass | pass (9) | mapped | yes | **PASS** |

Fixture = `Scenario.validate()` empty errors + family test rolls one live check.
Book→funcs = every `resolution` / `reading` / `price` / `turn` book entry is either
named against a real module function in `status/<id>.md` or listed under Deferred
with a one-line reason.

## Spot-checks (pre-existing deep engines)

| Surface | Result |
|---------|--------|
| `tests.test_dicebound` | pass |
| `tests.test_engine` (ember-lite / plain d20 path) | pass |
| `tests.test_coc` + `tests.test_engine_brp` (coc7 still wired) | pass |
| `tests.test_engines` (multi-family smoke) | pass |

## Full suite

```bash
cd prototype && python -m unittest discover -s tests -t .
```

**Ran 560 tests — OK** (≈79s; includes sheet-editor coverage after CoC investigator expansion).

## Remaining gaps (documented deferrals only)

These match the contract’s `runs=False` / deferred allowance (growth, scene
authoring, campaign bookkeeping, edition-specific chrome). Prefer implementing
later if a scenario needs them as pure helpers.

| Family | Deferred (high level) |
|--------|------------------------|
| ore | growth/xp spends |
| fitd | turn/no-order; clocks/downtime table flow; scene/enemy scale fiction |
| gumshoe | pool refresh bookkeeping; growth.build; scene clue/enemy framing |
| osr | resource inventory; growth/xp; scene/monster stat blocks |
| tiny | HP entity mutation / fallen; heritage & weapons sheet keys; growth trait; scene/enemy |
| icrpg | milestones / loot growth |
| gurps | growth points; scene/enemy; sheet advantages buys |
| d20 | daily resources; growth/level; scene enemy/object |
| fourth | growth/level picks; scene enemy roles / grid fiction |
| fifth | hit-dice spend; rests; conditions FSM; turn economy; growth/level; scene enemy/light |
| fate | milestones; zones/situation aspects; fractal (scene authoring) |
| storyteller | blood pool; humanity degeneration; split-pool multi-action; growth/xp; V5 hunger |
| amber | powers (Pattern/etc.); advancement auction |
| brp | chase scene runner |

## Checker notes

- All 14 profiles resolve via `systems.PROFILES` with `engine=True` and a non-empty `rail`.
- BRP keeps `engines/brp.py` → `dmcore.coc`; `coc7` and `brp` both work.
- Fate status checklist uses entry titles rather than ids; functions
  (`resolve`, `shifts_level`, `invoke`, `absorb_stress`, `consequence`,
  `absorb_hit`, `taken_out`, `concede`, `exchange_order`) cover the book rows.
- No git commit/push. Ports 8043/8055 and `--reset` 8010 untouched.
