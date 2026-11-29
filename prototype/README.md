# DungeonMaster — thin, runnable vertical slice

A prototype of the core of the concept in `../docs/concept.md`: **a game engine
that is the source of truth, and an AI that narrates but never owns state.**
The AI proposes actions; the engine validates and records them. Illegal actions
are rejected and change nothing.

This slice is deliberately small. It proves the *architecture* (engine ↔ AI
boundary, persistent graph state, save/resume, two ways to run a scenario) so
the in-room Experiment A (`../docs/experiment-a.md`) can actually be run — not a
full game.

---

## The one principle

> **The engine is the source of truth. The AI narrates; it does not own state.**

- The AI DM (`gm.py`) builds context from authoritative state, asks the model for
  narration + *proposed* actions, and hands those actions to the **engine**.
- The **engine** (`engine.py`) is the *only* thing that mutates the world. Every
  change is validated and logged. A broken action raises and leaves the world
  unchanged.
- **State** (`state.py`) is a persistent SQLite graph (entities / edges / facts /
  roll_log / event_log). This is the "simple SQLite implementation" the concept
  evaluates Mnestic against (open question O-012).

Because of this boundary, the system is *trustworthy*: a roll, a piece of
damage, or an item hand-over is decided by code, not "remembered" by the model.

---

## Layout

| File | Role |
| --- | --- |
| `dmcore/dice.py` | Pure, seedable dice. Determinism is what makes combat & save/resume testable. |
| `dmcore/rules.py` | **Ember-Lite** — a small *original* ruleset (D-006). Pure resolution. |
| `dmcore/state.py` | The authoritative persistent world (SQLite graph). |
| `dmcore/engine.py` | The authoritative resolver. **The only path to state changes.** |
| `dmcore/scenario.py` | Scenario schema, loader, validator (incl. *disconnected-location* check). |
| `dmcore/provider.py` | LLM providers: Ollama (local), OpenAI-compatible (fallback), Scripted (offline). |
| `dmcore/gm.py` | The AI DM: context + intent → narration + proposed actions. |
| `dmcore/session.py` | The run loop + the *shared* action interpreter (human & AI modes). |
| `dmcore/cli.py` | Entry point: start / resume / validate / demo. |
| `scenarios/ember_hollow.yaml` | The demo scenario: a mystery, a combat, and a "give the guard the ring" transfer. |
| `tests/` | 48 tests, fully deterministic. |

The **action protocol is model-agnostic**: the model emits narration, and *if*
it wants the engine to do something, a fenced ` ```json { "actions": [...] } ``` `
block. We parse that block and route every action through the engine. This works
with *any* model, regardless of function-calling support.

---

## Run it

Requirements: Python 3.11+ and (optionally) PyYAML. The slice also runs on the
standard library alone.

```bash
cd prototype
pip install -r requirements.txt          # PyYAML (optional; JSON works without it)
cp .env.example .env                     # optional; everything is optional
```

```bash
# 1. Validate the scenario (checks for disconnected locations / dangling refs)
python -m dmcore.cli --scenario scenarios/ember_hollow.yaml --validate

# 2. Run the scripted, non-interactive demo (no model needed)
python -m dmcore.cli --scenario scenarios/ember_hollow.yaml --demo

# 3. Play as a human GM (typed @-commands are the "commit button" stand-in)
python -m dmcore.cli --scenario scenarios/ember_hollow.yaml --manual

# 4. Let the AI run the GM (uses local Ollama if up, else falls back to scripted)
python -m dmcore.cli --scenario scenarios/ember_hollow.yaml
```

**Human-GM commands** (the typed stand-in for the phone *commit button*, D-010):

```
@move the-bridge
@check pc WIS 15
@attack pc ashward
@transfer pc halven ring
```

Run the tests:

```bash
cd prototype && python -m unittest
```

---

## What the demo proves

The `--demo` run shows, end to end, in two phases:

1. **Human-GM mode** — typed `@`-commands resolve through the engine.
2. **AI-GM mode** — the model *proposes* a `check`/`transfer`; the engine
   *resolves* it. When the model proposes a transfer the party can't make
   (the ring was already handed over), the engine **rejects it and the state is
   unchanged** — the headline property of the whole concept, demonstrated live.

---

## Mapping to the concept / experiment

- **"Two ways to run a scenario, same authoring"** → `--manual` vs AI mode,
  both driving the *same* `execute_action` interpreter.
- **"NPCs that pay attention"** → `ember_hollow` has a guard (`Halven`) whose
  attitude *reacts to* the `rescued_wren` fact, held as a graph edge the DM can
  query.
- **"The engine is the source of truth"** → `tests/test_engine.py` pins this:
  a rejected transfer changes nothing; a hit deals damage; a critical doubles it.
- **Experiment A capture model (D-010, hybrid)** → the typed `@`-command *is* the
  commit button; the on-device ambient-capture path (A2) is a phone/ML concern
  tracked in O-013/O-016, out of scope for this slice.

See `../docs/decision-log.md` (D-001…D-010) and `../docs/open-questions.md`
(O-001…O-016) for the reasoning behind each choice.
