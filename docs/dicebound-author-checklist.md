# Dicebound author checklist (D-028 / U5)

Human gate for Studio: **Check → Save → Launch → Play → Close → Resume** on Nightmare Dock. Automated spine: `test_studio_author.py`, `test_design_mode.py` Dicebound edit/bind/roll/resume, `cargo test dicebound_transport_switch_and_resume -- --ignored`.

## Happy path

1. Open Studio → Nightmare / Dicebound scenario (Board).
2. Change something small (place name, voice line, or kit stamp).
3. **Check** — hard validation 0; note any warnings.
4. **Save** — revision advances; external journal and unedited rules stay intact.
5. **Launch / Play** — bind or keep example dice; glance; take or equip; roll pool; spend or react; touch journal.
6. **Close** the table.
7. **Resume** — same campaign, revision, equipment, and transcript beat.

**Pass:** all steps complete from in-product copy; author can say what the engine enforced vs what was prose.

## Mistake cases (observe, do not coach)

| Probe | Expected |
| --- | --- |
| Invalid field / empty required | Check refuses; Save does not write; message names the field |
| Stale revision (two editors) | Save refuses with revision conflict |
| Board save while a campaign is live | Status: start a **new** campaign to rebuild from the saved scenario |
| Live editor save mid-play | Campaign state retained on the new revision; dirty draft blocks switch |

## Notes

- File pass/fail under the proving-ground dry-run log (date, build, facilitator).
- Do not rewrite authored YAML to silence tests; fix engine or update assertions.
- Cold creator brief: [dicebound-cold-briefs.md](./dicebound-cold-briefs.md).
