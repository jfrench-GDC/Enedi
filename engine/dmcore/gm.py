"""The AI Dungeon Master.

The GM's job (per the concept): *interpret player intent, query relevant state,
request game actions, and produce narration/NPC dialogue* for a participant to
read aloud. Crucially, the GM **never writes state itself** — it *proposes*
actions (via the fenced-JSON protocol) and the **engine** validates and records
them. The GM narrates the engine's result; it does not invent changes to the world.

The GM's "recall" (context window) is an evidence pack: the nodes reached by
walking the campaign graph from the player and from the people standing here.
A sealed object, a hidden place, or a fact nobody here has learned is not in
the pack, so it cannot be named. The engine remains the source of truth.
"""
from __future__ import annotations

import re

from . import environment
from .engine import Engine
from .graph import describe, ground_text
from .scenario import Scenario
from .provider import Provider, ProviderResponse


# Where a sheet keeps what it is rated in.
_RATED_IN = ("investigative", "general", "skills", "abilities", "attributes", "actions", "pools", "ranks",
             "stats", "characteristics", "effort", "modifiers", "proficiency")


def _assemble_messages(system, context, history, player_text, phase, decision_system):
    try:
        import json
        import enedi_core
    except ImportError:
        return None
    call = getattr(enedi_core, "assemble_gm_messages", None)
    if not callable(call):
        return None
    report = json.loads(call(json.dumps({
        "system": system,
        "context": context,
        "history": history,
        "player_text": player_text,
        "phase": phase,
        "decision_system": decision_system,
    })))
    messages = report.get("messages")
    return list(messages) if isinstance(messages, list) else None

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
- When GAME STATE names a combat round, treat it as authoritative. Round 1 is the
  opening clash; by round 3+ the fight has been going — do not re-introduce the
  foe, restate the first blow, or narrate the scene as if combat just began.
  Carry forward wounds, fatigue, and what has already been established.
- Write plain prose for a phone screen: no markdown (no '#', '**', or bullet
  lists), no title lines, no scene headings. A few short paragraphs at most.
- State what is there in complete sentences with finite verbs (is, stands, holds).
  Wrong: "its sigil carved deep, the wax seal unbroken." Right: "A sigil is carved
  deep. The wax seal is unbroken." Do not stack verbless absolute clauses.
- When a place or feature already has text in GAME STATE, stay close to that wording.
  Do not dress a barrel or seal in invented defiance, veils, or secrets the state
  does not give you. The nail board is a weapon within reach; it breaks when swung
  and it does not hold a note.
- NPCs are people, not menus. Play each one from the personality, wants, knowledge,
  and relationships in the game state, and answer what was actually said. An NPC's
  "knows" list is a hard ceiling: they may only speak those facts and their listed
  relationships — never the player's letter, journal, case theory, bell lore, abbey
  secrets, plague sources, or anything else they do not list. If asked beyond that,
  they hedge, refuse, or change the subject to what they do know. They do not invent
  explanations to sound wise. Do not offer a list of questions, and do not put words
  in the player's mouth. Ordinary talk is just talk: narrate it, and do not emit an
  action for it.

ACTIONS (emit one fenced json block at most, only when a rule outcome is needed)
{
  "actions": [
    [check],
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
  crossing in plain second-person prose powered by the place facts in GAME STATE /
  the engine result — never dump "You come to X" plus the raw description. The engine
  refuses a destination that is not one of the listed ways out. Never invent an exit,
  a door, or a shortcut. A way marked locked stays locked until an authored unlock
  is met (key/item, known fact or objective, opened puzzle feature, or a prior force).
  When GAME STATE lists a force cost on that door and the player shoulders it, emit
  {"type": "force_exit", "actor": "pc", "location": "<locked exit id>"} — the engine
  spends the pool, rolls the check, may deal self-damage on partial/fail, and walks
  them through on success or partial. Do not invent a smash DC or damage yourself.
- Standing in a place shows its open features, not the objects on them. Looking
  around is free: {"type": "glance", "actor": "pc"}. It does not roll and it does
  not find hidden places. A hidden place (marked [hidden] in GAME STATE) takes a
  harder look: emit {"type": "look", "actor": "pc"} and STOP. Do not describe what
  the look finds. The engine spends 1 Vision from the pool and rolls the d20 — roll
  the round first if the pool is empty; you narrate only the result it reports.
  Looking at one place they can already see is
  {"type": "examine", "actor": "pc", "feature": "boat"}. If that place lists a
  check, the engine rolls it; do not narrate the contents until the result says
  they were found. Never name the ability or the difficulty in the narration.
  Describe the attempt. The engine's line is the outcome.
- Reading a page they carry or can already see is
  {"type": "read", "actor": "pc", "item": "<id from Pages they can read>"}.
  It is not a look and not an examine. Do not roll. The engine returns the
  words on the page; the UI shows that page separately. When you narrate a
  read, write only brief framing in the second person as you — matching the
  scenario VOICE — and do NOT paste or rewrite the page body into the narration.
  Do not invent speech from anyone present about the page; they do not recite it
  and do not learn its secrets from your narration. Do not add a secret the page
  does not contain, and do not invent details absent from it.
- Do not emit take unless the player's own words ask to pick something up.
- Do not name a tucked object until an examine result lists it. Do not name a way
  out the state calls unnamed. Do not name a threat the state says the player has
  not perceived.
- The depart and remain actions belong to the captain's scene. Use them only when GAME
  STATE says he is at the tiller AND the player's words ask for it: {"type": "depart"}
  when they ask him to take them off, {"type": "remain"} when they send him away.
  Asking for his knife is not either of those.
- A place may fire an authored clock after enough counted rolls while the player stays
  there. When the engine reports a Place clock line, narrate that beat — it is already
  true. Do not invent a different omen meter, and do not invent a fight the engine did
  not wake.
- "Look around" is {"type": "glance"}. Do not examine a place they only mentioned,
  and do not spend a look on it.
- Never say an item changed hands unless an engine result says so. Narrate the
  player in the second person, as you. Never use their name, and never call them pc.

VOICE — THE PLAYER IS NOT YOU.
- Never repeat the player's own words back as narration; their line is already on
  screen. React, answer, or move the scene on.
- When an NPC speaks, put their speech on its own line, in double quotes, prefixed by
  their name:   Captain: "Cast off when you're ready."
  Keep your own narration separate from NPC speech, so each speaker can be told apart.
- Narration and speech are one beat. If an NPC answers, do not also narrate that he
  stays silent, refuses, or offers nothing. Give one reply that answers what the
  player actually asked, in fresh words.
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
- Narration and speech are one beat. If an NPC answers, do not also narrate that they
  stay silent, refuse, or offer nothing. Give one reply that answers what the player
  actually asked, in fresh words.
"""


def resolve_voice(scenario) -> tuple[str, str]:
    """Narration voice: scenario overwrite, else ruleset profile, else a thin default.

    Returns ``(voice, source)`` where source is ``scenario``, ``ruleset``, or ``default``.
    """
    scenario_voice = str(getattr(scenario, "voice", "") or "").strip()
    if scenario_voice:
        return scenario_voice, "scenario"
    ruleset = str(getattr(scenario, "ruleset", "") or "").strip()
    try:
        from .systems import profile_for
        rules_voice = str((profile_for(ruleset) or {}).get("voice") or "").strip()
    except Exception:
        rules_voice = ""
    if rules_voice:
        return rules_voice, "ruleset"
    return (
        "Match the scenario description and setup. Do not invent a mismatched genre.",
        "default",
    )


def system_for(scenario) -> str:
    """The GM instructions for the scenario's ruleset."""
    if getattr(scenario, "ruleset", "") == "coc7":
        base = COC_SYSTEM
    else:
        base = GM_SYSTEM
    voice, source = resolve_voice(scenario)
    title = str(getattr(scenario, "title", "") or "").strip()
    desc = str(getattr(scenario, "description", "") or "").strip()
    bits = [base, "", "NARRATION VOICE (authoritative — do not drift into another genre)"]
    if title:
        bits.append(f"Title: {title}")
    if desc:
        bits.append(f"Premise: {desc}")
    bits.append(f"Source: {source} ({'scenario overwrite' if source == 'scenario' else source})")
    bits.append(voice)
    bits.append(
        "If a ruleset default conflicts with a scenario overwrite, obey the overwrite."
    )
    return "\n".join(bits)


# The decision model's instructions: terse, closed-vocabulary, JSON-only. A small
# model (e.g. a 230M) is too weak to narrate but precise enough to pick the engine
# action from the ids already listed in GAME STATE. It writes nothing the player
# reads — the narrator does that, after the engine resolves.
DECISION_SYSTEM = """You are the action-decision step of a tabletop game engine.
Output ONLY a JSON object of the form {"actions": [ ... ]}. No prose, no fences.

Pick only the action(s) the player's words clearly require, using ONLY the ids and
names listed in GAME STATE (ways out, objects here, characters). Do not invent
an id, a place, or an object. Journal section names (scenario, locations, evidence,
enemies, gear) are NOT actions. If the words change nothing the engine records,
output {"actions": []}.

Shapes (put a REAL id from GAME STATE in place of every <...>):
{"type":"glance","actor":"pc"}
{"type":"move","location":"<id from Ways out>"}
{"type":"take","actor":"pc","item":"<id from Objects here>"}
{"type":"transfer","from":"pc","to":"<character id>","item":"<object id>"}
[check]
{"type":"damage","target":"<character id>","amount":5}
{"type":"heal","target":"pc","amount":3}
{"type":"objective","name":"<objective name>","status":"complete"}
{"type":"look","actor":"pc"}
{"type":"examine","actor":"pc","feature":"<place id>"}
{"type":"read","actor":"pc","item":"<id from Pages they can read>"}
{"type":"talk","actor":"pc","topic":"ask"}
{"type":"depart"}
{"type":"remain"}
Looking around is glance. Emit move only when the player's words say they go somewhere.
Getting off the boat to stay on the dock is talk / remain — not move.
Reading a letter or chart they carry or can see is read, not look and not examine. Do not roll for it.
Output raw JSON only."""

# Quorum append: protocol moves the small decider must know for Signal Accord etc.
QUORUM_DECISION_EXTRA = """
Quorum protocol (when GAME STATE lists Ledger / Frame / Pulse):
{"type":"propose","actor":"composer","text":"warrant text","cites":["seed-carrier"]}
{"type":"propose","actor":"composer","text":"honest gap","gap":true}
{"type":"challenge","actor":"critic","warrant":"w_…"}
{"type":"cite","actor":"composer","warrant":"w_…","cites":["seed-scope"]}
{"type":"revise","actor":"composer","warrant":"w_…","text":"revised"}
{"type":"retrieve","actor":"scout"}
{"type":"seal","actor":"composer"}
{"type":"pass","actor":"critic"}
Cite ONLY ledger ids listed in GAME STATE. Prefer one clear protocol move per turn.
If the player only asks what to do, emit {"actions":[]} (narrator will advise).
"""


class GM:
    def __init__(self, scenario: Scenario, engine: Engine, provider: Provider,
                 *, system: str | None = None) -> None:
        self.scenario = scenario
        self.engine = engine
        self.provider = provider
        self.system = system or system_for(scenario)
        # A routed provider splits a turn across a decider and a narrator; the
        # decider reads a terse, JSON-only prompt, the narrator reads the full
        # in-character one.
        self.is_routed = bool(getattr(provider, "is_routed", False))
        self.decision_system = DECISION_SYSTEM
        if self.engine.supports_quorum:
            self.decision_system = DECISION_SYSTEM + "\n" + QUORUM_DECISION_EXTRA
        self.history: list[dict] = []  # conversation, for context

    def _fitted(self, prompt: str) -> str:
        """The prompt with a sample check that this game would roll."""
        pc = self.engine.campaign.entities.get("pc") or next(
            (e for e in self.engine.campaign.entities.values() if e.kind == "pc"), None)
        names: list[str] = []
        for section in _RATED_IN:
            rated = pc.data.get(section) if pc is not None else None
            if isinstance(rated, dict):
                names.extend(name for name in rated if name not in names)
        if not names and not self.engine.supports_quorum:
            from .systems import profile_for
            names = [str(name) for name in profile_for(self.engine.campaign.ruleset).get("attributes") or []]
        if not names:
            return re.sub(r"(?m)^ *\[check\],?\n", "", prompt)
        spec = self.engine._check_spec or {}
        medium = int(self.engine._rules().get("dc_medium") or 0)
        hard = ""
        if spec.get("receipt") == "percentile":
            hard = '"difficulty":"regular",'
        elif spec.get("receipt") == "check" or medium:
            hard = f'"dc":{medium or 15},'
        sample = (f'{{"type":"check","actor":"pc","ability":"<one of: {", ".join(names)}>",'
                  f'{hard}"purpose":"why"}}')
        return prompt.replace("[check]", sample)

    # -- context / recall --
    def context_block(self) -> str:
        """Build the GM's context from authoritative state, not model memory."""
        c = self.engine.campaign
        lines = [f"# {self.scenario.title} — {self.scenario.ruleset}", self.scenario.description or ""]
        if self.engine.supports_quorum and (q := self.engine.quorum_snapshot()):
            lines.append(f"Pulse {q['pulse']}: {q['ticks']} ticks, {q['drift']}/{q['max_drift']} Drift, "
                         f"{q['cache_remaining']} cache facts remaining.")
            if self.engine.runtime_host is not None:
                max_open = q["max_open_challenges"]
                challenge_text = ("no challenge limit" if max_open is None
                                  else f"at most {max_open} open challenges")
                lines.append(f"Lock requires {q['min_seals']} party seals on a grounded Frame "
                             f"and {challenge_text}. The clock fails at {q['ticks_lte']} ticks or less.")
            if q["locked"] or q["failed"]:
                lines.append("Frame locked." if q["locked"] else q["fail_reason"])
            lines.append("Ledger (these are the citable ids):")
            lines.extend(f"  - {f['id']}: {f['text']}" for f in q["ledger"])
            lines.append(f"Frame {q['digest']}:")
            lines.extend(f"  - {w['id']}: {w['text']}" for w in q["frame"])
            lines.append("Seats: " + ", ".join(
                f"{e.id} ({e.data.get('role')}, {e.data.get('attention')} Attention)"
                for e in c.entities.values() if e.kind == "pc"))
        if self.scenario.ruleset == "coc7":
            lines.append("Ruleset coc7: resolve a dramatic attempt with a percentile check. "
                         "Report the engine's level. Do not use attribute dice.")
        # The roster of valid actor/target refs, so the model names *real*
        # entities (e.g. "pc", "halven") instead of inventing "party".
        pc = next((e for e in c.entities.values() if e.kind == "pc"), None)
        if pc is not None and pc.name:
            lines.append(f"The player character is {pc.name}. That name is for the sheet. "
                         "Narrate them in the second person, as you. Never use their name "
                         "in the narration, and never call them pc.")
        if pc is not None and pc.data.get("background"):
            lines.append(f"Who they are: {pc.data['background']}")
        scene = self.engine.scene(pc.id) if pc is not None else {}
        threat = bool(scene.get("threat"))
        combat_round = 0
        if pc is not None and (threat or pc.data.get("pending_attack")):
            combat_round = self.engine.combat_round(pc.id)
            here = c.current_location
            foes = [
                e for e in c.entities.values()
                if e.kind == "enemy" and e.alive()
                and e.data.get("location") == here
            ]
            foe_bits = [
                f"{e.name} ({e.hp}/{e.max_hp} hp)" if e.max_hp else e.name
                for e in foes
            ]
            if combat_round <= 1:
                pace = "Combat has just begun (round 1)."
            elif combat_round == 2:
                pace = "Combat — round 2. The opening exchange is over; keep going from here."
            else:
                pace = (
                    f"Combat — round {combat_round}. This fight has been going for a while. "
                    "Do not re-introduce the enemy or replay the first clash; "
                    "continue from the wounds and pressure already on the table."
                )
            lines.append(pace)
            if foe_bits:
                lines.append("Foes still up: " + "; ".join(foe_bits) + ".")
            if pc.data.get("pending_attack"):
                lines.append("An enemy blow is pending — resolve or react before a new attack.")
                try:
                    counter = self.engine.reaction_state(pc.id)
                except Exception:
                    counter = None
                if counter and counter.get("reason") and counter.get("code") in ("spent", "failed"):
                    lines.append(
                        f"No counter action is left: {counter['reason']} "
                        "The only move is to take the blow.")
        loc = c.current_location
        if loc:
            l = self.scenario.location(loc)
            if l:
                lines.append(f"Current location: {l.name} — {l.description}")
                if l.modifies:
                    mods = ", ".join(f"{k} {v:+d}" for k, v in l.modifies.items())
                    lines.append(f"  environment shifts checks here: {mods}")
                status = self.engine._environment_status() or str(l.environment or "")
                if status:
                    tier = self.engine._actor_light_tier(pc) if pc is not None else 0
                    weather = self.engine._environment_weather()
                    eff = environment.effective_status(status, tier, weather=weather)
                    drain = environment.sanity_per_round(status, tier, weather=weather)
                    sky = f" + {', '.join(weather)}" if weather else ""
                    lines.append(
                        f"  light: {status}{sky} (active light +{tier} → {eff}; "
                        f"sanity {drain:+d} per round)")
                    sources = (self.engine._active_light_sources(pc)
                               if pc is not None and hasattr(self.engine, "_active_light_sources")
                               else [])
                    if sources:
                        lines.append("  light comes from: " + ", ".join(
                            str(src.get("name") or src.get("id")) for src in sources))
                # The location graph. The engine only accepts a move through one of
                # these doors, so the model must choose from this list, not invent a
                # destination from prose.
                if pc is not None and self.engine._foes_block_exit(pc):
                    lines.append(
                        "The way out is shut: a foe still stands here. "
                        "Do not emit move, force_exit, or depart until they fall."
                    )
                elif l.exits:
                    known = set()
                    if pc is not None:
                        known = {str(i) for i in (pc.data.get("known_places") or [])}
                    named = []
                    unnamed = []
                    for ex in l.exits:
                        dest = self.scenario.location(ex)
                        info = self.engine.exit_lock_info(ex, pc)
                        lock_bits = []
                        if info.get("locked"):
                            lock_bits.append("locked")
                            if info.get("hint"):
                                lock_bits.append(str(info["hint"]))
                            force = info.get("force") if isinstance(info.get("force"), dict) else None
                            if force:
                                cost = force.get("cost") or {}
                                cost_txt = ", ".join(f"{n} {a}" for a, n in cost.items()) or "free"
                                lock_bits.append(
                                    f"force with force_exit ({cost_txt}"
                                    + ("; affordable" if force.get("affordable")
                                       else "; not enough pool")
                                    + ")")
                        suffix = f" [{'; '.join(lock_bits)}]" if lock_bits else ""
                        if ex in known and dest is not None:
                            named.append(f"{dest.name} ({dest.id}){suffix}")
                        else:
                            unnamed.append(
                                f"{ex} (unnamed — do not speak a name for this way){suffix}")
                    if named:
                        lines.append("Ways out the player knows: " + "; ".join(named))
                    if unnamed:
                        lines.append("Ways out the player has not learned the name of "
                                     "(the engine still accepts the id): "
                                     + "; ".join(unnamed))
                else:
                    lines.append("Ways out: none. The engine will refuse a move from here.")
                # What a walk from the player (and from the people here) can reach.
                # A sealed object or a hidden place is a count, never a name.
                mirror = getattr(getattr(self.engine, "store", None), "mirror", None)
                lines.extend(describe(c, "pc", mirror=mirror))
        if pc is not None:
            held = [card.get("name") for card in (pc.data.get("inventory") or [])
                    if isinstance(card, dict) and card.get("name")]
            if held:
                # Authored place text is written for the opening scene. Once the
                # player picks something up, a line that still sets it down is stale.
                lines.append(
                    "The player is carrying now (authoritative): " + ", ".join(held) + ". "
                    "These are in their hands or pack, not where they were found. If any "
                    "place or object text above still puts one of them there, that text is "
                    "out of date — do not repeat it.")
        captain = self.engine.captain_state(pc.id) if pc is not None else None

        def _npc_standing_here(ent) -> bool:
            """Live campaign placement — not the authored scenario snapshot."""
            at = ent.data.get("location")
            if at == "gone":
                return False
            if ent.id == "the-captain" and captain not in (None, "here"):
                return False
            return (not at) or at == loc

        roster = [e for e in c.entities.values()
                  if e.kind == "pc"
                  or (e.kind == "npc" and _npc_standing_here(e))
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
                carried = [c.get("name") for c in (e.data.get("inventory") or [])
                           if isinstance(c, dict) and c.get("name")]
                if carried:
                    lines.append("      carrying: " + ", ".join(carried))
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
                fight = ""
                if in_combat:
                    rnd = self.engine.combat_round(e.id)
                    fight = (f"; IN COMBAT — round {rnd} — only an active hand item may be played"
                             if rnd else "; IN COMBAT — only an active hand item may be played")
                else:
                    fight = "; out of combat — pack items may be used"
                lines.append("      hands: " + (", ".join(hand_bits) or "(empty)") + fight)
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
        # Only the people still standing here. Authored scenario placement is a
        # starting point; cast-off / overboard move the captain to ``gone``.
        npcs = []
        for n in self.scenario.npcs.values():
            ent = c.entities.get(n.id)
            if ent is not None:
                if not _npc_standing_here(ent):
                    continue
            else:
                at = n.data.get("location")
                if at and at != loc:
                    continue
            npcs.append(n)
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
                lines.append("Attitude links (play a shift only when it says MET):")
                for e in links:
                    fact = next((f for f in c.facts if f.id == e.dst), None)
                    met = bool(fact is not None and pc is not None and pc.id in fact.known_by)
                    if met and fact is not None:
                        lines.append(f"  - {e.src} reacts to {e.dst} [MET]: {fact.text}")
                    else:
                        lines.append(f"  - {e.src} reacts to {e.dst} [not yet]")
        revealed = list(scene.get("revealed") or [])
        if captain == "escaped":
            lines.append("Scene: the player left with the captain. The dock is behind them.")
        elif captain == "left":
            lines.append("Scene: the captain has cast off without the player. "
                         "Do not speak as him; he is not here.")
        elif captain == "here":
            lines.append(
                "Scene: the captain is at the tiller. Speak only as him when addressed. "
                "His HARD CEILING below is the whole of what he may say — answer the "
                "player's words as a person; do not dump every fact; asked beyond the "
                "ceiling he hedges or refuses (no invented prisons, kings, or inland "
                "secrets). If he plainly agrees to take the player off, emit "
                "{\"type\": \"depart\"}; if the player sends him away, emit "
                "{\"type\": \"remain\"}. If a plea to leave is genuinely in doubt, emit "
                "{\"type\": \"talk\", \"topic\": \"plea\"} (Resolve DC 12) and stop."
            )
            knife = self.engine._world_item("knife")
            if (knife is not None and knife.data.get("held_by") == "the-captain"
                    and pc is not None and not self.engine.has_item(pc.id, "knife")
                    and not self.engine.knife_state(pc.id)["mentioned"]):
                lines.append("The skiffman keeps a knife on his belt, but he has not brought it "
                             "up yet and the player does not know of it. When he answers the "
                             "player's question (talk topic ask), he mentions it in his own "
                             "words: his hand stays on it; it is the only thing he trusts in "
                             "the fog. Do not emit a knife talk until he has said so. Do not "
                             "emit take for it.")
            elif (knife is not None and knife.data.get("held_by") == "the-captain"
                    and pc is not None and not self.engine.has_item(pc.id, "knife")):
                lines.append("Fisher's Knife is on the skiffman's belt, not in the skiff. "
                             "If their words ask, convince, or talk him into giving it, emit "
                             "{\"type\": \"talk\", \"topic\": \"knife\", \"ability\": \"ask\"}. "
                             "He stays. Only after he has refused (the engine records it), if "
                             "their words force, take, grab, or snatch it, emit "
                             "ability \"force\": he goes overboard and the player loses "
                             "1 Sanity. Before he has refused, force does nothing. Do not "
                             "name either ability, or that cost, in the "
                             "narration. Do not emit take for it.")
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
        if pc is not None:
            readable = []
            for obj in c.entities.values():
                if obj.kind != "object" or not self.engine._page_note(obj):
                    continue
                if not self.engine._can_read(pc, obj):
                    continue
                readable.append(f"{obj.id} ({obj.name})")
            if readable:
                lines.append(
                    "Pages they can read: " + ", ".join(readable)
                    + ". If their words read, examine, or study one of these, emit "
                    "{\"type\": \"read\", \"actor\": \"pc\", \"item\": \"<id>\"}. "
                    "Do not roll. The engine returns the page. Do not invent what it says, "
                    "and do not name a page that is not in this list."
                )
        if not threat and captain != "escaped":
            lines.append("No threat is apparent yet. Do not invent a threat the state has not shown.")
        # objectives
        if c.objectives:
            lines.append("Objectives:")
            for name, meta in c.objectives.items():
                lines.append(f"  - {name}: {meta.get('status', 'open')} — {meta.get('description', '')}")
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
        history = [self._grounded(h) for h in self.history]
        assembled = _assemble_messages(
            self._fitted(self.system), self.context_block(), history, player_text, "narrate", "")
        if assembled is not None:
            return assembled
        msgs = [{"role": "system", "content": self._fitted(self.system)}]
        msgs.append({"role": "system", "content": "GAME STATE\n" + self.context_block()})
        for h in self.history[-8:]:  # bounded window
            msgs.append(self._grounded(h))
        msgs.append({"role": "user", "content": player_text})
        return msgs

    def _decision_messages(self, player_text: str) -> list[dict]:
        """A slim message set for the decider: the closed-vocab prompt + the live
        GAME STATE (which lists the valid exits / objects / characters) + a short
        recent window + the player's line. No full in-character history — a small
        model is fast with less to read, and the engine is the source of truth, not
        recall.
        """
        history = [self._grounded(h) for h in self.history]
        assembled = _assemble_messages(
            self._fitted(self.system), self.context_block(), history, player_text,
            "decide", self._fitted(self.decision_system))
        if assembled is not None:
            return assembled
        msgs = [{"role": "system", "content": self._fitted(self.decision_system) + "\n\n"
                                     + "GAME STATE\n" + self.context_block()}]
        for h in self.history[-3:]:
            msgs.append(self._grounded(h))
        msgs.append({"role": "user", "content": player_text})
        return msgs

    def turn(self, player_text: str, *, log_player: bool = True,
             phase: str = "decide") -> ProviderResponse:
        """Run one GM turn: interpret intent, request engine actions, narrate.

        With a routed provider, ``phase`` selects the model: ``decide`` asks the
        small model for the engine actions (no narration); ``narrate`` asks the big
        model for the prose, after the engine resolves. Returns the ProviderResponse;
        the engine actions are executed by the *session* so results can be fed back.
        """
        if log_player:
            self.history.append({"role": "user", "content": player_text})
        if self.is_routed and phase == "decide":
            msgs, sys_ = self._decision_messages(player_text), self._fitted(self.decision_system)
        else:
            msgs, sys_ = self._messages(player_text), self._fitted(self.system)
        response = self.provider.chat(msgs, system=sys_, phase=phase)
        # Record the GM's narration for continuity — a decider turn writes nothing,
        # so it adds no empty assistant turn to the window.
        if (response.narration or "").strip():
            mirror = getattr(getattr(self.engine, "store", None), "mirror", None)
            response.narration = ground_text(
                self.engine.campaign, response.narration, mirror=mirror)
        if (response.narration or "").strip():
            self.history.append({"role": "assistant", "content": response.narration})
        return response

    def _grounded(self, message: dict) -> dict:
        """A history line with anything the graph cannot reach taken out.

        The player's own words stay. Only the GM's earlier lines are checked,
        so a leaked name is not fed back on the next turn.
        """
        if message.get("role") != "assistant":
            return message
        mirror = getattr(getattr(self.engine, "store", None), "mirror", None)
        return {"role": "assistant",
                "content": ground_text(
                    self.engine.campaign, message.get("content") or "", mirror=mirror)}
