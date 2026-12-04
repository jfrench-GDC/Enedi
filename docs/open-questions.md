# Open Questions

Decisions that are **not yet made**. Tracked so the live choices stay visible and owned.
`Status`: `open` | `in-progress` | `deciding` | `resolved`. "Answer needed by" is the decision gate.
Staffing (O-007) is the master blocker: most "owner" fields below resolve once capacity is confirmed.

The first decision gate (after the ~6–8 week discovery sprint, see `experiment-a.md`) needs at least
**O-007, O-008, O-009, O-010** resolved before the in-room test is scheduled.

| ID | Question | Status | Owner | Answer needed by | Notes / links |
| --- | --- | --- | --- | --- | --- |
| **O-007** | Available **game-engineering, mobile, and ML capacity**? Who owns scenario, speech-capture, and adaptation work? | open | *(team lead)* | **Before sprint** | Master blocker. Most owner fields below are TBD until this resolves. |
| **O-008** | Which **representative host computer + phone** models, for iOS and Android? | open | *(TBD, mobile)* | **Before sprint** | Drives feasibility budget. See O-010, O-013. |
| **O-009** | Are **consent and measurement practices** agreed (retention, deletion, opt-out, training-use consent)? | open | *(TBD, privacy/lead)* | **Before sprint** | Experiment A cannot be scheduled without this. Separate recording vs training consent. |
| **O-010** | **Minimum supported hardware** + the on-device feasibility threshold: can a consumer host run DM + emotion + state (+later voice) at acceptable latency? | open | *(TBD, ML)* | Before sprint | The single biggest existential unknown. See D-007, D-005. |
| **O-011** | **Speaker attribution / read-aloud separation**: how do we attribute in-room speech to the right person and keep the GM's read-aloud out of player input? | deciding | *(TBD, ML)* | Experiment A | A **commit button** (D-010) may largely retire this: the button-holder *is* the speaker, and the narrator never presses. Reframe to "is open-mic attribution even needed?" if the button is primary. Open-mic / CHiME-8 remain the *comparison* case. |
| **O-001** | For the **adventure slice**: solo first, in-person first, or both in parallel? | open | *(TBD, lead)* | After Exp A | D-001 settled *listening* as in-person; the adventure's sequencing is separate. |
| **O-002** | Do **players roll on their phones, auto-roll, or both**? | open | *(TBD, eng)* | Adventure slice | Affects UI and the "conversation first" principle. |
| **O-003** | Is a **shared display / speaker** needed, or is each phone enough? | open | *(TBD, design)* | Adventure slice | "Optional design to test, not a settled requirement." |
| **O-004** | **Who pays, for what, how often** — individual / household / group? Subscription vs one-off vs both? | open | *(lead)* | Commercial eval | Willingness-to-pay and repeat-use are *not yet established*. |
| **O-005** | **Scenario sharing / sales / creator rights** — can creators share or sell scenarios, on what terms? | open | *(TBD, legal/lead)* | Deferred | Part of D-009 deferral. |
| **O-006** | **Ruleset & setting rights** for the first test and beyond (original-lite now; licensed systems later — BItD, MÖRK BORG)? | deciding | *(TBD, legal)* | Before commercial | D-006 uses original-lite for the prototype. Confirm editions, rights holders, licence terms before any partner approach. |
| **O-012** | **Mnestic**: mobile-binding matrix, persistent storage / background-resume, version upgrades / backups, and MPL-2.0 + dependency review. | **in progress** | *(TBD, eng)* | Dual-write spike (D-002b) | Desktop dual-write + evidence parity landed 2026-12-01. **Graph P3:** desktop kill/reopen resume + pack provenance ids stable across SQLite reopen (`test_pack_provenance`). **Desktop backup/restore drill landed 2026-12-03:** file-level sqlite + Mnestic sidecar copy via `StateStore.backup` / `restore_from_backup`; `PRAGMA user_version` (`SCHEMA_VERSION`) stamped/checked on open; provenance + entities match after delete→restore (`test_campaign_backup`). **2026-12-03 remainder:** eng licence note filed ([mnestic-licence.md](mnestic-licence.md) — MPL-2.0 inventory; **not** a legal opinion; cutover still blocked); desktop **incremental sync** landed (`MnesticMirror.sync_campaign`, `test_mnestic_incremental`) with `replace_campaign` fallback. Still open: mobile bindings, background resume, **legal** licence review, store cutover. |
| **O-013** | **Parakeet Unified English** iOS/Android runtime, streaming conversion, latency/accuracy/battery/heat. | deferred | *(TBD, mobile)* | After Exp A | sherpa-onnx unified conversion is documented *non-streaming only*. Commercial terms under NVIDIA Open Model License. |
| **O-014** | **Future remote play**: auth, synchronisation, and privacy when players are not on the same local network. | **partial** | *(TBD, eng)* | Seat auth landed | **D-014b** covers QR join, claim cookies, private seat views, and `--public-url` for WWW invites. **2026-12-02:** multi-seat player APIs require a claimed seat (`_player_ready`); host mutations / full party sheets need the `dm_gm` cookie from `/gm` (or `/edit`/`/app`/`/rules`); solo tables still treat the token holder as host. **2026-12-03 slice:** host token vs rotate-able guest invite (`guest_token`, `/api/invite/rotate`); guest join token rejected for GM routes/mutations; `/api/state` carries `ETag` / `X-State-Revision` with `If-None-Match` → 304. Still open: WebSocket/streaming sync, IdP / stronger identity than invite tokens, automatic tunnels. |
| **O-015** | **Input mechanism / capture scope**: pure commit-button vs **hybrid** vs keep open-mic as a comparison. | **decided: hybrid** | lead | — | **Resolved 2026-11-29**: commit button for actions + on-device ambient capture for adaptation signals only. See D-010. |
| **O-016** | **Ambient-capture consent**: do participants opt in to having their group's *private off-table chat* analysed on-device for adaptation signals? Default opt-in or opt-out? Retention of the *derived* signal vs raw audio? | **resolved (opt-in)** | **privacy / lead** | **Resolved this session** | **Resolved: opt-in.** A2 is OFF unless each participant explicitly enables it, with a **separate, revocable consent** distinct from session participation and from recording (O-009) — because "analyse your group's private chat" is invasive enough that a default-on posture could read as a breach and undermine the trust the concept rests on. The signal is already tentative (not authoritative), so a default-off is acceptable; re-scope risk if adoption is too low to yield signal. Recorded as D-011. |
| **O-017** | Dicebound **point budget**: is a character built on **10 points total**, and are they spent on **faces, stats, or both**? | **decided (level 1)** | lead | Level-up still open | **Level 1:** 10 points on the faces of **four d4s** (`face_cap` 1). Those totals *are* the four stats (Brawn, Finesse, Vision, Insight; Resolve aliases Insight). Proficiency is `min(3, points // 2)`. Sanity is mind-health, not a face. Quilp unlocks one die beyond the book. Level-up still deferred. See D-016 / D-028. |
| **O-018** | Dicebound **spend model**: can one ability combine attributes (e.g. Finesse + Brawn) on one action, or does each ability spend one attribute? | open | *(TBD, design)* | Before more cards are authored | `hard_stab` combines; `quick_slash` / `pry` / `decipher` are single-attribute. The engine's `cost` is a dict, so both are supported without a rewrite. |
| **O-019** | **Situational D20 gate shape**: proficiency on/off; are *all* abilities gated or only skill-like ones; exact partial-band width; is `choice` a flat shift or per-point? | deciding | *(TBD, design)* | Before the first balance pass | Settled this pass (D-016): proficiency is derived from face totals; excess spend is +1 per point over the requirement, cap +3, added to the d20; resistance shifts the DC and does **not** reduce damage; crit (natural 20 or total ≥ 20) adds force to the ability's listed damage. Still open: whether every ability is gated, the partial-band width, and whether `choice` is flat or per-point. |
| **O-020** | **Kernel interpreter vs native modules**: do composable rules kernels run through a shared interpreter, stay as parameterized `engines/*` modules, or a hybrid (Quorum/Dicebound native + thin struggle/pool host)? How long do first-party families stay Python-only? | **deferred (P3)** | eng (platform kernels) | Post-P3 / before unifying Dicebound | See [design-rules-kernels.md](./design-rules-kernels.md) §5; [D-025](decision-log.md). **P3 status (2026-12-03):** hybrid interpreter recommended and in use — Quorum stays native `engines/quorum.py` + `kernels.protocol` config; pool/card struggle runs via shared `kernels` host (`pool_spend_roll`) without new `engines/<id>.py`. Full unification / mega-interpreter remains deferred; do not invent new kernel families in the interim. |
| **O-021** | **Graph speech / event ontology**: freeze node/edge kinds for play `event`, `utterance`, Quorum protocol projection (`warrant`, `ledger_fact`, `seal`, …), and provenance fields so packs and tests do not thrash. | **resolved (2026-12-03)** | eng | — | **Frozen P3+.** Published sets live in `prototype/dmcore/ontology.py` (node/edge kinds, play event types, utterance/event fields, pack provenance keys). Matches what `sync_quorum` / `protocol_pack` emit; see [design-graph-memory.md](./design-graph-memory.md) §2 Frozen. **Additions need an explicit ontology bump** (`ONTOLOGY_VERSION` + docs); do not rename existing node id prefixes. Guarded by `tests/test_ontology.py`. |
| **O-022** | **AI authoring patch API**: wire format, endpoints, auth, apply UX (diff / apply-all-that-passed), and which editor surfaces get chat-assist first — reuse `author.py` / `save_profile` vs new routes. | open | *(TBD, eng)* | AI authoring P1 | See [design-ai-authoring.md](./design-ai-authoring.md) §3–§4; must not share the live GM write path. |
| **O-023** | **Card / LCG verb vocabulary**: published icons, struggle steps, and card `effect.kind` values for CoC LCG–like systems in the Rules editor; rights posture for demos (original-lite only?). | **deferred (P3)** | design/legal (vocab); eng (validators) | Before broader LCG demos / AI Phase C expansion | See [design-rules-kernels.md](./design-rules-kernels.md) §4.4; ties O-006, overlay validation, and AI Phase C. **P3 status (2026-12-03):** LCG vocab stays **provisional** — published only as `kernels.ICONS` / `kernels.EFFECTS` (and matching `verbs.CARD_*`). Unknown icons/effects refuse on save; do not invent a full LCG verb table until rights posture (O-006) and design freeze. |
| **O-024** | **Content compatibility contract**: explicit schema versions for scenarios and rulesets; declared engine/API compatibility ranges; version-pinned dependencies; defined migration behaviour; refuse/identify incompatible packs *before* load; automated compatibility tests for published packages; guarantee engine N can load content authored on N−k within the declared window. | open | eng (platform) + lead | **After D-028 proving ground exits; before marketplace (D-027)** | Spec drafted in [content-compatibility.md](./content-compatibility.md). Revision fingerprints protect edit conflicts, not engine drift. **Do not start O-024 implementation until** cold author (U5) and cold player (U6) Dicebound sessions pass. Marketplace stays blocked until this lands. Ties O-005, D-009, D-027, D-028. |

### Kernels P3 deferrals (2026-12-03)

- **O-020 — interpreter vs modules.** Explicitly deferred past P3 with owner **eng (platform kernels)**. Working recommendation remains hybrid: Quorum/Dicebound native modules parameterized by kernel config; thin shared host for pool + card/icon struggle (`prototype/dmcore/kernels.py`). Stopship: marking book-only overlays `engine: true`, executing unknown verbs, or inventing kernel families.
- **O-023 — LCG vocabulary.** Explicitly deferred with owners **design/legal** (rights + published legend) and **eng** (validator parity). Until then the provisional set is `kernels.ICONS` / `kernels.EFFECTS` only; Rules editor and save path refuse anything else.

### Dicebound / gate notes (2026-11-29)

- **O-017 — point budget.** Settled for level 1 (D-016): **10 points total** across both dice, and those
  face totals are the stats. The Dock's example is iron 8 + glass 2, including blanks and one Resolve.
  Proficiency is derived, not written beside the dice. Level-up is still deferred.
- **O-018 — together vs separate.** The knife's `hard_stab` costs `{Finesse: 1, Brawn: 1}` on one action,
  while `quick_slash` costs `{Finesse: 1}`. Both are legal because a cost is a multiset. The open choice is
  whether *combining* attributes is a core rule (and what it buys) or a one-off card design.
- **O-019 — gate sub-forks.** Resistance and the room still shift the DC; they do not reduce damage.
  Proficiency is derived from face points. Excess spend (above the requirement) adds to the d20, capped at
  +3. A crit (natural 20 or modified total ≥ 20) adds the committed attribute points — the force — to the
  ability's listed damage. Still open: (a) whether proficiency's formula should change,
  (b) whether every ability gets a gate or only skill-like ones (`decipher`, `hard_stab` are gated;
  `quick_slash`, `pry` are instant), (c) the partial-band width (currently 2–3 in the Dock), and (d) whether
  `choice` is a flat DC shift or a per-point discount. The code is fork-robust: all fields are optional, and
  a gate with no modifiers reduces to a flat `1d20`-vs-DC.

---

## Immediate team decisions (must be settled to start the sprint)

From the concept's closing section, restated as the go/no-go checklist:

1. **Capacity** — confirm game-engineering, mobile, and ML availability and assign owners. → **O-007**
2. **Devices** — select representative host and phone devices. → **O-008**
3. **Consent & measurement** — agree the consent and measurement practices. → **O-009**
4. **Feasibility threshold** — set the on-device hardware/latency bar we will judge against. → **O-010**
5. **Scenario + test criteria** — agree the small scenario and Experiment A's success criteria.
   The scenario is drafted in `prototype/scenarios/ember_hollow.yaml`; criteria in `docs/experiment-a.md`.
6. **Schedule** the first in-person listening-and-adaptation test.

> **Reminder:** a handful of positive tests is a reason to keep learning, not proof of a market.
