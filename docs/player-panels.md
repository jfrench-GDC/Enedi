# Player panel completeness (RHSP)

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

- `prototype/dmcore/web/panels.js` — registry + helpers (`DMPanels`).
- `prototype/dmcore/web/panels/<family>.js` — one file per family id
  (`dicebound`, `brp`, `ember`, `ore`, `fitd`, `gumshoe`, `osr`, `tiny`,
  `icrpg`, `gurps`, `d20`, `fourth`, `fifth`, `fate`, `storyteller`, `amber`).
- `index.html` / `ui.js` call into `DMPanels`; they must not grow per-family
  branches. Dicebound keeps the existing pool/slots path as the default when a
  panel returns `null`.

## Module API

```js
DMPanels.register("fitd", {
  you(pc, system) { /* HTML for You extras or full sheet block; "" = skip */ },
  youReplace: false, // true → replace DMUI.sheet entirely with you()
  pack(items, state) { /* HTML or null for default item cards */ },
  hands(state) { /* HTML or null; used when system.hands; dicebound keeps slots */ },
  play(state, parts) { /* mutate parts (actions/seen/…); return parts */ },
});
```

Helpers on `DMPanels`: `esc`, `stat`, `track`, `ratings`, `suggest(text)` (fills
`#input`), `chip(label, text, opts)` (button), `act(spec)` (`POST /api/act`).

Play chips:
- Prefer `chip(label, text, { act: { type, ... } })` when the action is fully
  specified (named skill check, protocol Retrieve/Seal/Pass, Fate invoke spend).
  Acts run through `execute_action`, populate `last_theater`, and open the desk
  theater — same loop as Dicebound gates.
- Keep `suggest(...)` / `/api/turn` for open fiction (“I use Spot Hidden to …”,
  Propose warrant text, Attack without a clear target).

## Done means

1. Panel file registered for the family.
2. **You** shows the fields the editor/`engines` party schema uses (not a bare
   ability dump when the sheet has more).
3. **Pack** uses family framing when load/loot/powers/stunts matter.
4. **Hands** (if `profile.hands`) shows that resource — not empty Dicebound
   slots (Fate points, Gumshoe pools, 4e surges, Dicebound slots).
5. **Play** offers family action chips (skills/actions/spends/ranks/powers) for
   non-pool rulesets; pool rulesets keep Roll + card plays.
6. Status note: `prototype/dmcore/engines/status/panel-<family>.md`.
7. Rights: procedures and desk chrome only (O-006) — no copyrighted prose.

## File ownership

| Agent | May edit |
|-------|----------|
| Family `<id>` | `web/panels/<id>.js`, `engines/status/panel-<id>.md` only |
| Coordinator | `panels.js`, `serve.py` (payload + `/panels` routes), `ui.js` / `index.html` hooks, this doc, `tests/test_player_panels.py` |
| Checker | Read all; fix wiring; update `engines/status/PANELS.md` |

Do **not** edit: git remotes, ports 8043/8055, `--reset` on 8010, engine procedure modules unless a missing PC field must be copied in `serve.py` (coordinator only).
