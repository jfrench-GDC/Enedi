# fifth — 5th edition

status: complete

## Book → functions

| Book entry | Kind | Function |
|------------|------|----------|
| resolution / test | resolution | `check` (also saves via `system_check`) |
| resolution / damage | resolution | `damage` |
| reading / advantage | rule | `check` / `attack` (`advantage` / `disadvantage`) |
| reading / critical | rule | `attack` (nat 20/1); `damage(..., critical=True)` |
| price / hp (death saves) | track | `death_save` |
| turn / concentration | rule | `concentration` |
| sheet / abilities | stats | `ability_mod` |
| sheet / proficiency | rule | `proficiency_bonus` |

Dispatch: `Engine.system_check` family `fifth` — check (default), `difficulty=attack|death|concentration`, named `easy|medium|hard` DCs, bonus/penalty → advantage/disadvantage.

## Deferred

- **hit-dice** — short-rest healing spend; no pure dice procedure beyond HP totals
- **rests** — short/long rest recovery; campaign clock, not a roll
- **conditions** — named state machine (prone, exhaustion, …); table fiction
- **turn** — initiative/move/action/bonus/reaction economy; turn structure
- **growth / level** — class features on level-up; content, not resolution
- **scene / enemy** — CR stat blocks; scenario data
- **scene / light** — bright/dim/dark Perception disadvantage; environment tags

## Tests

```bash
cd prototype && python -m unittest tests.test_engine_fifth -v
```

Fixture: `scenarios/fixtures/fifth_minimal.yaml`
