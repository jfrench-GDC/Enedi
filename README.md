# DungeonMaster

**Status:** Early concept for exploration — *not* an approved pivot, roadmap, or delivery commitment.
Architecture, commercial proposition, and model choices are **hypotheses to be validated**, not decisions.

> **Where we are now:** the docs capture the concept and the first experiment; `prototype/` is a **thin,
> runnable vertical slice** of the core — engine + authoritative state + one scenario + a text-out AI DM —
> **built and verified** (48 acceptance tests pass; the scripted demo and the local Ollama AI-GM path both
> run end-to-end). Nothing here is committed to delivery.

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
| `docs/decision-log.md` | Decisions taken / deferred, with rationale and owners (D-001…D-012). |
| `docs/open-questions.md` | Open decisions, with status, owner, and the answer needed by (O-001…O-016). |
| `prototype/` | The thin end-to-end slice: engine + state + one scenario + text-out DM. **Built; see `prototype/README.md`.** |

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

Generated voices, the full AI-assisted scenario editor, a marketplace, subscriptions, licensed multi-system
rules, remote play, and non-RPG formats — all deferred. See `docs/decision-log.md`.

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

python3 -m unittest -v                                # 48 acceptance tests (deterministic, no model needed)
python3 -m dmcore.cli --scenario scenarios/ember_hollow.yaml --validate   # check the scenario is play-ready
python3 -m dmcore.cli --scenario scenarios/ember_hollow.yaml --demo       # scripted end-to-end demo
python3 -m dmcore.cli --scenario scenarios/ember_hollow.yaml --manual     # run a session with a human as DM
python3 -m dmcore.cli --scenario scenarios/ember_hollow.yaml             # run with the local AI DM (Ollama)
```

See `prototype/README.md` for details, including how the typed `@`-commands stand in for the phone *commit
button* (D-010) and how the demo demonstrates "the engine is the source of truth" live.
