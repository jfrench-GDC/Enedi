# fitd — Forged in the Dark

status: complete

## Book → functions

| Book entry | Function(s) |
|------------|-------------|
| resolution / action | `action_roll` |
| resolution / resistance | `resistance_roll` |
| resolution / fortune | `fortune_roll` |
| reading / result | `action_roll` levels (critical / success / partial / failure) |
| reading / position-effect | `action_roll` (`position`, `effect`), `POSITIONS`, `EFFECTS` |
| price / stress | `stress_cost`, `apply_stress`, `STRESS_MAX` |
| price / trauma | `apply_stress` (`trauma`, `retired`), `TRAUMA_MAX` |
| price / harm | `harm_level`, `HARM_LEVELS` |
| price / bargain | `devils_bargain`, `action_roll(..., extra_dice=)` |
| clocks / progress | `clock_ticks`, `tick_clock` |
| clocks / heat | `heat_track` |
| growth / xp | `xp_mark` |
| sheet / attributes | `attribute_from_actions`, `ATTRIBUTE_ACTIONS` |

## Dispatch

- `Engine.system_check` fitd branch: action / resist / fortune; attribute names derive dice from actions; `bonus` adds dice (bargain / push).
- RHSP: play=`Score`, you=`Playbook`, pack=`Load`, journal=`Clocks`; sanity label=`Stress`.

## Party schema

`actions` (action → 0–4 dots); optional `stress` / `max_stress` / `trauma` / `harm`.

## Deferred

- turn / no-order — scene passing is table fiction, not a dice procedure (`runs=False` in module docstring).
- clocks / downtime — payoff / entanglement / activity picks are GM table flow (`runs=False`).
- scene / enemy — tier and scale shift effect in fiction; clocks already cover progress (`runs=False`).

## Tests

```
cd prototype && python -m unittest tests.test_engine_fitd -v
```

13 tests OK. Fixture: `scenarios/fixtures/fitd_minimal.yaml`.
