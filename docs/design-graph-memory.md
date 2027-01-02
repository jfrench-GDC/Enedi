# Design: Graph Memory (Mnestic dual-write)

> The Python files named here were removed in M6. [The ownership ledger](ownership.md) says which Rust code does each job now.

**Status:** design + tech plan (in progress)  
**Scope:** durable graph memory for world, rules/procedures, scenario content, play events, and speech — queried for AI GM evidence packs without replacing the engine store.  
**Code today:** `engine/dmcore/mnestic_store.py`, `engine/dmcore/graph.py`, `engine/dmcore/state.py` (dual-write on save), `engine/tests/test_mnestic_parity.py`  
**Related:** [concept.md § graph-first](concept.md#game-state-and-memory-graph-first-approach), [decision-log D-002b](decision-log.md), [open-questions O-012](open-questions.md), [mnestic-licence.md](mnestic-licence.md) (eng note; not legal clearance)

### The live graph (2026-12-30)

The Rust table keeps one graph in memory ([`core/src/scene_graph.rs`](../core/src/scene_graph.rs)). `NativeHost` rebuilds it from the engine's state whenever that state changes, so the graph itself is never saved and never decides anything. It also holds what each character knows for themselves. The AI GM speaks for a character from these alone:

- what the author wrote for them: manner, wants, ties and knowledge;
- where they live, the open places one step away, and the places their notes name;
- the people who live there, and those their notes name;
- what they see: the scene that every player reaches, what each player's character has equipped, how hurt they look, the light and the foes. The players' packs and exact counts are not seen;
- things no player has seen, only when the character carries them or the author's notes for them name them. A reply may not name one until a player has.
- what they remember: each deed and each spoken line is one row with the ids of all who stood there ([`core/src/remembered.rs`](../core/src/remembered.rs)). The rows are saved beside the campaign, so backups and reopened games hold them. A reply is given the few that bear on the line. No desk shows them.

"Knows nothing of" in an author's notes wins over the map.

The screens read the same graph ([`core/src/graph_view.rs`](../core/src/graph_view.rs)). Who is present, what a player has found, learned or holds, which ways are open to them, their aims and their journal come from it, and so do the GM's map, people, foes, facts and links. What the rules count, such as health, packs and clocks, is kept with the graph for the GM's desk. It is no node in it, so no character knows a number. The author's own words are read from the scenario. What a press may do is still decided by the rules, from the engine's state.

The Mnestic copy described below belongs to the Python engine and is not used by the Rust table.

---

## 1. Problem / goals / non-goals

### Problem

The AI GM must recall what happened, what each actor may know, and what may be said — without inventing secrets the table has not earned. Conversational model context is ephemeral and unbounded. Prompt-only ceilings failed freestyle knowledge checks. Quorum protocol state (Frame, Ledger, seals, pulses) is engine-authoritative on a meta entity but is not yet a first-class graph of warrants, cites, and consensus events.

### Goals

1. **Durable memory graph** — map rules procedures, authored scenario nodes, play events, and speech utterances into a GraphDB (Mnestic / Cozo-style) so recall survives restart and is queryable by relationship, not only by recency in a prompt.
2. **Bounded evidence packs** — for any knower, return a closed set of reachable nodes; narration and NPC speech may not name unreached content (`graph.ground_text`, NPC “may say” ceilings).
3. **Provenance** — every mirrored fact/event carries enough lineage (source scenario id, engine event id, speaker seat, valid/transaction time where available) that retrieval can explain *why* a line is in the pack.
4. **Dual-write, not cutover** — prove Datalog packs and ceilings against the live Slipway / Quorum workload while SQLite remains the engine SoT (D-002b).

### Non-goals

- **SQLite `StateStore` remains engine source of truth.** Rolls, HP, inventory, Frame lock, Attention, and move legality are resolved in Python/`StateStore`. The graph does not adjudicate rules.
- **No full store cutover** until parity stays green and O-012 (mobile bindings, resume, upgrades/backups, MPL-2.0) is closed.
- **No requirement that Mnestic be the production choice** — it is the leading evaluation candidate per concept; a SQLite-backed graph walk remains the parity oracle and fallback.
- **No silent invention.** Retrieval returns packs; the model may paraphrase *within* the pack but must not introduce unreached node names or unread page bodies.

---

## 2. Entity / edge ontology

Kinds are logical; physical Mnestic relations may denormalize fields (as today: `dm_entity`, `dm_edge`, `dm_fact`, …).

### Frozen (P3+) — O-021 resolved 2026-12-03

**Single source of truth:** `engine/dmcore/ontology.py`.

P0–P3 landed the emit shapes; they are now pinned so packs/tests do not thrash:

| Freeze | Contents |
| --- | --- |
| `PROTOCOL_NODE_KINDS` | `ledger_fact`, `warrant`, `frame_digest`, `quorum_pulse`, `event`, `utterance` |
| `PROTOCOL_EDGE_RELATIONS` | `cites`, `on_frame`, `sealed`, `ledger_of`, `frame_of`, `pulse_of`, `in_pulse`, `acted`, `targets`, `said`, `grounds` |
| `STRUCTURAL_EDGE_RELATIONS` | `has_feature`, `located_at`, `placed_on`, `sealed_in`, `holds`, `knows` |
| `PLAY_EVENT_TYPES` | `quorum_move` |
| `PROVENANCE_KEYS` / sources | `campaign_id`, `scenario_id`, `source`, `node_id`, `event_id`, `utterance_id`, `at` — sources: `scenario` \| `engine` \| `speech` \| `gm` |
| Id prefixes | `qledger:`, `qwarrant:`, `qdigest:`, `qpulse:`, `qev:`, `utt:` / `qutt:` |

`graph.sync_quorum` imports the protocol replace-sets from this module. **Additions require an explicit ontology bump** (`ONTOLOGY_VERSION` + this section); do not rename existing node ids in a breaking way. Tables below remain the narrative map; unpublished target edges (`authored`, `challenged`, `derived_from`, …) stay aspirational until bumped.

### Nodes

| Layer | Kinds (examples) | Notes |
| --- | --- | --- |
| **World** | `location`, `feature`, `object`, `npc`, `enemy`, `pc`, `faction` | Scene topology; features keyed `location#local`. |
| **Rules / procedures** | `ruleset`, `procedure`, `move`, `ability`, `role` | Authored procedure ids the engine can fire; Quorum moves are a family of procedures. |
| **Scenario authored** | clue texts, NPC `knowledge[]`, warrants seed, ledger seed, voice strings | Immutable relative to a scenario revision; campaign may *learn* them via edges. |
| **Play events** | `event` (engine log: move, look, talk, fact_learned, quorum_move, …) | Append-only chronicle; linked to actors, targets, and resulting state nodes. |
| **Speech utterances** | `utterance` | Transcript line (or commit-window text): speaker seat, timestamp, session, optional commit-action link. |
| **Protocol (Quorum)** | `warrant`, `ledger_fact`, `challenge`, `seal`, `pulse`, `frame_snapshot` | See §4. Today collapsed into `__quorum__.data`; target is rich nodes. |
| **Meta** | `campaign`, `session`, `__quorum__` (bridge) | Campaign scope; quorum meta remains until protocol nodes are mirrored. |

### Edges (relation vocabulary)

Structural (from `graph.index_world` / perception sync):

- `has_feature` — location → feature  
- `located_at` — object → location  
- `placed_on` / `sealed_in` — object → feature  
- `holds` — actor → object  
- `knows` — knower → fact \| object \| feature \| place (perception / teach)

Play / speech / protocol (target; partial today):

- `caused` / `resulted_in` — event → state change nodes  
- `said` — speaker → utterance  
- `grounds` — utterance → reachable evidence nodes named or implied (post-grounding)  
- `cites` — warrant → ledger_fact  
- `authored` — actor → warrant  
- `challenged` — actor → warrant (via challenge node)  
- `sealed` — actor → frame_digest (seal)  
- `in_pulse` — event \| utterance → pulse  
- `derived_from` — fact → event \| utterance \| scenario node (provenance)

### Provenance fields (on nodes / edge data)

Minimum: `campaign_id`, `source` (`scenario` \| `engine` \| `speech` \| `gm`), `event_id` or `utterance_id`, `at` (wall clock), optional `valid_from` / `tx_at` for bitemporal experiments (concept). Do not treat DB timestamps as in-world time.

---

## 3. What Mnestic already stores vs gaps

### Already mirrored (`MnesticMirror.sync_campaign` / `replace_campaign`)

On every SQLite save (`StateStore._mirror` → `sync_campaign`):

| Relation | Content |
| --- | --- |
| `dm_meta` | `campaign` → `current_location` |
| `dm_entity` | id, kind, name, loc, threat (PC scene), alive, JSON `data` blob |
| `dm_feature` | feature id → hidden |
| `dm_knowledge` | NPC authored knowledge lines (ord, text) |
| `dm_edge` | src, dst, relation, JSON data |
| `dm_fact` / `dm_fact_known` | fact text + known_by |

Queries live today:

- `evidence(campaign, knower)` — Datalog reachability matching `graph.evidence` (self, location, known facts, `knows` edges, visible features, co-located NPCs, threat enemies, `holds` closure).
- `npc_may_say` — authored knowledge ∪ fact texts whose ids are in that NPC’s evidence set.

Fallback: Python walk in `graph.py` when mirror is missing/failed. GM prompts use `describe()`; narration is clipped by `ground_text()`.

### Gaps

1. **No append-only play-event graph** — engine `record_event` lives in SQLite logs; not projected as `event` nodes/edges in Mnestic.
2. **No speech / utterance layer** — commit transcripts and ambient-derived signals are not nodes; no `said` / `grounds` edges.
3. **Quorum state not decomposed** — `__quorum__` is one entity; Frame warrants, Ledger entries, seals, challenges, pulses are JSON fields, not traversable protocol nodes (see §4).
4. **Rules/procedures not mirrored as ontology** — ruleset family and move ids are not first-class nodes for “what procedure fired.”
5. **No bitemporal history** — desktop incremental sync puts/updates current rows and deletes removed ids (`sync_campaign`); `replace_campaign` remains fallback for first sync / force / failure. Belief change over time is still not versioned.
6. **Provenance thin** — entity `data` JSON is opaque; retrieval cannot yet cite derivation paths beyond “in evidence set.”
7. **PC scene / inventory extras** — Python `evidence` also unions scene features, revealed, known_places, inventory when walking without mirror; Datalog path approximates via loc/threat/`knows`/`holds` after `index_world` + `sync_perception`. Parity tests guard this; any new perception channel must update both walks.
8. **O-012 unfinished** — mobile bindings, background resume, and **legal** licence/cutover review still open (eng licence note + desktop incremental sync landed; see [mnestic-licence.md](mnestic-licence.md)).

---

## 4. Quorum / protocol mapping

**Today:** `Engine._quorum_state()` reads `campaign.entities["__quorum__"].data`:

- `frame[]` — warrants `{id, text, cites[], gap, author}`  
- `ledger[]` — checkable facts `{id, …}`  
- `seals{}` — actor → digest (or seal record)  
- `challenges[]` — `{warrant, by, author, due_pulse}`  
- `pulse`, `ticks`, `drift`, `opacity`, `cache`, `acted_this_pulse`, `locked`, `failed`  
- Moves recorded as engine events `quorum_move` with payload; **not** mirrored as rich graph events.

**Target mapping** (mirror + query; engine still mutates `__quorum__` / SQLite first):

| Protocol concept | Node | Edges |
| --- | --- | --- |
| Ledger entry | `ledger_fact` | `on_ledger` ← campaign/session |
| Warrant on Frame | `warrant` | `on_frame`, `authored` ← PC, `cites` → ledger_fact (or `gap` flag) |
| Challenge | `challenge` | `challenged` → warrant, `by` → PC, `due` → pulse |
| Seal | `seal` | `sealed` → frame_digest / snapshot, `by` → PC |
| Pulse | `pulse` | contains moves/utterances; close advances next pulse |
| Retrieve / propose / … | `event` kind `quorum_move` | `actor`, `targets` warrant/ledger, `in_pulse` |
| Frame digest lock | `frame_snapshot` | hash of warrant set; seals reference it |

**Invariants the graph must reflect (not enforce):** cite targets ∈ Ledger; propose/revise clear seals; pulse advances when all PCs acted; locked/failed terminal. Packs for Quorum GM/desk: current Frame texts + cite closure + open challenges + seal set + last N protocol events — still bounded, still no invention beyond those nodes.

---

## 5. Speech grounding

Pipeline:

1. **Capture** — commit button trailing window (D-010) → local STT → text + seat + timestamp. Ambient A2 signals stay tentative and opt-in (D-011); they are not established game facts.
2. **Utterance node** — `utterance{id, speaker, text, at, session, commit_action?}`.
3. **Link** — `said` speaker→utterance; optional `in_pulse` / `during_event`.
4. **Reachability gate** — before an utterance (or GM reply) may *establish* named content as shared table knowledge, run the same ceiling as narration: union `evidence` over `speakers(campaign)` (PC + co-located NPCs). `ground_text` drops sentences that name forbidden phrases (unreached object/feature names, unread page bodies).
5. **Post-accept edges** — if the engine validates a commit (talk, propose warrant text, etc.), add `grounds` or teach `knows` / facts via existing engine paths; then dual-write. Speech alone does not invent Ledger facts or Frame warrants — Quorum moves still go through `quorum_move`.

NPC speech ceilings remain: authored `knowledge` ∪ facts in that NPC’s evidence (`npc_may_say`). Player-facing packs never include GM-only or unreached nodes.

---

## 6. AI GM retrieval contract

**Input:** campaign id, knower (usually `pc` or named NPC), optional focus (location, warrant id, topic).  
**Output:** a **bounded pack** — ordered lines / node ids from graph queries only:

1. Place + visible features (reached).  
2. Found / held objects (reached).  
3. Facts the knower has learned.  
4. Per co-located NPC: hard ceiling list (`npc_may_say`).  
5. Counts of unseen/shut content (“Do not name them”) — never their ids/names.  
6. (P1+) recent play events and utterances linked to reached nodes.  
7. (P1+) Quorum Frame/Ledger/challenge/seal slice when ruleset is Quorum.

**On a native table** (a game made of editable steps) the graph is `core/src/scene_graph.rs`. It is written from the scenario and what play has changed, each time a reply is asked for, and nothing extra is saved. One reply has one knower:

- *The scene.* Nobody is spoken to. The pack is what every player reaches: the place, what they have noticed, who and which foes are here, and the facts all of them have learned. Nobody in the story speaks.
- *A person here.* The pack is the scene without what the players know and want, with that person's knowledge and the facts they have been taught. Only they speak.

The person is whoever the line names. If it names nobody, the model that reads the line says who is meant, and a pressed topic settles it. The numbers on the table and the latest deeds are added to both, from what every seat may read. A reply then loses each sentence that names what is still hidden, shows someone who is elsewhere, uses a name nobody has given, or tells what only another person knows.

**Hard rules:**

- Name only nodes in the pack’s reach set.  
- Invent nothing beyond pack text (paraphrase allowed; new proper nouns / secret content forbidden).  
- State changes require engine tools/moves; graph recall is read-only.  
- If Mnestic fails, Python `evidence`/`describe`/`ground_text` remain correct fallbacks.  
- Pack size budgets (token / node caps) are implementation knobs; correctness is reachability, not length.

---

## 7. Phased delivery (P0–P3) + tests

### P0 — Mirror sync parity (landed / harden)

- Dual-write on save; soft no-op if Mnestic missing.  
- Datalog `evidence` ≡ Python walk; `npc_may_say` ceilings.  
- File reopen keeps evidence (`test_mnestic_parity.py`).  
- **Tests:** parity after talk/read; skiffman ceiling excludes prison secrets; reopen persistence.

### P1 — Play events + Quorum protocol projection

- Project `record_event` / `quorum_move` into `event` (+ protocol nodes from §4) on mirror sync.  
- Query packs: last-N events joined to reached nodes; Quorum Frame/Ledger/seal slice.  
- **Tests:** after propose/cite/seal, mirror contains warrant–cite edges and seal→digest; pack omits non-Frame warrants; engine SoT still drives legality.

### P2 — Speech utterances + grounding

- Persist utterance nodes from commit transcripts; `said` / optional `grounds`.  
- Run `ground_text` (or equivalent reach filter) before accepting GM/NPC outward speech into shared memory.  
- **Tests:** utterance naming an unreached object does not add `knows`; grounded GM line keeps only allowed sentences; resume loads utterances with campaign.

### P3 — Incremental sync, provenance, resume / mobile spike (O-012)

- Incremental puts instead of full wipe; optional bitemporal fields.  
- Provenance on pack lines (event/utterance/scenario ids).  
- Mobile binding, background resume; licence pass. Cutover decision only after green.  
- **Desktop landed:** kill/reopen + pack provenance (`test_pack_provenance`); file-level backup/restore + `SCHEMA_VERSION` / `user_version` (`test_campaign_backup`); incremental dual-write (`sync_campaign`, `test_mnestic_incremental`); eng licence note ([mnestic-licence.md](mnestic-licence.md)). Still open: mobile, legal review, cutover.  
- **Tests:** kill/reopen host mid-session → SQLite + mirror agree; backup restore; pack provenance ids stable across reopen; propose→save→propose keeps prior warrants without wipe.

---

## 8. Links

| Doc | Relevance |
| --- | --- |
| [concept.md — Game state and memory: graph-first](concept.md#game-state-and-memory-graph-first-approach) | Mnestic candidate, knowledge/visibility, provenance, evaluation plan |
| [concept.md — Maintain a living world graph](concept.md#maintain-a-living-world-graph) | Established facts vs character knowledge vs uncertain interpretations |
| [decision-log.md D-002 / D-002b](decision-log.md) | SQLite SoT; Mnestic dual-write for evidence and ceilings |
| [decision-log.md D-010 / D-011](decision-log.md) | Commit speech + opt-in ambient signals |
| [decision-log.md D-024](decision-log.md) | Quorum protocol family (Frame / Ledger / seals / pulses) |
| [open-questions.md O-012](open-questions.md) | Mnestic mobile, resume, upgrades, licence, cutover |
| [mnestic-licence.md](mnestic-licence.md) | Eng MPL-2.0 / dependency inventory (not legal clearance) |
| [open-questions.md O-011](open-questions.md) | Attribution / read-aloud (commit button posture) |

---

## Implementation anchors

- Ontology freeze (O-021): `engine/dmcore/ontology.py`  
- Ontology walk + grounding: `engine/dmcore/graph.py`  
- Mnestic schema + Datalog: `engine/dmcore/mnestic_store.py`  
- Dual-write hook: `engine/dmcore/state.py` (`StateStore._mirror`)  
- Quorum SoT: `engine/dmcore/engine.py` (`_quorum_state`, `quorum_move`)  
- Parity tests: `engine/tests/test_mnestic_parity.py`  
- Incremental sync tests: `engine/tests/test_mnestic_incremental.py`  
- Ontology guard: `engine/tests/test_ontology.py`

## The character sheet (2026-12-30)

An author fills in a person on one page of Studio: open an adventure, choose
**NPCs**, then the person. Every field is optional, and each one has a reader:

| On the sheet | In the file | What reads it |
| --- | --- | --- |
| Looks | `appearance`, `clothing`, `movement`, `distinguishing_features` | Everyone who sees them, on people and on party characters |
| What drives them, and how they talk | `personality`, `motivations`, `values`, `fears`, `backstory`, `voice`, `mannerisms`, `dialogue_exemplars` | The person's own prompt |
| Who they know | `knows: [{person, tie, feels}]` | A `knows_person` link. The other side's feeling is on the other person's row |
| Where they know | `known_places: [{place, how, note}]` | A `knows_place` link. `how` is `well`, `been`, `heard` or `never`; without it, the map decides |
| What they know | `knowledge`, `false_beliefs`, `knowledge_boundaries` | What they may say, what they say wrongly, and what they know nothing of |
| Orders | `orders: [{text, ends}]` | Among what they know, until a player learns the fact in `ends` |
| Secrets | `secrets: [{text, needs, until}]` | Left out of the prompt until a player learns the fact in `needs`. Until then the prompt says that something is kept back, and `until` says what the person does when asked about it |
| Things only they know about | `hidden_things: [{item or name, where, at, note}]` | A `knows_thing` link. `where` is `carried`, `stored` or `behind` the players |

The panel beside the page comes from `character_brief`, which walks the same graph
as play does, on a table where nothing has happened yet. A line of `relationships`
that names somebody is offered as a link, and only the author's press makes it one.
