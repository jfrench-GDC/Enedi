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

## Dicebound / playable slice

### D-013 — Dicebound: Nightmare content on an attribute-dice economy
- **Status:** accepted (implementation: `prototype/dmcore/dice.py`, `gate.py`, `engine.py`;
  content: `prototype/scenarios/nightmare_dicebound.yaml`)
- **Decision:** Run Nightmare: Dicebound's **content** (the Dock) on an Escape-the-Dark-Castle-style
  economy, not Nightmare's unfinished dice-pool. Four attributes on die faces — **Brawn / Finesse /
  Vision / Sanity**; faces are a **stable character property** (fixed between rounds); each round rolls
  the dice into a fresh **pool**; a card in hand is played by **spending** attribute-points from that
  pool. Per-face cap **3**; blank faces are legal. Items are cards; abilities are the card's plays.
  Level-up (+1 point +1 die) is deferred.
- **The gate is situational, not flat.** When a card declares a `check`, resolve a d20 through a
  **derived** DC: `effective_dc = max(1, base + environment + target − choice + spent_mod)`, where
  `spent_mod = −per_point × spent`. `success` if `d20 + proficiency ≥ dc`; `partial` in
  `[dc − partial, dc)`; else `fail`. Resist adds to DC, vulnerability subtracts. **The dice are
  committed regardless of outcome**; the gate only chooses which effect fires (`effect` /
  `partial_effect` / `fail_effect`).
- **Modifiers are looked up by tag, then ability**, so one location table can bend a `perception`
  gate (the Dock's fog, `Vision +2`) and one enemy table can bend a `cut` gate (the Night Marauder's
  `resist: {cut: 1}`). The engine remains the source of truth: a rejected play (not in hand, no such
  ability, unaffordable) changes nothing.
- **Why:** the user's reframe — keep the pool/spend for *what you may attempt*, but make the d20
  *how it goes* depend on the situation (fog, resistances, the action chosen). This makes the fiction
  mechanically legible without hard-coding a flat DC.
- **Fork-robustness:** the economy (`cost` is a dict) and the gate (all modifiers optional; a bare
  gate reduces to the old flat check) are built so O-017/O-018/O-019 can be settled later without a
  rewrite.
- **Open:** O-017 (point budget), O-018 (together-vs-separate spending), O-019 (gate sub-forks:
  proficiency, all-abilities vs skill-only, partial width).
- **Links:** O-017, O-018, O-019; `prototype/tests/test_dicebound.py` (`TestGate`,
  `TestSituationalGate`)

### D-014 — The first phone test is solo, PC-hosted, same Wi-Fi
- **Status:** accepted (milestone M1 built)
- **Decision:** The first phone + PC test is **solo**: the PC runs the engine, the SQLite state, and
  the AI GM (local Ollama); the phone is a thin browser client on the same Wi-Fi. No accounts, no
  cloud, no remote play. The server prints a tokenised LAN URL (`?k=...`), exchanged for an HttpOnly
  cookie: `python3 -m dmcore.serve --scenario scenarios/nightmare_dicebound.yaml`.
- **Scope of M1:** roll a round and see the dice faces + pool; tap a card ability (the cost is spent;
  unaffordable abilities are disabled); target a living enemy; see the gate breakdown (d20 +
  proficiency vs the derived DC, with environment/target modifiers); and type an action for the AI GM.
  The engine/action boundary is the same `Session`/`execute_action` path as the CLI.
- **Deliberately deferred:** multiple phones and **private per-player views** (`engine.view(who)` is
  still shared); **streamed narration** (the phone shows "the GM is thinking" and waits for the full
  reply); transcript persistence across a server restart; and the on-device ambient capture of
  Experiment A (O-013/O-016). Remote play remains deferred (O-014).
- **Why solo first:** it is the smallest end-to-end test of the architecture (transport + engine +
  GM) and the fastest way to feel the dicebound loop in hand before adding multi-phone state and
  privacy.
- **Links:** D-010 (commit button), D-013 (dicebound), O-014 (remote play), O-017/O-018/O-019

### D-015 — The enemy answers, and the phone can spend dice to meet it
- **Status:** accepted (built, previously unlogged)
- **Decision:** A card ability that damages a living enemy stages **one** counterattack as a pending blow. The enemy's d20 is rolled and shown immediately; damage is rolled only when the player resolves it. Until then the player may spend leftover pool on Block, Dodge, or cover, each raising AC against that one blow. A killing blow provokes nothing.
- **Links:** D-013, D-014

### D-016 — Faces are the stats; the d20 is the moment
- **Status:** accepted
- **Decision:** Die-face attributes are **Brawn, Finesse, Vision, Resolve**. **Sanity is mind-health** beside HP (body), not a face. Level 1 is **10 points** across the two dice; those face totals **are** the four stats. Proficiency is **derived**, `min(3, points // 2)`, and stored so it can be overridden after load. Spending less than an ability's cost is rejected. Points spent **above** the check's requirement add +1 to the d20 per point, **capped at +3**, and are still spent. Resistance **shifts the DC** (hit and partial thresholds). It does not reduce damage. A natural 20, or a modified total ≥ 20, is a **crit**: the listed damage plus the **force** (points of the check attribute actually committed). The phone starts at character creation; the Dock's knife, crowbar, and lantern are on the scene, not in hand. The phone animates the server's dice, including the d20 — the client does not choose the number.
- **Links:** O-017, O-019, D-013, D-014, D-015

---

## Open / unresolved (tracked in `open-questions.md`)

Nothing here is decided. The list lives in `docs/open-questions.md`; the items most blocking the first test are
O-007 (capacity/owners), O-008 (devices), O-009 (consent & measurement), and O-010 (on-device feasibility).
