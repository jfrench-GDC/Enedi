# TDD v1.3 amendment — M2.0 mechanical neutrality

Status — required design, implementation incomplete. This amends the [baseline](tdd-v1.3-baseline.md) for new publications. Existing pins retain their recorded semantics. See the [audit](mechanics-audit.md) and [migration plan](plan.md).

## Author contract

A creator starts with a blank Book. In Engine values they declare a scope, type, initial value, constraints, visibility and optional source for each value. A sheet binding specifies the subject, typed source, stable field key, missing-value policy and whether it seeds once or is read at execution. Literal zero is a value. Absent optional bindings leave the authored initial value intact. An absent required value blocks the affected action with an actionable diagnostic. Never guess from a field name.

In the Book the author links a rule to an executable procedure. In Engine the author selects eligible actors and targets, conditions, typed inputs, costs, instruments, outcome branches, interruptions, effects and timing. Editing a reference changes the compiled dependency. Pure explanatory text has no consumer. Overview shows consumers, dangling links and simulated changes by seat. Studio must let authors create, inspect, change and remove every supported binding without hand-editing a file. Renaming a label preserves references. Deleting a referenced value blocks publication until repaired.

For example an author defines a pool called Tide, spends one on a visible ally, draws a card, and advances a shared track only for a matching symbol. Another procedure unlocks at three marks. Offers, sheet, deck, history and track must agree after resolution and reload. Changing the cost or threshold changes behaviour through the same compiled path. Naming an unrelated counter Tide grants no behaviour.

## Execution contract

1. Validate the reference graph before publication. Resolve owner, scope, type, bounds, cycles, allowed writes, seat visibility and target permissions. Report the offending path and repair. Reject unsupported operations before play. Include executable bindings and version in the pin, exclude display-only content.
2. Build offers from the same Rust predicates as command validation. Recheck authority against current state on submission and resume. A client target is a request. Never reveal concealed state through an offer, reason, trace or a target list.
3. Rust implements general operations such as comparisons, bounded iteration, random draws, selection, transfers, interrupts and atomic writes. Authors specify eligible faces, repeat predicates, tie rules, limits, targets and consequences. Enforce independent engine safety budgets and refuse exhaustion atomically. No family switch, magic identifier, implicit default game or Python fallback.
4. Resolve all linked effects in the pinned command transaction. Persist pending choices, random results, effects and receipt. Retry returns the original result without new draws or charges. Resume after reload uses the same pin. Rehearsal and live play must agree before seat redaction.
5. Importers may recognise a versioned legacy format and emit ordinary authored data with a migration report. Isolate any remaining game-specific evaluator behind an explicit old pin with owner, tests and retirement condition. A template can be removed after publication without affecting play.

## Evidence

For each supported operation compare a renamed graph after mapping identifiers back, two unrelated graphs sharing keys, a changed parameter and a missing binding. Compare legal actions, results, hidden state, projections, history and replay. Include forbidden targets and stale submissions. Run an original system absent from the catalogue from blank Studio authoring through installed play with Python evaluation disabled. A passing importer or catalogue fixture alone cannot establish this. The remaining M2 matrix and CP-01 through CP-09 still apply.
