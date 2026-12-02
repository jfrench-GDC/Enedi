# BRP / Call of Cthulhu — engine status

status: complete

## Book → functions

| Book entry | Function(s) |
|------------|-------------|
| percentile (bound) | `grade`, `percentile`, `choose_tens`, `threshold`, `meets`, `resolve` |
| levels | `grade`, `meets`, `LEVELS` |
| opposed | `opposed` |
| damage bonus / bonus bands | `damage_bonus` |
| hp / sanity tracks | engine vitals + sheet keys (`hp`, `sanity`) |
| madness (5+ / fifth) | `temporary_insanity`, `indefinite_insanity` |
| attack | Fighting/Firearms via `Engine.system_check` / `coc_check` + flat damage |
| dodge / fight back | `defence`, `act_order` |
| skill tick | `skill_tick_check`, `skill_tick_gain` |
| luck-sanity / characteristics / skills | sheet keys; rolled via `coc_check` |

Profiles: `brp`, `coc7` (both `family: brp`). Module: `engines/brp.py` → `dmcore.coc`.

## Deferred

| Entry | Reason |
|-------|--------|
| chase | MOV line-of-locations chase needs a scene runner the table does not yet drive (`runs=False`). |

## Tests

```bash
cd prototype && python -m unittest tests.test_engine_brp tests.test_coc -v
```

Fixture: `scenarios/fixtures/brp_minimal.yaml`
