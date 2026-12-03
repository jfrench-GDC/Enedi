# Roadmap: Platform North Star + Usability

**Status:** living plan (design accepted — [D-025](decision-log.md); build phased)  
**North star:** a local-first, multi-seat table where authors compose playable rules from kernels, the world and talk live in a queryable graph, AI proposes document patches (not silent state), and the desk stays legible under real play.  
**Design pillars:** [design-rules-kernels.md](./design-rules-kernels.md) · [design-graph-memory.md](./design-graph-memory.md) · [design-ai-authoring.md](./design-ai-authoring.md)

---

## 1. Workstreams

| Workstream | Outcome | Primary docs / code |
| --- | --- | --- |
| **Kernels** | Overlays become runnable via composable roll/pool/spend/protocol/card-struggle | [design-rules-kernels.md](./design-rules-kernels.md), `systems.py`, `book.py`, `engines/` |
| **Graph memory** | Play events, Quorum protocol, and speech mirrored for bounded evidence packs | [design-graph-memory.md](./design-graph-memory.md), `mnestic_store.py`, `graph.py` |
| **AI authoring** | Propose → validate → commit patches for scenario + ruleset | [design-ai-authoring.md](./design-ai-authoring.md), `author.py`, editors |
| **Multi-seat** | QR join, private hands/sheets, stable 3-seat Quorum tables | D-014b, `serve` / seat cookies, desk clients |
| **Desk UX** | RHSP clarity: Frame/Ledger/Play/You/Pack/Journal findable under time pressure | `engines/status/panel-*.md`, player panels, Quorum desk |

Workstreams advance in parallel where dependencies allow; P0 slices below are the immediate cross-cut.

---

## 2. Phases P0–P3 (exit criteria)

Each phase exits only when **functional** and **usability** bars both pass.

### P0 — Prove the loop on Quorum + mirror

| | Exit criteria |
| --- | --- |
| **Functional** | Graph-mirror projects Quorum events (and speech hooks stubbed or live); Signal Accord desk smoke green (host + seats claim, propose/cite/seal path); no unknown-verb execution |
| **Usability** | 3-seat Signal Accord script completes without facilitator debugging the engine; players can find Frame and Ledger on the desk without a coach after one orientation |

### P1 — Events + author assist foundation

| | Exit criteria |
| --- | --- |
| **Functional** | Mnestic packs include last-N protocol/play events; Quorum Frame/Ledger/seal slice queryable; scenario AI assist Phase A applies through `check_document` / `save_document`; kernel/overlay validation refuses bad verbs |
| **Usability** | Author script: create a tiny protocol-flavored scenario (or Quorum variant room) with assist; desk script: recover Frame/Ledger after a mid-pulse interruption |

### P2 — Speech grounding + rules assist + struggle preview

| | Exit criteria |
| --- | --- |
| **Functional** | Utterance nodes + grounding ceilings; rules AI assist Phase B; card/icon struggle schema validated in Rules editor (runnable host may still be thin) |
| **Usability** | Commit-speech does not leak unreached names in GM paraphrase checks; authors edit one unlocked card entry with assist and understand the diff |

### P3 — Composed kernels + provenance + multi-seat polish

| | Exit criteria |
| --- | --- |
| **Functional** | Author-composed kernel profile playable end-to-end; protocol config variant without forking `quorum.py`; pack provenance ids; multi-seat turn/privacy polish as scoped |
| **Usability** | Card-struggle-in-editor script passes; 3-seat Seal win is repeatable cold (new players, written brief only); open questions O-020/O-023 decided or explicitly deferred with owners |

---

## 3. Concrete usability scripts

Recruit players familiar with light board/card games or TTRPGs. Facilitator may orient once; **cold** runs use only in-product copy.

### U1 — Signal Accord, 3-seat Seal win (P0+)

1. Host starts Signal Accord; three phones claim Composer / Critic / Scout (or party seats).
2. Players build a citable Ledger, propose warrants, resolve one challenge, seal a shared Frame digest.
3. **Pass:** table reaches Seal win without host editing YAML or restarting; each seat used private view correctly; timebox ≤ 45 minutes including join.

### U2 — Author a tiny protocol scenario (P1+)

1. Author opens scenario editor (+ AI assist when available).
2. Add ≥2 locations, one shared objective, party seats, Quorum (or protocol) ruleset, minimal Ledger seed / voice.
3. Validate clean; optional dry run of one propose move.
4. **Pass:** hard validation 0; author can explain what the engine will check vs what is prose.

### U3 — Desk Frame / Ledger find (P0+)

1. Mid-pulse, ask each player: “Where is the current Frame? Where is the Ledger fact you just cited?”
2. **Pass:** all seats locate both within 30 seconds without facilitator pointing; labels match RHSP profile.

### U4 — Future card-struggle in editor (P3)

1. In Rules editor, compose or edit a card/icon struggle kernel: icon legend, one card with two plays, one struggle step preview.
2. Save; load fixture desk; play one legal and one unaffordable spend.
3. **Pass:** preview matches live refuse/resolve; unknown icon rejected on save; author never touches Python.

---

## 4. Functional test matrix

| Area | P0 | P1 | P2 | P3 |
| --- | --- | --- | --- | --- |
| Quorum moves / Seal win (engine) | ✓ | ✓ | ✓ | ✓ |
| Signal Accord desk smoke (host + seats) | ✓ | ✓ | ✓ | ✓ |
| Mnestic parity (evidence / ceilings) | ✓ | ✓ | ✓ | ✓ |
| Quorum event → graph projection | ✓ | ✓ | ✓ | ✓ |
| Speech utterance + ground_text | | stub | ✓ | ✓ |
| Overlay unknown-verb refuse | | ✓ | ✓ | ✓ |
| Scenario AI patch apply | | ✓ | ✓ | ✓ |
| Ruleset AI patch apply | | | ✓ | ✓ |
| Card struggle host + fixture | | | schema | ✓ |
| Protocol config variant ≠ code fork | | extract | | ✓ |
| Pack provenance / resume | | | | ✓ |

Pin with existing suites (`test_mnestic_parity`, Quorum/engine tests, `test_book`, author checks) plus new fixtures named in the design docs.

---

## 5. Status + next slice

**Functional matrix P0–P3 landed (2026-12-03)** on `main` (through composed kernels, provenance, seat privacy). Phase **usability** exits still need real-table dry-runs (U1/U3 phones on LAN; U4 author script on Rules editor → fixture desk).

### Post-P3 immediate slice

1. **O-021 ontology freeze** — pin published graph node/edge/provenance kinds so packs stop thrashing.
2. **O-012 desktop backup/upgrade drill** — backup → restore → SQLite + mirror agree; incremental sync + eng licence note landed (mobile/legal review/cutover still open).
3. **Desk U3 Frame/Ledger findability** — mid-pulse cues so seated players locate Frame (Play) and Ledger (Pack) without a coach.
4. **Usability dry-runs** — one cold 3-seat Signal Accord on LAN; one U4 card-struggle editor pass.

Exit: O-021 decided; desktop backup green; U3 cues in desk state/UI; dry-run notes filed (pass/fail).

### Simulated dry-run (2026-12-03, this host)

Automated stand-ins for U1/U3/U4 (cookie clients + engine/API, not real phones):

| Script | Simulation | Result |
| --- | --- | --- |
| **U1** Seal win | `test_signal_accord_desk_smoke` + `test_seat_privacy` — host + Composer/Critic/Scout claim, propose→cite→seal, no actor spoof | **pass** |
| **U3** Frame/Ledger find | `test_desk_frame_ledger_find` — `/api/state` `quorum.desk` + RHSP labels; no facilitator strings | **pass** |
| **U4** Struggle editor→desk | `test_struggle_schema` + `test_composed_kernels` — check/preview, unknown icon refuse, legal spend + unaffordable refuse on `lantern-struggle` | **pass** |

Still **not** covered by simulation: QR/camera join, touch layout, cold human timing (30s / 45m), or facilitator-free orientation with strangers.

---

## 6. Open questions (roadmap-facing)

Tracked in [open-questions.md](./open-questions.md); these gate phase exits:

| ID | Topic | Blocks |
| --- | --- | --- |
| O-012 | Mnestic mobile / resume / cutover | Graph P3 |
| O-014 | Remote sync beyond seat auth | Multi-seat WWW polish |
| O-020 | Kernel interpreter vs native modules | Kernels P2–P3 shape |
| O-021 | Graph speech / event ontology freeze | **Resolved 2026-12-03** — `dmcore/ontology.py`; bump to extend |
| O-022 | AI authoring patch API shape | AI P1 endpoints |
| O-023 | Card / LCG verb vocabulary | Kernels + editor P2–P3 |
| O-006 | Rights for named systems | Commercial packaging only |

---

## 7. Links

- Concept & listening gate: [concept.md](./concept.md), [experiment-a.md](./experiment-a.md)
- Decisions: [decision-log.md](./decision-log.md) (esp. D-002b, D-014b, D-022–D-025)
- Engine contract: [engine-completeness.md](./engine-completeness.md)
- Desk panels: [player-panels.md](./player-panels.md)
- Doc index: [README.md](./README.md)
