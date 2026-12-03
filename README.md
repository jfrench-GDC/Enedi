# DungeonMaster

**Status:** Personal / side / new-company project — owned and driven outside GameDataCore’s product roadmap.
Working Studio + engine prototype; architecture and commercial bets are still being proven in the build.

> **Where we are now:** `prototype/` is a **runnable vertical slice** (engine, authoritative state, scenarios,
> text-out AI DM, solo phone client) with a large automated test suite. `studio/` is a native authoring and
> play shell (scenario board, doors, desks, rules). Docs still hold the concept and open questions; this is
> no longer a paper-only exploration.

A tabletop role-play platform that can run adventures with a **fully AI Dungeon Master** or a **human GM**,
for play in the same room or solo, using phones as private game spaces. The point of departure is a real
experience: a holiday D&D session on ChatGPT that lost continuity, forced players to re-roll reminders, and
felt mechanically thin.

## The core promise to test

> **Play solo or together without a human DM — and without having to remind the system what happened or how the
> game works.**

Differentiation is a hypothesis: *reliable game state and mechanics make the game playable; expressive voice,
character performance, and adaptive storytelling could make it memorable.* These are unproven.

## How this repo is organised

| Path | What it is |
| --- | --- |
| `docs/concept.md` | The canonical concept (the full brief). Read this first. |
| `docs/experiment-a.md` | The first, decisive test (the **gate**): the **hybrid capture** model — a *commit button* for actions + on-device ambient signals for adaptation. |
| `docs/decision-log.md` | Decisions taken / deferred, with rationale and owners (D-001…D-014). |
| `docs/open-questions.md` | Open decisions, with status, owner, and the answer needed by (O-001…O-019). |
| `prototype/` | Engine + state + scenarios + text-out DM + phone client. **Built; see `prototype/README.md`.** |
| `studio/` | Native Studio shell: scenario board, inspector, desks, rules authoring. |

## The one principle that governs everything

**The game engine is the source of truth; the AI narrates but never owns state.**
State-changing actions (rolls, damage, item transfer, objective changes) must pass through the engine, which
validates and records them, rather than relying on the language model's conversational memory. The AI requests
actions and narrates the result; it does not silently mutate the world.

## The first slice (what we are actually building first)

A minimal, **runnable** vertical slice in `prototype/`:

- a **rules engine + authoritative state** (SQLite) that owns rolls, health, inventory, and consequences, with
  save/resume;
- one small **original scenario** (a mystery + a combat encounter, solo or 2–3 players);
- an **AI DM** that interprets player intent, queries state, requests game actions through the engine, and
  produces **text** narration for a participant to read aloud (voices are deferred);
- **acceptance tests** for rolls, combat, and save/resume — defined before building, per the concept.

The AI DM responds in **text** that a participant reads aloud. Generated GM/NPC voices and vocal-expression
analysis are later work. The slice is built to be **testable without a live model** (a deterministic scripted
provider), so the verifiable core (engine, state, scenario, save/resume) never depends on a model being up.

## What we deliberately do *not* build yet

Generated voices, a marketplace, subscriptions, licensed multi-system rules, remote play, and non-RPG
formats — still deferred. Scenario authoring in Studio is in progress (board, doors, desks), not finished.
See `docs/decision-log.md`.

## Grounding: the existing GameDataCore technology we might reuse

The "adaptive experience" idea leans on GameDataCore's existing analysis. The actual asset in this workspace
(`../GameDataCore/GDC_Repos/`) is a **batch, offline, written-text** pipeline
(`Reviews → Snippets → Categorized → Topics → Sentiment → Emotions`) built on a **VAD emotion taxonomy**
(valence/arousal/dominance, 67 gaming-specific emotions, motivational signatures). That taxonomy and the
*idea* of motivational signatures are the reusable intellectual property; the **pipeline is not** — live roleplay
is streaming, spoken, and in-character, where "I'm terrified" may be a performance. See `docs/decision-log.md`
D-004.

## Run the prototype

```bash
cd prototype
pip install -r requirements.txt                       # PyYAML (optional; JSON works without it)

python3 -m pytest -q                                  # ~600 tests (deterministic, no model needed)
python3 -m dmcore.cli --scenario scenarios/ember_hollow.yaml --validate   # check the scenario is play-ready
python3 -m dmcore.cli --scenario scenarios/ember_hollow.yaml --demo       # scripted end-to-end demo
python3 -m dmcore.cli --scenario scenarios/ember_hollow.yaml --manual     # run a session with a human as DM
python3 -m dmcore.cli --scenario scenarios/ember_hollow.yaml             # run with the local AI DM (Ollama)

# Dicebound: the Dock + the situational D20 gate
python3 -m dmcore.cli --scenario scenarios/nightmare_dicebound.yaml --demo
python3 -m scripts.play_the_dock                      # narrated, deterministic gate demo

# Solo phone + PC (PC hosts the engine + AI GM; phone plays over the LAN)
python3 -m dmcore.serve --scenario scenarios/nightmare_dicebound.yaml
```

The `serve` command prints a tokenised URL such as `http://192.168.1.23:8000/?k=…`; open it on a phone on
the same Wi-Fi. See `prototype/README.md` for details, including how the typed `@`-commands stand in for the
phone *commit button* (D-010), how the demo demonstrates "the engine is the source of truth" live, and what
the solo phone client deliberately leaves out (private multi-phone views, streaming, remote play).
