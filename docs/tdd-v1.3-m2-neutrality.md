# TDD v1.3 amendment — M2.0 mechanical neutrality

Status — implemented for M2 on 30 December 2026. The [audit](mechanics-audit.md) names the proofs. This amends the [baseline](tdd-v1.3-baseline.md) for new publications. Existing pins retain their recorded semantics. See also the [migration plan](plan.md).

## Author contract

A creator starts with a blank Book. In Engine values they declare a scope, type, initial value, constraints, visibility and optional source for each value. A sheet binding specifies the subject, typed source, stable field key, missing-value policy and whether it seeds once, is read at execution, or keeps the number itself. A number kept on the sheet is read before each action and written back when the action finishes. Literal zero is a value. Absent optional bindings leave the authored initial value intact. An absent required value blocks the affected action with an actionable diagnostic. Never guess from a field name.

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

## Live procedure bindings under test

A personal resource with `"sheet": {"field": "sounding"}` reads the exact stable key from the character’s fields when the balance has no saved value. A `track` selector reads only the character’s tracks. Try It projects the selected character into a temporary document. Editing a rule must never copy a player’s value into the shared template. An absent optional key uses the initial balance. A present zero remains zero. A malformed or out-of-range number refuses initialisation. Reload never refreshes a paid balance.

A live `adjust` step with `"target": "other"` requires its resource to declare both `"owner": "personal"` and `"other_write": true`. This permits that write only through an otherwise legal action. It grants no read access. Submission and resumption require a different living, visible player character at the acting seat’s location. A stale selection must leave the pending decision recoverable. The host must not expose private binding failures through another player’s refusal or replay log.

These live examples remain subject to the publication gate. Unsupported typed imports must fail until Studio and rehearsal can preserve the same meaning.

### Explicit numeric inputs

A document with `"binding_version": 2` names the source of every number a player action takes: `{"name": "force", "type": "number", "source": {"ref": "resource.focus"}}`. The source is a declared resource or a numeric Engine value. A resource, value or sheet field that shares the input's name is unrelated.

Rust checks the sources and resolves them before publication, rehearsal or play. A missing, unknown or repeated source is refused at that input. An action takes its numbers when it starts, before any cost is paid, and every step uses them, as an older document does. An internal procedure takes its numbers from its caller, and a caller cannot override a number that a player action reads for itself.

A document with no binding version keeps its earlier contract, so an existing book or table plays as before. Studio can turn its shared names into chosen sources. New Studio documents start at version 2.

### Authored numeric checks

A single numeric check references a die and a difficulty. Its optional `again` threshold compares the authored face value, before any modifiers, with the threshold. Each qualifying face adds one draw of that same die. Sum all faces before resolving the margin. A weighted die uses weight only for selection. Neither its ticket number nor the length of the face list is a face value.

A valid expansion needs both a qualifying face and a stopping face. Preserve each draw across continuations and refuse a request for more than 80 extra faces. A refused action must publish no partial effects. The saved plan includes the threshold, face values, weights, difficulty reference and result consumers. Changing the difficulty or a linked branch must affect the next published plan. Historical catalogue instruments remain isolated until their authored replacements have equivalent coverage.
