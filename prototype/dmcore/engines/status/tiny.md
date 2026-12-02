# TinyD6 (`tiny`)

status: complete

## Book → functions

| Book entry | Function |
|------------|----------|
| resolution / test | `test`, `dice_count`, `advantage`, `disadvantage` |
| reading / one | binary `success`/`fail` on `test` (no degrees) |
| turn / focus | `focus` (succeed on 4+) |
| turn / evade | `evade` |
| turn / two actions | move & attack are fiction; attack/test use above |
| price / hp | deferred — see below |
| sheet / heritage, weapons | deferred — authoring only |
| growth / trait | deferred — session pacing |
| scene / enemy | deferred — scenario content |

## Deferred

- **price/hp**: Hit subtraction and the fallen state mutate campaign entities; the per-turn survive roll reuses `test`.
- **sheet heritage & weapons**: Party YAML keys (`heritage`, `traits`, `weapon_group`, `hp`) document the sheet; no resolution math.
- **growth / new trait**: Not a dice procedure.
- **scene / enemy**: Scenario authoring (HP + traits), not an engine procedure.

## Dispatch

`Engine.system_check` (`family == "tiny"`): `bonus>0` → advantage (3d6), `penalty>0` → disadvantage (1d6, overrides), `difficulty=evade|focus`, `focus=True` for 4+.

## Profile

`systems.PROFILES["tiny"]` — sheet `hits`, rail You=`Hero`, Pack=`Weapons`.

## Test command

```
cd prototype && python -m unittest tests.test_engine_tiny -v
```
