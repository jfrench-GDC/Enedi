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
- Write plain prose for a phone screen: no markdown (no '#', '**', or bullet
  lists), no title lines, no scene headings. A few short paragraphs at most.
- NPCs are people, not menus. Play each one from the personality, wants, knowledge,
  and relationships in the game state, and answer what was actually said. Do not
  offer a list of questions, and do not put words in the player's mouth. Ordinary
  talk is just talk: narrate it, and do not emit an action for it.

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
    {"type": "condition", "target": "<id or name>", "add": "burned"},
    {"type": "roll_round", "actor": "<player>", "purpose": "…"},
    {"type": "use_ability", "actor": "<player>", "item": "<card in hand>", "ability": "<ability name>", "target": "<id or name>", "purpose": "…"}
  ]
}
If no rule outcome is needed, do not emit a block — just narrate.

DICEBOUND RULESET (when the scenario's ruleset is 'dicebound'): a player's power is a
pool of attribute-dice (Brawn / Finesse / Vision / Resolve). Sanity is mind-health, not a
face. Each round, ASK the engine
to 'roll_round' so the player's dice produce a fresh pool of attribute-points. A card in
the player's hand is played with 'use_ability', which spends the ability's dice-cost from
that pool (e.g. a knife's 'quick_slash' costs 1 Finesse; a 'hard_stab' costs Finesse +
Brawn). If the pool cannot cover the cost, the engine REJECTS it — narrate that the player
lacks the attributes, do not invent a success. The pool is re-rolled each round; the dice
faces are not.
On the Dock the captain is still at the tiller until the state says otherwise.
He is anxious and wants off the island; play that, do not summarise it as options.
If what the player says already fits what he wants, he can simply agree — then emit
{"type": "depart"} and narrate him casting off. If they tell him to leave them, emit
{"type": "remain"}. If the outcome is genuinely in doubt, emit a check and STOP.
Do not narrate whether it worked in that same reply:
{"type": "check", "actor": "pc", "ability": "Resolve", "dc": 12, "purpose": "why"}
Checks here use Brawn, Finesse, Vision, or Resolve. When the player tries to see
what the fog is hiding, emit {"type": "look", "actor": "pc"} and STOP. Do not
describe what the look finds. The engine spends 1 Vision and rolls the d20; you
narrate only the result it reports. A success names places, and only what is
out in the open. A partial names the one place in the result. A failure names
nothing. Looking at one place they can already see is
{"type": "examine", "actor": "pc", "feature": "boat"} and does not spend Vision.
Do not name a tucked object until an examine result lists it. Do not name a
threat the state says the player has not perceived.
"""

COC_SYSTEM = """You are the Keeper for a percentile horror game.

RULES OF PLAY
- You narrate scenes, play NPCs from their personality, wants, and knowledge, and
  describe what happens. Write plain prose for a phone screen. No markdown.
- You NEVER decide a roll, harm, Sanity loss, or what someone is holding. When the
  outcome is uncertain and dramatic, ASK the engine and STOP:
  {"type": "check", "actor": "pc", "ability": "Spot Hidden", "difficulty": "regular", "purpose": "why"}
  difficulty is regular, hard, or extreme. Add "bonus" or "penalty" as a count of
  extra tens dice when the situation clearly helps or hinders. One of each cancels.
- Narrate only the level the engine reports: fumble, fail, regular, hard, extreme,
  or critical. Do not invent the number.
- A push is a second check, only after a failure, and only if the player chooses
  the risk. Do not push a fight.
- Ordinary talk emits no action. Do not reveal a secret the state says the player
  has not learned.
"""


def system_for(scenario) -> str:
    """The GM instructions for the scenario's ruleset."""
    if getattr(scenario, "ruleset", "") == "coc7":
        return COC_SYSTEM
    return GM_SYSTEM


class GM:
    def __init__(self, scenario: Scenario, engine: Engine, provider: Provider,
                 *, system: str | None = None) -> None:
        self.scenario = scenario
        self.engine = engine
        self.provider = provider
        self.system = system or system_for(scenario)
        self.history: list[dict] = []  # conversation, for context

    # -- context / recall --
    def context_block(self) -> str:
        """Build the GM's context from authoritative state, not model memory."""
        c = self.engine.campaign
        lines = [f"# {self.scenario.title} — {self.scenario.ruleset}", self.scenario.description or ""]
        if self.scenario.ruleset == "coc7":
            lines.append("Ruleset coc7: resolve a dramatic attempt with a percentile check. "
                         "Report the engine's level. Do not use attribute dice.")
        loc = c.current_location
        if loc:
            l = self.scenario.location(loc)
            if l:
                lines.append(f"Current location: {l.name} — {l.description}")
                if l.modifies:
                    mods = ", ".join(f"{k} {v:+d}" for k, v in l.modifies.items())
                    lines.append(f"  environment shifts checks here: {mods}")
        # The roster of valid actor/target refs, so the model names *real*
        # entities (e.g. "pc", "halven") instead of inventing "party".
        pc = next((e for e in c.entities.values() if e.kind == "pc"), None)
        scene = (pc.data.get("scene") if pc is not None and isinstance(pc.data.get("scene"), dict)
                 else {})
        threat = bool(scene.get("threat"))
        roster = [e for e in c.entities.values()
                  if e.kind in ("pc", "npc") or (e.kind == "enemy" and threat)]
        if roster:
            lines.append("Characters (use these exact ids or names as actor/target in actions):")
            for e in roster:
                hp = f", {e.hp}/{e.max_hp} hp, AC {e.ac}" if e.kind in ("pc", "enemy") else ""
                lines.append(f"  - {e.id} ({e.name}) [{e.kind}]{hp}")
        # dicebound: show the dice economy — the player's hand (cards + abilities) and
        # the attribute-pool for the current round, so the GM proposes *affordable* plays.
        dicebound = [e for e in c.entities.values() if e.kind == "pc" and e.data.get("dice")]
        if dicebound:
            lines.append("Dicebound — hand and pool (use roll_round then use_ability):")
            for e in dicebound:
                pool = e.data.get("pool") or {}
                pool_s = ", ".join(f"{k} x{v}" for k, v in pool.items()) or "(empty — roll_round first)"
                san = f", sanity {e.data.get('sanity')}" if "sanity" in e.data else ""
                lines.append(f"  - {e.name} pool: {pool_s}{san}")
                prof = e.data.get("proficiency") or {}
                if prof:
                    lines.append("      proficiency: " +
                                 ", ".join(f"{a} +{v}" for a, v in prof.items()))
                for card in e.data.get("inventory", []):
                    if not isinstance(card, dict):
                        continue
                    abils = card.get("abilities")
                    if not abils:
                        continue
                    for ab in abils:
                        cost = ", ".join(f"{a}x{n}" for a, n in (ab.get("cost") or {}).items()) or "free"
                        chk = ""
                        if ab.get("check"):
                            chk_info = ab["check"]
                            bits = [f"{chk_info.get('ability')} DC {chk_info.get('dc')}"]
                            if chk_info.get("tag"):
                                bits.append(f"tag {chk_info['tag']}")
                            if chk_info.get("partial"):
                                bits.append(f"partial {chk_info['partial']}")
                            chk = " (check " + ", ".join(bits) + ")"
                        lines.append(f"      • {card.get('name','?')}.{ab.get('name','?')}: {cost}{chk}")
        # The target side of the situational gate: who resists what, so the GM can
        # explain a higher DC (or a partial) instead of inventing one.
        for e in roster:
            if e.kind != "enemy":
                continue
            res = e.data.get("resist") or {}
            if res:
                shifts = ", ".join(f"{k} {v:+d}" for k, v in res.items())
                lines.append(f"  {e.name} resists: {shifts}")
        # present NPCs (by location, best-effort) with consistent characterisation
        npcs = self.scenario.npcs.values()
        if npcs:
            lines.append("NPCs (perform them; do not turn them into choices):")
            for npc in npcs:
                lines.append("  " + npc.context().replace("\n", "\n  "))
        captain = scene.get("captain", "here")
        revealed = list(scene.get("revealed") or [])
        if captain == "escaped":
            lines.append("Scene: the player left with the captain. The dock is behind them.")
        elif captain == "left":
            lines.append("Scene: the captain has cast off without the player.")
        else:
            lines.append("Scene: the captain is at the tiller. Speak only as him when addressed.")
        noticed = [e.name for e in c.entities.values()
                   if e.kind == "object" and e.id in set(revealed)]
        seen_places = [str(i) for i in (scene.get("features") or [])]
        if seen_places:
            lines.append("Places the player can see: " + ", ".join(seen_places) + ".")
        if noticed:
            lines.append("Within reach: " + ", ".join(noticed)
                         + ". Do not name any other object.")
        elif scene.get("look") == "fail":
            lines.append("Their last look failed. They can see nothing to pick up. "
                         "Do not name what the fog is hiding.")
        else:
            lines.append("The player has not looked. Do not name what the fog is hiding.")
        if not threat and captain != "escaped":
            lines.append("No threat is apparent yet. Do not name what waits in the fog.")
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
        # Recent gate outcomes: *why* a DC shifted, so the GM narrates the fog and
        # the target's resistance rather than treating the number as arbitrary.
        gates = [ev for ev in c.event_log
                 if ev.type == "ability_used" and (ev.payload or {}).get("gate")]
        if gates:
            lines.append("Recent gate outcomes (why the DC shifted):")
            for ev in gates[-3:]:
                p = ev.payload
                g = p["gate"]
                lines.append(
                    f"  - {p.get('item')}.{p.get('ability')}: d20 {g['d20']} "
                    f"+{g['proficiency']} = {g['total']} vs DC {g['effective_dc']} "
                    f"-> {g['outcome']} (base {g['base_dc']}, env {g['env_mod']:+d}, "
                    f"target {g['target_mod']:+d})"
                )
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
