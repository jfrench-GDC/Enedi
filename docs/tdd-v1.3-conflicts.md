# TDD v1.3 conflicts

Recorded for T0.3. Nothing here has been undone. Each item is fixed in the stage that owns the later page.

## Revision table

### Page 7 against pages 105–106

`02598fb` keeps an incomplete draft in a recovery file and refuses a copied literal whose source is gone. A decision still has no `answered_by`, domain, timeout, or `automation_level`.

Fix in T2.1 and T2.2.

### Page 13 against page 77

`6b330ca` can stop one session after a child has paid. `Host._apply` still refuses a second start while a decision is open, so a campaign has one open root.

Fix in T3.1. Each root needs its own stack, read set, and random stream.

### Page 14 against pages 75 and 112

`2ffc453` records an empty window as a stop and lets a pass leave its use unspent. Those stops are on the settle trace. They are not a public schedule that hides who was eligible.

Fix in T3.6.

### Page 18 against pages 90 and 114

`3364141` creates the procedure tables on the campaign database and can commit a segment with the campaign log. `runtime.Archive` still opens its own SQLite file, and `Host` still writes there. Graph edges are not in that commit. `blank_play.open_host` still pins a campaign to a temporary archive file.

Fix in T1.1.

### Page 19 against pages 77 and 105–106

`2dc54f0` accepts `root_id`, `prompt_epoch`, and `decision_id` on an offer, and a confirmation must match the proposal. `Host._start` still takes the seat from the command body. `accept_offer` takes the seat from its caller, not from the authenticated session. A live `Host.command` still accepts `seed` and `force`.

Fix the seat in T1.2, the live seed and force in T1.3, and the decision binding in T1.4.

### Page 25 against pages 19 and 101

`3aaf540` shows the open procedure id and the draft digest. Forcing a face is still a field on the live command, not only an isolated Try It sandbox.

Fix in T1.3.

## Not a revision conflict

`book_plan.freshness`, added in `8312fe7`, marks an entry stale only when both the sentence and the procedure digest changed. The comment says to flag a changed procedure. T0.5.10 needs the generated section marked stale when the rule underneath it changes.

`book_plan.compile` is still an input. The build order makes the Book a generated reading view. That is stage 0.5, not a page to revert.

### M2.0 — Named examples and executable requirements

The [neutrality amendment](tdd-v1.3-m2-neutrality.md) governs new work. Named examples describe acceptance scenarios. A game-specific outcome in a design example belongs in the example's authored graph. Every supported binding needs an editable source, a validated consumer and an observable consequence. Preserve the historical baseline and original acceptance IDs.
