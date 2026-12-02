# Design: AI-supported Scenario Editing and Rule Building

**Status:** design + tech sketch for the authoring half of the platform  
**Scope:** fill kernel schemas, cards, rooms, facts, and voice as structured data the engine and graph accept  
**Out of scope here:** the live AI GM (`gm.py` / `session.py`) — that path proposes *play* actions; this path proposes *document* patches  
**Sibling:** [design-rules-kernels.md](./design-rules-kernels.md) (kernel families, published verbs, book entry kinds)

---

## 1. Goals and non-goals

### Goals

- Help authors produce play-ready scenario YAML and ruleset overlays without freeform Lua or ad-hoc scripts.
- AI **proposes schema patches**; existing loaders and validators **accept or refuse**; the file on disk and the UI always show the post-validation document.
- Keep creators in control: every suggestion is reviewable (diff / apply / reject). No silent mutation of scenario or profile state.
- Stay inside what the engine already understands: `author.EDITABLE` scenario fields, rules-book entry kinds, profile flags/rules numbers, and published clock/resolution verbs.

### Non-goals

- Inventing new runnable procedures, resolution engines, or clock verbs outside published kernels (see sibling kernels doc; `Scenario.CLOCK_VERBS`; ids in `systems.PROFILES`).
- Letting the authoring AI write campaign instance state (HP, inventory, perception edges) during play.
- Replacing the scenario board or rules book UI — AI assists those surfaces; it does not become the only editor.
- Shipping a full marketplace, rights clearance, or multi-author merge workflow in the first phases.

Invariant (same spirit as the AI GM): **propose → validate → commit**. The model never becomes the source of truth.

---

## 2. Surfaces

| Surface | Path | Role |
|--------|------|------|
| Scenario editor | `prototype/dmcore/web/editor.html` | Graph board for locations/exits; inspectors for NPCs, items, facts, objectives, encounters, setup, starting place, scenario `voice` |
| Rules editor | `prototype/dmcore/web/rules.html` | Rulebook shelf/chapters; cards, tables, resolutions, rails, profile `voice`; saves JSON overlays |
| Author API | `prototype/dmcore/author.py` | Load / merge `EDITABLE` fields / `check_document` / `save_document` |
| Optional chat-assist | (new, editor-adjacent) | Natural-language briefs (“add a sealed letter in the vestry known only to Mabel”) that emit patch ops; never a separate save path |

Chat-assist is a **proposal channel**. Apply still goes through the same merge + validate + write path the Save buttons use (`/api` scenario check/save; `/api/ruleset` for profiles). The live GM (`gm.py`) stays session-only and must not share this write path.

---

## 3. Patch protocol

Patches are JSON ops against three document kinds. Ops are declarative; the server materializes a candidate document, validates, then returns `{ok, issues, warnings, document}` (or profile). On failure the previous file is untouched (already true for `save_document`).

### 3.1 Scenario YAML

Target: fields in `author.EDITABLE` plus controlled `ruleset` / non-empty `party` / `reactions` via `_merge`.

Suggested op shapes (illustrative):

```json
{
  "target": "scenario",
  "ops": [
    {"op": "set", "path": "voice", "value": "…"},
    {"op": "upsert", "collection": "locations", "id": "vestry", "value": { "name": "Vestry", "exits": ["nave"], "features": [] }},
    {"op": "upsert", "collection": "facts", "id": "letter_seal", "value": { "kind": "gm_secret", "text": "…", "known_by": ["mabel"] }},
    {"op": "patch", "collection": "items", "id": "sealed_letter", "fields": { "at": "vestry", "feature": "desk", "tucked": true }},
    {"op": "remove", "collection": "encounters", "id": "old_threat"}
  ]
}
```

Rules:

- `upsert`/`patch`/`remove` only on known collections: `locations`, `items`, `npcs`, `facts`, `objectives`, `encounters`.
- Nested feature/door rows live under their location; clock beats must use published `do` verbs only.
- Editor geometry (`pos`, `pool_pos`, `_virtual`, `_loc`) is never authored by AI; `_strip_layout` continues to drop it on save.
- Partial posts still merge like today’s editor: omitted `EDITABLE` keys leave current values; empty `party` does not wipe sheets.

### 3.2 Ruleset overlay

Target: profile + book overlay written by `systems.save_profile` / `books.to_store`.

```json
{
  "target": "ruleset",
  "id": "dicebound",
  "ops": [
    {"op": "set", "path": "voice", "value": "…"},
    {"op": "upsert_entry", "chapter": "scene", "entry": { "id": "…", "kind": "card", "plays": [] }},
    {"op": "set_rules", "fields": { "crit_natural": 20 }}
  ]
}
```

Locked/`runs` entries for built-in engines stay reference-only (`{"ref": id}`). AI may rewrite author text and unlocked entries; it may not claim `engine: true` for a custom id.

### 3.3 Kernel / profile config

Narrow ops against the published profile contract (sheet family, attributes, labels, rail, boolean caps). Numbers go through `merge_rules(sheet, …)` so illegal keys for that sheet model are dropped or refused at save. Kernel *behavior* is not patched here — only configuration the sibling kernels doc enumerates as author-tunable.

---

## 4. Validation gates

Every apply pipeline runs these gates in order. Soft advice (`warning:`) may save; hard issues refuse.

1. **Structural parse** — `Scenario.from_dict` / profile shape checks (`save_profile` ValueErrors).
2. **`Scenario.validate()`** — ruleset in `SUPPORTED_RULESETS` (`PROFILES`), starting location exists and graph is connected enough, encounter/fact refs, environments, clock verbs (`CLOCK_VERBS`), dicebound dice/vitals, reactions.
3. **Author design notes** — `author.design_notes` / `_reference_notes` (orphan exits, tucked items without features, duplicate ids, bad `known_by` / `reacts_to`). Warnings only.
4. **Profile merge** — `profile_for` + `merge_rules` + `books.compose` so the UI and engine see one coherent profile; overlay cannot invent a new resolution engine.
5. **Kernel schema** — card plays, costs, and effects must match the family’s published effect vocabulary (sibling doc); unknown clock `do` verbs and unknown action types stay hard errors.

Server already exposes the scenario half via check-then-save (`check_document` / `save_document`). Ruleset half already refuses bad sheet/family and persists only through `save_profile`. AI apply endpoints should reuse those functions, not duplicate rules.

---

## 5. GraphDB memory: authored nodes vs campaign instances

**Authored (scenario / rules documents)**  
Locations, features, items, NPCs, facts, and exits are the *template* graph. On campaign build, `graph.index_world` materializes entities and structural edges (`has_feature`, `located_at`, `placed_on` / `sealed_in`, `holds`, initial `knows` from `known_by`). SQLite remains engine truth; MnesticMirror dual-writes for Datalog evidence walks.

**Instance (live campaign)**  
Perception edges (`sync_perception`), inventory moves, HP/sanity, clocks advanced in play, and journal unlocks are **instance** state. Authoring AI must not patch instance stores. Editing a scenario YAML after a campaign has started does not retroactively rewrite that campaign unless an explicit “rebase / new run” flow is added later.

**Implication for AI fill**  
When the model adds a tucked item or a secret, it is authoring nodes and static `known_by` lists so later evidence packs can exclude or include them correctly. Narration during play still cannot name nodes the walk did not reach — authoring quality directly feeds GM recall hygiene.

---

## 6. Safety

- **No invented procedures.** Custom overlays are books and tunables; only `PROFILES` ids run. Blank/custom families remain non-engine until a published kernel exists.
- **Verbs and actions.** Clock `do` values ⊆ `Scenario.CLOCK_VERBS`. Card/effect vocab ⊆ family kernel. Session GM action types stay in `gm.py`; authoring patches never emit those.
- **No silent state.** UI shows proposed ops and validator output; commit is an explicit accept (or an explicit “apply all that passed”). Reject leaves disk unchanged.
- **Secrets stay structured.** Facts use `kind` / `known_by`; AI must not fold GM-only text into public `description` fields without a fact node.
- **Voice is content, not math.** Scenario `voice` overwrites ruleset voice (D-023); AI may draft register strings but not hardcode gothic (or any) tone into shared prompts outside those fields.
- **Strip non-schema noise.** Layout keys, free markdown “scripts,” and executable blobs are rejected or ignored.

---

## 7. Phased delivery and usability test plan

### Phase A — Scenario assist (read + propose)

- Chat or “suggest” against one open scenario; ops limited to locations, features, items, NPCs, facts, voice, setup.
- Apply via existing `check_document` / `save_document`.
- Success: hard validation clean; warnings surfaced in the editor.

### Phase B — Rules assist

- Propose unlocked book entries and voice/labels; refuse locked/`runs` mutation except by `ref`.
- Apply via `save_profile`; confirm `profile_for(..., book=True)` round-trip.

### Phase C — Kernel-aware fill

- Card plays, costs, and clocks constrained by published kernel schemas (sibling doc).
- Batch “fill this room to kernel X” with a single reviewable patch set.

### Phase D — Optional chat-assist polish

- Multi-turn brief → patch; cite existing ids; conflict detection against open dirty editor buffer.

### Usability test plan (author tasks)

Recruit creators familiar with TTRPG prep. Within-subject: same tasks **without** then **with** AI assist (counterbalance order across participants).

| Task | Without AI | With AI | Measures |
|------|------------|---------|----------|
| T1 — Seed a three-room map with exits and a start | Manual board | Brief → patch → edit | Time to `validate` clean; error count |
| T2 — Add one tucked clue and one NPC who knows it | Manual inspectors | Assist propose fact + item + `known_by` | Correct graph refs; no public leak of secret text |
| T3 — Set scenario voice distinct from ruleset default | Type voice field | Draft + accept | Voice resolution order respected in a dry GM prompt |
| T4 — (Phase B+) Add or edit one unlocked card entry | Rules book UI | Assist upsert_entry | Overlay saves; engine still runs only published math |
| T5 — Repair a broken scenario (bad exit, missing start) | Read issues list | “Fix validation” propose | Hard issues → 0; author understands diff |

Stopship for assist: any apply that writes without showing a diff, any accept that skips `Scenario.validate` / `save_profile`, or any generated unknown clock/engine verb.

---

## 8. Code and doc links

| Artifact | Path |
|----------|------|
| Scenario merge / validate / save | [`prototype/dmcore/author.py`](../prototype/dmcore/author.py) |
| Scenario editor UI | [`prototype/dmcore/web/editor.html`](../prototype/dmcore/web/editor.html) |
| Rules book UI | [`prototype/dmcore/web/rules.html`](../prototype/dmcore/web/rules.html) |
| Scenario schema + `validate` / `CLOCK_VERBS` | [`prototype/dmcore/scenario.py`](../prototype/dmcore/scenario.py) |
| Profile merge, overlays, `PROFILES` | [`prototype/dmcore/systems.py`](../prototype/dmcore/systems.py) |
| Book compose / overlay store | [`prototype/dmcore/book.py`](../prototype/dmcore/book.py) |
| Graph index + evidence | [`prototype/dmcore/graph.py`](../prototype/dmcore/graph.py) |
| AI GM (play-time; not this write path) | [`prototype/dmcore/gm.py`](../prototype/dmcore/gm.py), [`prototype/dmcore/session.py`](../prototype/dmcore/session.py) |
| Kernel / verb publication (sibling) | [`docs/design-rules-kernels.md`](./design-rules-kernels.md) |
| Product framing | [`docs/concept.md`](./concept.md) (AI-assisted scenario creation) |
| Voice + ruleset decisions | [`docs/decision-log.md`](./decision-log.md) (D-021–D-023) |
