# Player panel completeness (RHSP)

> The Python files named here were removed in M6. [The ownership ledger](ownership.md) says which Rust code does each job now.

Close the live desk gaps left after D-022 engines + guides: every profile must
render family-true **Play / You / Pack / Journal / Hands** content, not only
rail labels.

## Screens editor

Rules → **Screens** edits the live panels for a ruleset (not abstract columns):

- **Player** face — RHSP chrome: rename `profile.rail` tab labels, drag blocks
  across `layout.player` zones (`play` / `hero` / `pack` / `journal` / `hands` /
  `off`). The desk (`index.html` `placePlayer`) honors those zones.
- **GM** face — desk chrome matching `gm.html`: drag blocks across
  `layout.gm` (`scene` / `table` / `off`). `placeGm` already applies that layout.

## Architecture

- `web/src/panels.rs` paints You, Pack, Hands, and Play for each family id.
- `index.html` loads `/boot.js`, which starts `enedi_web`. The desk does not
  load family panel JavaScript.
- Dicebound keeps the existing pool/slots path as the default when a
  panel returns empty Hands.

## Module API

`web/src/panels.rs` resolves a family from `system.id`, then `system.family`,
then `system.sheet`, and paints You, Pack, Hands, and Play from the authored
sheet. The desk does not register family JavaScript.

## Done means

1. The Wasm panel module names the family.
2. **You** shows the fields the editor/`engines` party schema uses (not a bare
   ability dump when the sheet has more).
3. **Pack** uses family framing when load/loot/powers/stunts matter.
4. **Hands** (if `profile.hands`) shows that resource — not empty Dicebound
   slots (Fate points, Gumshoe pools, 4e surges, Dicebound slots).
5. **Play** offers family action chips (skills/actions/spends/ranks/powers) for
   non-pool rulesets; pool rulesets keep Roll + card plays.
6. Status note: `engine/dmcore/engines/status/panel-<family>.md`.
7. Rights: procedures and desk chrome only (O-006) — no copyrighted prose.

## File ownership

| Agent | May edit |
|-------|----------|
| Family `<id>` | `web/src/panels.rs`, `engines/status/panel-<id>.md` only |
| Coordinator | `web/src/desk.rs`, `serve.py` payload, `index.html` hooks, this doc, `tests/test_player_panels.py` |
| Checker | Read all; fix wiring; update `engines/status/PANELS.md` |

Do **not** edit: git remotes, ports 8043/8055, `--reset` on 8010, engine procedure modules unless a missing PC field must be copied in `serve.py` (coordinator only).
