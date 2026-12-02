# Player panel pass — checker report

Contract: `docs/player-panels.md`

**Result: 16/16 families PASS.** Wiring intact; no checker patches required.
Hands-required families (`gumshoe`, `fate`, `fourth`) return non-null Hands HTML.
Dicebound correctly leaves `hands()` null so default ready-slots remain.

## Family verdicts

| Family | Verdict | You / Pack / Play | Hands | Status note |
|--------|---------|-------------------|-------|-------------|
| amber | **pass** | non-stub + chips | n/a (null) | `panel-amber.md` |
| brp | **pass** | non-stub + chips | n/a (null) | `panel-brp.md` |
| d20 | **pass** | non-stub + chips | n/a (null) | `panel-d20.md` |
| dicebound | **pass** | non-stub + chips | null → default slots | `panel-dicebound.md` |
| ember | **pass** | non-stub + chips | n/a (null) | `panel-ember.md` |
| fate | **pass** | non-stub + chips | **non-null** (Fate points) | `panel-fate.md` |
| fifth | **pass** | non-stub + chips | n/a (null) | `panel-fifth.md` |
| fitd | **pass** | non-stub + chips | n/a (null) | `panel-fitd.md` |
| fourth | **pass** | non-stub + chips | **non-null** (Surges) | `panel-fourth.md` |
| gumshoe | **pass** | non-stub + chips | **non-null** (Pools) | `panel-gumshoe.md` |
| gurps | **pass** | non-stub + chips | n/a (null) | `panel-gurps.md` |
| icrpg | **pass** | non-stub + chips | n/a (null) | `panel-icrpg.md` |
| ore | **pass** | non-stub + chips | n/a (null) | `panel-ore.md` |
| osr | **pass** | non-stub + chips | n/a (null) | `panel-osr.md` |
| storyteller | **pass** | non-stub + chips | n/a (null) | `panel-storyteller.md` |
| tiny | **pass** | non-stub + chips | n/a (null) | `panel-tiny.md` |

Stub definition used: `you` returns `""` **and** `pack` returns `null` **and** `play` returns `parts` unchanged with no chips → incomplete. None matched.

## Wiring check (checker scope)

| Surface | Status |
|---------|--------|
| `web/panels.js` registry + helpers | OK |
| `serve.py` `/panels.js` + `/panels/<id>.js` routes | OK |
| `index.html` script tags (registry then all 16 families) | OK |
| `ui.js` `DMUI.sheet` / `DMUI.pack` → `DMPanels` | OK |
| `index.html` Hands / Play / `bindChips` hooks | OK |
| `tests/test_player_panels.py` scaffold | OK |

No wiring bugs found; no edits to family panel designs.

## Worker roster (completed)

| Bundle | Agent | Role |
|--------|-------|------|
| fitd | [FitD panels](4053449b-d875-4506-ba26-17456af89719) | complete |
| gumshoe | [Gumshoe panels](30b052b9-3c0b-4685-838f-71cb5774c331) | complete |
| fate | [Fate panels](bcd15fbf-9af1-4dce-9693-12ffba17afda) | complete |
| fourth | [Fourth panels](49f745f5-f948-49f7-8b90-aec14b59bbd2) | complete |
| brp | [BRP panels](f5c93fa9-d0ad-4f40-961d-bda591538c11) | complete |
| ore+amber+storyteller | [ORE/Amber/ST](8ce075e3-4efb-4062-9551-f7909f74a848) | complete |
| d20+osr+fifth | [d20/OSR/5e](ba0ae264-ec53-45f1-bd79-500fbf6accb5) | complete |
| tiny+icrpg+gurps | [Tiny/ICRPG/GURPS](ae8b9cd4-47cf-4e85-97aa-4418412edc64) | complete |
| dicebound+ember | [Dicebound/Ember](f5dbce9c-53fc-41e3-883f-b4f25c15b345) | complete |
| — | [Panels checker](79f4f9e8-14a6-4b39-a31d-f0670fd76423) | verified; wrote this file |

## Tests

```text
cd prototype && python -m unittest tests.test_player_panels tests.test_book tests.test_sheet_editors -v
```

**Ran 24 tests in 0.040s — OK**

- `tests.test_player_panels`: 5 passed
- `tests.test_book`: 15 passed
- `tests.test_sheet_editors`: 4 passed

## Summary

All sixteen family panel modules are non-stub, registered, loaded by the desk, and documented under `engines/status/panel-*.md`. Critical Hands rails for Gumshoe pools, Fate points, and 4e surges are implemented. Checker made no code changes beyond this report.

## Wave 1 play parity (2026-12-02)

Ember, BRP/coc7, Fate/contextbound, and Quorum chips now call `POST /api/act` for fully specified moves. Results populate `last_theater` (with `last_gate` alias) and open family theaters (d20 / percentile / 4dF / protocol+d6). See `panel-ember.md`, `panel-brp.md`, `panel-fate.md`, `panel-quorum.md`. Fixture-only families remain intent-line chips until Wave 2.
