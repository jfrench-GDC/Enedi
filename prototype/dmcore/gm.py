"""The AI Dungeon Master.

The GM's job (per the concept): *interpret player intent, query relevant state,
request game actions, and produce narration/NPC dialogue* for a participant to
read aloud. Crucially, the GM **never writes state itself** — it *proposes*
actions (via the fenced-JSON protocol) and the **engine** validates and records
them. The GM narrates the engine's result; it does not invent changes to the world.

The GM's "recall" (context window) is built from the *authoritative* state —
current location, present NPCs with their personality/knowledge/relationships,
objectives, recent rolls and events, and GM-only secrets — not from the model's
own memory. That is what makes continuity trustworthy.
"""
from __future__ import annotations

from .engine import Engine
from .scenario import Scenario
from .provider import Provider, ProviderResponse

GM_SYSTEM = """You are the Dungeon Master for a tabletop role-play game.

RULES OF PLAY
- You narrate scenes, play NPCs in distinct, consistent voices, and describe what
  happens. You write for a participant to READ ALOUD, so keep it vivid and paced.
- You NEVER decide dice, damage, item possession, or objectives yourself. When the
  players' intent requires a rule outcome, you must ASK the engine to do it by
  emitting a fenced ```json``` block with an "actions" list. The engine is the
  source of truth; you narrate its result.
- Use only what the players have discovered and what the game state says. Do not
  reveal GM secrets as known facts to the players. NPCs only know what they know.
- Keep continuity: refer back to established facts, rolls, and consequences.

ACTIONS (emit one fenced json block at most, only when a rule outcome is needed)
{
  "actions": [
    {"type": "check", "actor": "<player or npc>", "ability": "STR|DEX|WIS|INT|CHA", "dc": 15, "purpose": "…"},
    {"type": "attack", "actor": "<id or name>", "target": "<id or name>", "purpose": "…"},
    {"type": "damage", "target": "<id or name>", "amount": 5, "source": "…"},
    {"type": "heal", "target": "<id or name>", "amount": 3},
    {"type": "transfer", "from": "<id or name>", "to": "<id or name>", "item": "<item>"},
    {"type": "objective", "name": "<objective>", "status": "in_progress|complete|abandoned"},
    {"type": "move", "location": "<location>"},
    {"type": "condition", "target": "<id or name>", "add": "burned"}
  ]
}
If no rule outcome is needed, do not emit a block — just narrate.
"""


class GM:
    def __init__(self, scenario: Scenario, engine: Engine, provider: Provider,
                 *, system: str | None = None) -> None:
        self.scenario = scenario
        self.engine = engine
        self.provider = provider
        self.system = system or GM_SYSTEM
        self.history: list[dict] = []  # conversation, for context

    # -- context / recall --
    def context_block(self) -> str:
        """Build the GM's context from authoritative state, not model memory."""
        c = self.engine.campaign
        lines = [f"# {self.scenario.title} — {self.scenario.ruleset}", self.scenario.description or ""]
        loc = c.current_location
        if loc:
            l = self.scenario.location(loc)
            if l:
                lines.append(f"Current location: {l.name} — {l.description}")
        # The roster of valid actor/target refs, so the model names *real*
        # entities (e.g. "pc", "halven") instead of inventing "party".
        roster = [e for e in c.entities.values() if e.kind in ("pc", "npc", "enemy")]
        if roster:
            lines.append("Characters (use these exact ids or names as actor/target in actions):")
            for e in roster:
                hp = f", {e.hp}/{e.max_hp} hp, AC {e.ac}" if e.kind in ("pc", "enemy") else ""
                lines.append(f"  - {e.id} ({e.name}) [{e.kind}]{hp}")
        # present NPCs (by location, best-effort) with consistent characterisation
        npcs = self.scenario.npcs.values()
        if npcs:
            lines.append("NPCs:")
            for npc in npcs:
                lines.append("  " + npc.context().replace("\n", "\n  "))
        # objectives
        if c.objectives:
            lines.append("Objectives:")
            for name, meta in c.objectives.items():
                lines.append(f"  - {name}: {meta.get('status', 'open')} — {meta.get('description', '')}")
        # world facts the GM may use
        world = [f for f in c.facts if f.kind in ("world", "gm_secret")]
        if world:
            lines.append("Known facts / secrets (GM-only):")
            for f in world:
                tag = "SECRET" if f.kind == "gm_secret" else "fact"
                lines.append(f"  - [{tag}] {f.text}")
        # recent rolls / events
        if c.roll_log:
            lines.append("Recent rolls:")
            for r in c.roll_log[-6:]:
                lines.append(f"  - {r.purpose}: {r.formula} = {r.total}"
                             + (f" ({r.outcome})" if r.outcome else ""))
        if c.event_log:
            lines.append("Recent events: " + ", ".join(ev.type for ev in c.event_log[-6:]))
        return "\n".join(line for line in lines if line is not None)

    def _messages(self, player_text: str) -> list[dict]:
        msgs = [{"role": "system", "content": self.system}]
        msgs.append({"role": "system", "content": "GAME STATE\n" + self.context_block()})
        for h in self.history[-8:]:  # bounded window
            msgs.append(h)
        msgs.append({"role": "user", "content": player_text})
        return msgs

    def turn(self, player_text: str, *, log_player: bool = True) -> ProviderResponse:
        """Run one GM turn: interpret intent, request engine actions, narrate.

        Returns the ProviderResponse (narration + the actions that were proposed).
        The engine actions are executed by the *session* so results can be fed back.
        """
        if log_player:
            self.history.append({"role": "user", "content": player_text})
        response = self.provider.chat(self._messages(player_text), system=self.system)
        # Record the GM's narration in the conversation for continuity.
        self.history.append({"role": "assistant", "content": response.narration})
        return response
