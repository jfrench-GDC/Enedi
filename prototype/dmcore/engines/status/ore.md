# ore — One-Roll Engine

status: complete

## Book → functions

| Book entry | Function(s) |
|------------|-------------|
| resolution / roll | `resolve`, `pool_size`, `apply_penalty` |
| reading / width-height | `sets_from` |
| reading / difficulty | `resolve` (height filter), `apply_penalty` |
| price / locations | `hit_location`, `LOCATIONS` |
| price / shock-killing | `empty_locations`, `apply_shock`, `apply_killing`, `location_full` |
| turn / declare | `declare_order`, `resolve_order`, `knock_die` |
| attack helper | `strike` (width = damage, height = location) |

## Dispatch

- `Engine.system_check` ore branch: pool from rating, penalty strips dice, `resolve` or `strike` when purpose is attack/strike/hit/fight.
- RHSP: play=`Declare`, labels for pool / roll sets / strike.

## Deferred

- growth / xp — session spends that buy skill/stat/expert/master dice; not a dice-resolution procedure (noted in module docstring).

## Tests

```
cd prototype && python -m unittest tests.test_engine_ore -v
```

14 tests OK. Fixture: `scenarios/fixtures/ore_minimal.yaml`.
