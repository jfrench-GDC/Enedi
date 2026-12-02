# icrpg — Index Card RPG

status: complete

## Book → functions

| Book entry | Kind | Function |
|------------|------|----------|
| attempt | resolution | `attempt` |
| effort-roll | resolution | `effort` |
| hearts | price | `hearts_to_hp`, `hp_to_hearts`, `wear`, `dying` |
| timer | clocks | `timer`, `tick` |
| turns | turn | `turn_move` |
| distance | scene | `distance` |
| enemy / task | scene | covered by `wear` + `effort` (hearts tracks) |
| milestones | growth | deferred |

## Deferred

- **milestones** — growth is loot and milestone rewards with no dice procedure (`runs=False` in module docstring).

## Dispatch

`Engine.system_check` family `icrpg`:
- default / easy / hard → `attempt` (room target, ±3)
- `effort` / `effort-roll` / `ultimate` → `effort` (die size from `effort` map)

## Party schema

`stats`, `effort`, `hp` / `max_hp` (copied via `scenario.build_campaign`).

## Test command

```
cd prototype && python -m unittest tests.test_engine_icrpg -v
```

Passes: 15 tests.
