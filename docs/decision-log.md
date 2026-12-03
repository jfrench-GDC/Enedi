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
- **Status:** superseded (2026-12-01)
- **Decision:** The prototype's world graph is a **SQLite** store (entities + edges + logs + a visibility field).
  **Mnestic** (the CozoDB fork) is **deferred to a spike *after* a real campaign workload exists.**
- **Rationale:** A graph engine (Rust crate, unproven mobile bindings, MPL-2.0) is high surface area for a
  6–8 week discovery sprint. The concept itself says to "evaluate against a simple SQLite implementation";
  sequencing that evaluation *after* the workload is the cheaper way to evaluate.
- **Superseded by:** D-002b (dual-write spike). Slipway play gave a real campaign workload; knowledge-boundary
  freestyle showed prompt-only ceilings are insufficient.
- **Links:** O-012

### D-002b — Mnestic dual-write for evidence and knowledge ceilings
- **Status:** accepted (2026-12-01)
- **Decision:** Keep **SQLite `StateStore` as the engine source of truth**. Dual-write the campaign graph into
  **Mnestic** on every save. GM evidence packs and NPC “may say” ceilings read from Mnestic Datalog when the
  mirror is live; the Python walk remains the fallback and the parity oracle. Full store cutover stays deferred
  until parity stays green and mobile/O-012 checks land.
- **Rationale:** Concept already named Mnestic for graph recall and knowledge/visibility. Dual-write proves
  retrieval without moving rolls, HP, or inventory off SQLite.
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

### D-014b — Multi-seat phones via QR join (LAN + WWW)
- **Status:** accepted (2026-12-02)
- **Decision:** Scenario ``party`` defines claimable seats. The host shows one **QR / join URL**
  (`/join?k=<table-token>`). Each phone claims an **open** seat; claim cookies
  (`dm_token` + `dm_seat` + `dm_claim`) bind that browser. Taken seats cannot be stolen; only the
  GM frees a seat. Player state is scoped to the seated PC (private hand / sheet / journal);
  scene narration stays shared. ``engine.view(who)`` hides other PCs' inventories. Solo tables
  auto-claim the single party seat. WWW invites use ``--public-url`` (Secure cookies on HTTPS);
  without it, LAN IPs are printed as before.
- **Addresses:** multi-phone gap deferred in D-014; seat auth portion of O-014.
- **Still deferred:** turn locks, streamed narration, OAuth/accounts, automatic tunnels.
- **Links:** D-014, O-014

### D-015 — The enemy answers, and the phone can spend dice to meet it
- **Status:** accepted (built, previously unlogged)
- **Decision:** A card ability that damages a living enemy stages **one** counterattack as a pending blow. The enemy's d20 is rolled and shown immediately; damage is rolled only when the player resolves it. Until then the player may spend leftover pool on Block, Dodge, or cover, each raising AC against that one blow. A killing blow provokes nothing.
- **Links:** D-013, D-014

### D-016 — Faces are the stats; the d20 is the moment
- **Status:** accepted
- **Decision:** Die-face attributes are **Brawn, Finesse, Vision, Resolve**. **Sanity is mind-health** beside HP (body), not a face. Level 1 is **10 points** across the two dice; those face totals **are** the four stats. Proficiency is **derived**, `min(3, points // 2)`, and stored so it can be overridden after load. Spending less than an ability's cost is rejected. Points spent **above** the check's requirement add +1 to the d20 per point, **capped at +3**, and are still spent. Resistance **shifts the DC** (hit and partial thresholds). It does not reduce damage. A natural 20, or a modified total ≥ 20, is a **crit**: the listed damage plus the **force** (points of the check attribute actually committed). The phone starts at character creation; the Dock's knife, crowbar, and lantern are on the scene, not in hand. The phone animates the server's dice, including the d20 — the client does not choose the number.
- **Links:** O-017, O-019, D-013, D-014, D-015

### D-017 — The session guarantees the round; the model only proposes the spend
- **Status:** accepted (built; regression-pinned)
- **Decision:** In the dicebound loop, a look and a card play spend the round's pool, and the pool
  only exists after a `roll_round`. A local 27B model — even one told in the state block
  "(empty — roll_round first)" — will emit the look or play without the roll, and the engine
  correctly refuses it ("cannot afford … missing Vision"), which stalls the game. The fix is
  **deterministic, not prompt-based**: `Session.turn` guarantees the preamble — if a proposed
  action spends the pool and the actor has not rolled this round, the session rolls the round
  first. The roll is an ordinary engine event (recorded, shown on the phone, narratable by the
  GM). The session **never re-rolls a live pool**: "cannot afford" is a game state (the dice said
  no this round), not a bookkeeping failure, so a refusal is surfaced, narrated, and left as-is.
  A pending attack also bars a fresh roll (the player defends with what is left of the pool).
- **Why the session and not the engine or the prompt:** the engine stays pure (it refuses
  unaffordable spends, as the tests pin); the prompt alone is not a guarantee (the playtest
  proved the model ignores it); and the session already holds the same power — it injects a
  missing `look` when the player's words ask for one. This is the same "thin harness around a
  non-deterministic model" boundary the AI-only-proposes rule rests on.
- **Pinned by:** `prototype/tests/test_session.py` (`TestDiceboundRoundPreamble`: look and card
  play roll the round first; a live pool is never re-rolled; a pending attack bars the roll).
- **Links:** D-013, D-015, D-016; `dmcore/session.py`, `dmcore/gm.py` (prompt now states the
  roll-first rule as well — belt for the suspenders)

### D-018 — The place has a light, and standing in it is already seeing
- **Status:** accepted (2026-11-30; built)
- **Decision:** Each location has an environment status. **Darkness** shifts Vision checks by +2 and drains 2 Sanity per round. **Fog** is +1 and −1 per round. **Dim** is 0 and 0. **Lit** shifts Vision by 0 and, once on entry, heals 1 Sanity. A carried lightsource downgrades a bad status by its tier (candle 1, lantern 2): effective severity is `max(0, base − tier)`, floored at dim. Light cannot turn a dark place into a lit one. The drain fires once per round. One roll is one round; in combat the round advances after an attack or a bare-fist strike. Environment modifiers bend Vision gates.
- **Seeing:** stepping into a place reveals its open features, open objects, and NPCs for free. That replaces a gated look as the only way to see. A feature marked hidden still needs a look ("look harder"). A failed look finds nothing new and does not blank what is already in sight. A partial look finds the first hidden feature; a success finds all of them. Tucked items still need an examine.
- **Links:** D-013, D-016; `dmcore/environment.py`, `prototype/tests/test_dicebound.py` (`TestEnvironment`)

### D-019 — Two hands in combat; the room can be grabbed now
- **Status:** accepted (2026-11-30; built)
- **Decision:** Dicebound combat has two active hands. Only an item in an active hand can be played. The rest of the pack is out of reach until combat ends. Equipping into a hand, or swapping a hand item, holds the item at once and makes it active next round. A bare fist spends 1 Brawn or 1 Finesse, deals a flat 1 damage, adds no bonus, and cannot crit. Objects marked improvised can be grabbed and used in the same round — a quick action that spends an attribute (Finesse to throw a bottle, Brawn to lift a chair). They are not inventory, they do not need a free hand, and they break after their uses run out. Improvised plays and card plays do not themselves open a new round. `roll_round`, an attack, and a bare-fist strike do. This hand model applies only when `campaign.ruleset == "dicebound"`. Call of Cthulhu keeps using pack items freely.
- **Links:** D-013, D-015, D-018; `prototype/tests/test_dicebound.py` (`TestHands`, `TestImprovised`)

### D-020 — Level 1 splits 25 points between HP and Sanity
- **Status:** accepted (2026-11-30; built)
- **Decision:** A level-1 dicebound character splits **25** points between HP and Sanity at session start. Each level grants **5** more to split the same way. Sanity heals stop at `max_sanity`. The example investigator on the Minster scenario is 15 HP and 10 Sanity, and the phone still asks for the split before play. An illegal split changes nothing.
- **Links:** D-016, D-018; `prototype/tests/test_dicebound.py` (`TestVitals`)

### D-021 — A ruleset is a book, and saving one does not make an engine
- **Status:** superseded (2026-12-02) by D-022 for engine coverage; the book editor shape stands
- **Decision:** The rules editor shows a ruleset as a book of eight chapters: Sheet, Resolution, Reading, Price, Turn, Other clocks, Growth, Scene. A chapter a game does not use is absent. A page holds entries of eight kinds: rule, resolution (with a shape, such as roll over or spend then roll), stats, track, clock, card (with plays, each a cost and an effect, and a cure when it is an ailment), table (rows with a band, a result, and, for ailments, where it lands and its cure), and a bound entry whose numbers the engine reads. A ruleset can hold several resolutions. New starts from a name and one of seventeen families (the fourteen studied, Dicebound, plain d20, blank); the family fills the book. For a built-in ruleset, an entry the engine runs is fixed and stored by reference; everything else is the author's text. `engine` is true for ids in `PROFILES`. Dicebound's Physical and Sanity omen tables are in its book as written tables. The engine does not roll them.
- **Open:** the Physical omen bands overlap at 16 as first described ("16–20 no effect", "1–16 effects"). The book has 16–20 as no effect and leaves the other bands blank.
- **Links:** D-013, D-019, D-022; `dmcore/book.py`, `dmcore/systems.py`, `dmcore/web/rules.html`, `prototype/tests/test_book.py`

### D-022 — Every studied family is a full engine with its own RHSP
- **Status:** accepted (2026-12-02; built)
- **Decision:** The fourteen studied families plus Dicebound and Ember-Lite are runnable engines in `dmcore/engines` and entries in `systems.PROFILES`. A scenario may name any of them (`SUPPORTED_RULESETS` follows `PROFILES`). Each profile publishes a customized desk RHSP (`rail`: Play / You / Pack / Journal / Hands labels and Hands visibility) and a sheet model for the You panel. Resolution stays pure functions; `Engine.system_check` dispatches by family. Procedures follow the published dice math of each design (percentile levels, FitD position/effect, ORE width×height, Fate shifts, GURPS 3d6, etc.). Saving a *custom* overlay still does not invent a new engine — only ids in `PROFILES` run. Blank remains a book-only starting point. Rights for commercial packaging of named systems stay under O-006; this decision is about mechanical completeness inside the prototype.
- **Links:** D-006, D-021, O-006; `dmcore/engines/`, `dmcore/systems.py`, `dmcore/engine.py`, `prototype/tests/test_engines.py`

### D-023 — Narration voice lives on the ruleset; a scenario may overwrite it
- **Status:** accepted (2026-12-02; built)
- **Decision:** Each ruleset profile has an editable **voice** string (Rules editor rail). A scenario may set its own **voice**; when filled it **overwrites** the ruleset default for GM system prompts and consequence narration. Resolution order is scenario → ruleset → thin genre-agnostic default. Hardcoded gothic tone is not allowed to leak across rulesets; Dicebound ships a Victorian gothic default, Contextbound a cyberpunk/systems default. Editors show both the ruleset default and the scenario overwrite.
- **Why:** Lattice play was narrated as fog/plague gothic because prompts assumed Nightmare/Dicebound register. Voice is author content, not engine math.
- **Links:** D-013, D-021, D-022; `dmcore/gm.py` (`resolve_voice`), `dmcore/systems.py`, `dmcore/web/rules.html`, `dmcore/web/editor.html`

### D-024 — Quorum is an AI-native protocol family; Contextbound stays a Fate skin
- **Status:** accepted (2026-12-02; built)
- **Decision:** **Quorum** is a new runnable family (`engines/quorum.py`): typed moves
  (propose / challenge / cite / revise / retrieve / seal / pass), a machine-checkable
  Ledger, a shared Frame digest, Attention spend, Drift, and engine-enforced win/lose.
  Dice appear only on Retrieve. Roles (Composer / Critic / Scout) cheapen moves — they
  are not Fate aspects. Showcase scenario is **Signal Accord**. **Contextbound** and
  Lattice Handshake remain the Fate reskin; they are not deleted.
- **Why:** AIs prefer checkable protocol and consensus hashes over soft 4dF theater.
- **Links:** D-022, D-023; `dmcore/engines/quorum.py`, `scenarios/signal_accord.yaml`

### D-025 — Composable kernels + graph memory expansion + AI authoring patches
- **Status:** accepted (design), build phased (2026-12-02)
- **Decision:** Platform direction is (1) **composable rules kernels** so overlays can
  become runnable without Lua (roll / pool / spend / protocol / card-icon struggle;
  Quorum as first protocol config migration), (2) **graph memory expansion** beyond
  world evidence (play events, Quorum protocol nodes, speech utterances) with SQLite
  still engine SoT, and (3) **AI authoring** as propose → validate → commit schema
  patches into scenario/rules/kernel docs — not a second write path for the live GM.
  Native `engines/*` modules remain until kernel parity. Build follows P0–P3 in the
  design docs and [roadmap-platform.md](./roadmap-platform.md); P0 immediate slice is
  graph-mirror Quorum events + speech hooks and Signal Accord desk smoke.
- **Why:** D-021/D-022 leave custom overlays non-runnable; authors want CoC LCG–like
  systems in the Rules editor; Quorum (D-024) showed protocol-as-engine; dual-write
  (D-002b) needs events/speech for the AI GM; authoring assist must stay inside
  published verbs.
- **Open:** O-020 (interpreter vs native modules), O-022 (patch API),
  O-023 (card/LCG vocabulary).
- **Resolved:** O-021 (2026-12-03) — graph speech/event ontology frozen in
  `prototype/dmcore/ontology.py`; see design-graph-memory §2 Frozen.
- **Links:** [design-rules-kernels.md](./design-rules-kernels.md),
  [design-graph-memory.md](./design-graph-memory.md),
  [design-ai-authoring.md](./design-ai-authoring.md),
  [roadmap-platform.md](./roadmap-platform.md); O-020–O-023; D-002b, D-021, D-022, D-024

---

## Open / unresolved (tracked in `open-questions.md`)

Nothing here is decided. The list lives in `docs/open-questions.md`; the items most blocking the first test are
O-007 (capacity/owners), O-008 (devices), O-009 (consent & measurement), and O-010 (on-device feasibility).
