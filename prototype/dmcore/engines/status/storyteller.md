# Storyteller — engine status

status: complete

## Book → functions

| Book entry | Function |
|------------|----------|
| resolution.pool | `roll`, `pool_size` |
| reading.successes | `roll` (marginal / complete / exceptional) |
| reading.botch | `botch`, `roll` |
| reading.editions | `roll(..., again=10)` + tuned `difficulty` / `again` |
| price.health | `health_penalty`, `health_level_name` |
| price.willpower | `willpower_success`, `apply_willpower` |
| turn.soak | `soak` |
| turn.turn (initiative) | `initiative` |

Dispatch: `Engine.system_check` storyteller branch — Attr+Ability pools, health_marked penalty, CoD 10-again from tuned rules, Willpower via `spend`.

RHSP: Scene / Sheet / Gear / Chronicle (`systems.PROFILES["storyteller"]`).

## Deferred

| Item | Reason |
|------|--------|
| price.blood | Spend/heal/discipline fuel is campaign state, not a dice read |
| price.humanity | Degeneration contest needs Virtue/Humanity session tracking |
| turn.turn (split pool) | Multiple actions from one pool need declaration/order state |
| growth.xp | Dot-cost multipliers are advancement meta, not resolution |
| reading.editions (V5 hunger) | Hunger dice swap is edition-specific; CoD again=10 covered |

## Test command

```
cd prototype && python -m unittest tests.test_engine_storyteller -v
```
