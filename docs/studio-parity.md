# Studio parity checklist

The browser is the reference for controls, visibility, outcome order and recovery at the table. `/app`, `/rules` and `/edit` open Studio itself, built for the browser, so authoring is one program in both places. Only the host may open them, and saves go to the host's own files. A host without the browser build says so instead of showing a page. Paint follows `design/DESIGN.md`: the marketing light press and Studio’s ink, bone, and oxblood. Python owns persistence and legacy execution. Rust owns migrated gameplay. A native control earns parity when it works through the shared contract; a headless snapshot alone verifies presentation.

| Browser reference | Shared contract | Studio acceptance workflows |
|---|---|---|
| Studio at `/app` | Library, launch, reset; campaign identity | Discover valid and invalid starters; continue after process exit; start new on confirmation; switch and preserve the old table on failure. |
| `join.html`, `gm.html` | Invite, role, seats and scoped state | Desktop guest joins, claims, disconnects, reclaims; host copies a reachable invite, shows QR and releases a seat. Repeat with browser phone guests. |
| `index.html`, `design_mode.js` | Board layout, turns, panel actions and scenario revision | Narrative and log, glance, look, movement, discoveries, journal privacy, waits and errors, result Theater → Continue → incoming reaction, terminal/reset, creation gate, live editor save/discard. |
| `gm.html` | Host state and table controls | Manual/AI mode, composer, campaign/provider readout, dice and gate detail, pending attacks, roster, combatants and reset. |
| Studio's board at `/edit` | Scenario dry-run/save and media references | Add/remove/reorder/rename entities, edit references/exits/doors/pools, rules/voice/reactions, typed default sheets, portrait assignment; preserve unrelated fields and external journals. |
| Studio's rules at `/rules` | Profile normalization, CRUD, layout and locked entries | Typed entries, ordering, add/remove, locked controls, save/discard/reset/delete; both desks render the saved labels, gates, wait lines and zones. |
| `index.html` audio and mic | Scene beds, action cues and transcription | Mute, crossfade, repeated cue events, gate-band cues, library attachment, in-scene audition, permission/file fallback and editable transcript. Preserve Studio FLAC and channel layout. |

## Family fixtures

**Primary parity gate: Dicebound.** Commercial proving ground per **D-028** — stabilize this loop before rules-family breadth. Use the same scripted campaign and authored revision in both clients. Run binding → roll pool → glance/examine → equip and use an ability with explicit target/spend → react/resolve → upgrade → journal → save and resume. Compare emitted actions, state changes, dice/gate readouts and recovery. Run the other families as focused checks for mechanics Dicebound does not exercise. Human gates: roadmap **U5** (author cold) and **U6** (player cold).

The live Dicebound gate covers edit/check/save → bind → glance → take/stow/equip → review a journal entry → examine for a face-point → roll → spend on a targeted strike → block/resolve the counterattack → upgrade a face → switch → resume. It asserts the same revision, campaign, equipment, reviewed status, upgraded dice, round, and transcript after restart. Native interaction tests cover ready/stow availability, targeted fist/improvised actions, ability target and pour selection, face-point gating, and result/counterattack sequencing. The native result readout shows the engine's proficiency, extra spend, omen penalty, and effective target. A browser walkthrough and visual comparison are still open.

The authoring regressions use an isolated copy of the Dicebound scenario and verify that the standalone Board preserves unedited rules data and the external journal. Browser and native writers share a revision-checked save. `cd studio && cargo test dicebound_transport_switch_and_resume -- --ignored` exercises the native connection against a scripted Python host and a temporary database: bind, roll, switch away and back on the same host, then restart and resume. Gameplay requests stage changes and commit campaign state and transcript together. During an action, `/api/state` and `/api/seats` serve the last committed view; `/api/turn-status` reports pending work.

Studio Human GM mode starts a private host without an AI GM. The GM composer can narrate or use `@` commands; player composer text stays in the transcript. Native interaction tests cover terminal-state recovery, repeated Dicebound theater, Quorum Frame/Ledger/Pulse, BRP/Fate controls, Gumshoe/Fourth Hands, and representative suggestion-only families. The GM party panel shows provider/campaign readout plus a QR invite. These are automated contract and control checks; visual comparison and real-device sessions remain separate release checks.

### Board / desk polish (Studio)

Landed against the WritersBlok-style board ports and chrome work:

- **Quorum U3 desk cues:** Studio player rail reads `quorum.desk` for Frame/Ledger labels and shows a Mid-pulse strip (`frame_summary` / `ledger_summary`) that jumps to Play / Pack — contract parity with web `#protocol-cue`.
- **Place stamp path:** Locations sidebar “Add a place” opens the same center stamp draft as the board Place button (name-before-commit), instead of instantly inserting “New place”.
- **Locked-exits filter:** Toggling the filter cancels an in-flight port connect, clears auto-fit so remapped wires re-layout, and status-notes when no locked exits exist.
- **Ruleset Kit:** Rules → Kit rail; scenario inspector “From kit” / “Add to kit” (D-026).
- **Asset attach:** Cover/portrait/audio pickers copy library files into the open scenario. Scenario `art` persists in YAML. Locations/Docs shelves are browse-only (no attach field yet).

Still open:

- True palette / library drag onto the board (click-stamp and context “New place here” cover placement; drag-from-shelf does not).
- Section-wide connect ports beyond Locations.
- Fuller asset-library drag onto cards.
- Browser visual comparison of board chrome and Quorum Mid-pulse cue styling.

Studio starts role-scoped tables bound for LAN (`0.0.0.0`). Library accepts loopback or private-LAN guest invites, the native player face can claim or release a seat, and the GM desk shows a phone-scannable QR plus selectable join URL and can release occupied seats on party tables. Join URLs prefer a LAN IP when one is available. The live gate switches to Signal Accord and verifies native guest credential checks, claim/reclaim/release, and continued host access after the guest disconnects. Real-phone join on Wi‑Fi remains a device sign-off.

The browser reference bound the example dice through its UI and replayed the seeded combat/upgrade path through same-origin HTTP requests: one earned face-point, a counter that would hit, zero damage after Block, and one Brawn pip added. This checks outcome parity, not a full click-by-click browser walkthrough.

Studio can record from the default microphone or import a recording into the active table's editable composer using the shared host transcription service. Native capture is capped at 60 seconds, and stays in memory. While the person speaks, the desk sends the phrase so far to the table's host about twice a second and shows the words in the composer. Stop decodes the whole recording once more and puts those words in their place. Esc takes the shown words out again. The host keeps no sound. Import and transcription run off the UI thread, retain existing draft text, and never send a turn automatically. Theater plays outcome-band cues (`band_sfx`) before falling back to transcript SFX, matching the browser. Account settings report Parakeet/ffmpeg readiness for transcription. The weights download on first dictation. Roots resolve from `DM_ENGINE_DIR` / `DM_DATA`, a packaged Resources folder, or the source tree; writable settings and campaign data prefer Application Support for packaged binaries. The build embeds its macOS microphone usage description; a real microphone permission prompt and a Parakeet dictation on device remain a release check. Keys may be supplied in memory or through `DM_OPENAI_KEY`.

Rules Screens exposes editable engine values and waiting lines with type validation. Save writes the shared profile; restoring a built-in removes its saved override after confirmation and rejects stale revisions. The desk can mute scene audio without changing the mix, consuming cues silently while muted and allowing successive uses of the same cue.

- **Ember:** attribute chips, attack target/prompt, Search, AC/to-hit/damage panel, known exits and d20 Theater. The play-rail regression now asserts the real browser chips and keeps reactions/glance gated.
- **Dicebound:** creation, pool, ready/replace/stow, target and spend, bare fist, improvised moves, reaction/resolve, face upgrades and journal.
- **Quorum:** suggested Propose/Cite, direct Challenge/Retrieve/Seal/Pass, Role/Ledger/Pulse/Frame and terminal/deadline gating; Signal Accord host plus three phones.
- **BRP and Fate/Contextbound:** regular percentile checks, Luck, Sanity suggestion and percentile Theater; tagged Fate checks, Invoke, Compel suggestion, stress, consequences, and 4dF results.
- **d20, Fifth, OSR, Fourth:** BAB/saves/skills; class/species/Perception; exploration/thief controls; defenses, powers and healing surges.
- **FitD, Gumshoe, ORE:** harm, Resist/Push; spend/test pools; wound zones and set/strike suggestions.
- **Tiny, ICRPG, GURPS, Storyteller, Amber:** Focus/Evade; room target and effort; maneuvers and active defenses; fuel and pools; contested footing and ranks. Keep browser suggestions as composer actions and use actual server actions where the panel provides them.

## Reproduce the baseline

- Studio (local source): `cd studio && cargo test`. Run `cargo test the_play_rail_follows_the_rules_and_the_scene` for the Ember fixture. Native unit tests use fake table state; add separate checks with an isolated Python process and temporary campaign and authoring data.
- Python: `cd engine && PYTHONDONTWRITEBYTECODE=1 python3 -m pytest -q -p no:cacheprovider`. Also run against an isolated export of the tracked tree to distinguish changes in authored content from baseline failures.
- Capture both desks at desktop and phone breakpoints with scripted fixtures, including keyboard focus, reduced motion and zoom. Measure guest join/rejoin and voice on real devices separately.

**Baseline (2026-12-04, D-028 Phase 1):** Python `778 passed` (`PYTHONDONTWRITEBYTECODE=1 python3 -m pytest -q -p no:cacheprovider`). Studio `117 passed`, `0 failed`, `1 ignored` (`cd studio && cargo test`). Author checklist: [dicebound-author-checklist.md](./dicebound-author-checklist.md). Cold briefs: [dicebound-cold-briefs.md](./dicebound-cold-briefs.md). Keep fixture-vs-defect triage when failures return; preserve authored scenario YAML.

Dicebound proving-ground alignment: rules book is **4×d4 / face_cap 1 / Insight** (Resolve aliases Insight); Quilp unlocks one die beyond the book. Combat tests stage foes in the actor's place. Percentile FakeRoller allows a units digit of `0`. NPC bubble grounding no longer treats `You'd` as an invented proper noun.
