# Decision Log

Decisions taken or deferred for the DungeonMaster concept, with rationale and owners.
Each item links to the open question(s) it resolves or leaves open. **Status** is one of
`accepted` (a deliberate choice for now), `deferred` (explicitly not now), `open` (unresolved),
`reframe` (a rewording of an assumption, recorded for the record).

Dates are 2026-11-29 (sprint planning start) unless noted. "Owner" is a role to be assigned —
see `docs/open-questions.md` O-007 for the staffing question.

---

## Accepted for the first slice

### D-001 — In-person, multi-phone, first for the *listening* experiment
- **Status:** accepted
- **Decision:** The first *listening-and-adaptation* test (Experiment A) is run **in-person with 2–3 phones**,
  not solo. The hard, novel, unproven problem is in-room audio (speaker attribution, overlap, the read-aloud
  narrator), which requires multiple microphones and a real room.
- **Rationale:** Solo play hides the room-audio problem, which is the make-or-break of the whole concept.
  Proving solo first would over-invest in the part that is already solvable.
- **Note:** This governs *listening*. The *adventure slice's* solo-vs-group sequencing is still open (O-001).
- **Links:** O-001, O-011, O-008

### D-002 — SQLite first; defer Mnestic to a post-workload spike
- **Status:** accepted
- **Decision:** The prototype's world graph is a **SQLite** store (entities + edges + logs + a visibility field).
  **Mnestic** (the CozoDB fork) is **deferred to a spike *after* a real campaign workload exists.**
- **Rationale:** A graph engine (Rust crate, unproven mobile bindings, MPL-2.0) is high surface area for a
  6–8 week discovery sprint. The concept itself says to "evaluate against a simple SQLite implementation";
  sequencing that evaluation *after* the workload is the cheaper way to evaluate.
- **Links:** O-012

### D-003 — Gate the programme on Experiment A
- **Status:** accepted
- **Decision:** The 30–45 minute stateful adventure (Experiment B) **depends on Experiment A passing** its
  pre-registered thresholds. A/B/C are sequential, not parallel commitments.
- **Rationale:** The DM + engine + state is well-trodden and buildable (e.g. Open Game Master). The genuinely
  novel, unproven part is in-room listening + attribution. Invest there first.
- **Links:** O-011, O-010

### D-004 — What we reuse from GameDataCore is the *taxonomy*, not the *pipeline*
- **Status:** reframe
- **Decision:** The reusable GameDataCore asset is the **VAD emotion taxonomy + motivational-signature design**.
  The existing **analysis pipeline is batch/offline/written-text** and is *not* the live path. We will rebuild a
  streaming, spoken, in-character inference path and *measure* transfer rather than assume it.
- **Rationale:** `GDC_FeedbackSystem`/`EmotionalTaxonomy` process written Steam-style reviews offline. Live
  roleplay is streaming, spoken, and in-character ("I'm terrified" is not necessarily real discomfort). The
  taxonomy and the idea carry; the pipeline does not. This changes the build-cost estimate and how Experiment C
  is designed.
- **Links:** O-013, Experiment C

### D-005 — Computer-hosting first; phone-hosting a later goal
- **Status:** accepted (from concept)
- **Decision:** The first host is a **player's home computer** running DM + engine + state + text output read
  aloud by a participant. **Phone-hosting is an explicit goal to investigate, not a launch requirement.**
- **Rationale:** Minimises on-device risk for the first test. The "no per-session cloud cost" thesis depends on
  host feasibility, which is the single biggest unknown (O-010).
- **Links:** O-010, O-008

### D-006 — Original minimal ruleset for the prototype
- **Status:** accepted (for the prototype only)
- **Decision:** The thin slice uses an **original, minimal d20-based ruleset** (internal name: *Ember-Lite*),
  not D&D, to avoid D&D/3rd-party licensing questions during a discovery test.
- **Rationale:** The concept flags that "do not assume a D&D-branded product or all rules content can be used
  without permission." An original lite system removes the rights question from the first build. Broader
  ruleset support (Blades in the Dark, MÖRK BORG, etc.) remains open and commercial (O-006).
- **Links:** O-006

### D-007 — Local-first by default; cloud is a research fallback only
- **Status:** accepted (from concept)
- **Decision:** Default operation is fully local. A cloud-model comparison may be used **temporarily** to
  decouple "is it fun?" from "can the hardware run it?", with cloud cost and consent implications measured
  separately. It is **not** an abandonment of local-first.
- **Links:** O-010

### D-008 — Text-out GM for the first slice; voices later
- **Status:** accepted (from concept)
- **Decision:** The AI DM outputs **text**, read aloud by a participant. Generated GM/NPC voices and
  vocal-expression analysis are deferred.
- **Links:** O-011

### D-010 — A "commit" button on each phone as the primary action input *(in progress)*
- **Status:** **decided: HYBRID** (see O-015) — supersedes the concept line "Push-to-talk and typed input are
  useful comparison or fallback controls, not the primary initial experiment."
- **Resolution (2026-11-29):** **hybrid** — a **commit button** for actions, plus **ambient chat captured
  *on-device* for *adaptation signals only*** (tentative, opt-in, aggregated, never raw audio to the host).
  This keeps robustness *and* the GameDataCore "adapt from words" thesis. The remaining privacy sub-question
  — the default consent posture for analysing the group's *private off-table chat* — was **resolved: opt-in**
  (D-011, resolving O-016).
- **Idea (from Justin):** Free table talk — planning, describing intent, banter — is **not** captured at all.
  Only when a player *commits to an in-game action* do they press a button on their phone, and **that**
  person's action is recorded (a trailing window of what they just said) and transcribed locally, with only
  text + timestamp + player-id sent to the host.
- **Why it's strong:** it structurally solves the three hardest, most failure-prone problems in Experiment A —
  **attribution** (the button-holder *is* the speaker; no proximity/VAD/mic-level heuristics, no CHiME-8
  distant-speech problem), **read-aloud separation** (the narrator never presses, so the GM's voice can't enter
  the player stream), and **consent / "minimise collected data"** (only a *committed action's* trailing window
  is captured, and can stay on-device; the table's private planning/banter is never captured). It also gives
  natural **turn-taking** and is the cleanest model for **combat** (each player commits in turn).
- **The tension to resolve (see O-015):** in *direct tension* with two things — (1) "conversation first"
  (mitigated: free chat stays natural and uncaptured; the button only marks the *commit* moment); and (2) the
  GameDataCore "adapt from what they say" thesis, which the *pure* button loses. The crux is pure-button vs a
  **hybrid** (button for actions + on-device ambient capture for *adaptation signals* only).
- **Net effect on Experiment A:** moves the make-or-break from "can we attribute/overlap/echo in a noisy room"
  (very hard) to "does a button-driven session feel good and is the DM good" (much easier, more likely to
  pass). The hard research moves into an *optional* ambient-capture sub-experiment, not the gate.
- **No impact on the prototype build:** the prototype's typed input already stands in for the button; the button
  is the phone-UI realisation of the same "commit an action" gesture.
- **Links:** O-015, O-011, Experiment A

### D-011 — Ambient-capture consent is opt-in *(resolves O-016)*
- **Status:** accepted (resolves O-016)
- **Decision:** The on-device analysis of the group's **private off-table chat** (the A2 adaptation signal in
  the hybrid capture model) is **opt-in**: it is **OFF unless each participant explicitly enables it**, with a
  **separate, revocable consent** that is distinct from (a) participation and (b) recording. The *derived*
  signal stays on-device and aggregated; **raw audio is never sent to the host** (consistent with D-010).
- **Rationale:** "Analyse your group's private chat" is invasive enough that a **default-on** posture could read
  as a breach and undermine the trust the whole concept rests on (minimise collected data). Because the A2
  signal is already *tentative* (never authoritative — the engine is the source of truth, D-010's core
  principle), a default-off posture costs little: the signal is a nudge to the DM, not a rule. Default-off is
  the safe and consistent posture; default-on would buy richer signal at the risk of eroding trust.
- **Re-scope risk (tracked):** if opt-in adoption is too low to yield usable signal, A2 cannot learn and the
  hybrid's "adapt from words" half is untested — the experiment would fall back to proving the button (A1)
  only. That is an acceptable, honest outcome for a discovery test, but it must be measured, not assumed.
- **No impact on the prototype build:** the prototype already keeps everything local and authoritative; A2
  on-device capture is a phone/ML concern (O-013) outside this slice.
- **Links:** O-016, D-010, O-009, O-013, Experiment A

---

## Deferred without losing the vision (from concept)

### D-009 — Postpone the heavy platform pieces
- **Status:** deferred
- **Decision:** Generated GM/NPC voices, the full AI-assisted scenario editor, marketplace, subscriptions,
  licensed multiple systems, remote play, and non-RPG formats are **deferred** until the first in-room
  listening-and-adaptation experience is tested.
- **Constraint:** Keep boundaries flexible enough to support these later **without** building a general-purpose
  engine prematurely (avoid hard-wiring RPG-specific concepts; see concept "Design for future game formats").
- **Links:** O-005, O-006, remote-play (O — see open-questions)

---

## Project / tooling

### D-012 — Version this project with Git, not the Forjego platform
- **Status:** accepted
- **Decision:** The DungeonMaster project is version-controlled with **Git** (a local repo with an initial
  commit), **not** the **Forjego** tool/platform. (The precise meaning of "Forjego" is a platform/tool the
  owner is steering this project away from; record the canonical remote/repo when one is chosen.)
- **Rationale:** Owner decision, 2026-11-29 — "This is going on Git, not Forjego." A local `git init` + first
  commit preserves the docs and the verified prototype; the `.gitignore` already excludes `.env` and runtime
  SQLite stores, so no secrets or generated state are committed.
- **Open:** the *destination* (which remote/repo, and whether to push) is not yet decided — only that the
  tool is Git.
- **Links:** D-010/D-011 (the docs being versioned)

---

## Open / unresolved (tracked in `open-questions.md`)

Nothing here is decided. The list lives in `docs/open-questions.md`; the items most blocking the first test are
O-007 (capacity/owners), O-008 (devices), O-009 (consent & measurement), and O-010 (on-device feasibility).
