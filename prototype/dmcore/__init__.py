"""DungeonMaster prototype — a thin, runnable vertical slice.

The slice proves the one principle that governs the whole concept:

    **The game engine is the source of truth; the AI DM narrates but never owns state.**

Modules
-------
dice      Pure, validated, seedable dice rolling (reproducible combat / save-resume).
rules     Ember-Lite: a small *original* ruleset. Pure resolution functions.
state     The authoritative, persistent world (SQLite) — the "SQLite graph" baseline.
engine    The authoritative resolver: validates + records every state change.
scenario  The structured scenario file + a validator (missing info / disconnected locations).
provider  LLM providers: Ollama (local), OpenAI-compatible (cloud fallback), Scripted (offline).
gm        The AI DM: builds context, asks the model, routes *proposed* actions through the engine.
session   The run loop for a human GM or an AI GM; the shared action interpreter.
cli       Entry point: start / resume a session, or just validate a scenario.

Nothing here mutates state except the engine. The provider (the AI) only ever
*proposes* actions; the engine decides whether they are legal and records the
result. That boundary is what lets the system be trusted.
"""

__version__ = "0.0.1"
