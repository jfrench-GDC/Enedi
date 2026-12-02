# fourth — 4th edition line

status: complete

## Book → functions

| Book entry | Kind | Function |
|------------|------|----------|
| resolution.attack | resolution | `attack`, `attack_bonus`, `half_level` |
| resolution.skill | resolution | `skill` |
| reading.hit-miss | reading | `hit_miss_effect` |
| reading.degrees (PF2e ±10) | reading | `degree`, `attack`/`skill` with `degrees=True` |
| reading.degrees (Draw Steel) | reading | `draw_steel` |
| reading.degrees (Trespasser) | reading | `trespasser` |
| price.hp (bloodied) | price | `bloodied` |
| price.surges | price | `surge_heal`, `spend_surge` |
| turn.turn | turn | `turn_budget` |
| clocks.challenge | clock helper | `skill_challenge` |

## Dispatch

- `Engine.system_check` family `fourth`: skill vs DC by default; `difficulty` in
  `attack` / `power` / defence names uses `attack`; `degrees` / `pf2e` (or
  profile `rules.degrees`) enables the ±10 ladder.

## RHSP

- Profile `fourth`: rail Powers / Hero / Gear / Journal / Surges (`hands=True`).

## Party YAML keys

`skills` (or `abilities`/`modifiers`), `level`, `hp`/`max_hp`, optional
`surges`/`max_surges`, optional defence numbers passed as `dc`.

## Deferred

- growth.level (feat/power pick on level-up) — character authoring, not a dice procedure.
- scene.enemy roles/ranks and scene.grid pushes/zones — encounter fiction / map, not resolution math.

## Test command

```
cd prototype && python -m unittest tests.test_engine_fourth -v
```

Passes (12 tests).
