# OSR engine status

status: complete

## Book → function

| Book entry | Function |
|------------|----------|
| resolution.attack | `attack` |
| resolution.save | `save` |
| resolution.chance | `chance` |
| resolution.thief | `thief` |
| resolution.reaction | `reaction` / `reaction_label` |
| reading.reaction-table | `REACTION` + `reaction` |
| reading.morale | `morale` |
| turn.round (initiative) | `initiative` |
| turn.turn (exploration) | `exploration_turn` |
| clocks.torch | `torch_clock` (`TORCH_TURNS` / `LANTERN_TURNS`) |
| clocks.wandering | `wandering_due` + `wandering` |
| price.hp | entity `hp` / `max_hp` (scenario sheet) |
| scene.door / trap / secret | `chance` (1-in-6 / 2-in-6 via `succeed_on`) |

## Deferred

| Book entry | Reason |
|------------|--------|
| price.resources | Counting torches, rations, spells, and arrows is inventory bookkeeping (`runs=False`) |
| growth.xp | Awarding treasure/monster XP and buying levels is campaign bookkeeping (`runs=False`) |
| scene.monster | Monster AC/HD/attacks/morale live on scenario encounters (`runs=False`) |

## Dispatch

`Engine.system_check` family `osr` kinds: `save` (default), `attack`/`hit`/`to-hit`, `chance`/`search`/`listen`/`door`/`trap`/`surprise`, `thief`, `reaction`, `morale`, `wandering`.

## Test command

```
cd prototype && python -m unittest tests.test_engine_osr -v
```
