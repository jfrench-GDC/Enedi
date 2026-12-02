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
  roll_log / event_log) — still the engine source of truth. A **Mnestic** mirror
  (`mnestic_store.py`) dual-writes the graph for Datalog evidence packs and NPC
  knowledge ceilings (D-002b / O-012).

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
| `dmcore/gate.py` | The **situational D20 gate**: derived DC from environment + target + action, with a partial tier. |
| `dmcore/serve.py` | **Solo phone + PC host**: a token-gated LAN server; the phone is a thin browser client. |
| `dmcore/web/index.html` | The phone page: pool, hand, target, gate breakdown, commit button. |
| `dmcore/cli.py` | Entry point: start / resume / validate / demo. |
| `scenarios/nightmare_dicebound.yaml` | The dicebound scenario: the Dock, fog, the Marauder, gated/partial checks. |
| `scenarios/ember_hollow.yaml` | The original demo scenario: a mystery, a combat, and a "give the guard the ring" transfer. |
| `tests/` | ~600 pytest cases, fully deterministic (no model). |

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
python3 -m dmcore.cli --scenario scenarios/ember_hollow.yaml --validate

# 2. Run the scripted, non-interactive demo (no model needed)
python3 -m dmcore.cli --scenario scenarios/ember_hollow.yaml --demo

# 3. Play as a human GM (typed @-commands are the "commit button" stand-in)
python3 -m dmcore.cli --scenario scenarios/ember_hollow.yaml --manual

# 4. Let the AI run the GM (uses local Ollama if up, else falls back to scripted)
python3 -m dmcore.cli --scenario scenarios/ember_hollow.yaml

# 5. Dicebound: the Dock, with the situational gate
python3 -m dmcore.cli --scenario scenarios/nightmare_dicebound.yaml --demo
python3 -m dmcore.cli --scenario scenarios/nightmare_dicebound.yaml --manual
```

## Phone + PC (solo, same Wi-Fi)

The PC is the host: it runs the scenario, the authoritative engine, the SQLite state, and the AI
GM (local Ollama). The phone is a thin browser client. Nothing leaves the local network.

```bash
cd prototype
python3 -m dmcore.serve --scenario scenarios/nightmare_dicebound.yaml
```

The server prints a **tokenised** URL, e.g. `http://192.168.1.23:8000/?k=…`. Open it on the phone
on the same Wi-Fi. Keep the terminal open; `Ctrl-C` stops the host. If the phone cannot connect,
allow Python through the macOS firewall and check both devices are on the same network.

- `--host 127.0.0.1` restricts it to the PC itself; the default `0.0.0.0` is LAN-wide.
- `--provider scripted` runs the whole phone UI with **no model** (useful for a smoke test).
- `--reset` starts a fresh campaign; `--token` fixes the URL across restarts.
- `--db data/phone.sqlite` is the default store; it is gitignored.

**What the phone can do:** roll a round and see the two dice faces + the attribute pool; tap a card
ability (the cost is spent; unaffordable abilities are disabled); pick a living target; see the
**gate breakdown** (d20 + proficiency vs the derived DC, with environment/target modifiers); and type
an action for the AI GM. A rejected play (not in hand / no such ability / unaffordable) is shown as
rejected and leaves the campaign unchanged.

**Deliberately not in M1:** multiple phones with **private hands** (`engine.view(who)` is still
shared), **streamed narration** (the phone shows "the GM is thinking" and waits for the full reply),
transcript persistence across a server restart, and the on-device ambient capture of Experiment A.
See D-014 in `../docs/decision-log.md`.

**Human-GM commands** (the typed stand-in for the phone *commit button*, D-010):

```
@move the-bridge
@check pc WIS 15
@attack pc ashward
@transfer pc halven ring
```

Run the tests:

```bash
cd prototype && python3 -m pytest -q
```

---

## What the demo proves

The `--demo` run shows, end to end, in two phases:

1. **Human-GM mode** — typed `@`-commands resolve through the engine.
2. **AI-GM mode** — the model *proposes* a `check`/`transfer`; the engine
   *resolves* it. When the model proposes a transfer the party can't make
   (the ring was already handed over), the engine **rejects it and the state is
   unchanged** — the headline property of the whole concept, demonstrated live.

The dicebound run (`python3 -m scripts.play_the_dock`) adds the **situational gate**:
`decipher` faces the Dock's fog (`Vision +2`, effective DC 14), `hard_stab` faces the
Marauder's cut resistance (`cut +1`, effective DC 15), and a near-miss can fire a
`partial_effect` instead of the full effect. The dice are spent either way; the gate
only decides which effect lands. The final unaffordable `quick_slash` still changes
nothing.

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
  commit button; the solo phone page (`dmcore/serve.py` + `dmcore/web/index.html`)
  is its first real UI. The on-device ambient-capture path (A2) is a phone/ML
  concern tracked in O-013/O-016, out of scope for this slice.
- **The situational gate (D-013 / O-019)** → `dmcore/gate.py` derives the DC from
  the location (`modifies`), the target (`resist`/`vuln`), the action (`choice`,
  `per_point`), and adds the actor's `proficiency` to the d20. `TestGate` and
  `TestSituationalGate` pin the math; the Dock's fog and the Marauder's cut
  resistance bend real checks.

See `../docs/decision-log.md` (D-001…D-014) and `../docs/open-questions.md`
(O-001…O-019) for the reasoning behind each choice.
