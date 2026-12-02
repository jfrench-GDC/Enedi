# Quorum engine status

status: complete

## Book → functions

| Book entry | Function / path |
|---|---|
| Role / Attention sheet | party YAML `role`, `attention`; `Engine.quorum_move` cost helpers |
| Protocol moves | `Engine.quorum_move` + session action types |
| Retrieve reading | `engines.quorum.retrieve` + `system_check` / `_quorum_retrieve` |
| Drift / ticks / seals | `recount_drift`, `win_predicate`, `lose_reason`, `_quorum_close_pulse` |
| Pulse turn | `acted_this_pulse` + `_quorum_close_pulse` |
| Frame / Ledger scene | state on `__quorum__` meta entity |

## Deferred

None for the core Pulse loop. Simultaneous HTTP commit barrier remains out of scope (v1 sequential seats).

## Test command

```bash
cd prototype && python -m unittest tests.test_engine_quorum -v
```
