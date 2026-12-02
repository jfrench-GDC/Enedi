# Gumshoe — engine status

status: complete

## Book → functions

| Book entry | Function |
|------------|----------|
| resolution.clue | `clue` |
| resolution.test | `test` |
| reading.difficulty | `clamp_difficulty` (used by `test` / `contest`) |
| reading.contest | `contest` |
| price.health | `health_ladder` |
| price.stability | `stability_ladder` |
| turn.order | `fight_order` |
| turn.damage | `damage` |

Dispatch: `Engine.system_check` gumshoe branch — `clue` / `investigate` / `look`, `contest`, `damage`, else general `test`.

RHSP: Investigator / Gear / Case / Pools (`systems.PROFILES["gumshoe"]`).

## Deferred

| Item | Reason |
|------|--------|
| price.pools refresh | Campaign/session state; spends are caller-tracked |
| growth.build | Session meta, not a dice procedure |
| scene.scene-clue / scene.enemy | Scenario fiction framing |

## Test command

```
cd prototype && python -m unittest tests.test_engine_gumshoe -v
```
