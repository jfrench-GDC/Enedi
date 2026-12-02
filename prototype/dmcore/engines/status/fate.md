# Fate — engine status

status: complete

## Book → functions

| Book entry | Kind | Function |
|------------|------|----------|
| The roll (4dF + skill) | resolution | `resolve` |
| Outcome / shifts | reading | `resolve` / `shifts_level` |
| Fate points (invoke +2 or reroll) | price track | `invoke` |
| Physical stress | price track | `absorb_stress` (boxes default `[1,2]`) |
| Mental stress | price track | `absorb_stress` (same helper; caller picks track) |
| Consequences (mild 2 / mod 4 / sev 6) | price rule | `consequence`, `absorb_hit` |
| Taken out and conceding | price rule | `taken_out`, `concede`, `absorb_hit` |
| Exchange (Notice / Empathy order) | turn rule | `exchange_order` |

## Deferred

| Book entry | Reason |
|------------|--------|
| Milestones (growth) | Campaign pacing / sheet edits between sessions — not a dice procedure |
| Zones and situation aspects (scene) | Fiction framing; aspects are data, not a roll |
| The fractal (scene) | Authoring pattern, not a resolution procedure |

## RHSP

Profile `fate`: sheet `fudge`, `hands: true`, rail You=Aspects / Pack=Stunts / Hands=Fate points.
Fate-points spend UI beyond the labeled Hands tab is shared client work (not owned here).

## Tests

```
cd prototype && python -m unittest tests.test_engine_fate -v
```

Passes (11). Fixture: `scenarios/fixtures/fate_minimal.yaml`.
