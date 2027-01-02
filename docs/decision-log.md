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
- **Decision:** The engine's world graph is a **SQLite** store (entities + edges + logs + a visibility field).
  **Mnestic** (the CozoDB fork) is **deferred to a spike *after* a real campaign workload exists.**
- **Rationale:** A graph engine (Rust crate, unproven mobile bindings, MPL-2.0) is high surface area for a
  6–8 week discovery sprint. The concept itself says to "evaluate against a simple SQLite implementation";
  sequencing that evaluation *after* the workload is the cheaper way to evaluate.
- **Superseded by:** D-002b (dual-write spike). Slipway play gave a real campaign workload; knowledge-boundary
  freestyle showed prompt-only ceilings are insufficient.
- **Links:** O-012

### D-002b — Mnestic dual-write for evidence and knowledge ceilings
- **Status:** accepted (2026-12-01; speech contract clarified 2026-12-04)
- **Decision:** Keep **SQLite `StateStore` as the engine source of truth**. Dual-write the campaign graph into
  **Mnestic** on every save. GM evidence packs and NPC “may say” ceilings read from Mnestic Datalog when the
  mirror is live; the Python walk remains the fallback and the parity oracle. Full store cutover stays deferred
  until parity stays green and mobile/O-012 checks land.
  **NPC speech (2026-12-04):** Authored `lines` are **reference beats** that inform tone — not forced monologues.
  Anti-hallucination is **graph-based** (`npc_may_say` / `ground_npc_speech`): after generation, NPC dialogue is
  stripped of other people's secrets and invented proper nouns outside the ceiling + scene pack. Ordinary ask/talk
  is performed by the GM under that ceiling; knife/plea/stay stay engine-authored when mechanical.
- **Rationale:** Concept already named Mnestic for graph recall and knowledge/visibility. Dual-write proves
  retrieval without moving rolls, HP, or inventory off SQLite.
- **Links:** O-012; `graph.ground_npc_speech`, `graph.npc_ceiling_lines`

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

### D-006 — Original minimal ruleset for the engine
- **Status:** accepted (for the engine only)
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
- **No impact on the engine build:** the engine's typed input already stands in for the button; the button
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
- **No impact on the engine build:** the engine already keeps everything local and authoritative; A2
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
- **Update (2026-12-04):** Marketplace remains deferred **and** additionally blocked by **content longevity**
  (D-027 / O-024). Remote play remains deferred and is not required for a first commercial Studio release.
- **Links:** O-005, O-006, O-014, O-024, D-027

---

## Project / tooling

### D-012 — Version this project with Git, not the Forjego platform
- **Status:** accepted
- **Decision:** The DungeonMaster project is version-controlled with **Git** (a local repo with an initial
  commit), **not** the **Forjego** tool/platform. (The precise meaning of "Forjego" is a platform/tool the
  owner is steering this project away from; record the canonical remote/repo when one is chosen.)
- **Rationale:** Owner decision, 2026-11-29 — "This is going on Git, not Forjego." A local `git init` + first
  commit preserves the docs and the verified engine; the `.gitignore` already excludes `.env` and runtime
  SQLite stores, so no secrets or generated state are committed.
- **Open:** the *destination* (which remote/repo, and whether to push) is not yet decided — only that the
  tool is Git.
- **Links:** D-010/D-011 (the docs being versioned)

---

## Dicebound / playable slice

### D-013 — Dicebound: Nightmare content on an attribute-dice economy
- **Status:** accepted (implementation: `engine/dmcore/dice.py`, `gate.py`, `engine.py`;
  content: `engine/scenarios/nightmare_dicebound.yaml`)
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
- **Links:** O-017, O-018, O-019; `engine/tests/test_dicebound.py` (`TestGate`,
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

### D-015 — Enemies open at the start of a Dicebound round
- **Status:** accepted (revised)
- **Decision:** **Dicebound only.** While a scene threat is live, each successful `roll_round` opens enemy attacks before the player spends the new pool. Every living foe sharing the PC's place that is not status-blocked stages a pending blow (first as `pending_attack`, the rest in `pending_attack_queue`; resolve promotes the next). The enemy's d20 is rolled and shown immediately; damage is rolled only when the player resolves it. Until then the player may spend leftover pool on Block, Dodge, or cover, each raising AC against that one blow. A connecting PC hit no longer stages a counter — it only wakes the threat. Player initiative on engage: the first enemy open is the next `roll_round` after the fight starts. Status gates: **Knocked Down** lasts N rounds and blocks attack while active; **Confused** rolls 1d6 each open and clears (then attacks) on a roll ≥ `max(2, 7 − Mind)` (default Mind 3 → 4+). Other rulesets keep their own combat paths.
- **Links:** D-013, D-014

### D-016 — Faces are the stats; the d20 is the moment
- **Status:** accepted (revised 2026-12-04 for Dock proving ground)
- **Decision:** Die-face attributes are **Brawn, Finesse, Vision, Insight** (older books used **Resolve** for the Insight slot; the engine aliases Resolve → Insight). **Sanity is mind-health** beside HP (body), not a face. Level 1 is **10 points** across **four d4s** (`die_count` 4, `die_sides` 4, `face_cap` 1); those face totals **are** the four stats. Proficiency is **derived**, `min(3, points // 2)`, and stored so it can be overridden after load. Spending less than an ability's cost is rejected. Points spent **above** the check's requirement add +1 to the d20 per point, **capped at +3**, and are still spent. Resistance **shifts the DC** (hit and partial thresholds). It does not reduce damage. A natural 20, or a modified total ≥ 20, is a **crit**: the listed damage plus the **force** (points of the check attribute actually committed). The phone starts at character creation; the Dock's knife, crowbar, and lantern are on the scene, not in hand. The phone animates the server's dice, including the d20 — the client does not choose the number. Quilp's bargain unlocks one die beyond the book count.
- **Links:** O-017, O-019, D-013, D-014, D-015, D-028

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
- **Pinned by:** `engine/tests/test_session.py` (`TestDiceboundRoundPreamble`: look and card
  play roll the round first; a live pool is never re-rolled; a pending attack bars the roll).
- **Links:** D-013, D-015, D-016; `dmcore/session.py`, `dmcore/gm.py` (prompt now states the
  roll-first rule as well — belt for the suspenders)

### D-018 — The place has a light, and standing in it is already seeing
- **Status:** accepted (2026-11-30; built)
- **Decision:** Each location has an environment status. **Darkness** shifts Vision checks by +2 and drains 2 Sanity per round. **Fog** is +1 and −1 per round. **Dim** is 0 and 0. **Lit** shifts Vision by 0 and, once on entry, heals 1 Sanity. A carried lightsource downgrades a bad status by its tier (candle 1, lantern 2): effective severity is `max(0, base − tier)`, floored at dim. Light cannot turn a dark place into a lit one. Players read this as an additive **Light** value (2026-12-10): darkness −2, fog −1, dim 0, lit +1, plus active sources (fog + lantern = Light 1, which plays as dim). The drain fires once per round.
- **Light sums (2026-12-10):**
  - **Weather layers.** Weather climates (`weather: true` on the world climate row; fog by default) stack on the place's base instead of replacing it: darkness −2 + fog −1 = −3. Weather smothers daylight: under any layer, a lit or dim base counts as 0, so fog over the lit Slipway is −1 (with the lantern, Light 1, dim — unchanged from before). A light-level climate (lit/dim/darkness) replaces the base and clears weather; fog over a place authored as fog counts once.
  - **Below −2: a Pitch black rung.** The faithful extension of the ladder is linear: Light −3 plays as **pitch**, which shifts Vision by +3 and drains 3 Sanity per round. Lower totals clamp to pitch. Rejected: clamping −3 to darkness, because then a fog bank in a dark crypt would do nothing.
  - **Sources.** Every lit source in the player's hands adds its value (lantern +2 + candle +1 = +3). Of the lit sources burning in the room, only the strongest counts; the rules don't say room light stacks. Held light and the strongest room light add together. Pack sources add nothing.
  - **The cap stays.** Carried or room light lifts a place no higher than dim. Lit is a property of the room. It doesn't conflict with the new sums: darkness + fog + lantern + candle = 0 is still dim.
  - **Lit / unlit.** A light source can be put out (`extinguish`) and lit again (`relight`). Unlit sources add 0. Authors set the starting state per item (`lit: false`; Studio "Starts lit").
  - **Relighting needs a means.** Either the player carries an item with `kindles: true` (matches, tinder; Studio "Lights a flame"), or another lit flame is burning in hand or in the room. A carried kindling item is checked first. Without a means, the engine refuses with "You have nothing to light it with." and the desk's Light button is disabled with that reason. Lighting from matches spends nothing: kit items have no uses mechanic (only improvised objects count uses), so we didn't invent one. The Dicebound kit's and Nightmare's **Inn Matchbook** now `kindles`.
  - **Signed off (2026-12-10):** the Pitch black rung (−3 or lower), fog smothering daylight, and "strongest room light + every in-hand light" were confirmed by the user. One roll is one round; in combat the round advances after an attack or a bare-fist strike. Environment modifiers bend Vision gates.
- **Seeing:** stepping into a place reveals its open features, open objects, and NPCs for free. That replaces a gated look as the only way to see. A feature marked hidden still needs a look ("look harder"). A failed look finds nothing new and does not blank what is already in sight. A partial look finds the first hidden feature; a success finds all of them. Tucked items still need an examine.
- **Links:** D-013, D-016; `dmcore/environment.py`, `engine/tests/test_dicebound.py` (`TestEnvironment`)

### D-019 — Two hands in combat; the room can be grabbed now
- **Status:** accepted (2026-11-30; built)
- **Decision:** Dicebound combat has two active hands. Only an item in an active hand can be played. The rest of the pack is out of reach until combat ends. Equipping into a hand, or swapping a hand item, holds the item at once and makes it active next round. A bare fist spends 1 Brawn or 1 Finesse, deals a flat 1 damage, adds no bonus, and cannot crit. Objects marked improvised can be grabbed and used in the same round — a quick action that spends an attribute (Finesse to throw a bottle, Brawn to lift a chair). They are not inventory, they do not need a free hand, and they break after their uses run out. Improvised plays and card plays do not themselves open a new round. `roll_round`, an attack, and a bare-fist strike do. This hand model applies only when `campaign.ruleset == "dicebound"`. Call of Cthulhu keeps using pack items freely.
- **Links:** D-013, D-015, D-018; `engine/tests/test_dicebound.py` (`TestHands`, `TestImprovised`)

### D-020 — Level 1 splits 25 points between HP and Sanity
- **Status:** accepted (2026-11-30; built)
- **Decision:** A level-1 dicebound character splits **25** points between HP and Sanity at session start. Each level grants **5** more to split the same way. Sanity heals stop at `max_sanity`. The example investigator on the Minster scenario is 15 HP and 10 Sanity, and the phone still asks for the split before play. An illegal split changes nothing.
- **Links:** D-016, D-018; `engine/tests/test_dicebound.py` (`TestVitals`)

### D-021 — A ruleset is a book, and saving one does not make an engine
- **Status:** superseded (2026-12-02) by D-022 for engine coverage; the book editor shape stands
- **Decision:** The rules editor shows a ruleset as a book of eight chapters: Sheet, Resolution, Reading, Price, Turn, Other clocks, Growth, Scene. A chapter a game does not use is absent. A page holds entries of eight kinds: rule, resolution (with a shape, such as roll over or spend then roll), stats, track, clock, card (with plays, each a cost and an effect, and a cure when it is an ailment), table (rows with a band, a result, and, for ailments, where it lands and its cure), and a bound entry whose numbers the engine reads. A ruleset can hold several resolutions. New starts from a name and one of seventeen families (the fourteen studied, Dicebound, plain d20, blank); the family fills the book. For a built-in ruleset, an entry the engine runs is fixed and stored by reference; everything else is the author's text. `engine` is true for ids in `PROFILES`. Dicebound's Physical and Sanity omen tables are in its book as written tables. The engine does not roll them.
- **Open:** the Physical omen bands overlap at 16 as first described ("16–20 no effect", "1–16 effects"). The book has 16–20 as no effect and leaves the other bands blank.
- **Links:** D-013, D-019, D-022; `dmcore/book.py`, `dmcore/systems.py`, `dmcore/web/rules.html`, `engine/tests/test_book.py`

### D-022 — Every studied family is a full engine with its own RHSP
- **Status:** accepted (2026-12-02; built)
- **Decision:** The fourteen studied families plus Dicebound and Ember-Lite are runnable engines in `dmcore/engines` and entries in `systems.PROFILES`. A scenario may name any of them (`SUPPORTED_RULESETS` follows `PROFILES`). Each profile publishes a customized desk RHSP (`rail`: Play / You / Pack / Journal / Hands labels and Hands visibility) and a sheet model for the You panel. Resolution stays pure functions; `Engine.system_check` dispatches by family. Procedures follow the published dice math of each design (percentile levels, FitD position/effect, ORE width×height, Fate shifts, GURPS 3d6, etc.). Saving a *custom* overlay still does not invent a new engine — only ids in `PROFILES` run. Blank remains a book-only starting point. Rights for commercial packaging of named systems stay under O-006; this decision is about mechanical completeness inside the prototype.
- **Links:** D-006, D-021, O-006; `dmcore/engines/`, `dmcore/systems.py`, `dmcore/engine.py`, `engine/tests/test_engines.py`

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
  `engine/dmcore/ontology.py`; see design-graph-memory §2 Frozen.
- **Links:** [design-rules-kernels.md](./design-rules-kernels.md),
  [design-graph-memory.md](./design-graph-memory.md),
  [design-ai-authoring.md](./design-ai-authoring.md),
  [roadmap-platform.md](./roadmap-platform.md); O-020–O-023; D-002b, D-021, D-022, D-024

### D-026 — Ruleset Kit holds templates; scenarios hold instances; promote is explicit
- **Status:** accepted (2026-12-03; built)
- **Decision:** Rulesets get a Kit (Items / NPCs / Enemies / Puzzles / Tokens). Scenarios keep instances with optional `template_id`. Stamp from kit; promote only via **Add to kit** (never on save). Book `scene` stays mechanics; Kit is named content. Load: kit defaults under instance fields; enemies prefer kit id for codex stability.
- **Why:** Shared content without stuffing catalogs into book chapters.
- **Links:** D-021, D-023; `dmcore/kit.py`, Studio Rules → Kit

### D-027 — Creator product first; content longevity before marketplace; remote after
- **Status:** accepted (2026-12-04; commercial release sequence)
- **Decision:** Treat **Dungeon Master Studio** as a locally hosted **creator platform**. Commercial sequencing is:
  1. **Creator product** — authoring, rulesets, scenarios, assets, AI GM, and local multiplayer excellent enough that Studio is worth buying *without* a marketplace catalogue.
  2. **Content longevity** — durable schemas, dependency contracts, and compatibility guarantees (engine N loads content authored on N−k); see O-024.
  3. **Creator ecosystem** — publishing, distribution, marketplace payments, discovery.
  4. **Remote multiplayer** — identity, encrypted transport, hosting options (builds on D-014b; still gated by O-014).
  **Marketplace stays blocked** until O-024's compatibility contract exists and is tested. Revision fingerprints / revision-checked saves are *not* that contract — they prevent edit races, not engine/content drift. Remote multiplayer is **not** a prerequisite for a first commercial Studio release if local hosting already delivers a complete experience. Marketplace is a growth accelerator, not the sole reason to pay for Studio.
- **Why:** Selling purchased packs without longevity creates long-term liability; cloud services must not become the product's reason to exist before the local core is valuable.
- **Links:** D-009 (marketplace still deferred), O-005, O-006, O-014, O-024; [roadmap-platform.md](./roadmap-platform.md) § commercial sequence

### D-028 — Dicebound + Nightmare is the commercial proving ground
- **Status:** accepted (2026-12-04)
- **Decision:** Until a **cold author** and a **cold player** session both succeed without facilitator debugging, treat **Dicebound + Nightmare Dock** (`engine/scenarios/nightmare_dicebound.yaml`) as the sole commercial proving ground for D-027 step 1 (creator product). Sequence: stabilize the automated baseline → Studio author Check→Save→Launch→Play→Close→Resume → cold creators then cold players on real devices → fix highest friction and repeat. Park rules-family breadth, new mechanics, and marketplace work. Quorum U1/U3 cold LAN dry-runs remain secondary platform checks, not the commercial gate. **O-024** (content compatibility) starts only after this proving ground exits.
- **Why:** Willingness to pay is learned from one polished original ruleset/scenario working cold, not from another partially verified system.
- **Links:** D-013, D-014, D-027, O-004, O-024; [roadmap-platform.md](./roadmap-platform.md) §5; [studio-parity.md](./studio-parity.md)


### D-029 — Design tools get their own sidebar section; a forked family runs its own engine
- **Status:** accepted (2026-12-12)
- **Decision:** Studio's sidebar gains a **Design** section (Table Designer, Kit, Engine, World). Each tool works on one ruleset: it keeps the one open, or the shelf asks which. The open ruleset's rail no longer lists the tools; it names the ruleset, offers *Open the book* and *Change ruleset*, and (for Kit) the kit kinds. *Rules* in Your Stuff returns to the book. Separately, a custom ruleset made from any studied family with its own engine (pool, Storyteller, BRP, ORE, FitD, GUMSHOE, OSR, Tiny, ICRPG, GURPS, d20, 4e, 5e, Fate, Amber) is an **authored** engine: it runs the family's procedures with the author's own rules, labels, sheet and book. Dicebound and Ember keep their own economies, Quorum stays a declarative host, and blank stays a book.
- **Why:** Authors could pick a family but only dice-pool and Storyteller books ran; everything else was "Book only", so a full ruleset could not be built. The tools were also buried as tabs beside chapters.
- **Links:** D-021, D-022, D-028 (this widens rules-family breadth at the author's explicit request; the proving-ground ruleset is unchanged); `engine/tests/test_authored_families.py`.

### D-030 — Builder controls are bound to catalogs; the World catalog is the vocabulary
- **Status:** accepted (2026-12-12)
- **Decision:** In the Rules, Design and Kit screens an author never types JSON or a name the engine must match. Numbers are number fields, flags are switches, fixed sets are dropdowns, lists are chips with a picker or an add row, dice damage is count / sides / bonus. The vocabulary those dropdowns offer lives in the ruleset's **World** catalog: climates, conditions (`statuses`), tags (`damage_tags`), surfaces, journal unlock moments, trigger kinds, clock types and clock ops. Built-in ids cannot be removed; a trigger kind or op an author adds is offered to authors but does not fire until the engine learns it, and the screen says so. A **Ready to play?** list on every Design rail reads the ruleset (engine, credits, kit references, World vocabulary, premade characters) and opens the tool that fixes each line.
- **Why:** Free text where the engine needs an exact value made editing guesswork and let a typo silently disable an effect.
- **Links:** D-026, D-029; `studio/src/pickers.rs`, `kit_controls.rs`, `world_edit.rs`, `checks.rs`; `engine/dmcore/world.py`.
- **Not done:** the character-sheet schema is still authored outside Studio; engine values are a read-only guide in the book; custom engine ops and trigger kinds have no runtime.

### D-031 — Building a ruleset has an order, and engine values show their effect
- **Status:** accepted (2026-12-13)
- **Decision:** A designer review of every Rules page found the parts good and the process unguided. Every Design rail and the book rail now carry **Build it**: How it rolls (Engine) → The table → Characters → The world → The kit → The book, each a way in, ticked when the ruleset has it, with a one-line hint for the step you are on. A new ruleset opens at Engine, and every family on the new-ruleset panel shows its one-line rule. **Engine values are typed by what they are**: number fields, switches, name lists, tables of numbers keyed by climate, dice as count and faces, damage-bonus bands as rows, and reworded table words. They edit `Book.mechanics` in place (`Studio::set_mechanic`, keeping each value's type and the flags that mirror it). The Engine inspector reads **At the table**: the chance of each result worked out from the values, and a *Roll it* sample. A forked family says it runs its own engine instead of offering starters. In the book, entries the engine runs say **Engine rule · read only** and point at Engine; pure references collapse to a single line, and a chapter says once which entries are engine and which are written. Table settings tabs are labelled buttons; waiting lines are named for what the table is doing; empty Kit libraries say how to start; templates that share a name show their id.
- **Why:** The pieces were usable one by one, but a new designer could not tell what to do first, what was fixed, or what a number did.
- **Links:** D-029, D-030; `studio/src/engine_values.rs`, `odds.rs`, `checks.rs` (`build_steps`, `guide`).
- **Not done:** the character-sheet schema is still authored outside Studio; odds are worked out for single-die families (d20, percentile, pools, keep-highest, roll-under), not for the card, quorum or declarative hosts; there is still no in-Studio playtest of a half-built ruleset.

### D-032 — An enemy can have several attacks, and a die picks which one a blow uses
- **Status:** accepted (2026-12-14)
- **Decision:** An enemy (kit template or encounter row) may list `attacks` and an `attack_choice` rule. Each attack is `{id, name, damage, line?, sanity?}`; the rule is `{die: d6, table: [{range: [1, 5], attack: strike}, {range: [6, 6], attack: heavy-blow}]}`. When a foe stages a blow the engine rolls the choice die through its own roller (seeded, in the roll log, after the d20) and plays the attack whose range holds the face. The staged and resolved blow carry `attack_id`, `attack_name`, `damage` and `attack_choice {die, sides, face, row, range, attack_id, attack_name, damage, roll_id}`. The die is one of d4/d6/d8/d10/d12/d20/d100; ranges must cover every face exactly once and name defined attacks, checked at scenario validation and on every Studio save (`dmcore/attacks.py`, `studio/src/enemy_attacks.rs`, same messages). One authored attack needs no rule and no roll; enemies without `attacks` and the 2d20 boss `attack_table` are unchanged (an enemy may not carry both rules). The Red Townsman is the first user: D1-5 Strike (1d4, his old single attack), D6 Heavy Blow (1d6+1, the knife's quick-slash / hard-stab step). Studio authors it in the Kit enemy inspector and the Board's threat Enemies inspector with a die select, a range table whose rows pick from the enemy's own attacks, and inline coverage errors.
- **Why:** One damage line per enemy could not express a minion that usually jabs and sometimes lands a heavy blow, and the choice has to be a visible, reproducible roll rather than narration.
- **Links:** D-015, D-030; `engine/tests/test_enemy_attacks.py`.
- **Not done:** attacks do not yet carry their own to-hit, tags or statuses; the boss 2d20 table is still its own mechanism.

### D-033 — Non-combat verbs are refused while a foe is on you; Charles's pool is four d4
- **Status:** accepted (2026-12-14)
- **Decision (pool):** Charles rolls four d4 every round, and it was already so: the Dicebound system table says `die_count` 4 / `die_sides` 4 / `face_cap` 1, and Charles's authored sheet in the Bell's Red Requiem holds four dice of four faces each (Brawn, Finesse, Vision, Insight or blank). Size and shape are system rules (Rules → Engine, bound number and chip controls); which faces sit on which die is per character (character designer). No data changed; `tests/test_combat_lock.py::TestCharlesPool` pins it. Face marks need no new mapping: a d4 face is one of the four attributes or blank, as before.
- **Decision (lock):** Every gameplay verb has a phase: `combat`, `noncombat` or `either`. While the actor is *in combat*, a verb tagged `noncombat` is refused with `CombatLockError` ("Not while the Red Townsman is on you."), through the same refusal path as every other rule. Defaults (the Dicebound `verb_phase` table): noncombat = `read`, `study_mark`, `recall_mark`, `talk`, `take`; combat = `strike`, `use_ability`, `improvise`, `react`, `resolve_pending`, `equip`, `unequip`; either = `roll_round`, `glance`, `look`, `examine`. Unlisted verbs are `either`; rulesets without the table (every non-Dicebound family) are untouched. A scenario retags a verb with a top-level `verb_phase: {read: either}` (session names `study`, `recall`, `resolve` are accepted as aliases); validation refuses unknown verbs and phases. *In combat* means a blow is staged against the actor (`pending_attack`), or the scene's `threat` has woken and a living enemy still stands in the place (so the stand-off before his first swing counts, and a dead or departed foe lifts the lock). Existing refusals (`PendingAttackError`, no target) are unchanged. `Engine.phase(actor)` reports `phase`, `in_combat`, `round`, `pending_attack`, `foes`, `verbs {name: {phase, allowed}}`, `allowed`, `blocked` and `reason`.
- **Why:** The engine let the player read a letter or study a mark with a blade in the air; the site had to fake the rule with its own tags.
- **Links:** D-015, D-019, D-032; `engine/tests/test_combat_lock.py`; Studio Rules → Engine → Combat lock.
- **Not done:** verbs outside the table (set-up and GM verbs, movement) keep their own guards; `either` and `combat` behave alike for the lock and differ only for display.

- **In the rebuilt rulebook (2026-12-31):** the lock is authored, not built in. A `needs` row can ask `{is: foe}`, or `{is: foe, not: true}` for a quiet moment. It counts foes still standing, in sight, beside whoever acts. In Studio it is "A foe here". The Bell's Red Requiem asks it of every topic, of the mark in the barrel's wax and of every paper that is read or thought over. `test_nobody_talks_or_studies_with_a_foe_on_them` in `engine/tests/test_gm_hand.py` plays it. Picking things up is not held back, and neither is typed talk with the GM.

### D-034 — The skiffman's knife: ask with Insight; once he refuses, force it with Brawn
- **Status:** accepted (2026-12-14)
- **Decision:** An NPC may author `knife: {ask: {ability, cost}, force: {ability, dc, cost, needs_refusal}}` (a cost is points of the route's own ability, or `{Ability: n}`; the ask DC stays `lines.knife_dc`). The Bell's Red Requiem skiffman: ask = **Insight**, cost Insight 1, DC 12 (as before); force = **Brawn**, cost Brawn 1, DC 12, `needs_refusal: true`. Both checks use the partial width 3 the old routes used. Each try spends its pool points, hit or miss, like asking him to wait; no pool, no try (`UnaffordableError`, and no refusal is recorded). A **miss or near miss on the ask is his refusal** (`scene.knife_refused`). Brawn before that rolls nothing, spends nothing, and returns his `knife_hold` line; after it, Brawn rolls. A forced success is the old take: the knife goes to Charles's pack, he goes overboard (`captain: overboard`), −1 Sanity, the skiff stays. A forced miss leaves him standing and the force may be retried (each try costs Brawn 1). A cast-off skiffman (round-3 `cast_off`) ends both routes (`EngineError`). The old Finesse take is retired for this scenario; an NPC with **no** `knife` block keeps the old pair (free Insight/Resolve ask, Finesse take, no refusal gate). Talk takes route words `ask` / `force` as well as stat names; free text maps ask/convince/please/insight → `ask`, force/brawn/grab/snatch/take → `force`. Lines: `knife_force` replaces `knife_finesse` (still read as a fallback, sound too); `knife_force_fail` is new (falls back to `knife_fail`). Studio: Person → Lines has ability pickers (ruleset attributes), typed DC and costs, and a "force only after he refuses" toggle, round-tripped through `studio_author._person`.
- **Why:** The request was Insight to ask, Brawn to force when he will not give it. Nothing authored a gate between the two, and Brawn was not a route at all (Finesse took it).
- **Values chosen (not specified by the user):** costs of 1 point each (same as the wait and the barrel force), DC 12 for both (every analogous authored check is 12), Sanity −1 and overboard on a forced success (unchanged from the Finesse take), a miss on the ask or force costs nothing beyond the points.
- **Links:** D-013, D-033; `engine/tests/test_knife_routes.py`; Studio inspector tests `skiffman_*` in `studio/src/inspect.rs`. Website: `engine.knife_state()` and the talk event's `knife_route` / `knife_refused` / `knife_force_open` / `knife_spent`.
- **Not done:** a player with no Insight in the pool cannot be refused and so cannot reach the Brawn route (open question: should "cannot ask" count as a refusal?); the browser design editors only list the new line keys, they have no knife-route controls.

### D-035 — The knife can only be asked for after the skiffman has mentioned it
- **Status:** accepted (2026-12-14)
- **Decision:** `knife.revealed_by: <talk topic>` on the NPC names the question whose reply makes him bring the knife up. The Bell's skiffman: `revealed_by: ask` (the existing GM-performed question), and his authored `lines.ask` now ends on the knife ("His hand never leaves the fisher's knife at his belt…"), plus a knowledge entry so the live reply mentions it. Running that topic sets `scene.knife_mentioned` (engine, saved with the scene, so it survives save/load/replay; the talk event carries `knife_mentioned`, and on the first time `knife_revealed: true` and `knife_mention: <line text>`). Only the revealing topic sets it. Before it, `talk(topic="knife")` (either route) raises `KnifeNotMentionedError` ("The Skiffman hasn't mentioned a knife"), costs nothing and records no refusal. `knife_state()` gains `mentioned`, `needs_mention`, `mention_topic`, `closed`, `reason`, `force_reason`, `present`; `phase()["knife"]` reports `{present, mentioned, ask:{allowed,reason}, force:{allowed,reason}}`; `/api/state` `scene.ask_knife` / `force_knife` are false until mentioned and `scene.knife` is the full state. He casting off first closes the route (`closed`, "The Skiffman is gone."). Defeat/victory, the combat lock and the old no-`revealed_by` scenario shape (routes offered from the start) are unchanged. The GM prompt only lets the knife be asked for once mentioned, and tells him to bring it up when answered the question. Scenario validation soft-warns when a knife block has no mention, a non-`ask` topic, or a line that never names the knife. Studio: Person → Lines has a bound "He mentions it when" picker (Offered from the start / You question him) with an inline warning, round-tripped through `studio_author._knife_block`.
- **Why:** The route was available from the first turn, before the player had any reason to know there was a knife.
- **Links:** D-034; `engine/tests/test_knife_routes.py` (`TestKnifeMention`); Studio tests `the_knife_mention_picker_commits_and_warns_when_unreachable`.
- **Not done:** only `ask` can reveal; a per-line keyword check (not the live reply) decides the warning.

### D-036 — The lodgings aim reads "Find out where Jamerson was staying" until the receipt is read
- **Status:** accepted (2026-12-14)
- **Decision (letter):** Jamerson's letter no longer says where he is staying. The heading is "Minster-on-Sea", the missing girl is "the daughter of a family here" (no innkeeper), and the closing paragraph reads "Please find me on the island before this place finishes what it has started. We will get to the bottom of it together." (was "I am at the Harbour Inn, Room 3, upper floor. Please find me before this place finishes what it has started…"). "Co-investigator" stays. Nothing the skiffman says or knows names the inn, and the lodging receipt's ground card (`found`) no longer carries the address; only reading the receipt shows "Room 3, upper floor, Harbour Inn."
- **Decision (aim):** An objective may author `updates: [{requires_fact, description}]`. The aim opens on its own `description`; when the player learns a listed fact the engine replaces the text (`Engine._reword_objectives`, called from `_on_facts_learned`), records an `objective_update` event, returns an `objective_update` result (`name`, `description`, `previous`; the player's transcript reads "Objective: <text>"), and saves it with the campaign's objectives, so it survives save/load and a replay of the same moves. A finished aim keeps the text it ended on. The Bell's Red Requiem: "Find Jamerson's Lodgings" opens as **"Find out where Jamerson was staying."** (was "Track him to the Harbour Inn, Room 3 ") and becomes **"Find Inspector Jamerson at the Harbour Inn, Room 3."** when `lodging-address` is learned. The lodging receipt (clue in the causeway rubbish bin, variants A/B) teaches `lodging-address` as well as `lodging-trail` when it is read; the matchbook and the kiosk note do not (the aim stays vague for them and still completes on `lodging-found`). Scenario validation: an update must have a fact and wording, the fact must exist (error), and a fact nothing teaches warns.
- **Decision (Studio):** the aim inspector has a bound fact picker ("They learn") and a "Then it reads" text, a warning when only one half is filled, and a "Only once they know" fact picker (`requires_fact`) on the Visibility tab. They round-trip through `studio_author._aim` as `updates[0]` / `requires_fact`; further authored updates in the source are kept.
- **Decision (homepage):** the demo takes the objective line from the engine (`minster_run._objective_line`) rather than a hand-written copy, and the build fails if anything within reach of the Slipway teaches the rewording fact. The 7-beat route never leaves the Slipway, so the page shows "Find out where Jamerson was staying." throughout.
- **Why:** the letter and the opening aim told the player the destination before any play had earned it.
- **Links:** D-034, D-035; `engine/tests/test_objective_updates.py`; Studio tests `the_lodgings_aim_*` and `the_aim_reword_*` in `studio/src/inspect.rs`.
- **Not done:** the inn matchbook's ground card and the harbour chart still name the Harbour Inn (separate clues, not Jamerson's lodging); the browser design editor does not edit `updates`.

### D-036 — The lodgings aim reads "Find out where Jamerson was staying" until the receipt is read
- **Status:** accepted (2026-12-14)
- **Decision (letter):** Jamerson's letter no longer says where he is staying. The heading is "Minster-on-Sea", the missing girl is "the daughter of a family here" (no innkeeper), and the closing paragraph reads "Please find me on the island before this place finishes what it has started. We will get to the bottom of it together." (was "I am at the Harbour Inn, Room 3, upper floor. Please find me before this place finishes what it has started…"). "Co-investigator" stays. Nothing the skiffman says or knows names the inn, and the lodging receipt's ground card (`found`) no longer carries the address; only reading the receipt shows "Room 3, upper floor, Harbour Inn."
- **Decision (aim):** An objective may author `updates: [{requires_fact, description}]`. The aim opens on its own `description`; when the player learns a listed fact the engine replaces the text (`Engine._reword_objectives`, called from `_on_facts_learned`), records an `objective_update` event, returns an `objective_update` result (`name`, `description`, `previous`; the player's transcript reads "Objective: <text>"), and saves it with the campaign's objectives, so it survives save/load and a replay of the same moves. A finished aim keeps the text it ended on. The Bell's Red Requiem: "Find Jamerson's Lodgings" opens as **"Find out where Jamerson was staying."** (was "Track him to the Harbour Inn, Room 3 ") and becomes **"Find Inspector Jamerson at the Harbour Inn, Room 3."** when `lodging-address` is learned. The lodging receipt (clue in the causeway rubbish bin, variants A/B) teaches `lodging-address` as well as `lodging-trail` when it is read; the matchbook and the kiosk note do not (the aim stays vague for them and still completes on `lodging-found`). Scenario validation: an update must have a fact and wording, the fact must exist (error), and a fact nothing teaches warns.
- **Decision (Studio):** the aim inspector has a bound fact picker ("They learn") and a "Then it reads" text, a warning when only one half is filled, and a "Only once they know" fact picker (`requires_fact`) on the Visibility tab. They round-trip through `studio_author._aim` as `updates[0]` / `requires_fact`; further authored updates in the source are kept.
- **Decision (homepage):** the demo takes the objective line from the engine (`minster_run._objective_line`) rather than a hand-written copy, and the build fails if anything within reach of the Slipway teaches the rewording fact. The 7-beat route never leaves the Slipway, so the page shows "Find out where Jamerson was staying." throughout.
- **Why:** the letter and the opening aim told the player the destination before any play had earned it.
- **Links:** D-034, D-035; `engine/tests/test_objective_updates.py`; Studio tests `the_lodgings_aim_*` and `the_aim_reword_*` in `studio/src/inspect.rs`.
- **Not done:** the inn matchbook's ground card and the harbour chart still name the Harbour Inn (separate clues, not Jamerson's lodging); the browser design editor does not edit `updates`.

### D-037 — The Red Townsman gets his own journal entry; "The Crimson Procession" moves to the Abbey Gate
- **Status:** accepted (2026-12-14)
- **Finding:** "The Crimson Procession" (`red-procession`, in `minster_journal.yaml`) was authored with `unlock: {on: see_enemy, enemy: red-procession}`, the Red Townsman's own encounter id, so the engine (not the homepage) opened it whenever the Townsman came into view. No Abbey Gate trigger existed for it.
- **Decision:** the Crimson Procession text and title are unchanged and now open when Charles examines `chapel-gate` (the iron gate toward the abbey in the Town Square), next to "Iron Between Square and Faith". A new entry, **`townsman-first` · "The Man in the Fog"**, opens on `see_enemy: red-procession` (the Townsman's first appearance, on the Slipway or in the square): *"A man came out of the fog, his eyes bloodshot, his lips moving through a passage of scripture. He looked straight at me and kept walking, as if I were weather. I have seen drunks, and fevered men, and men who had lost their reason. This was none of those. Something has been done to the people here. Jamerson wrote that he felt watched. I find I am asking whether he is still alive to be found."* It never names the inn or the room.
- **Validation:** scenario validation now checks the journal: ids unique, text present, trigger one of `start enter read talk examine recall learn see_enemy defeat`, and the trigger's location / item / npc / feature / fact exists (error); an enemy no encounter holds warns; `expands` must name an entry.
- **Editor:** the browser design editor's Journal card now lists every engine trigger (it offered `take` and `arrive`, which the engine never runs, and lacked `enter`, `recall`, `see_enemy`, `defeat`) and picks location, item, fact, feature, npc and enemy from menus built from the open document instead of free text. The native Studio has no journal editor yet.
- **Homepage:** the demo's journal tracks `townsman-first` instead of `red-procession` (`minster_run.TRACKED`, `build_minster.JOURNAL_ORDER`, `minster.js` `ORDER`); the text comes from the scenario.
- **Links:** D-036; `engine/tests/test_townsman_journal.py`.
- **Not done:** the Abbey Gate moment is the gate examine in the square; there is no separate "view of the abbey from its gate" location, and the passage still says "the Red Procession" in its second sentence.

### D-038 — One counter action per round; a failed counter means the hit lands
- **Status:** accepted (2026-12-14)
- **User rule (verbatim):** "The player can only choose one counter action per round; if they try to dodge/block/etc and fail, they take the hit automatically."
- **Finding:** `react` let the player try every reaction on a blow (block, then dodge, then cover) as long as the pool paid, and a failed counter "left the original hit or miss", so a failure could still be a miss and a second try was one click away.
- **Decision (limit):** the Dicebound engine value `reactions_per_round` (Rules → Engine → Counter actions, default **1**, 1–9, clamped on load) caps counter tries per round. A *try* is one `react` that got as far as spending its cost; refusals (unknown id, unaffordable, spent) cost nothing, record nothing and are not counted. The count (`pc.data.reactions_used`) is shared across every blow that round, so a second foe's blow in the same round gets no counter once the first was used. It resets on `roll_round` (a fresh pool is a fresh round) and when the fight ends. A ruleset with no value (every non-Dicebound family) is uncapped, as before. The Red Townsman swings once per round (one blow per living foe per `roll_round`), so one counter covers him; only a wave of several foes puts several blows in a round.
- **Decision (failure):** a failed counter is final. The blow is marked `hit_lands` with `would_hit` true (even if the foe's d20 would have missed AC), no retry and no substitute counter against that blow, whatever the round's allowance; `resolve_pending` then lands it with its full damage roll. A held counter applies its authored defence as before, and with a value above 1 may be followed by another counter (on this or a later blow) until the allowance is gone. **The blow resolves automatically** (amended the same day, `failed_counter_resolves`, default on): when the counter's check fails, `react` immediately runs `resolve_pending` and returns its result, so the player takes the hit with no "Take the blow" press. The returned dict is the resolved blow (`resolved`, `auto_resolved`, `hit`, `damage`, `damage_dice`, `next_pending` when a second foe's blow opens) and still carries `last_counter` (`success: false`, `text`, `blow_lands`). `/api/react` answers with no `pc.pending_attack`, `last_attack` = the resolution, `last_theater` = the counter's own die (its fail band is the failed line), and two transcript lines (the failed line, then the blow and its damage). A held counter, and "take what comes" (`resolve_pending`), are unchanged. With the value off (Rules → Engine switch, and any ruleset without it) the old two-step flow stays: `react` stages the blow with `hit_lands`, and `resolve_pending` lands it.
- **Decision (refusal):** `ReactionSpentError` (a `ReactionError`; `kind` `spent` or `failed`) with the ruleset's words: `labels.reaction_spent` "You have already reacted this round." and `labels.reaction_failed` "You failed to {action} — the blow lands." (`{action}` is the reaction's name in lower case). The failed line is also the counter's `text`/`note`, the pending blow's `hit_text`, the transcript line and the theater's fail band.
- **Decision (state):** `Engine.phase(actor)["reaction"]` = `{allowed, reason, code, used, limit, remaining, spent, last, options}`; `code` is `none_incoming`, `spent`, `failed` or null; `options` lists the counters still open against this blow with `affordable`. `/api/state` `pc.phase.reaction` carries it. It is saved with the entity (`reactions_used`, `reaction_last`, and `hit_lands`/`hit_text` on the pending blow), so it survives save/load and replay.
- **Decision (Studio and web):** Rules → Engine has a **Counter actions** section with a bound number (1–9), a switch for the automatic landing and the two lines in the labels table; a catalog ruleset shows it read-only. The table's reaction block and the web client hide every counter button once `phase.reaction.allowed` is false, say the reason (or the engine's failed line) and keep only "Take the blow" (a blow only waits there when the switch is off; with it on a failure leaves nothing to take); "spend more or take it" shows only while a counter is still allowed.
- **Why:** the player gets one considered defensive choice per round, and a failed gamble costs the blow instead of buying another attempt.
- **Links:** D-015, D-033; `engine/tests/test_reaction_limit.py`, `test_dicebound.py` (`test_failed_counter_spends_and_leaves_the_blow`), `test_server.py` (`test_one_counter_per_round_over_http`); Studio tests `the_reaction_limit_is_a_bound_number_not_text`, `a_spent_or_failed_counter_offers_no_second_try`, `test_build_catalog.py`.
- **Not done:** the value is per ruleset, not per scenario or per enemy; a scenario cannot grant an extra counter for one fight; the failed line has no per-reaction override (`fail_line`).

### D-039 — Human authorship is the founding commitment
- **Status:** accepted (2026-12-16)
- **Decision:** Creative work stays with people. Enedi does not write an author's narrative, dialogue, mechanics, or character sheets. Authored mechanics govern outcomes, and AI does not override them. Players may attempt actions beyond a script. What happens emerges from authored systems, those choices, and persistent world state. AI may interpret intent, facilitate play, and respond inside the author's rules, knowledge, constraints, and direction. Creating, running, and playing a game stays available without AI. The line is **Human-authored. System-driven. Player-shaped.**
- **Why:** The platform's identity is the relationship between a human author, the systems they design, and the players who discover what happens. AI is support inside that frame.
- **Links:** `README.md` (founding statement and creative principles), `AGENTS.md`, `design/DESIGN.md`. Where `concept.md` treats a model as the author of narrative, mechanics, or sheets, this decision wins.

### D-040 — One frame for every Studio page
- **Status:** accepted (2027-01-02)
- **Finding:** the sidebar listed twelve authoring pages that all opened the same ruleset shelf beside an empty panel, and opening a ruleset then replaced the whole sidebar and turned the page from dark to paper.
- **Decision:** one fixed bar that never changes, a second menu beside it while a ruleset or a scenario is open, and a paper page everywhere except the play table. A side panel shows only when something is selected. Questions such as New ruleset are dialogs over the page.
- **Why:** you can tell where you are, and the way back is always in the same place.
- **Links:** `design/DESIGN.md` (Studio layouts); `studio/src/shell.rs`; Studio tests `the_bar_stays_the_same_and_a_ruleset_adds_its_own_menu`, `new_ruleset_is_a_question_over_the_shelf`.
- **Not done:** the Play and Shop shelves and the sign-in page are still dark.

### D-041 — Short routes are tested
- **Status:** accepted (2027-01-02)
- **Finding:** trying the scenario you were building took three presses through another page, a linked place took five and moved the rest of the map, a new scenario got whichever ruleset came first, and nothing on the board could be undone.
- **Decision:** the board plays, undoes and redoes from its toolbar. A new place joins the selected one and leaves the others where they are. A new scenario asks for its name and ruleset in a dialog. Each route has a test that counts presses.
- **Why:** a page can look right and still take too many steps, and only a count notices when one is added.
- **Links:** `design/DESIGN.md` (Studio layouts); `studio/src/tests/short_routes.rs`; `studio/src/model/board_history.rs`.

### D-042 — A ruleset is built along a path
- **Status:** accepted (2027-01-02)
- **Finding:** a new ruleset opened on an empty Engine page with storage settings on it. The guide to building one sat on the Review page in cream on paper, where nobody could read it. The menu listed twelve pages in no order, named after how Enedi is built (Engine, Kit, Book), and two of them only listed scenarios. Opening World wrote default climates into the ruleset.
- **Decision:** the menu follows the order a designer works in, under plain names: Actions, Numbers, Characters, Items and cards, World, Table, Rulebook, then Try it and Check. A new ruleset opens on an Overview that lists those parts with one sentence each and marks the next one. Scenarios on the ruleset are listed there with New scenario. Scenario and GM desk leave the menu. An empty Actions page explains an action and offers a roll to start from. World writes a section only when the author changes it.
- **Why:** a designer should always know what to do next and never meet a word that describes the software instead of their game.
- **Links:** `design/DESIGN.md` (Studio layouts); `studio/src/checks.rs` (`build_steps`); `studio/src/rules.rs` (`overview`); the approved path, https://claude.ai/artifact/T7sXuoZSKCg2nozyWRPdNA.

---

## Open / unresolved (tracked in `open-questions.md`)

Nothing here is decided. The list lives in `docs/open-questions.md`; the items most blocking the first test are
O-007 (capacity/owners), O-008 (devices), O-009 (consent & measurement), and O-010 (on-device feasibility).
