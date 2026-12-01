"""The session run loop.

A session ties together the engine, the state store, the scenario, and a provider
(human or AI). One thing routes *all* state changes: ``execute_action``. Both the
human-GM mode (typed @-commands) and the AI-GM mode (fenced-JSON actions from the
model) feed the *same* interpreter, so the "engine is the source of truth"
boundary holds identically in both modes — exactly the concept's "two ways to run
a scenario, same authoring."

The slice's input is typed text. That typed text *is* the stand-in for the
commit-button on a phone (decision D-010): "say your action, commit it."
"""
from __future__ import annotations

import re
from dataclasses import dataclass, field

from .dice import DiceError
from .engine import Engine, EngineError
from .gm import GM
from .provider import (Provider, ProviderResponse, build_provider,
                       player_wants_to_look, player_wants_to_move)
from .scenario import Scenario
from .state import StateStore, Campaign


@dataclass
class TurnResult:
    player_text: str
    narration: str
    actions: list = field(default_factory=list)
    results: list = field(default_factory=list)  # engine results, incl. rejections
    rejections: list = field(default_factory=list)


# --------------------------------------------------------------------------- #
# The action interpreter — the ONLY way to change state (via the engine)
# --------------------------------------------------------------------------- #
def _consequence(results: list, rejections: list) -> str:
    """Tell the GM what the engine just resolved, so the NPC can answer it."""
    lines = ["The engine has resolved the attempt. Narrate only the consequence, "
             "in character. Do not repeat the player's words."]
    for r in results:
        if r.get("kind") == "check":
            outcome = (r.get("result") or {})
            lines.append(
                f"Check {outcome.get('ability', '')}: total {outcome.get('total')} "
                f"vs DC {outcome.get('dc')} -> "
                f"{'success' if outcome.get('success') else 'failure'}."
            )
        elif r.get("kind") == "look":
            lines.append(f"Look: {r.get('result')} — {r.get('note')}")
        elif r.get("kind") == "examine":
            lines.append(f"Examine: {r.get('note')}")
        elif r.get("kind") == "roll_round":
            pool = r.get("pool") or {}
            pool_s = ", ".join(f"{k} {v}" for k, v in sorted(pool.items())) or "no points"
            lines.append(f"Round rolled for {r.get('actor', 'pc')}: the pool is now {pool_s}.")
        elif r.get("kind") == "move":
            lines.append(f"Move: the player is now at {r.get('location')}.")
        elif r.get("kind") == "take":
            lines.append(f"Take: the player now holds {r.get('name') or r.get('item')}.")
        elif r.get("kind") == "transfer":
            lines.append(f"Transfer: {r.get('item')} moved from {r.get('from')} to {r.get('to')}.")
        elif r.get("kind") in ("damage", "heal"):
            lines.append(f"{r.get('kind').capitalize()}: the target is now at "
                         f"{r.get('new_hp')} HP.")
    for rej in rejections:
        lines.append(f"Rejected: {rej.get('reason')}")
    lines.append(
        "If this was a look, the result is success, partial, or failure. "
        "Narrate only that note. Success names the places, not every tool. "
        "Partial names only the place in the note. Failure names nothing. "
        "If the look was refused because the pool holds no Vision, narrate the "
        "round's dice and the pool, and let the fog keep what it hides. "
        "If this was an examine, narrate only what that one place held. "
        "Do not invent objects, and do not emit another look. "
        "If a Resolve check to leave with the captain succeeded, also emit "
        '{"type": "depart"}. If it failed, he refuses in his own voice. '
        "If the player is now staying without him, emit "
        '{"type": "remain"}. Do not invent a success the engine did not record.'
    )
    return " ".join(lines)


def _place_already_seen(engine: Engine, text: str) -> str | None:
    """A place the player can already see, if their words name it.

    Looking at that place is an examine, not another roll against the fog.
    """
    pc = engine.campaign.entity("pc")
    if pc is None:
        return None
    scene = engine.scene("pc")
    seen = {str(i) for i in (scene.get("features") or [])}
    if not seen:
        return None
    loc = engine.campaign.entities.get(engine.campaign.current_location)
    features = (loc.data.get("features") or []) if loc is not None else []
    low = (text or "").lower()
    for f in features:
        if str(f.get("id") or "") not in seen:
            continue
        keys = [str(f.get("id") or ""), str(f.get("name") or "")]
        keys.extend(str(w) for w in (f.get("words") or []))
        for key in keys:
            if key and re.search(rf"\b{re.escape(key.lower())}\b", low):
                return str(f.get("id"))
    return None


# Words that carry no place-specific meaning: dropping them keeps a crossing match
# to the distinctive part of a location's name (so "the old Corbitt Place" matches
# on "corbitt", and "house" never makes three floors all look like the same place).
_MOVE_STOP = {
    "the", "a", "an", "to", "of", "in", "at", "on", "up", "down", "out",
    "into", "from", "and", "or", "by", "with", "for", "old", "new",
    "house", "place",
}


def _exit_named(engine: Engine, text: str) -> str | None:
    """The one reachable exit the player's words name, if they name exactly one.

    Movement is an engine event: the model must emit a ``move``, but a small model
    narrates a crossing without emitting it. This pairs the player's intent with the
    graph — only a place the current location actually has an exit to is a candidate,
    and an ambiguous crossing (zero or two-or-more matches) is left to the engine,
    not guessed by the session.
    """
    low = re.sub(r"[^a-z0-9]+", " ", (text or "").lower()).strip()
    if not low:
        return None
    current = engine.campaign.current_location
    here = engine.campaign.entities.get(current) if current else None
    exits = (here.data.get("exits") if here is not None else None) or []
    matched: list[str] = []
    for dest_id in exits:
        dest = engine.campaign.entities.get(dest_id)
        if dest is None or dest_id == current:
            continue
        raw = re.split(r"[^a-z0-9]+", f"{dest_id} {dest.name or ''}".lower())
        toks = {t for t in raw if t and t not in _MOVE_STOP}
        if not toks:
            continue
        if any(re.search(rf"\b{re.escape(t)}\b", low) for t in toks):
            if dest_id not in matched:
                matched.append(dest_id)
    return matched[0] if len(matched) == 1 else None


def execute_action(spec: dict, engine: Engine) -> dict:
    """Run one action spec through the engine. Returns a result dict.

    A spec that breaks the rules raises an :class:`EngineError` (caught by the
    caller), which is how a rejected action is surfaced *without* changing state.
    """
    t = spec.get("type")
    if t == "roll":
        r = engine.roll(spec.get("formula", "1d20"), actor=spec.get("actor", "gm"),
                        purpose=spec.get("purpose"))
        return {"ok": True, "kind": "roll", "formula": r.formula, "total": r.total,
                "dice": r.dice}
    if t == "check":
        if getattr(engine.campaign, "ruleset", "") == "coc7":
            o = engine.coc_check(
                spec["actor"], spec["ability"],
                difficulty=spec.get("difficulty") or "regular",
                bonus=int(spec.get("bonus") or 0),
                penalty=int(spec.get("penalty") or 0),
                purpose=spec.get("purpose"),
            )
        else:
            difficulty = str(spec.get("difficulty") or "").lower()
            named = {"easy": "dc_easy", "medium": "dc_medium", "hard": "dc_hard"}
            if difficulty in named and spec.get("dc") is None:
                dc = int(engine._rules().get(named[difficulty], 15))
            else:
                dc = int(spec["dc"])
            o = engine.ability_check(spec["actor"], spec["ability"], dc,
                                     formula=spec.get("formula", "1d20"),
                                     purpose=spec.get("purpose"))
        out = o.to_dict()
        out["ability"] = spec["ability"]  # the skill/characteristic rolled, for the readout
        return {"ok": True, "kind": "check", "result": out}
    if t == "attack":
        o = engine.attack(spec["actor"], spec["target"],
                          damage_formula=spec.get("damage"), purpose=spec.get("purpose"))
        return {"ok": True, "kind": "attack", "result": o.to_dict()}
    if t == "damage":
        new = engine.apply_damage(spec["target"], int(spec["amount"]), source=spec.get("source"))
        return {"ok": True, "kind": "damage", "new_hp": new}
    if t == "heal":
        new = engine.heal(spec["target"], int(spec["amount"]), source=spec.get("source"))
        return {"ok": True, "kind": "heal", "new_hp": new}
    if t == "roll_round":  # dicebound: roll the actor's dice into a fresh pool
        actor = spec.get("actor", "pc")
        pool = engine.roll_round(actor, purpose=spec.get("purpose"))
        # The pool is what the engine returns; the per-die faces live in the
        # roll_round result it just recorded. Pass them through so a phone (or the
        # GM) can show *which* faces landed, not just the totals.
        shown = (engine.last_result or {}).get("shown") or []
        return {"ok": True, "kind": "roll_round", "actor": actor,
                "pool": pool, "shown": shown}
    if t == "use_ability":  # dicebound: play a card by spending its dice-cost
        # Flattened (not nested under "result"): the engine's payload already carries
        # "kind": "use_ability", and a phone UI wants the gate/effect at the top level.
        r = engine.use_ability(spec["actor"], spec["item"], spec["ability"],
                               target=spec.get("target"), purpose=spec.get("purpose"),
                               spend=spec.get("spend"))
        return {"ok": True, **r}
    if t == "equip":  # dicebound: ready an item into one of two hands (D-019)
        r = engine.equip(spec.get("actor", "pc"), spec["item"], replace=spec.get("replace"))
        return {"ok": True, **r}
    if t == "unequip":  # dicebound: stow a hand item back into the pack
        r = engine.unequip(spec.get("actor", "pc"), spec["item"])
        return {"ok": True, **r}
    if t == "strike":  # dicebound: a bare-fisted attack, 1 Brawn or 1 Finesse
        r = engine.strike(spec.get("actor", "pc"), spec["target"],
                          attribute=spec.get("attribute"), purpose=spec.get("purpose"))
        return {"ok": True, **r}
    if t == "improvise":  # dicebound: grab a room object and use it this round
        r = engine.improvise(spec.get("actor", "pc"), spec["item"],
                             ability=spec.get("ability"), target=spec.get("target"),
                             purpose=spec.get("purpose"), spend=spec.get("spend"))
        return {"ok": True, **r}
    if t == "depart":  # the captain takes the player off, because the talk earned it
        r = engine.depart(spec.get("actor", "pc"))
        return {"ok": True, **r}
    if t == "remain":  # the player stays; the captain casts off and the threat wakes
        r = engine.remain(spec.get("actor", "pc"))
        return {"ok": True, **r}
    if t == "look":  # spend Vision to notice what the fog is hiding
        r = engine.look(spec.get("actor", "pc"))
        return {"ok": True, **r}
    if t == "examine":  # one place the player can already see; no second Vision roll
        r = engine.examine(spec.get("actor", "pc"), spec.get("feature", ""))
        return {"ok": True, **r}
    if t == "talk":  # speak with the captain before the dock turns hostile
        r = engine.talk(spec.get("actor", "pc"), spec.get("topic", "ask"))
        return {"ok": True, **r}
    if t == "take":  # pick up an object lying in the current location
        card = engine.take(spec.get("actor", "pc"), spec.get("item", ""))
        return {"ok": True, "kind": "take", "actor": spec.get("actor", "pc"),
                "item": card.get("id"), "name": card.get("name")}
    if t == "set_dice":
        forged = engine.set_dice(spec.get("actor", "pc"), spec.get("dice") or [])
        return {"ok": True, "kind": "dice_forged", **forged}
    if t == "accept_dice":
        kept = engine.accept_dice(spec.get("actor", "pc"))
        return {"ok": True, "kind": "dice_kept", **kept}
    if t == "set_vitals":  # dicebound: the 25-point HP/Sanity split (D-020)
        chosen = engine.set_vitals(spec.get("actor", "pc"),
                                   spec.get("hp"), spec.get("sanity"))
        return {"ok": True, "kind": "vitals_chosen", **chosen}
    if t == "level_up":  # spend the 5 points a new level grants
        gained = engine.level_up(spec.get("actor", "pc"),
                                 spec.get("hp_points", 0), spec.get("sanity_points", 0))
        return {"ok": True, "kind": "level_up", **gained}
    if t == "react":  # dicebound: spend a reaction die against the pending attack
        pending = engine.react(spec.get("actor", "pc"), spec.get("reaction", ""))
        return {"ok": True, "kind": "react", "reaction": spec.get("reaction"),
                "pending_attack": pending}
    if t == "resolve":  # dicebound: commit the pending enemy attack
        r = engine.resolve_pending(spec.get("actor", "pc"))
        return {"ok": True, **r}
    if t == "transfer":
        ok = engine.transfer_item(spec["from"], spec["to"], spec["item"])
        return {"ok": ok, "kind": "transfer", "from": spec["from"], "to": spec["to"], "item": spec["item"]}
    if t == "objective":
        engine.set_objective(spec["name"], spec.get("status", "in_progress"),
                             **{k: v for k, v in spec.items() if k not in ("type", "name", "status")})
        return {"ok": True, "kind": "objective", "name": spec["name"]}
    if t == "move":
        dest = engine.set_location(spec["location"])
        return {"ok": True, "kind": "move", "location": dest}
    if t == "condition":
        if spec.get("add"):
            engine.add_condition(spec["target"], spec["add"])
        elif spec.get("remove"):
            engine.clear_condition(spec["target"], spec["remove"])
        return {"ok": True, "kind": "condition"}
    if t == "fact":
        engine.record_fact(spec.get("kind", "world"), spec["text"], spec.get("known_by"))
        return {"ok": True, "kind": "fact"}
    raise EngineError(f"Unknown action type: {t!r}")


# --------------------------------------------------------------------------- #
# Human-GM input parsing: @-commands + free narration
# --------------------------------------------------------------------------- #
_CMD_RE = re.compile(r"^@(\w+)\s*(.*)$")


def parse_human_commands(text: str) -> tuple[str, list[dict]]:
    """Parse a human-GM line into (narration, action specs).

    Lines starting with @ are engine actions; everything else is free narration
    the human GM is reading aloud. This is the typed stand-in for the commit
    button + the DM reading their text aloud.
    """
    actions: list[dict] = []
    narration_lines: list[str] = []
    for raw in text.splitlines():
        line = raw.strip()
        if not line:
            continue
        m = _CMD_RE.match(line)
        if not m:
            narration_lines.append(line)
            continue
        name, rest = m.group(1), m.group(2).strip()
        spec = {"type": name}
        if rest:
            # simple "key=value key=value" args, plus a few positional conveniences
            for tok in rest.replace("=", " ").split():
                if re.match(r"^-?\d+(?:\.\d+)?$", tok):
                    spec["_pos"] = spec.get("_pos", []) + [tok]
                else:
                    spec.setdefault("_words", []).append(tok)
        actions.append(_normalize_command(name, spec))
    return "\n".join(narration_lines), actions


def _normalize_command(name: str, spec: dict) -> dict:
    """Turn a parsed @command into an action spec the interpreter understands."""
    words = spec.get("_words", [])
    nums = [float(x) for x in spec.get("_pos", [])]
    ints = [int(x) for x in nums]
    if name == "roll":
        # join the word + number tokens into a single formula, e.g. "1d20+3"
        parts = words + [f"{int(n)}" if isinstance(n, float) and n.is_integer() else str(n)
                         for n in nums]
        formula = " ".join(parts) or "1d20"
        return {"type": "roll", "formula": formula}
    if name == "check":
        # @check <actor> <ability> <dc>
        actor = words[0] if len(words) >= 1 else "pc"
        ability = words[1] if len(words) >= 2 else "WIS"
        dc = ints[0] if ints else 15
        return {"type": "check", "actor": actor, "ability": ability, "dc": dc}
    if name == "attack":
        return {"type": "attack", "actor": words[0] if words else "pc",
                "target": words[1] if len(words) >= 2 else "enemy"}
    if name in ("damage", "heal"):
        return {"type": name, "target": words[0] if words else "enemy",
                "amount": ints[0] if ints else 0}
    if name == "transfer":
        # @transfer <from> <to> <item...>
        frm = words[0] if len(words) >= 1 else "pc"
        to = words[1] if len(words) >= 2 else "npc"
        item = " ".join(words[2:]) if len(words) >= 3 else (ints[0] if ints else "")
        return {"type": "transfer", "from": frm, "to": to, "item": str(item)}
    if name == "objective":
        status = "complete" if words and words[0] in ("done", "complete", "closed") else "in_progress"
        name2 = " ".join(words[1:]) if status == "complete" else " ".join(words)
        return {"type": "objective", "name": name2 or "objective", "status": status}
    if name == "move":
        return {"type": "move", "location": " ".join(words) or "somewhere"}
    if name == "round":  # dicebound: roll the actor's dice (default the single PC)
        return {"type": "roll_round", "actor": words[0] if words else "pc"}
    if name == "use":  # dicebound: @use <item> <ability> [target]
        item = words[0] if words else ""
        ability = words[1] if len(words) >= 2 else ""
        target = " ".join(words[2:]) if len(words) >= 3 else None
        return {"type": "use_ability", "actor": "pc", "item": item, "ability": ability, "target": target}
    if name == "take":  # dicebound: @take <item>
        return {"type": "take", "actor": "pc", "item": " ".join(words)}
    if name == "react":  # dicebound: @react <reaction>  (block / dodge / cover)
        return {"type": "react", "actor": "pc", "reaction": words[0] if words else ""}
    if name == "resolve":  # dicebound: commit the pending enemy attack
        return {"type": "resolve", "actor": "pc"}
    return {"type": name}


# --------------------------------------------------------------------------- #
# The session
# --------------------------------------------------------------------------- #
class Session:
    def __init__(self, scenario: Scenario, engine: Engine, *, provider: Provider | None = None,
                 manual: bool = False, out=None, gm: "GM | None" = None) -> None:
        self.scenario = scenario
        self.engine = engine
        self.manual = manual
        self.out = out or (lambda *a, **k: None)
        self.provider = provider
        self.gm = gm
        self.turns: list[TurnResult] = []
        if not manual and provider is not None and gm is None:
            self.gm = GM(scenario, engine, provider)

    # -- opening --
    def intro(self) -> str:
        """The opening narration a participant reads aloud."""
        return (self.scenario.setup or f"{self.scenario.title}. The group gathers. "
                f"You are at {self.scenario.starting_location}. What do you do?").strip()

    def _needs_round_roll(self, actor: str) -> bool:
        """Whether ``actor`` has not rolled this round and a roll is lawful.

        A pending attack bars a fresh roll (the player defends with what is left
        of the pool), and a live pool means the round has already been paid for.
        The per-round pool is a *dicebound* economy: a diceless actor (a CoC
        investigator, who has no dice) never rolls a round — its actions cost
        nothing, and a roll would be a spurious empty event the AI GM would
        otherwise inject before every cost-free play.
        """
        ent = self.engine.campaign.entity(actor)
        if ent is None or not ent.alive():
            return False
        if ent.data.get("pending_attack"):
            return False
        if not ent.data.get("dice"):
            return False
        return not ent.data.get("pool")

    def _actor_can_look(self, actor: str) -> bool:
        """Whether ``actor`` can spend a Vision die to look.

        'look' is a dicebound economy: it spends a Vision die from the per-round
        pool. A diceless actor (a CoC investigator, who has no dice) has no pool,
        so 'look around' is the Keeper's narration or a Skill check — never a Vision
        roll the engine would reject as 'missing Vision'.
        """
        ent = self.engine.campaign.entity(actor)
        return bool(ent and (ent.data.get("dice") or ent.data.get("pool")))

    # -- one turn --
    def turn(self, player_text: str, *, log_player: bool = True) -> TurnResult:
        """Process one player utterance. In manual mode the human types @commands;
        in AI mode the GM interprets intent and proposes actions.
        """
        actions: list[dict] = []
        narration = ""

        if self.manual:
            narration, actions = parse_human_commands(player_text)
        else:
            assert self.gm is not None, "AI mode needs a GM/provider"
            resp = self.gm.turn(player_text, log_player=log_player)
            narration = resp.narration
            actions = list(resp.actions)

        # Looking is an engine roll, not a sentence the model may invent. If the
        # player tried to see and the model forgot the action, roll anyway.
        injected_look = False
        named = _place_already_seen(self.engine, player_text)
        if named and not self.manual:
            # A named place turns a forgotten look into an examine — but only when
            # the GM proposed no other action. "Study the diaries" is a card play,
            # not a second look at the cupboard; a word match alone must not inject
            # an action on top of the model's own.
            looks = [a for a in actions if a.get("type") == "look"]
            if looks:
                actions = [a for a in actions if a.get("type") != "look"]
                actions.append({"type": "examine", "actor": "pc", "feature": named})
            elif not actions:
                actions.append({"type": "examine", "actor": "pc", "feature": named})
        elif (not self.manual and player_wants_to_look(player_text)
                and not any(a.get("type") == "look" for a in actions)
                and self._actor_can_look("pc")):
            actions.append({"type": "look", "actor": "pc"})
            injected_look = True

        # Movement is an engine event: the model must emit a `move`, but a small
        # model narrates a crossing without emitting it. When the player's words
        # name one reachable exit and the model offered no move, inject it so the
        # world cannot be stalled by a silent narration. The engine stays the source
        # of truth — an unreachable destination is rejected by set_location, never
        # forced, and the move is prepended so the player arrives before any other
        # action the model proposed this turn.
        injected_move = False
        if (not self.manual and not any(a.get("type") == "move" for a in actions)
                and player_wants_to_move(player_text)):
            dest = _exit_named(self.engine, player_text)
            if dest and dest != self.engine.campaign.current_location:
                actions = [{"type": "move", "actor": "pc", "location": dest}] + actions
                injected_move = True

        # dicebound: the pool is rolled per round, not assumed. The state tells the
        # GM "(empty — roll_round first)" and a small local model still spends a
        # pool that was never rolled, so the session guarantees the preamble: if a
        # proposed action spends the pool and the actor has not rolled this round,
        # roll first. The roll is an ordinary engine event (recorded, shown). It
        # never *re-rolls* an existing pool — "cannot afford" is a game state, not
        # a bookkeeping failure.
        if not self.manual and not any(a.get("type") == "roll_round" for a in actions):
            spending = {a.get("actor", "pc") for a in actions
                        if a.get("type") in ("look", "use_ability", "react",
                                             "strike", "improvise")}
            rolls = [{"type": "roll_round", "actor": actor,
                      "purpose": "the round this action belongs to"}
                     for actor in sorted(spending) if self._needs_round_roll(actor)]
            if rolls:
                actions = rolls + actions

        results: list[dict] = []
        rejections: list[dict] = []

        def _run(specs: list) -> None:
            for spec in specs:
                try:
                    results.append(execute_action(spec, self.engine))
                except EngineError as e:
                    # Rejected action: the world is unchanged. Surface it for narration.
                    rejections.append({"action": spec, "reason": str(e)})
                except (KeyError, DiceError) as e:
                    rejections.append({"action": spec, "reason": f"bad action: {e}"})

        _run(actions)
        # A check or a look is unresolved fiction until the GM hears the result
        # and answers in character. One follow-up, so this cannot loop.
        looked = any(r.get("kind") == "look" for r in results)
        look_refused = any((rj.get("action") or {}).get("type") == "look"
                           for rj in rejections)
        # A state-changing action the model narrated in silence (a bare move, a bare
        # pickup) still needs a voice: the GM narrates the crossing the engine just
        # recorded. This is what turns a one-line JSON action into a scene.
        silent = any(r.get("ok") for r in results) and not (narration or "").strip()
        if not self.manual and (
                any(r.get("kind") in ("check", "look", "examine") for r in results)
                or look_refused or silent or injected_move):
            follow = self.gm.turn(_consequence(results, rejections), log_player=False)
            follow_text = follow.narration or ""
            if looked:
                # The model's reply was a guess. Keep only the scene it set
                # before the action, then the line that follows the real roll.
                prefix = "" if injected_look else narration
                narration = "\n\n".join(p for p in (prefix, follow_text) if p).strip()
            elif injected_move:
                # The model narrated a crossing without emitting the move; its line was
                # a guess about a crossing the engine did not perform. Discard it and
                # keep only the line that follows the engine's authoritative arrival.
                narration = follow_text.strip()
            elif follow_text:
                narration = (narration + "\n\n" + follow_text).strip()
            actions = actions + list(follow.actions)
            _run([a for a in follow.actions if a.get("type") in ("depart", "remain")])

        tr = TurnResult(player_text=player_text, narration=narration, actions=actions,
                        results=results, rejections=rejections)
        self.turns.append(tr)
        return tr

    def run_turns(self, inputs: list[str]) -> list[TurnResult]:
        """Non-interactive run (for tests and demos)."""
        for text in inputs:
            self.turn(text)
        return self.turns

    def interactive(self, *, max_turns: int | None = None) -> None:
        """Interactive loop. Ctrl-D / 'end' stops."""
        self.out(self.intro())
        self.out("Type the player's words/actions. In manual mode, prefix engine "
                 "actions with @ (e.g. @attack ashward, @check pc WIS 15). "
                 "Type 'end' to stop, or 'save' to persist.")
        n = 0
        while True:
            try:
                line = input(">>> ").strip()
            except (EOFError, KeyboardInterrupt):
                break
            if not line:
                continue
            if line.lower() in ("end", "quit", "exit"):
                break
            if line.lower() == "save":
                self.engine.store.save(self.engine.campaign) if self.engine.store else None
                self.out(f"[saved campaign {self.engine.campaign.id}]")
                continue
            tr = self.turn(line)
            if tr.narration:
                self.out(tr.narration)
            for r in tr.rejections:
                self.out(f"[the engine rejected: {r['reason']}]")
            for r in tr.results:
                if r.get("ok") is not False:
                    self.out(f"[engine: {r}]")
            n += 1
            if max_turns and n >= max_turns:
                break
