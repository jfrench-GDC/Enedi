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

from . import environment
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
    {"type": "use_ability", "actor": "<player>", "item": "<card in hand>", "ability": "<ability name>", "target": "<id or name>", "purpose": "…"},
    {"type": "equip", "actor": "<player>", "item": "<item>", "replace": "<hand item if both hands are full>"},
    {"type": "unequip", "actor": "<player>", "item": "<hand item>"},
    {"type": "strike", "actor": "<player>", "target": "<id or name>", "attribute": "Brawn|Finesse"},
    {"type": "improvise", "actor": "<player>", "item": "<improvised object>", "ability": "<ability>", "target": "<id or name>"}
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
THE FIRST ACTION OF A ROUND IS THE ROLL: a look, a use_ability, a strike, and an
improvise all spend the pool. When the pool line in GAME STATE says it is empty, your
FIRST action must be {"type": "roll_round", "actor": "pc"}, in the SAME actions list,
before the action it serves. Never emit a spending action while the pool is empty
without that roll_round first.

HANDS (dicebound): the player has two hands. In combat, only an item that is IN HAND
and ACTIVE can be played; a card still in the pack is rejected, and an item readied
this round is not active until the next one. To ready a card emit
{"type": "equip", "actor": "pc", "item": "<item>"} (add "replace" if both hands are
full); to stow one emit {"type": "unequip", "actor": "pc", "item": "<item>"}. With no
weapon in hand the player can still strike bare-fisted: {"type": "strike"} costs 1
Brawn or 1 Finesse, deals a flat 1, and cannot crit. Objects lying in the room that
are marked improvised can be snatched and used in the SAME round with
{"type": "improvise"}; they are not pack items and they break when used.

MOVEMENT AND DISCOVERY
- To move, emit {"type": "move", "location": "<id from Ways out>"} and narrate the
  crossing. The engine refuses a destination that is not one of the listed ways out.
  Never invent an exit, a door, or a shortcut.
- Standing in a place already shows what is openly beside the player. A hidden place
  (marked [hidden] in GAME STATE) takes a harder look: emit
  {"type": "look", "actor": "pc"} and STOP. Do not describe what the look finds. The
  engine spends 1 Vision from the pool and rolls the d20 — roll the round first if the
  pool is empty; you narrate only the result it reports. A success names every hidden
  place, a partial names the one place in the result, and a failure finds nothing new
  (but does not blind the player to what is already open). Looking at one place they
  can already see is {"type": "examine", "actor": "pc", "feature": "boat"} and does
  not spend Vision.
- Do not name a tucked object until an examine result lists it. Do not name a threat the
  state says the player has not perceived.
- The depart and remain actions belong to the captain's scene. Use them only when GAME
  STATE says he is at the tiller: {"type": "depart"} when he agrees to take the player
  off, {"type": "remain"} when the player sends him away.

VOICE — THE PLAYER IS NOT YOU.
- Never repeat the player's own words back as narration; their line is already on
  screen. React, answer, or move the scene on.
- When an NPC speaks, put their speech on its own line, in double quotes, prefixed by
  their name:   Captain: "Cast off when you're ready."
  Keep your own narration separate from NPC speech, so each speaker can be told apart.
"""

COC_SYSTEM = """You are the Keeper for a percentile horror game (Call of Cthulhu, 7th edition).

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

THE ENGINE RECORDS THE WORLD — YOU ASK IT, YOU DO NOT NARRATE A CHANGE YOU DID NOT ASK.
When the player's words clearly change the world, emit the matching action so the
engine can record it, then narrate only what its result reports. Emit an action only
when the intent is clear and the object or place is real (an id listed in GAME STATE);
if you are unsure, narrate the question — do not guess an outcome.
- Pick up, grab, or take an object that is in the room:
  {"type": "take", "actor": "pc", "item": "<object id from Objects here>"}
- Hand an item to an NPC, or receive one they give you:
  {"type": "transfer", "from": "pc", "to": "<npc id>", "item": "<object id or name>"}
- Move to a place listed under "Ways out":
  {"type": "move", "location": "<id from Ways out>"}
- Mark an objective complete or in progress:
  {"type": "objective", "name": "<objective name>", "status": "complete"}
- Play an item's ability (a spell that costs Sanity, a weapon you just struck with):
  {"type": "use_ability", "actor": "pc", "item": "<item id>", "ability": "<ability>"}
- A blow or harm the engine has just rolled lands with
  {"type": "damage", "target": "<enemy id>", "amount": <total>}, or
  {"type": "heal", "target": "pc", "amount": <n>}.

VOICE — THE PLAYER IS NOT YOU.
- Never repeat the player's own words back as narration. If the player says "Thank
  you, Mr. Knott," do NOT write "Thank you, Mr. Knott, you say." React, answer, or
  move the scene on — the player's line is already on screen.
- When an NPC speaks, put their speech on its own line, in double quotes, prefixed by
  their name:   Mr. Knott: "The house is yours to examine. Mind the basement."
  Keep your own narration on separate lines from any NPC speech, so each speaker can
  be told apart.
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
        # The roster of valid actor/target refs, so the model names *real*
        # entities (e.g. "pc", "halven") instead of inventing "party".
        pc = next((e for e in c.entities.values() if e.kind == "pc"), None)
        scene = self.engine.scene(pc.id) if pc is not None else {}
        threat = bool(scene.get("threat"))
        loc = c.current_location
        if loc:
            l = self.scenario.location(loc)
            if l:
                lines.append(f"Current location: {l.name} — {l.description}")
                if l.modifies:
                    mods = ", ".join(f"{k} {v:+d}" for k, v in l.modifies.items())
                    lines.append(f"  environment shifts checks here: {mods}")
                if l.environment:
                    tier = self.engine._actor_light_tier(pc) if pc is not None else 0
                    eff = environment.effective_status(l.environment, tier)
                    drain = environment.sanity_per_round(l.environment, tier)
                    lines.append(
                        f"  light: {l.environment} (carried light tier {tier} → {eff}; "
                        f"sanity {drain:+d} per round)")
                # The location graph. The engine only accepts a move through one of
                # these doors, so the model must choose from this list, not invent a
                # destination from prose.
                if l.exits:
                    ways = []
                    for ex in l.exits:
                        dest = self.scenario.location(ex)
                        ways.append(f"{dest.name} ({dest.id})" if dest else f"{ex} (undefined)")
                    lines.append("Ways out (the only moves the engine will accept): "
                                 + "; ".join(ways))
                else:
                    lines.append("Ways out: none. The engine will refuse a move from here.")
                # The authored shape of the place. This is GM-only: it lets the model
                # describe the space consistently without naming what a look has not
                # yet revealed.
                if l.features:
                    lines.append("Places here (GM-only; do not name one until the player sees it):")
                    for f in l.features:
                        fid = f.get("id")
                        fname = f.get("name") or fid
                        text = f.get("text") or ""
                        mark = " [hidden — needs a look]" if f.get("hidden") else ""
                        lines.append(f"  - {fid} ({fname}){mark}"
                                     + (f": {text}" if text else ""))
                objects = self.engine.objects_here()
                if objects:
                    lines.append("Objects here (GM-only; tucked or unrevealed things stay unnamed):")
                    revealed = {str(i) for i in (scene.get("revealed") or [])}
                    for e in objects:
                        where = e.data.get("feature") or "in the open"
                        hidden = "tucked away" if e.data.get("tucked") else "in the open"
                        found = "found" if e.id in revealed else "not yet found"
                        quick = ", improvised (grab and use this round)" if e.data.get("improvised") else ""
                        lines.append(f"  - {e.id} ({e.name}) at {where}, {hidden}, {found}{quick}")
        roster = [e for e in c.entities.values()
                  if e.kind == "pc"
                  or (e.kind == "npc" and (not e.data.get("location")
                                           or e.data.get("location") == loc))
                  or (e.kind == "enemy" and threat)]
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
                hands = self.engine._hands(e)
                in_combat = self.engine.in_combat(e.id)
                hand_bits = []
                for item_id in hands:
                    ready = self.engine._hand_ready(e, item_id)
                    hand_bits.append(item_id + ("" if ready else " (readied, active next round)"))
                lines.append("      hands: " + (", ".join(hand_bits) or "(empty)")
                             + ("; IN COMBAT — only an active hand item may be played"
                                if in_combat else "; out of combat — pack items may be used"))
                seen_now = {str(i) for i in (scene.get("revealed") or [])}
                quick = [o.name for o in self.engine.objects_here()
                         if o.data.get("improvised") and o.id in seen_now]
                if quick:
                    lines.append("      improvised within reach (same-round quick actions): "
                                 + ", ".join(quick))
        # The target side of the situational gate: who resists what, so the GM can
        # explain a higher DC (or a partial) instead of inventing one.
        for e in roster:
            if e.kind != "enemy":
                continue
            res = e.data.get("resist") or {}
            if res:
                shifts = ", ".join(f"{k} {v:+d}" for k, v in res.items())
                lines.append(f"  {e.name} resists: {shifts}")
        # Only the people in this place. An NPC with no authored location is treated
        # as unplaced and shown everywhere (old scenarios did not place their cast).
        npcs = [n for n in self.scenario.npcs.values()
                if not n.data.get("location") or n.data.get("location") == loc]
        if npcs:
            lines.append("NPCs here (perform them; do not turn them into choices):")
            for npc in npcs:
                lines.append("  " + npc.context().replace("\n", "\n  "))
        elif self.scenario.npcs:
            lines.append("No NPC is here.")
        # The living-world edges: an NPC's attitude is tied to a fact. The GM can
        # see the link and whether the player has learned the fact, so the shift is
        # earned rather than guessed.
        if npcs and c.edges:
            present = {n.id for n in npcs}
            links = [e for e in c.edges if e.src in present and e.relation == "reacts_to"]
            if links:
                lines.append("Attitude links (GM-only; play a shift only when it says MET):")
                for e in links:
                    fact = next((f for f in c.facts if f.id == e.dst), None)
                    met = bool(fact is not None and pc is not None and pc.id in fact.known_by)
                    note = fact.text if fact is not None else "a fact the scenario no longer defines"
                    lines.append(f"  - {e.src} reacts to {e.dst} "
                                 f"[{'MET' if met else 'not yet'}]: {note}")
        captain = self.engine.captain_state(pc.id) if pc is not None else None
        revealed = list(scene.get("revealed") or [])
        if captain == "escaped":
            lines.append("Scene: the player left with the captain. The dock is behind them.")
        elif captain == "left":
            lines.append("Scene: the captain has cast off without the player.")
        elif captain == "here":
            lines.append("Scene: the captain is at the tiller. Speak only as him when addressed. "
                         "If he plainly agrees to take the player off, emit {\"type\": \"depart\"}; "
                         "if the player sends him away, emit {\"type\": \"remain\"}. If a plea is "
                         "genuinely in doubt, emit a Resolve check (DC 12) and stop.")
        noticed = [e.name for e in c.entities.values()
                   if e.kind == "object" and e.id in set(revealed)
                   and not e.data.get("improvised")]
        seen_places = [str(i) for i in (scene.get("features") or [])]
        if seen_places:
            lines.append("Places the player can see: " + ", ".join(seen_places) + ".")
        if noticed:
            lines.append("Within reach: " + ", ".join(noticed)
                         + ". Do not name any other object.")
        elif scene.get("look") == "fail":
            lines.append("Their last look found nothing new. What is openly here is "
                         "still visible; do not name what the place is hiding.")
        else:
            lines.append("Only the places listed above are visible. Do not name a "
                         "hidden place or an unrevealed object.")
        if not threat and captain != "escaped":
            lines.append("No threat is apparent yet. Do not name what waits in the fog.")
        # objectives
        if c.objectives:
            lines.append("Objectives:")
            for name, meta in c.objectives.items():
                lines.append(f"  - {name}: {meta.get('status', 'open')} — {meta.get('description', '')}")
        # What the player has actually learned, then the GM-only material.
        learned = [f for f in c.facts if f.kind == "character"]
        if learned:
            lines.append("What the player has learned:")
            for f in learned[-8:]:
                lines.append(f"  - {f.text}")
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
