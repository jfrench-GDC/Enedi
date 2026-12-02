# gurps

status: complete

## Book → functions

| Book entry | Function |
|------------|----------|
| resolution.success | `success_roll` |
| resolution.contest | `contest` |
| resolution.damage | `damage_after_dr` |
| reading.margin | `margin` (also on every `Outcome.margin`) |
| reading.critical | `grade` / `critical` |
| price.hp | `hp_effects` |
| price.fp | `spend_fp` |
| turn.second | `turn_order` |
| turn.defense | `defense` |
| growth.points | deferred |
| scene.enemy | deferred |
| sheet.advantages | deferred |

## Deferred

- **growth.points** — character-point awards/spends are session bookkeeping, not a dice procedure (`runs=False`).
- **scene.enemy** — foes use the same sheet; scenario encounter HP already covers them (`runs=False`).
- **sheet.advantages** — author-time point buys on the character sheet (`runs=False`).

## Dispatch

`Engine.system_check` (`family == "gurps"`):

- default → `success_roll`
- `difficulty` in `defense` / `dodge` / `parry` / `block` → `defense`
- `difficulty` in `contest` / `quick` → `contest` (opponent skill from `dc` or `target_rank`)

## Party keys

`attributes`, `skills`, `stats` (Will/Per/FP/Basic Speed/Move/Dodge/Parry/DR), `hp` / `max_hp`.

## Test command

```
cd prototype && python -m unittest tests.test_engine_gurps -v
```

Passes (12 tests). Fixture: `scenarios/fixtures/gurps_minimal.yaml`.
