# Amber Diceless — engine status

status: complete

## Book → functions

| Book entry | Kind | Function |
|------------|------|----------|
| comparison | resolution | `compare` |
| footing (changing the footing) | reading | `footing` (also `compare(..., footing_changed=True)`) |
| wounds / long contest (Endurance) | price / reading | `endurance_duration` |
| stuff | sheet | `stuff_note` (GM luck note) |
| attributes (rank auction) | sheet | covered by `compare` ranks; auction is creation fiction |
| powers | sheet | deferred |
| advancement | growth | deferred |

## Deferred

- **powers** (Pattern, Logrus, Trump, Shape Shifting) — point buy and narrative powers, not a rank-compare procedure.
- **advancement** — points between stories spent without knowing the new rank; no runtime auction helper.

## Dispatch

`Engine.system_check` amber branch: default → `compare`; `difficulty` endurance/duration/long → `endurance_duration`; `footing_changed` or `difficulty=footing` → `footing`; `difficulty=stuff` → `stuff_note`.

## Profile

`systems.PROFILES["amber"]` — sheet `rank`, rail Contest / Rank / Powers / Shadow.

## Test command

```
cd prototype && python -m unittest tests.test_engine_amber -v
```
