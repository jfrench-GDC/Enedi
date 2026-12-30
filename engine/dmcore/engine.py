"""The authoritative game engine.

THE PRINCIPLE
-------------
The engine is the **source of truth**. The AI DM (or a human GM) *proposes*
actions; the engine validates them, resolves them through the rules, and records
the result. **No state is ever mutated outside the engine**, and an action that
breaks the rules is *rejected* and leaves the world unchanged.

This is what lets players trust the system: a dice roll, a piece of damage, an
item handed over, or an objective completed are all decided here, not "remembered"
by the language model. The model can suggest; only the engine can commit.
"""
from __future__ import annotations

import functools
import re
from copy import deepcopy
from dataclasses import replace

from .dice import (
    ATTRIBUTES, FACE_CAP, FACE_POINT_BOSS, FACE_POINT_CHECK, FACE_POINT_COMBAT,
    MAX_DICE, QUILP_SEED_POINTS, STARTING_DICE, Die, DiceError, Roller, normalise_face,
    parse_formula, proficiency_from_dice, validate_character_dice, conform_dice,
    dice_shape, allowed_attributes, canonical_attribute, roller_from_campaign,
)
from .gate import EXCESS_CAP, Gate, modifier_for
from . import attacks as attacks_mod
from . import clocks as clocklib
from . import environment
from . import kernels
from . import rules
from . import world as worlds
from .rulings import VERB_ALIASES, die_kind, normalize_verb_phase
from .scenario import sound_from_map
from .state import (
    Campaign, StateStore, Entity, RollRecord, EventRecord, KERNEL_ACTOR_KINDS, new_id, now,
)


# --------------------------------------------------------------------------- #
# Errors — each is a *rejected* action, surfaced to the GM so they can narrate it
# --------------------------------------------------------------------------- #
class RollParked(Exception):
    """The seated command stopped at a persisted waiting_roll."""


def _storyteller_spec(tuned: dict) -> dict:
    """The authored Storyteller knobs, with classic defaults when a key is absent."""
    again = tuned.get("again")
    again = int(again) if again not in (None, "", False, 0) else None
    if again is not None:
        again = max(2, min(10, again))
    if "ones_cancel" in tuned:
        ones_cancel = bool(tuned.get("ones_cancel"))
    else:
        ones_cancel = again is None
    if "botch" in tuned:
        botch = bool(tuned.get("botch"))
    else:
        botch = bool(ones_cancel) and again is None
    health = tuned.get("health") if isinstance(tuned.get("health"), list) else None
    return {
        "difficulty": int(tuned.get("difficulty", 6) or 6),
        "again": again,
        "ones_cancel": ones_cancel,
        "botch": botch,
        "marginal_at": int(tuned.get("marginal_at", 1) or 1),
        "complete_at": int(tuned.get("complete_at", 3) or 3),
        "exceptional_at": int(tuned.get("exceptional_at", 5) or 5),
        "willpower_gain": max(0, int(tuned.get("willpower_gain", 1) or 0)),
        "health": health,
        "soak": str(tuned.get("soak") or "Stamina"),
        "attack_attribute": str(tuned.get("attack_attribute") or "Strength"),
        "attack_ability": str(tuned.get("attack_ability") or "Brawl"),
    }


def _refusal(exc, ent) -> str:
    """Name the actor in a check program's own refusal, without its step name."""
    return re.sub(r"^\w+: Actor ", f"{ent.name} ", str(exc))


def _storyteller_faces(engine, pool_n: int, again) -> list[int]:
    """Roll a d10 pool, exploding each face at or over ``again``."""
    faces: list[int] = []
    remaining = max(0, int(pool_n))
    guard = 0
    while remaining > 0 and guard < 80:
        face = int(engine.roller.roll("1d10").dice[0])
        faces.append(face)
        remaining -= 1
        guard += 1
        if again is not None and face >= again:
            remaining += 1
    return faces


def _rating(ent, name: str):
    """A named rating on an actor: skill, characteristic, action, attribute, pool, or rank."""
    key = str(name or "").strip().lower()
    if not key:
        return None
    tables = [
        ent.data.get("skills") or {},
        ent.data.get("characteristics") or {},
        ent.data.get("actions") or {},
        ent.data.get("attributes") or {},
        ent.data.get("stats") or {},
        ent.data.get("effort") or {},
        ent.data.get("modifiers") or {},
        ent.data.get("pools") or {},
        ent.data.get("ranks") or {},
        ent.data.get("investigative") or {},
        ent.data.get("general") or {},
        ent.data.get("abilities") or {},
    ]
    if key in ("luck",):
        tables.append({"luck": ent.data.get("luck")})
    if key in ("san", "sanity"):
        tables.append({"sanity": ent.data.get("sanity"), "san": ent.data.get("sanity")})
    for table in tables:
        if not isinstance(table, dict):
            continue
        for label, value in table.items():
            if str(label).strip().lower() == key and value is not None and value != "":
                try:
                    return int(value)
                except (TypeError, ValueError):
                    continue
    # Full sheets name specialities ("Fighting (Brawl)", "Knowledge (arcana)"); a
    # check may name either half. The best matching rating wins.
    best = None
    for table in tables[:1] + tables[-1:]:
        if not isinstance(table, dict):
            continue
        for label, value in table.items():
            text = str(label).strip().lower()
            if "(" not in text or not text.endswith(")"):
                continue
            head, spec = (part.strip() for part in text[:-1].split("(", 1))
            if key not in (head, spec) and key != f"{head} {spec}":
                continue
            try:
                number = int(value)
            except (TypeError, ValueError):
                continue
            best = number if best is None else max(best, number)
    return best


def _matched_key(table, name: str) -> str:
    """The sheet key that a case-insensitive rating lookup would read."""
    want = str(name or "").strip().lower()
    if isinstance(table, dict) and want:
        for label in table:
            if str(label).strip().lower() == want:
                return label
    return str(name or "")


def _whole_number(value, label: str) -> int:
    """A leftover input as an integer. Invalid text is a rules refusal."""
    if value in (None, ""):
        return 0
    try:
        return int(value)
    except (TypeError, ValueError) as exc:
        raise EngineError(f"{label} must be a whole number") from exc


def _legacy_stress_track(spec: dict) -> str:
    """The named stress track on an unpinned Fate leftover. Default stays physical."""
    track = str(spec.get("track") or "physical_stress").strip() or "physical_stress"
    if track not in ("physical_stress", "mental_stress"):
        raise EngineError("that track is not a stress track")
    return track


class EngineError(Exception):
    """Base class for a rejected / illegal action.

    ``str(err)`` is the logged reason; :attr:`player_message` is what the table
    shows the player.
    """

    @property
    def player_message(self) -> str:
        return _plain_sentence(str(self))


def _plain_sentence(text: str) -> str:
    text = str(text or "").strip()
    if not text:
        return "That can't be done right now."
    text = text[0].upper() + text[1:]
    return text if text[-1] in ".!?" else text + "."


def player_rejection(error) -> str:
    """The plain-language line for a refused action (an error or a logged reason)."""
    if isinstance(error, EngineError):
        return error.player_message
    return _plain_sentence(str(error or ""))


class EntityNotFoundError(EngineError):
    pass


class InsufficientPossessionError(EngineError):
    """Raised when transferring an item the source does not have."""

    def __init__(self, source: str, item: str) -> None:
        if str(source) == "pc":
            msg = f"You do not have {item!r}"
        else:
            msg = f"{source!r} does not have {item!r}"
        super().__init__(msg)
        self.source = source
        self.item = item


class TargetDownError(EngineError):
    pass


class NotHereError(EngineError):
    """The item is not lying in the actor's current location."""

    def __init__(self, item: str) -> None:
        super().__init__(f"{item!r} is not here to take")
        self.item = item


def _you(actor: str) -> bool:
    """The player is addressed as you. A rejection must not say 'pc'."""
    return str(actor) == "pc"


class ItemNotFoundError(EngineError):
    """The actor does not hold the card in their hand."""

    def __init__(self, actor: str, item: str) -> None:
        if _you(actor):
            msg = f"You do not have {item!r} in hand"
        else:
            msg = f"{actor!r} does not have {item!r} in hand"
        super().__init__(msg)
        self.actor = actor
        self.item = item


class AbilityNotFoundError(EngineError):
    """The held card has no such ability."""

    def __init__(self, actor: str, item: str, ability) -> None:
        holder = "you" if _you(actor) else f"{actor!r}"
        super().__init__(f"{item!r} (held by {holder}) has no ability {ability!r}")
        self.actor = actor
        self.item = item
        self.ability = ability


class UnaffordableError(EngineError):
    """The actor's rolled pool cannot cover the ability's dice cost."""

    def __init__(self, actor: str, item: str, ability, missing: list) -> None:
        who = "You" if _you(actor) else f"{actor!r}"
        super().__init__(f"{who} cannot afford {ability!r} on {item!r}: "
                         f"missing {', '.join(missing)}")
        self.actor = actor
        self.item = item
        self.ability = ability
        self.missing = missing

    @property
    def player_message(self) -> str:
        # Dice faces, not light: a lantern eases the DC but never adds a Vision die.
        faces = " or ".join(str(m) for m in self.missing) or "the right face"
        if self.ability == "look":
            return (f"None of your dice show {faces} this round, so you can't look "
                    f"harder yet. Roll the next round to try again.")
        return (f"Your dice this round don't cover the {faces} that needs. "
                f"Roll the next round to try again.")


class ActorDownError(EngineError):
    """A downed or dead entity cannot act."""

    def __init__(self, actor: str, *, dead: bool = False) -> None:
        if _you(actor):
            msg = "You are dead" if dead else "You are down and cannot act"
        else:
            msg = f"{actor!r} is dead" if dead else f"{actor!r} is down and cannot act"
        super().__init__(msg)
        self.actor = actor
        self.dead = dead


class PendingAttackError(EngineError):
    """An enemy attack is unresolved; react or take it before acting again."""

    def __init__(self, actor: str) -> None:
        if _you(actor):
            msg = "You have an incoming attack to resolve first"
        else:
            msg = f"{actor!r} has an incoming attack to resolve first"
        super().__init__(msg)
        self.actor = actor


class CombatLockError(EngineError):
    """A non-combat verb was tried while a foe is on the actor (D-033)."""

    def __init__(self, actor: str, verb: str, foes: list) -> None:
        names = [str(n) for n in foes if str(n)]
        if not names:
            who = "the fight is on"
        else:
            shown = [n if n.lower().startswith("the ") else "the " + n for n in names]
            if len(shown) == 1:
                who = f"{shown[0]} is on you"
            else:
                who = f"{', '.join(shown[:-1])} and {shown[-1]} are on you"
        if not _you(actor):
            who = who.replace(" on you", f" on {actor!r}")
        super().__init__(f"Not while {who}")
        self.actor = actor
        self.verb = verb
        self.foes = names


class KnifeNotMentionedError(EngineError):
    """The knife was asked for (or forced) before the skiffman ever mentioned it (D-035)."""

    def __init__(self, who: str = "The Skiffman") -> None:
        super().__init__(f"{who} hasn't mentioned a knife")
        self.who = who


def _phased(verb: str):
    """Tag an engine verb with its phase name. Refused if the table says ``noncombat``
    and the actor is in combat. Verbs the table does not list stay open."""
    def deco(fn):
        @functools.wraps(fn)
        def wrapper(self, *args, **kwargs):
            actor = args[0] if args else kwargs.get("actor", "pc")
            self._require_phase(actor, verb)
            return fn(self, *args, **kwargs)
        wrapper.phase_verb = verb
        return wrapper
    return deco


class NoPendingAttackError(EngineError):
    """There is no incoming attack to react to or resolve."""

    def __init__(self, actor: str) -> None:
        if _you(actor):
            msg = "You have no incoming attack"
        else:
            msg = f"{actor!r} has no incoming attack"
        super().__init__(msg)
        self.actor = actor


class ReactionError(EngineError):
    """An unknown, already-used, or malformed defence reaction."""


class ReactionSpentError(ReactionError):
    """No reaction may be tried: the round's allowance is spent, or the last one failed (D-038).

    ``kind`` is ``"spent"`` (the per-round limit is reached) or ``"failed"`` (this
    blow is already landing because the reaction against it failed). A refusal costs
    nothing and changes nothing.
    """

    def __init__(self, actor: str, limit: "int | None", message: str,
                 kind: str = "spent") -> None:
        super().__init__(message)
        self.actor = actor
        self.limit = limit
        self.kind = kind


class NotInHandError(EngineError):
    """In combat, the card is in the pack — not in a hand the actor can reach."""

    def __init__(self, actor: str, item: str) -> None:
        if _you(actor):
            msg = f"You are in combat; {item!r} is in the pack, not in hand"
        else:
            msg = f"{actor!r} is in combat; {item!r} is in the pack, not in hand"
        super().__init__(msg)
        self.actor = actor
        self.item = item


class HandNotReadyError(EngineError):
    """The card was readied this round; it becomes active next round."""

    def __init__(self, actor: str, item: str) -> None:
        super().__init__(f"{item!r} was just readied; it becomes active next round")
        self.actor = actor
        self.item = item


# Two active hands: a card must be readied into one to be played in combat (D-019).
HAND_SLOTS = 2

# Nightmare/Dicebound vitality budget (D-020): a level-1 character splits 25
# points between body (HP) and mind (Sanity). Every level adds 5 more to split.
STARTING_VITALS = 25
VITALS_PER_LEVEL = 5


def vitals_budget(level: int, *, starting: int | None = None, per_level: int | None = None) -> int:
    """The HP + Sanity budget for a character at ``level`` (1-based)."""
    start = STARTING_VITALS if starting is None else int(starting)
    step = VITALS_PER_LEVEL if per_level is None else int(per_level)
    return start + step * max(0, int(level or 1) - 1)


def validate_vitals(level: int, hp, sanity, *, starting: int | None = None,
                    per_level: int | None = None, min_hp: int = 1, min_sanity: int = 1) -> list[str]:
    """Check a proposed HP/Sanity split against the level's budget."""
    issues: list[str] = []
    try:
        hp_i, san_i = int(hp), int(sanity)
    except (TypeError, ValueError):
        return ["HP and Sanity must be whole numbers"]
    budget = vitals_budget(level, starting=starting, per_level=per_level)
    if hp_i < int(min_hp):
        issues.append(f"HP must be at least {int(min_hp)}")
    if san_i < int(min_sanity):
        issues.append(f"Sanity must be at least {int(min_sanity)}")
    if hp_i + san_i != budget:
        issues.append(f"HP + Sanity must equal {budget} at level {int(level or 1)}")
    return issues


# --------------------------------------------------------------------------- #
# Dicebound economy helpers (decision D-013)
# --------------------------------------------------------------------------- #
def affordability_gaps(pool: dict, cost: dict) -> list:
    """Human-readable list of attribute-points the pool lacks, e.g. ``['Finesse x1']``.

    The pool and the cost are both multisets of attribute-points. A gap is any
    attribute the cost wants more of than the pool holds. Empty means the cost is
    covered — the action is *affordable*.
    """
    gaps = []
    for attr, n in (cost or {}).items():
        have = pool.get(attr, 0)
        if have < n:
            gaps.append(f"{attr} x{n - have}")
    return gaps


def find_ability(card, ability):
    """Find an ability on a held card by name or id. Returns the ability dict or None.

    Card abilities live under the card's ``abilities`` list, each a
    ``{name/id, cost, effect, [check, fail_effect]}`` mapping.
    """
    if not isinstance(card, dict):
        return None
    want = str(ability).lower()
    for ab in card.get("abilities") or []:
        if isinstance(ab, dict):
            if str(ab.get("name", "")).lower() == want or str(ab.get("id", "")).lower() == want:
                return ab
        elif str(ab).lower() == want:
            return ab
    return None


def attack_hits(natural: int, to_hit: int, ac: int, *,
                crit: int | None = None, fumble: int | None = None) -> bool:
    """The d20-vs-AC rule, shared by immediate attacks and pending ones.

    A natural fumble always misses, a natural critical always hits, otherwise
    ``d20 + to_hit >= ac``.
    """
    if natural == (rules.FUMBLE_NATURAL if fumble is None else int(fumble)):
        return False
    if natural == (rules.CRIT_NATURAL if crit is None else int(crit)):
        return True
    return int(natural) + int(to_hit) >= int(ac)


# --------------------------------------------------------------------------- #
# The engine
# --------------------------------------------------------------------------- #
class Engine:
    def __init__(
        self,
        campaign: Campaign,
        store: "StateStore | None" = None,
        roller: "Roller | None" = None,
        persist: bool = True,
    ) -> None:
        self.campaign = campaign
        self._runtime_spec = campaign.runtime_spec()
        runtime = campaign.runtime or {}
        checks = runtime if runtime.get("kind") == "checks" else runtime.get("check")
        self._check_spec = deepcopy(checks["spec"]) if checks else None
        self._frame_pinned = self._check_spec is not None and "frame" in self._check_spec
        self._frame_program = self._check_spec.get("frame") if self._frame_pinned else None
        self._kernel_executor = runtime.get("executor") if runtime.get("kind") == "declarative" else None
        from .wave3_play import procedure_document
        self.procedure_doc = procedure_document(campaign.runtime)
        if isinstance(self.procedure_doc, dict) and self.procedure_doc.get("journeys"):
            # The pin keeps what the author wrote. The table plays it expanded.
            from . import core_bridge
            self.procedure_doc = core_bridge.journeys("expand", self.procedure_doc)
        self._quorum_protocol = kernels.quorum_protocol_for(campaign.ruleset, self._runtime_spec)
        self._kernel_spec = self._runtime_spec if self.runtime_host == kernels.HOST else None
        self.store = store
        self.roller = roller if roller is not None else roller_from_campaign(campaign)
        self.persist = persist and store is not None
        self.hold_roll_pause = False
        self.stop_at_roll_pause = False
        self._in_seated_command = False
        self._direct_native = None
        self._resume_check = None
        self._results: list[dict] = []  # most recent action results, for the GM
        # One-off migration: older saves kept a single flat scene on the character.
        # It belongs to wherever they are standing at load time.
        loc = campaign.current_location or ""
        if loc:
            for ent in campaign.entities.values():
                old = ent.data.get("scene")
                if isinstance(old, dict) and not isinstance(ent.data.get("scenes"), dict):
                    ent.data["scenes"] = {loc: ent.data.pop("scene")}
            # Standing in a place shows its open features (the barrel, the skiff).
            # The objects on them stay unseen until the player looks around. This is
            # idempotent, so a reload cannot farm the starting room; the lit-room
            # heal belongs to an actual entry (D-018).
            for ent in campaign.entities.values():
                if ent.kind == "pc":
                    self._reveal_adjacent(ent, loc)
                    self._unlock_journal(ent, on="start")
        # Structural edges, then a knows-edge for what standing here already shows.
        # Reading a pack later only walks these; it does not invent new ones.
        from .graph import index_world, sync_perception, sync_quorum
        index_world(campaign)
        sync_quorum(campaign)
        for ent in campaign.entities.values():
            if ent.kind in ("pc", "npc"):
                sync_perception(campaign, ent.id)
            if ent.kind == "pc":
                # Starting pack counts as discovered without waiting for a state poll.
                for card in (ent.inventory or []):
                    iid = str((card or {}).get("id") or "")
                    if iid:
                        self._note_discovered_item(ent, iid)
                for hid in self._hands(ent):
                    self._note_discovered_item(ent, hid)

    # -- helpers --
    def _park_roll(self, pending: dict) -> None:
        """Keep a waiting_roll on the campaign before any face is drawn."""
        from .state import new_id

        state = dict(self.campaign.procedure_state or {})
        previous = state.get("pending") if isinstance(state.get("pending"), dict) else {}
        parked = dict(pending)
        if "spec" not in parked and isinstance(previous.get("spec"), dict):
            parked["spec"] = previous["spec"]
        parked.setdefault("decision", new_id("decision"))
        parked.setdefault("draws", [])
        state["pending"] = parked
        self.campaign.procedure_state = state
        self._save()

    def finish_parked_roll(self) -> dict:
        """Draw the faces a saved waiting_roll asked for and record the outcome."""
        pending = (self.campaign.procedure_state or {}).get("pending")
        if not isinstance(pending, dict) or pending.get("kind") != "waiting_roll":
            raise EngineError("That roll is no longer waiting")
        route = pending.get("route")
        resume = pending.get("resume") if isinstance(pending.get("resume"), dict) else {}
        held = self.hold_roll_pause
        previous = getattr(self, "_in_seated_command", False)
        self.hold_roll_pause = False
        self._in_seated_command = True
        try:
            if route == "check":
                return self._finish_parked_check(pending, resume)
            if route == "kernel":
                return self._finish_parked_kernel(pending, resume)
            if route == "quorum_retrieve":
                return self._finish_parked_retrieve(pending, resume)
            if route == "procedure":
                return self._finish_parked_procedure(pending)
            if route in (
                "pinned", "attack", "react", "roll_round", "strike",
                "use_ability", "look", "improvise", "study",
            ):
                return self._finish_parked_pinned(pending, resume)
            raise EngineError("That roll is no longer waiting")
        finally:
            self.hold_roll_pause = held
            self._in_seated_command = previous

    def _clear_parked_roll(self) -> None:
        state = dict(self.campaign.procedure_state or {})
        state.pop("pending", None)
        self.campaign.procedure_state = state

    def _finish_parked_check(self, pending, resume) -> dict:
        return self._finish_parked_pinned(pending, resume)

    def _finish_parked_kernel(self, pending, resume) -> dict:
        from .core_bridge import resolve_kernel

        spec = self._kernel_spec
        action_id = resume.get("action")
        action = next((row for row in kernels.actions(spec) if row["id"] == action_id), None)
        if action is None:
            raise EngineError("Unknown action")
        ent = self._kernel_actor(resume.get("actor") or pending.get("actor"))
        target = resume.get("target")
        tgt = ent if action["target"] == "self" else self._kernel_targets(ent).get(target)
        if tgt is None:
            raise EngineError("Target is not available")
        before = resume.get("before") or {}
        sides = int(resume.get("sides") or (action.get("roll") or {}).get("sides") or 0)
        face = self.roller.roll(f"1d{sides}").total
        try:
            resolved = resolve_kernel(
                spec, action_id, ent.id, tgt.id, before, self.roller, face=face,
            )
        except ValueError as exc:
            raise EngineError(str(exc)) from exc
        participants = {ent.id: ent, tgt.id: tgt}
        fields = {"balances": kernels.STATE_FIELDS["balances"]}
        if "tracks" in spec:
            fields["tracks"] = kernels.STATE_FIELDS["tracks"]
        if "card_struggle" in spec:
            fields["hands"] = kernels.STATE_FIELDS["hands"]
        result = {"kind": "kernel_action", "actor": ent.id, "label": action["label"],
                  **{key: value for key, value in resolved.items() if key != "hands"}}
        roll = None
        if resolved["roll"] is not None:
            drawn = resolved["roll"]
            outcome = (resolved["outcome"]["id"] if "outcome" in resolved
                       else "hit" if resolved["hit"] else "miss")
            roll = RollRecord(new_id("r"), self.campaign.id, now(), ent.id,
                              f"1d{action['roll']['sides']}", drawn, [drawn],
                              purpose=action["label"], outcome=outcome)
        event = EventRecord(new_id("ev"), self.campaign.id, now(),
                            "kernel_action", deepcopy(result))
        for key, field in fields.items():
            for pid, member in participants.items():
                member.data[field] = deepcopy(resolved[key][pid])
        if roll is not None:
            self.campaign.roll_log.append(roll)
        self.campaign.event_log.append(event)
        self._clear_parked_roll()
        self._save()
        self._results.append(deepcopy(result))
        return {"ok": True, **result}

    def _finish_parked_retrieve(self, pending, resume) -> dict:
        actor = resume.get("actor") or pending.get("actor")
        self._resume_check = resume
        previous = getattr(self, "_in_seated_command", False)
        self._in_seated_command = True
        try:
            result = self.quorum_move(actor, resume.get("frame_move", "retrieve"),
                                      **resume.get("move_inputs", {}))
        finally:
            self._resume_check = None
            self._in_seated_command = previous
        self._clear_parked_roll()
        self._save()
        return {"ok": True, **result}

    def _finish_parked_procedure(self, pending) -> dict:
        from . import core_bridge
        from .procedure_play import TableRunner, _settle
        from .procedures import ProcedureError

        resume = pending.get("resume") if isinstance(pending.get("resume"), dict) else {}
        held_result = resume.get("result") if isinstance(resume.get("result"), dict) else None
        if not isinstance(held_result, dict):
            raise EngineError("That roll is no longer waiting")
        runner = TableRunner(self)
        runner.draws = list(pending.get("draws") or [])
        session = held_result.get("session") if isinstance(held_result.get("session"), dict) else {}
        session = dict(session)
        session["document"] = self.procedure_doc
        held_result = dict(held_result)
        held_result["session"] = session
        command = resume.get("command") if isinstance(resume.get("command"), dict) else None
        if not isinstance(command, dict) or not command.get("type"):
            raise EngineError("That roll is no longer waiting")
        try:
            result = core_bridge._supply_faces(
                held_result, self.roller, command, list(runner.draws),
            )
        except ProcedureError as exc:
            raise EngineError(str(exc)) from exc
        row = runner.procedures.get(pending.get("name")) or {
            "id": pending.get("name"), "label": pending.get("name"),
        }
        public = _settle(
            self, runner, row, pending.get("actor"), result, core_bridge.RUST,
            command=command,
        )
        return {"ok": True, **public}

    def _finish_parked_pinned(self, pending, resume) -> dict:
        from .session import _execute_action_body

        spec = pending.get("spec") if isinstance(pending.get("spec"), dict) else None
        if not isinstance(spec, dict):
            raise EngineError("That roll is no longer waiting")
        from .dicebound_play import owns
        if owns(spec, self):
            # Rust refuses a new play while a pause is open. The caller puts this
            # pause back if the finish fails.
            self._clear_parked_roll()
        self._resume_check = resume
        previous = getattr(self, "_in_seated_command", False)
        self._in_seated_command = True
        try:
            result = _execute_action_body(spec, self)
        finally:
            self._resume_check = None
            self._in_seated_command = previous
        self._clear_parked_roll()
        self._save()
        return result

    def _open_pause(self):
        state = self.campaign.procedure_state if isinstance(self.campaign.procedure_state, dict) else {}
        pending = state.get("pending")
        return pending if isinstance(pending, dict) else None

    def _direct_seated(self, spec: dict, restore):
        """Run a direct engine call through the seated command path."""
        from .session import execute_action

        held = getattr(self, "_direct_native", None)
        self._direct_native = None
        try:
            result = execute_action(spec, self)
            if self._direct_native is not None:
                return self._direct_native
            return restore(result)
        finally:
            self._direct_native = held

    def _outcome_from_check(self, result: dict):
        from .engines.common import Outcome

        payload = dict(result.get("result") or {})
        payload.pop("ability", None)
        core = {}
        for key in ("success", "natural", "total", "modifier", "difficulty", "level", "margin"):
            if key in payload:
                core[key] = payload.pop(key)
        payload.pop("dc", None)
        return Outcome(detail=payload, **core)

    def _attack_from_result(self, result: dict):
        row = result.get("result") if isinstance(result.get("result"), dict) else result
        natural = int(row.get("natural") or row.get("roll") or 0)
        hit = bool(row.get("hit"))
        damage = row.get("damage")
        if damage is None:
            damage = 1 if hit else 0
        return rules.AttackOutcome(
            natural=natural,
            to_hit=int(row.get("to_hit") or 0),
            ac=int(row.get("ac") or 0),
            hit=hit,
            critical=bool(row.get("critical")),
            fumble=bool(row.get("fumble")) or natural == 1,
            damage=int(damage or 0),
            damage_formula=row.get("damage_formula"),
        )

    def _react_from_result(self, result: dict):
        if result.get("resolved"):
            landed = dict(result.get("resolution") or result)
            landed["resolved"] = True
            if result.get("auto_resolved"):
                landed["auto_resolved"] = True
            return landed
        return result.get("pending_attack") or result

    def _pool_from_result(self, result: dict):
        return dict(result.get("pool") or {})

    def _strike_from_result(self, result: dict):
        return {key: value for key, value in result.items() if key != "ok"}

    def _face_from_result(self, result: dict):
        return {key: value for key, value in result.items() if key != "ok"}

    def _card_from_result(self, result: dict):
        return {key: value for key, value in result.items() if key != "ok"}

    def _procedure_action_ids(self) -> set[str]:
        procedures = (self.procedure_doc or {}).get("procedures") or []
        return {
            str(row.get("id"))
            for row in procedures
            if isinstance(row, dict) and row.get("id")
        }

    def _procedure_attack_outcome(self, played: dict, target) -> "rules.AttackOutcome":
        natural = int(played.get("roll") or 0)
        hit = bool(played.get("hit"))
        damage = int(played.get("damage") or (1 if hit else 0))
        return rules.AttackOutcome(
            natural=natural,
            to_hit=0,
            ac=int(getattr(target, "ac", 0) or 0),
            hit=hit,
            critical=False,
            fumble=natural == 1,
            damage=damage,
            damage_formula=None,
        )

    def _save(self) -> None:
        # A successful change records what the actor can now reach, as edges.
        # A rejected action never gets here, so a refusal cannot grow the graph.
        # NPCs get public reveals / open features so their surroundings stay live.
        # A failed write reloads the last committed campaign, including its history.
        # An open play transaction still holds this attempt, so that reload waits
        # until the owner has rolled the attempt back.
        from .graph import sync_perception, sync_quorum
        roller = self.roller
        roller_before = roller.capture() if hasattr(roller, "capture") else None
        results_before = list(self._results)
        sync_quorum(self.campaign)
        for ent in self.campaign.entities.values():
            if ent.kind in ("pc", "npc"):
                sync_perception(self.campaign, ent.id)
        self._capture_roller()
        if self.persist and self.store is not None:
            try:
                self.store.save(self.campaign)
            except Exception:
                self._restore_persisted_campaign()
                if roller_before is not None and hasattr(roller, "restore"):
                    roller.restore(roller_before)
                self._results[:] = results_before
                raise

    def _restore_persisted_campaign(self) -> None:
        """Put the live campaign back to the last committed rows.

        Callers keep the same campaign object. A campaign that has never been
        stored stays as it is, and the original save error still propagates.
        An open transaction still contains this attempt. Reading it would revive
        the unsaved edit, so the transaction owner rolls those rows back instead.
        """
        store = self.store
        if store is None or getattr(store, "_tx_depth", 0):
            return
        try:
            saved = store.load_campaign(self.campaign.id)
        except KeyError:
            return
        self.campaign.__dict__.clear()
        self.campaign.__dict__.update(saved.__dict__)

    def _capture_roller(self) -> None:
        roller = self.roller
        if not isinstance(roller, Roller):
            return
        self.campaign.roller_state = roller.capture()

    def _resolve(self, ref: str) -> Entity:
        ent = self.campaign.entity(ref)
        if ent is None:
            raise EntityNotFoundError(f"No such entity: {ref!r}")
        return ent

    def _actor_here(self, actor_ent: Entity) -> str:
        return str(actor_ent.data.get("location") or self.campaign.current_location or "")

    def _shares_place(self, actor_ent: Entity, other: Entity) -> bool:
        here = self._actor_here(actor_ent)
        there = str(other.data.get("location") or "")
        return bool(here) and here == there

    def _require_hostile_here(self, actor_ent: Entity, target_ref: str) -> Entity:
        """Resolve a living foe that shares the actor's place (no telefrag)."""
        tgt = self._resolve(target_ref)
        if tgt.kind != "enemy":
            return tgt
        if not self._shares_place(actor_ent, tgt):
            raise EngineError(f"{tgt.name} is not here")
        if not tgt.alive():
            raise TargetDownError(f"{tgt.name!r} is already down")
        return tgt

    def _weak_points(self, foe: Entity) -> list[dict]:
        """Authored marks on any foe. Look/Examine unlocks them; aim applies their effects."""
        found = foe.data.get("weak_points")
        return [dict(p) for p in found] if isinstance(found, list) else []

    def _match_weak_point(self, foe: Entity, target_ref: str) -> dict | None:
        """Match a player aim to an authored weak point on ``foe``, or None."""
        key = str(target_ref or "").strip().lower()
        if not key:
            return None
        for point in self._weak_points(foe):
            pid = str(point.get("id") or "").strip().lower()
            name = str(point.get("name") or "").strip().lower()
            words = [str(w).strip().lower() for w in (point.get("words") or []) if str(w).strip()]
            if key in (pid, name, *words):
                return point
            if name and (key.endswith(name) or name in key):
                return point
        return None

    def _known_weak_ids(self, pc: Entity, foe: Entity) -> set[str]:
        known = pc.data.get("known_weak_points") or {}
        if not isinstance(known, dict):
            return set()
        return {
            str(x).strip() for x in (known.get(foe.id) or [])
            if str(x).strip()
        }

    def _resolve_combat_aim(
        self, actor_ent: Entity, target_ref: str,
    ) -> tuple[Entity, dict | None]:
        """Resolve a strike target to ``(foe, weak_point|None)``.

        Naming a mark aims it only after Look/Examine has unlocked it. Naming the
        foe itself is a body shot — foes with ``body_shot: glance`` shrug those off.
        """
        key = str(target_ref or "").strip()
        if not key:
            raise EngineError("no target")
        for foe in self._living_foes_here(actor_ent):
            point = self._match_weak_point(foe, key)
            if point is not None:
                pid = str(point.get("id") or point.get("name") or "").strip()
                if pid not in self._known_weak_ids(actor_ent, foe):
                    raise EngineError(
                        "you have not made that mark out — look harder, or examine it"
                    )
                return foe, point
        return self._require_hostile_here(actor_ent, key), None

    def _boss_attack_row(self, foe: Entity, total: int) -> dict | None:
        """Pick a row from the foe's 2d20 attack table by summed faces."""
        table = foe.data.get("attack_table")
        if not isinstance(table, list):
            return None
        for row in table:
            if isinstance(row, dict) and self._band_holds(row.get("band"), total):
                return dict(row)
        return None

    def _choose_enemy_attack(self, foe: Entity) -> "tuple[dict, dict | None] | None":
        """Pick which authored attack a foe uses for the blow it is staging.

        Enemies with ``attacks`` + ``attack_choice`` roll the choice die through
        the engine roller (seeded, in the roll log) and play the row whose range
        holds the face. One authored attack with no rule is simply used. Foes
        with no ``attacks`` return None and keep their single ``damage`` line.
        Returns ``(attack, info)``; ``info`` is the logged selection (die, face,
        row, attack id/name/damage) or None when nothing was rolled.
        """
        attacks = foe.data.get("attacks")
        if not isinstance(attacks, list) or not attacks:
            return None
        rule = foe.data.get("attack_choice")
        sides = attacks_mod.choice_sides(foe.data) if isinstance(rule, dict) else None
        if sides is None:
            first = next((a for a in attacks if isinstance(a, dict)), None)
            return (first, None) if len(attacks) == 1 and first else None
        rec = self.roll(f"1d{sides}", actor=foe.id,
                        purpose=f"{foe.name} chooses an attack")
        face = int(rec.dice[0]) if rec.dice else int(rec.total)
        picked = attacks_mod.pick(foe.data, face)
        if picked is None:
            rec.outcome = "no attack"
            return None
        attack, row_index = picked
        rec.outcome = str(attack.get("name") or attack.get("id") or "")
        row = rule["table"][row_index]
        span = attacks_mod.parse_range(row.get("range")) or (face, face)
        return attack, {
            "die": attacks_mod.die_label(sides),
            "sides": sides,
            "face": face,
            "dice": [face],
            "row": row_index,
            "range": [span[0], span[1]],
            "attack_id": str(attack.get("id") or ""),
            "attack_name": str(attack.get("name") or attack.get("id") or ""),
            "damage": attack.get("damage"),
            "roll_id": rec.id,
        }

    def _body_shot_glances(self, foe: Entity) -> bool:
        """True when unmarked hits against this foe are authored to glance."""
        if not self._weak_points(foe):
            return False
        mode = str(foe.data.get("body_shot") or "full").strip().lower()
        return mode in ("glance", "glancing", "half")

    def _scale_body_shot(
        self, foe: Entity, amount: int, weak_point: dict | None,
    ) -> int:
        """Apply authored body-shot glance and per-mark damage bonuses.

        Any foe may list ``weak_points``. Set ``body_shot: glance`` when unmarked
        hits should half; omit it (or ``full``) when marks only change the hit
        (``ac_mod``, ``vuln``, ``damage_bonus``, ``on_hit``) without shrugging
        the body.
        """
        if amount <= 0:
            return amount
        if weak_point is not None:
            amount = amount + int(weak_point.get("damage_bonus") or 0)
            mult = weak_point.get("damage_mult")
            if mult is not None:
                try:
                    amount = max(1, int(round(float(mult) * amount)))
                except (TypeError, ValueError):
                    pass
            return max(0, amount)
        if self._body_shot_glances(foe):
            return max(1, amount // 2)
        return amount

    def _apply_mark_on_hit(
        self, actor_ent: Entity, foe: Entity, weak_point: dict | None,
    ) -> dict:
        """Fire a mark's authored ``on_hit`` effect (status, sanity, …) at the foe."""
        if weak_point is None:
            return {}
        on_hit = weak_point.get("on_hit")
        if not isinstance(on_hit, dict) or not on_hit:
            return {}
        return self._apply_effect(actor_ent, foe.id, dict(on_hit))

    def _ensure_fight(self, actor_ent: Entity) -> None:
        """A blow that lands here wakes the scene's threat clock."""
        self._raise_threat(self._scene(actor_ent, create=True))

    def _reveal_weak_points(
        self, pc: Entity, foe: Entity, *, limit: int | None = None,
    ) -> list[dict]:
        """Unlock authored weak points on ``foe`` (Look/Examine). Returns newly found."""
        points = self._weak_points(foe)
        if not points:
            return []
        known = pc.data.setdefault("known_weak_points", {})
        if not isinstance(known, dict):
            known = {}
            pc.data["known_weak_points"] = known
        have = {
            str(x).strip() for x in (known.get(foe.id) or [])
            if str(x).strip()
        }
        fresh: list[dict] = []
        for point in points:
            pid = str(point.get("id") or point.get("name") or "").strip()
            if not pid or pid in have:
                continue
            fresh.append(point)
            if limit is not None and len(fresh) >= limit:
                break
        if not fresh:
            return []
        unlocked = list(have) + [
            str(p.get("id") or p.get("name") or "").strip() for p in fresh
        ]
        known[foe.id] = unlocked
        hints = [
            str(p.get("hint") or p.get("name") or "").strip()
            for p in fresh
            if str(p.get("hint") or p.get("name") or "").strip()
        ]
        names = [
            str(p.get("name") or p.get("id") or "").strip()
            for p in fresh
            if str(p.get("name") or p.get("id") or "").strip()
        ]
        if len(names) == 1:
            line = f"{foe.name} — you mark the {names[0]}."
        else:
            line = f"{foe.name} — you mark the " + ", ".join(names) + "."
        if hints:
            line = f"{line} " + " ".join(hints)
        self.record_fact("character", line, [pc.id])
        self._results.append({
            "kind": "intel", "actor": pc.id, "foe": foe.id, "line": line,
            "weak_points": [
                str(p.get("id") or p.get("name") or "").strip() for p in fresh
            ],
        })
        return fresh

    def _find_item(self, ent: Entity, item: str):
        """Find an item in an entity's inventory by name or id. Returns it or None."""
        wanted = item.lower()
        for it in ent.inventory:
            if isinstance(it, dict):
                if it.get("id", "").lower() == wanted or it.get("name", "").lower() == wanted:
                    return it
            elif str(it).lower() == wanted:
                return it
        return None

    @property
    def last_result(self) -> "dict | None":
        return self._results[-1] if self._results else None

    def clear_results(self) -> None:
        self._results.clear()

    def _rules(self) -> dict:
        """The tuned numbers for this campaign's ruleset. Defaults match the code."""
        from .systems import profile_for
        ruleset = getattr(self.campaign, "ruleset", "") or ""
        return dict(profile_for(ruleset).get("rules") or {})

    def _hit_bounds(self) -> tuple[int, int, int]:
        ruleset = self._rules()
        crit = int(ruleset.get("crit_natural", rules.CRIT_NATURAL))
        fumble = int(ruleset.get("fumble_natural", rules.FUMBLE_NATURAL))
        mult = int(ruleset.get("crit_multiplier", 2))
        return crit, fumble, mult

    @property
    def kernel_spec(self) -> dict | None:
        """A detached copy of the running pool/card spec, if any."""
        return deepcopy(self._kernel_spec)

    @property
    def runtime_spec(self) -> dict | None:
        return deepcopy(self._runtime_spec)

    @property
    def runtime_host(self) -> str | None:
        return self._runtime_spec["host"] if self._runtime_spec else None

    @property
    def supports_quorum(self) -> bool:
        return self._quorum_protocol is not None

    def quorum_move_ids(self) -> tuple[str, ...]:
        from .frame_play import move_bindings

        return tuple(move for move, _ in move_bindings(self))

    def quorum_move_ops(self) -> dict[str, str]:
        from .frame_play import move_bindings

        return dict(move_bindings(self))

    def _kernel_actor(self, actor: str) -> Entity:
        ent = self.campaign.entities.get(actor) if isinstance(actor, str) else None
        if (ent is None or ent.kind != "pc" or self._kernel_spec is None
                or not kernels.valid_actor_state(self._kernel_spec, ent.data)):
            raise EngineError("Actor is not available")
        if not ent.alive():
            raise ActorDownError(ent.name, dead="dead" in (ent.conditions or []))
        place = self.campaign.entities.get(self._actor_here(ent))
        if place is None or place.kind != "location":
            raise EngineError("Actor is not available")
        return ent

    def _kernel_targets(self, actor: Entity) -> dict[str, Entity]:
        here = self._actor_here(actor)
        return {
            ent.id: ent for ent in self.campaign.entities.values()
            if ent.id != actor.id and ent.kind in KERNEL_ACTOR_KINDS and ent.alive()
            and not ent.data.get("hidden")
            and (self._actor_here(ent) if ent.kind == "pc" else ent.data.get("location")) == here
            and kernels.valid_actor_state(self._kernel_spec, ent.data)
        }

    def kernel_actor_available(self, actor: str) -> bool:
        try:
            self._kernel_actor(actor)
        except EngineError:
            return False
        return True

    def kernel_targets(self, actor: str) -> list[dict]:
        """Other visible, living, co-located actors selectable by a player."""
        if self._kernel_spec is None:
            return []
        try:
            ent = self._kernel_actor(actor)
        except EngineError:
            return []
        return [{"id": target.id, "name": target.name, "kind": target.kind}
                for target in self._kernel_targets(ent).values()]

    def kernel_action(self, actor: str, action_id: str | None, target: str | None = None, *,
                      command_id: str | None = None, text: str | None = None) -> dict:
        """Resolve a player action against pinned rules and the authoritative scene."""
        if (
            not getattr(self, "_in_seated_command", False)
            and not self.hold_roll_pause
            and (
                self.procedure_doc is not None
                or self._kernel_executor == "rust"
            )
        ):
            from .session import execute_action

            request = {"type": "kernel_action", "actor": actor, "action": action_id}
            if target is not None:
                request["target"] = target
            if text is not None:
                request["text"] = text
            if command_id is not None:
                request["command_id"] = command_id
            result = execute_action(request, self)
            return {key: value for key, value in result.items() if key != "ok"}
        if self.procedure_doc is not None:
            from . import core_bridge
            from .procedure_play import _names_another, ensure_executor, perform
            pinned = ensure_executor(self, persist=self.store is not None)
            if pinned != core_bridge.RUST:
                if _names_another(self.procedure_doc, action_id):
                    if target in (None, ""):
                        raise EngineError("no target")
                    if target == actor:
                        raise EngineError("Choose another actor")
                elif target not in (None, "", actor):
                    raise EngineError("This action targets yourself")
            return perform(self, actor, action_id, command_id=command_id, target=target, text=text)
        spec = self._kernel_spec
        if spec is None:
            raise EngineError("This campaign has no authored actions")
        action = next((row for row in kernels.actions(spec) if row["id"] == action_id), None)
        if action is None:
            raise EngineError("Unknown action")
        ent = self._kernel_actor(actor)
        if action["target"] == "self":
            if target not in (None, "", ent.id):
                raise EngineError("This action targets yourself")
            tgt = ent
        else:
            if target in (None, "", ent.id):
                raise EngineError("Choose another actor")
            tgt = self._kernel_targets(ent).get(target) if isinstance(target, str) else None
            if tgt is None:
                raise EngineError("Target is not available")

        participants = {ent.id: ent, tgt.id: tgt}
        fields = {"balances": kernels.STATE_FIELDS["balances"]}
        if "tracks" in spec:
            fields["tracks"] = kernels.STATE_FIELDS["tracks"]
        if "card_struggle" in spec:
            fields["hands"] = kernels.STATE_FIELDS["hands"]
        before = {key: {pid: member.data[field] for pid, member in participants.items()}
                  for key, field in fields.items()}
        try:
            if self._kernel_executor == "rust":
                from .core_bridge import resolve_kernel
                resolved = resolve_kernel(
                    spec, action_id, ent.id, tgt.id, before, self.roller,
                    hold=bool(self.hold_roll_pause),
                )
                if resolved.get("status") == "waiting_roll":
                    self._park_roll({
                        "kind": "waiting_roll", "route": "kernel", "actor": ent.id,
                        "name": action_id, "target": tgt.id,
                        "session": {"pause": {"kind": "waiting_roll",
                                              "prompt": "Waiting for the roll",
                                              "participant": ent.id}},
                        "resume": {
                            "action": action_id, "actor": ent.id, "target": tgt.id,
                            "before": before, "sides": resolved.get("sides"),
                            "request": resolved.get("request"),
                        },
                    })
                    raise RollParked()
            else:
                from .core_bridge import require_python_gameplay
                require_python_gameplay("kernel_action")
                resolved = kernels.resolve(spec, action_id, ent.id, tgt.id, **before,
                                           roll_die=lambda sides: self.roller.roll(f"1d{sides}").total)
        except ValueError as exc:
            raise EngineError(str(exc)) from exc

        result = {"kind": "kernel_action", "actor": ent.id, "label": action["label"],
                  **{key: value for key, value in resolved.items() if key != "hands"}}
        roll = None
        if resolved["roll"] is not None:
            face = resolved["roll"]
            outcome = (resolved["outcome"]["id"] if "outcome" in resolved
                       else "hit" if resolved["hit"] else "miss")
            roll = RollRecord(new_id("r"), self.campaign.id, now(), ent.id,
                              f"1d{action['roll']['sides']}", face, [face],
                              purpose=action["label"], outcome=outcome)
        event = EventRecord(new_id("ev"), self.campaign.id, now(),
                            "kernel_action", deepcopy(result))
        for key, field in fields.items():
            for pid, member in participants.items():
                member.data[field] = deepcopy(resolved[key][pid])
        if roll is not None:
            self.campaign.roll_log.append(roll)
        self.campaign.event_log.append(event)
        try:
            # Only authored actor state and logs changed; no graph changes to sync.
            if self.persist and self.store is not None:
                self.store.save(self.campaign)
        except Exception:
            for key, field in fields.items():
                for pid, member in participants.items():
                    member.data[field] = before[key][pid]
            if roll is not None:
                self.campaign.roll_log.pop()
            self.campaign.event_log.pop()
            raise
        self._results.append(deepcopy(result))
        return result

    # -- rolls (always recorded) --
    def roll(self, formula: str, actor: str = "gm", purpose: str | None = None,
             outcome: str | None = None) -> RollRecord:
        """Roll a formula, validate it, and record it. Raises DiceError on bad formula."""
        r = self.roller.roll(formula)
        rec = RollRecord(
            id=new_id("r"),
            campaign_id=self.campaign.id,
            ts=now(),
            actor=actor,
            formula=r.formula,
            total=r.total,
            dice=list(r.dice),
            modifier=r.modifier,
            purpose=purpose or "roll",
            outcome=outcome,
        )
        self.campaign.roll_log.append(rec)
        self._results.append({"kind": "roll", "formula": r.formula, "result": r.to_dict(),
                              "actor": actor, "purpose": rec.purpose})
        self._save()
        return rec

    def ability_check(self, actor: str, ability: str, dc: int, formula: str = "1d20",
                      purpose: str | None = None):
        """A d20 + the actor's modifier for ``ability`` against a difficulty class.

        Returns a :class:`rules.CheckOutcome`. The modifier is applied to the
        recorded roll so the log reads naturally (e.g. "1d20+3 = 16").
        """
        if self._check_spec and self._check_spec["receipt"] == "check" and formula == "1d20":
            return self.system_check(actor, ability, dc=dc, purpose=purpose)
        ent = self._resolve(actor)
        attr = canonical_attribute(ability, self._rules())
        mod = (ent.data.get("modifiers") or {}).get(attr, 0) or (ent.data.get("modifiers") or {}).get(ability, 0)
        if not mod:
            mod = int((ent.data.get("proficiency") or {}).get(attr, 0)
                      or (ent.data.get("proficiency") or {}).get(ability, 0) or 0)
        if not mod:
            rated = _rating(ent, ability)
            mod = int(rated or 0)
        full = f"{formula}+{mod}" if mod > 0 else (f"{formula}{mod}" if mod < 0 else formula)
        rec = self.roll(full, actor=actor, purpose=purpose or f"{ability} check vs DC {dc}")
        natural = sum(rec.dice)
        outcome = rules.resolve_check(natural, mod, dc)
        rec.outcome = "success" if outcome.success else "fail"
        self._results.append(
            {"kind": "check", "ability": ability, "dc": dc, "result": outcome.to_dict()}
        )
        return outcome

    def _percentile_digit(self) -> int:
        """One percentile digit, 0–9. A d10 face of 10 is the zero face."""
        face = int(self.roller.roll("1d10").dice[0])
        return 0 if face >= 10 else face

    def coc_check(self, actor: str, ability: str, difficulty: str = "regular",
                  bonus: int = 0, penalty: int = 0, purpose: str | None = None):
        """A percentile skill or characteristic roll for the coc7 ruleset.

        The rating is read from the actor's skills, then characteristics, then
        Luck or Sanity stored on the actor. The engine rolls. It does not invent
        the level.
        """
        if self._check_spec and self._check_spec["receipt"] == "percentile":
            return self.system_check(actor, ability, difficulty=difficulty, bonus=bonus,
                                     penalty=penalty, purpose=purpose)
        from .coc import PercentileOutcome, choose_tens, grade, percentile

        ent = self._resolve(actor)
        value = _rating(ent, ability)
        if value is None:
            raise EngineError(f"{ent.name} has no rating for {ability}")
        net = int(bonus) - int(penalty)
        tens = tuple(self._percentile_digit() for _ in range(1 + abs(net)))
        units = self._percentile_digit()
        chosen = choose_tens(list(tens), bonus=bonus, penalty=penalty)
        roll = percentile(chosen, units)
        tuned = self._rules()
        hard = int(tuned.get("hard_divisor", 2))
        extreme = int(tuned.get("extreme_divisor", 5))
        level = grade(
            roll, value,
            critical=int(tuned.get("critical_roll", 1)),
            fumble=int(tuned.get("fumble_roll", 100)),
            fumble_from=int(tuned.get("fumble_from", 96)),
            fumble_below=int(tuned.get("fumble_below", 50)),
            hard=hard,
            extreme=extreme,
        )
        outcome = PercentileOutcome(
            roll=roll, value=value, difficulty=difficulty or "regular",
            level=level, tens=tens, units=units, hard_div=hard, extreme_div=extreme,
        )
        self.campaign.roll_log.append(self._percentile_record(
            ent.id, roll, tens, units, purpose or f"{ability} {outcome.difficulty}", level))
        payload = outcome.to_dict()
        payload["ability"] = ability
        self._results.append({"kind": "check", "ability": ability, "result": payload})
        self._save()
        return outcome

    def _check_cost_due(self, inputs: dict) -> list[tuple[str, int]]:
        """Authored check costs that this request owes. Empty when none apply."""
        due = []
        invokes = int(inputs.get("invokes") or 0)
        purpose = str(inputs.get("purpose") or "").lower()
        for cost in (self._check_spec or {}).get("costs") or []:
            if not isinstance(cost, dict) or not cost.get("field"):
                continue
            amount = int(cost.get("amount") or 0)
            if amount <= 0:
                continue
            matched = False
            if cost.get("if_invokes") and invokes > 0:
                due.append((str(cost["field"]), amount * invokes))
                matched = True
            purposes = [str(item).lower() for item in cost.get("if_purpose") or []]
            prefixes = [str(item).lower() for item in cost.get("if_purpose_prefix") or []]
            if not matched and (
                purpose in purposes or any(purpose.startswith(prefix) for prefix in prefixes)
            ):
                due.append((str(cost["field"]), amount))
        return due

    def _pay_check_costs(self, ent, inputs: dict) -> list[tuple[object, str, int]]:
        paid = []
        for field, amount in self._check_cost_due(inputs):
            have = int(ent.data.get(field) or 0)
            label = field.replace("_", " ")
            if have < amount:
                raise EngineError(f"need {amount} {label} (have {have})")
            ent.data[field] = have - amount
            paid.append((ent, field, amount))
        return paid

    def _refund_check_costs(self, paid: list[tuple[object, str, int]]) -> None:
        for ent, field, amount in paid:
            ent.data[field] = int(ent.data.get(field) or 0) + amount

    def prepare_seated_check(self, actor: str, ability: str, *,
                             aspect: str | None = None, versus: str | None = None) -> None:
        """Refuse an illegal seated check before any authored cost is spent."""
        ent = self._resolve(actor)
        if self._check_spec is None:
            if versus:
                other = self._resolve(versus)
                if other.id == ent.id:
                    raise EngineError("choose another actor")
            return
        named = str(aspect or "").strip()
        if named:
            held = [str(item) for item in (ent.data.get("aspects") or [])]
            if named not in held:
                raise EngineError("that aspect is not on this sheet")
        if versus:
            other = self._resolve(versus)
            if other.id == ent.id:
                raise EngineError("choose another actor")

    def pay_seated_check_costs(self, actor: str, spec: dict) -> list[tuple[object, str, int]]:
        """Spend the pinned check cost on the seated command. Engine.system_check does not spend."""
        if self._check_spec is None:
            return []
        ent = self._resolve(actor)
        inputs = {
            "invokes": int(spec.get("invokes") or 0),
            "purpose": spec.get("purpose"),
        }
        return self._pay_check_costs(ent, inputs)

    def opposed_check(self, actor: str, target: str, ability: str, *,
                      bonus: int = 0, penalty: int = 0, purpose: str | None = None):
        """Compare two percentile degrees. A refused aim leaves both sheets unchanged."""
        if not str(target or "").strip():
            raise EngineError("no target")
        actor_ent = self._resolve(actor)
        other = self._resolve(target)
        if actor_ent.id == other.id:
            raise EngineError("choose another actor")
        if self._check_spec is not None:
            if not self._check_spec.get("opposed"):
                raise EngineError("this pin does not compare opposed degrees")
            return self.system_check(
                actor_ent.id, ability, bonus=bonus, penalty=penalty, purpose=purpose,
                versus=other.id,
            )
        from .core_bridge import require_python_gameplay
        from .coc import opposed
        from .engines import family_for
        require_python_gameplay("opposed_check")
        family = family_for(self.campaign.ruleset)
        if family != "brp" and self.campaign.ruleset != "coc7":
            raise EngineError("this save does not compare opposed degrees")
        ours = self.coc_check(actor_ent.id, ability, bonus=bonus, penalty=penalty, purpose=purpose)
        theirs = self.coc_check(other.id, ability, purpose=purpose)
        winner = opposed(ours.level, ours.value, ours.roll, theirs.level, theirs.value, theirs.roll)
        payload = ours.to_dict()
        payload.update({
            "success": winner == "a",
            "level": winner,
            "opposed": True,
            "winner": winner,
            "degree": ours.level,
            "opposition": theirs.level,
            "opposition_roll": theirs.roll,
            "opposition_value": theirs.value,
            "ability": ability,
        })
        self._results.append({"kind": "opposed", "ability": ability, "result": payload})
        self._save()
        return replace(ours, resolved_success=(winner == "a"))

    def _runs_on_rust(self) -> bool:
        """Whether this table is pinned. Only a save from before pins decides in Python."""
        return (self._check_spec is not None or self.procedure_doc is not None
                or self._kernel_executor is not None)

    def _shared_program(self, binding: str, actor, inputs: dict) -> dict:
        """Run a decision every table shares, with this table's own numbers."""
        from . import core_bridge
        from .procedures import ProcedureError
        from .systems import action_program

        try:
            return core_bridge.resolve_check(
                action_program("attack", binding, self._rules()), actor, inputs, self.roller)
        except ProcedureError as exc:
            raise EngineError(_refusal(exc, actor)) from exc

    def _blow_lands(self, foe, natural: int, to_hit: int, ac: int) -> bool:
        """Whether a die already on the table hits this armour."""
        if self._runs_on_rust():
            return bool(self._shared_program(
                "standing_blow", foe, {"natural": natural, "to_hit": to_hit, "ac": ac})["success"])
        crit, fumble, _mult = self._hit_bounds()
        return attack_hits(natural, to_hit, ac, crit=crit, fumble=fumble)

    def _pin_runs_action(self, name: str) -> bool:
        action = ((self._check_spec or {}).get("actions") or {}).get(name)
        return isinstance(action, dict) and isinstance(action.get("program"), dict)

    def _pinned_action(self, name: str) -> dict:
        action = ((self._check_spec or {}).get("actions") or {}).get(name)
        if name == "attack" and not self._pin_runs_action(name):
            from .systems import SHEET_ATTACK, action_program

            return action_program(name, SHEET_ATTACK, self._rules())
        if not isinstance(action, dict) or not isinstance(action.get("program"), dict):
            raise EngineError("this pin does not run that action")
        return action

    def _resolve_pinned_action(self, name: str, actor, inputs: dict, opposition=None) -> dict:
        from . import core_bridge
        from .procedures import ProcedureError
        action = self._pinned_action(name)
        spec = {"program": action["program"], "rules": action.get("rules") or {}}
        resume = self._resume_check if isinstance(self._resume_check, dict) else None
        try:
            if (
                resume is not None
                and resume.get("request") is not None
                and resume.get("action") == name
            ):
                self._resume_check = None
                return core_bridge.resolve_check(
                    spec, actor, inputs, self.roller,
                    faces=list(resume.get("faces") or []),
                    request=resume.get("request"),
                )
            report = core_bridge.resolve_check(
                spec, actor, inputs, self.roller, opposition=opposition,
                hold=bool(self.hold_roll_pause),
            )
        except ProcedureError as exc:
            raise EngineError(str(exc)) from exc
        if report.get("status") == "waiting_roll":
            self._park_roll({
                "kind": "waiting_roll", "route": "pinned", "actor": actor.id,
                "name": name,
                "session": {"pause": {"kind": "waiting_roll",
                                      "prompt": "Waiting for the roll",
                                      "participant": actor.id}},
                "resume": {
                    "action": name, "actor": actor.id, "inputs": inputs,
                    "opposition": getattr(opposition, "id", None),
                    "request": report.get("request"),
                    "faces": list(report.get("faces") or []),
                },
            })
            raise RollParked()
        return report

    def _seated_attack(self, atk, tgt, damage_formula, purpose):
        report = self._resolve_pinned_action(
            "attack", atk, {"target": tgt.id, "purpose": purpose}, opposition=tgt,
        )
        detail = report.get("detail") or {}
        natural = int(report["natural"])
        to_hit = int(detail["to_hit"] if "to_hit" in detail else (report.get("modifier") or 0))
        ac = int(detail["ac"] if "ac" in detail else (report.get("difficulty") or 0))
        hit = bool(detail.get("hit"))
        critical = bool(detail.get("critical"))
        fumble = bool(detail.get("fumble"))
        dmg_formula = damage_formula or atk.data.get("damage")
        rec = RollRecord(
            id=new_id("r"),
            campaign_id=self.campaign.id,
            ts=now(),
            actor=atk.id,
            formula="1d20" + (f"+{to_hit}" if to_hit > 0 else (f"{to_hit}" if to_hit < 0 else "")),
            total=int(report["total"]),
            dice=list(report.get("dice") or [natural]),
            modifier=to_hit,
            purpose=purpose or f"attack {tgt.name}",
            outcome="hit" if hit else "miss",
        )
        self.campaign.roll_log.append(rec)
        dmg_total = 0
        if hit and dmg_formula:
            dmg_roll = self.roll(dmg_formula, actor=atk.id,
                                purpose=f"damage for {atk.id}->{tgt.name}")
            dmg_total = dmg_roll.total
            if critical:
                dmg_total *= int(detail.get("crit_multiplier") or 2)
        outcome = rules.AttackOutcome(
            natural=natural, to_hit=to_hit, ac=ac, hit=hit, critical=critical,
            fumble=fumble, damage=dmg_total if hit else 0, damage_formula=dmg_formula,
        )
        if outcome.hit and outcome.damage:
            self.apply_damage(tgt.id, outcome.damage, source=f"{atk.id}'s attack")
        if atk.kind == "pc" and tgt.kind == "enemy" and tgt.alive():
            self._ensure_fight(atk)
            if outcome.hit and self.campaign.ruleset != "dicebound":
                self.begin_pending_attack(atk, tgt.id)
        attacked = {"kind": "attack", "attacker": atk.id, "target": tgt.id,
                    "result": outcome.to_dict()}
        self._results.append(attacked)
        clock = self._advance_round(atk)
        if clock:
            attacked["clock"] = clock
        return outcome

    def defence(self, actor: str, target: str, ability: str, *,
                mode: str = "dodge", bonus: int = 0, penalty: int = 0,
                purpose: str | None = None):
        """Compare a dodge or fight-back with the attack. Mode comes from the pin."""
        if self._pin_runs_action("defence"):
            checked = self._resolve_pinned_action(
                "defence", self._resolve(actor), {"mode": mode, "ability": ability},
            )
            mode = (checked.get("detail") or {}).get("mode") or mode
            outcome = self.opposed_check(
                actor, target, ability, bonus=bonus, penalty=penalty, purpose=purpose,
            )
            recorded = self._results[-1]["result"] if self._results else {}
            winner = recorded.get("winner")
            mapped = {"a": "attacker", "b": "defender"}.get(winner, "tie")
            payload = dict(recorded)
            payload.update({"defence": mapped, "mode": mode, "success": mapped == "defender"})
            self._results.append({"kind": "defence", "ability": ability, "result": payload})
            self._save()
            return payload
        from .core_bridge import require_python_gameplay
        from .coc import DEFENCE_MODES, defence as catalog_defence
        from .engines import family_for
        require_python_gameplay("defence")
        if family_for(self.campaign.ruleset) != "brp" and self.campaign.ruleset != "coc7":
            raise EngineError("this save does not compare a dodge or fight-back")
        mode = str(mode or "dodge").strip().lower()
        if mode not in DEFENCE_MODES:
            raise EngineError("Choose dodge or fight back")
        actor_ent = self._resolve(actor)
        other = self._resolve(target)
        if actor_ent.id == other.id:
            raise EngineError("choose another actor")
        ours = self.coc_check(actor_ent.id, ability, bonus=bonus, penalty=penalty, purpose=purpose)
        theirs = self.coc_check(other.id, ability, purpose=purpose)
        who = catalog_defence(
            ours.level, ours.value, ours.roll, theirs.level, theirs.value, theirs.roll,
            mode=mode,
        )
        payload = ours.to_dict()
        payload.update({
            "defence": who, "mode": mode, "success": who == "defender",
            "degree": ours.level, "opposition": theirs.level,
            "opposition_roll": theirs.roll, "opposition_value": theirs.value,
        })
        self._results.append({"kind": "defence", "ability": ability, "result": payload})
        self._save()
        return payload

    def seated_protocol(self, kind: str, actor: str, spec: dict) -> dict:
        """Run one pinned leftover action. A refusal leaves the sheet unchanged."""
        ent = self._resolve(actor)
        if not self._pin_runs_action(kind):
            return self._legacy_protocol(kind, ent, spec)
        inputs = {
            "mode": None, "ability": None, "loss": None, "day_loss": None,
            "amount": None, "track": None, "shifts": None, "use_stress": None,
            "severity": None, "aspect": None, "before_roll": None, "target": None,
            "chase_left": None,
        }
        inputs.update({key: spec.get(key) for key in spec if key not in ("type", "actor", "command_id")})
        if kind == "chase":
            here = str(ent.data.get("location") or self.campaign.current_location or "")
            place = self.campaign.entities.get(here)
            inputs["here"] = here
            inputs["exits"] = list((place.data.get("exits") if place is not None else None) or [])
            inputs["target"] = spec.get("target")
            token = int(ent.data.get("round_token") or 0)
            stored_round = ent.data.get("chase_round")
            if stored_round is None or int(stored_round) != token:
                inputs["chase_left"] = ent.data.get("mov")
            else:
                inputs["chase_left"] = ent.data.get("chase_left", ent.data.get("mov"))
        report = self._resolve_pinned_action(kind, ent, inputs)
        self._apply_action_effects(kind, ent, spec, report)
        detail = dict(report.get("detail") or {})
        payload = {
            "success": report.get("success"),
            "level": report.get("level"),
            "natural": report.get("natural"),
            "total": report.get("total"),
            **detail,
        }
        self._results.append({"kind": kind, "actor": ent.id, "result": payload})
        self._save()
        return payload

    def _apply_action_effects(self, kind: str, ent, spec: dict, report: dict) -> None:
        action = self._pinned_action(kind)
        detail = report.get("detail") or {}
        for effect in action.get("effects") or []:
            if not isinstance(effect, dict):
                continue
            when = effect.get("when")
            if when and not detail.get(when) and not report.get(when):
                continue
            apply = effect.get("apply")
            if apply == "damage_bonus":
                ent.data["damage_bonus"] = detail.get("formula")
                ent.data["build"] = detail.get("build")
            elif apply == "condition":
                name = str(effect.get("name") or "")
                if name:
                    conds = ent.data.setdefault("conditions", [])
                    if name not in conds:
                        conds.append(name)
            elif apply == "skill_gain":
                ability = str(spec.get("ability") or detail.get("ability") or "")
                skills = ent.data.setdefault("skills", {})
                key = _matched_key(skills, ability)
                skills[key] = int(skills.get(key) or detail.get("skill") or 0) + int(detail.get("gain") or 0)
            elif apply == "chase":
                target = str(detail.get("target") or spec.get("target") or "")
                ent.data["location"] = target
                ent.data["chase_left"] = int(detail.get("chase_left") or 0)
                ent.data["chase_round"] = int(ent.data.get("round_token") or 0)
            elif apply == "stress":
                track = str(detail.get("track") or "physical_stress")
                self._write_stress_track(kind, ent, track, detail.get("open_boxes"))
            elif apply == "absorb":
                track = str(detail.get("track") or "physical_stress")
                self._write_stress_track(kind, ent, track, detail.get("open_boxes"))
                held = dict(ent.data.get("consequences") or {})
                pending = (action.get("rules") or {}).get("pending", True)
                for severity in ("mild", "moderate", "severe"):
                    if detail.get(severity) and held.get(severity) in (None, ""):
                        held[severity] = pending
                ent.data["consequences"] = held
                if detail.get("taken_out"):
                    ent.data["taken_out"] = True
            elif apply == "consequence":
                held = dict(ent.data.get("consequences") or {})
                held[str(detail.get("severity"))] = str(detail.get("aspect") or "")
                ent.data["consequences"] = held
            elif apply == "concede":
                ent.data["conceded"] = True
            elif apply == "taken_out":
                ent.data["taken_out"] = True

    def _write_stress_track(self, kind: str, ent, track: str, boxes) -> None:
        allowed = ((self._pinned_action(kind).get("rules") or {}).get("tracks")
                   or ["physical_stress", "mental_stress"])
        if track not in allowed:
            raise EngineError("that track is not a stress track")
        ent.data[track] = list(boxes or [])

    def _legacy_protocol(self, kind: str, ent, spec: dict) -> dict:
        from .core_bridge import require_python_gameplay
        from . import coc
        from .engines import fate
        require_python_gameplay(kind)
        if kind == "damage_bonus":
            formula, build = coc.damage_bonus(
                int((ent.data.get("characteristics") or {}).get("STR") or 0),
                int((ent.data.get("characteristics") or {}).get("SIZ") or 0),
            )
            ent.data["damage_bonus"] = formula
            ent.data["build"] = build
            payload = {"formula": formula, "build": build, "success": True}
        elif kind == "insanity":
            loss = _whole_number(spec.get("loss"), "loss")
            day = _whole_number(spec.get("day_loss") if spec.get("day_loss") not in (None, "") else loss, "day_loss")
            sanity = int(ent.data.get("sanity") or 0)
            temporary = coc.temporary_insanity(loss)
            indefinite = coc.indefinite_insanity(day, sanity)
            if temporary:
                ent.data.setdefault("conditions", []).append("temporary_insanity")
            if indefinite:
                ent.data.setdefault("conditions", []).append("indefinite_insanity")
            payload = {"temporary": temporary, "indefinite": indefinite, "success": temporary or indefinite}
        elif kind == "skill_tick":
            ability = str(spec.get("ability") or "")
            skill = int((ent.data.get("skills") or {}).get(ability) or 0)
            face = int(self.roller.roll("1d100").dice[0])
            improved = coc.skill_tick_check(face, skill)
            gain = coc.skill_tick_gain(int(self.roller.roll("1d10").dice[0])) if improved else 0
            if improved:
                ent.data.setdefault("skills", {})[ability] = skill + gain
            payload = {"success": improved, "gain": gain, "natural": face, "skill": skill}
        elif kind == "chase":
            raise EngineError("the chase is not wired on this save")
        elif kind == "stress":
            track = _legacy_stress_track(spec)
            info = fate.absorb_stress(
                _whole_number(spec.get("amount"), "amount"), ent.data.get(track),
            )
            if not info.get("ok"):
                raise EngineError("no open stress box covers that hit")
            ent.data[track] = list(info.get("open_boxes") or [])
            payload = {**info, "track": track}
        elif kind == "absorb":
            track = _legacy_stress_track(spec)
            info = fate.absorb_hit(
                _whole_number(spec.get("shifts"), "shifts"), ent.data.get(track),
                use_stress=spec.get("use_stress", True) is not False,
            )
            ent.data[track] = list(info.get("open_boxes") or [])
            if info.get("taken_out"):
                ent.data["taken_out"] = True
            payload = {**info, "track": track}
        elif kind == "consequence":
            try:
                info = fate.consequence(str(spec.get("severity") or ""))
            except ValueError as exc:
                raise EngineError(str(exc)) from exc
            aspect = str(spec.get("aspect") or "").strip()
            if not aspect:
                raise EngineError("a consequence needs aspect text")
            held = dict(ent.data.get("consequences") or {})
            if held.get(info["severity"]) not in (None, "", True):
                raise EngineError("that consequence is already written")
            held[info["severity"]] = aspect
            ent.data["consequences"] = held
            payload = {**info, "aspect": aspect}
        elif kind == "concede":
            if ent.data.get("taken_out"):
                raise EngineError("already taken out")
            ent.data["conceded"] = True
            payload = fate.concede(before_roll=bool(spec.get("before_roll"))).detail
        elif kind == "taken_out":
            ent.data["taken_out"] = True
            payload = fate.taken_out(_whole_number(spec.get("shifts"), "shifts")).detail
        elif kind == "aspects":
            aspects = list(ent.data.get("aspects") or [])
            named = str(spec.get("aspect") or "").strip()
            if named and named not in aspects:
                raise EngineError("that aspect is not on this sheet")
            payload = {"aspects": aspects, "aspect": named, "success": True}
        else:
            raise EngineError(f"Unknown action type: {kind!r}")
        self._results.append({"kind": kind, "actor": ent.id, "result": payload})
        self._save()
        return payload

    def system_check(self, actor: str, ability: str, *,
                     difficulty=None, dc=None, bonus: int = 0, penalty: int = 0,
                     spend: int = 0, invokes: int = 0, pool: int | None = None,
                     position: str = "risky", effect: str = "standard",
                     focus: bool = False, footing_changed: bool = False,
                     target_rank: int | None = None, purpose: str | None = None,
                     versus: str | None = None, aspect: str | None = None,
                     command_id: str | None = None):
        """Resolve a check using the campaign ruleset's engine family.

        Dicebound still uses the pool economy; Call of Cthulhu keeps
        :meth:`coc_check`. Every other built-in profile rolls here.
        """
        if self._check_spec is not None and not getattr(self, "_in_seated_command", False):
            spec = {
                "type": "system_check", "actor": actor, "ability": ability,
                "difficulty": difficulty, "dc": dc, "bonus": bonus, "penalty": penalty,
                "spend": spend, "invokes": invokes, "pool": pool, "position": position,
                "effect": effect, "focus": focus, "footing_changed": footing_changed,
                "target_rank": target_rank, "purpose": purpose, "versus": versus,
                "aspect": aspect,
            }
            if command_id:
                spec["command_id"] = command_id
            return self._direct_seated(spec, self._outcome_from_check)
        from . import engines

        ruleset = self.campaign.ruleset
        if self._check_spec is not None:
            from . import core_bridge
            from .procedures import ProcedureError
            from .engines.common import Outcome
            ent = self._resolve(actor)
            named = str(aspect or "").strip()
            if named:
                held = [str(item) for item in (ent.data.get("aspects") or [])]
                if named not in held:
                    raise EngineError("that aspect is not on this sheet")
            opposition = None
            if versus:
                opposition = self._resolve(versus)
                if opposition.id == ent.id:
                    raise EngineError("choose another actor")
            from . import wave4_catalog
            resume = self._resume_check if isinstance(self._resume_check, dict) else None
            try:
                if (
                    resume is not None
                    and resume.get("request") is not None
                    and not resume.get("action")
                ):
                    self._resume_check = None
                    inputs = dict(resume.get("inputs") or {})
                    report = core_bridge.resolve_check(
                        self._check_spec, ent, inputs, self.roller,
                        faces=list(resume.get("faces") or []),
                        request=resume.get("request"),
                    )
                else:
                    inputs = wave4_catalog.prepare(
                        self, ent, ability=ability, difficulty=difficulty, dc=dc,
                        bonus=bonus, penalty=penalty, spend=spend, invokes=invokes,
                        pool=pool, position=position, effect=effect, focus=focus,
                        purpose=purpose, footing_changed=footing_changed,
                        target_rank=target_rank,
                    )
                    inputs["versus"] = versus
                    report = core_bridge.resolve_check(
                        self._check_spec, ent, inputs, self.roller, opposition=opposition,
                        hold=bool(self.hold_roll_pause),
                    )
            except ProcedureError as exc:
                raise EngineError(_refusal(exc, ent)) from exc
            if report.get("status") == "waiting_roll":
                self._park_roll({
                    "kind": "waiting_roll", "route": "check", "actor": ent.id,
                    "name": ability,
                    "session": {"pause": {"kind": "waiting_roll",
                                          "prompt": "Waiting for the roll",
                                          "participant": ent.id}},
                    "resume": {
                        "actor": actor, "ability": ability, "purpose": purpose,
                        "inputs": inputs, "request": report.get("request"),
                        "faces": list(report.get("faces") or []),
                    },
                })
                raise RollParked()
            if self._check_spec["receipt"] == "percentile":
                return self._record_percentile(ent, ability, actor, purpose, report)
            if self._check_spec["receipt"] == "check":
                return self._record_ability(ability, actor, purpose, report)
            faces = report.pop("dice")
            outcome = wave4_catalog.apply(
                self, ent, Outcome(**report), ability=ability,
                difficulty=difficulty, spend=spend, dc=dc, pool=pool,
                effect=effect, purpose=purpose,
            )
            return self._record_check(
                ent, ability, self._check_spec["family"], purpose, faces, outcome)
        from .core_bridge import require_python_gameplay
        require_python_gameplay("system_check")
        family = "quorum" if self.supports_quorum else engines.family_for(ruleset)
        if family == "brp" or ruleset == "coc7":
            return self.coc_check(
                actor, ability,
                difficulty=str(difficulty or "regular"),
                bonus=bonus, penalty=penalty, purpose=purpose,
            )
        if family in ("ember", "dicebound") or ruleset in ("ember-lite", "dicebound"):
            # Dicebound's table economy is roll_round/spend; a plain check still
            # uses the shared d20 + proficiency path when the GM asks for one.
            named = {"easy": "dc_easy", "medium": "dc_medium", "hard": "dc_hard"}
            diff = str(difficulty or "").lower()
            if diff in named and dc is None:
                dc = int(self._rules().get(named[diff], 15))
            if dc is None:
                raise EngineError("a check needs a difficulty")
            return self.ability_check(actor, ability, int(dc), purpose=purpose)

        ent = self._resolve(actor)
        value = _rating(ent, ability)
        # Storyteller / authored pool may name ``Attribute+Skill``; the branch sums.
        paired_pool = (
            family in ("storyteller", "pool")
            and "+" in str(ability or "")
            and value is None
        )
        # FitD Insight/Prowess/Resolve are derived from action dots.
        fitd_attr = (
            family == "fitd"
            and any(
                str(ability or "").strip().lower() == name.lower()
                for name in engines.fitd.ATTRIBUTE_ACTIONS
            )
        )
        storyteller_initiative = (
            family == "storyteller"
            and str(ability or "").strip().lower() == "initiative"
        )
        if value is None and family not in ("tiny", "amber") and not paired_pool and not fitd_attr and not storyteller_initiative:
            # Tiny tests traits by fiction; Amber compares ranks.
            raise EngineError(f"{ent.name} has no rating for {ability}")
        value = 0 if value is None else int(value)
        tuned = self._rules()
        dice_faces: list[int] = []
        outcome = None

        if family == "ore":
            # Rating is the full pool (stat + skill). A penalty removes dice first.
            raw = int(pool if pool is not None else max(0, value))
            pool_n = engines.ore.apply_penalty(raw, int(penalty or 0))
            dice_faces = [
                int(self.roller.roll("1d10").dice[0]) for _ in range(pool_n)
            ]
            kind = str(purpose or "").lower()
            diff = int(difficulty if difficulty is not None else (dc or 0) or 0)
            if kind in ("attack", "strike", "hit", "fight"):
                outcome = engines.ore.strike(dice_faces, difficulty=diff)
            else:
                outcome = engines.ore.resolve(dice_faces, difficulty=diff)
        elif family == "fitd":
            kind = str(difficulty or "action").lower()
            attr_names = engines.fitd.ATTRIBUTE_ACTIONS
            ability_key = str(ability or "").strip()
            if any(ability_key.lower() == name.lower() for name in attr_names):
                rating = engines.fitd.attribute_from_actions(
                    ent.data.get("actions") or {}, ability_key)
            else:
                rating = value
            extra = max(0, int(bonus))
            if kind in ("fortune",):
                pool_n = int(pool) if pool is not None else max(0, rating)
                zero = pool_n <= 0
                n = 2 if zero else pool_n
                dice_faces = [int(self.roller.roll("1d6").dice[0]) for _ in range(n)]
                outcome = engines.fitd.fortune_roll(dice_faces, zero_dice=zero)
            elif kind in ("resist", "resistance"):
                n = rating if rating > 0 else 2
                dice_faces = [int(self.roller.roll("1d6").dice[0]) for _ in range(n)]
                outcome = engines.fitd.resistance_roll(dice_faces, rating=rating)
            else:
                pool_size = rating + extra
                zero = pool_size <= 0
                n = 2 if zero else pool_size
                dice_faces = [int(self.roller.roll("1d6").dice[0]) for _ in range(n)]
                outcome = engines.fitd.action_roll(
                    dice_faces, rating=rating, extra_dice=extra,
                    position=position, effect=effect)
        elif family == "gumshoe":
            kind = str(difficulty or "test").lower()
            if kind in ("clue", "investigate", "look"):
                outcome = engines.gumshoe.clue(value, spend=spend)
            elif kind == "damage":
                die = int(self.roller.roll("1d6").dice[0])
                dice_faces = [die]
                outcome = engines.gumshoe.damage(die, modifier=int(bonus) - int(penalty))
            elif kind == "contest":
                a_die = int(self.roller.roll("1d6").dice[0])
                b_die = int(self.roller.roll("1d6").dice[0])
                dice_faces = [a_die, b_die]
                target = int(dc if dc is not None else tuned.get("default_difficulty", 4))
                b_spend = int(pool if pool is not None else 0)
                outcome = engines.gumshoe.contest(
                    [(a_die, int(spend))], [(b_die, b_spend)], difficulty=target)
            else:
                die = int(self.roller.roll("1d6").dice[0])
                dice_faces = [die]
                target = int(dc if dc is not None else tuned.get("default_difficulty", 4))
                outcome = engines.gumshoe.test(die, spend, target)
        elif family == "tiny":
            kind = str(difficulty or "test").lower()
            adv = int(bonus) > 0
            dis = int(penalty) > 0
            n = engines.tiny.dice_count(advantage=adv, disadvantage=dis)
            dice_faces = [int(self.roller.roll("1d6").dice[0]) for _ in range(n)]
            if kind == "evade":
                outcome = engines.tiny.evade(dice_faces, focus=focus)
            elif kind == "focus":
                outcome = engines.tiny.focus(dice_faces)
            elif dis:
                outcome = engines.tiny.disadvantage(dice_faces, focus=focus)
            elif adv:
                outcome = engines.tiny.advantage(dice_faces, focus=focus)
            else:
                outcome = engines.tiny.test(dice_faces, focus=focus)
        elif family == "icrpg":
            kind = str(difficulty or "").lower()
            if kind in ("effort", "effort-roll", "ultimate"):
                sides = int(value) if value else 4
                if sides not in engines.icrpg.EFFORT_SIDES:
                    sides = 4
                face = int(self.roller.roll(f"1d{sides}").dice[0])
                dice_faces = [face]
                ult = kind == "ultimate"
                ult_die = 0
                if ult:
                    ult_die = int(self.roller.roll("1d12").dice[0])
                    dice_faces.append(ult_die)
                outcome = engines.icrpg.effort(
                    face, int(bonus), ultimate=ult, ultimate_die=ult_die)
            else:
                natural = int(self.roller.roll("1d20").dice[0])
                dice_faces = [natural]
                target = int(dc if dc is not None else tuned.get("target_default", 12))
                hard = kind == "hard"
                easy = kind == "easy"
                outcome = engines.icrpg.attempt(
                    natural, value, target, hard=hard, easy=easy)
        elif family == "gurps":
            skill = value + int(bonus) - int(penalty)
            kind = str(difficulty or "success").lower()
            if kind in ("defense", "dodge", "parry", "block"):
                dice_faces = [int(self.roller.roll("1d6").dice[0]) for _ in range(3)]
                outcome = engines.gurps.defense(dice_faces, skill, kind=kind)
            elif kind in ("contest", "quick"):
                a_dice = [int(self.roller.roll("1d6").dice[0]) for _ in range(3)]
                b_dice = [int(self.roller.roll("1d6").dice[0]) for _ in range(3)]
                dice_faces = a_dice + b_dice
                other = int(
                    dc if dc is not None
                    else (target_rank if target_rank is not None else 10)
                )
                outcome = engines.gurps.contest(a_dice, skill, b_dice, other)
            else:
                dice_faces = [int(self.roller.roll("1d6").dice[0]) for _ in range(3)]
                outcome = engines.gurps.success_roll(dice_faces, skill)
        elif family == "osr":
            kind = str(difficulty or "save").lower()
            if kind in ("chance", "search", "listen", "door", "trap", "surprise"):
                die = int(self.roller.roll("1d6").dice[0])
                dice_faces = [die]
                succeed_on = int(
                    dc if dc is not None else tuned.get("chance_success", 1) or 1)
                outcome = engines.osr.chance(die, succeed_on=succeed_on)
            elif kind == "thief":
                roll = int(self.roller.roll("1d100").total)
                dice_faces = [roll]
                outcome = engines.osr.thief(roll, value)
            elif kind == "reaction":
                rec = self.roller.roll("2d6")
                dice_faces = list(rec.dice)
                outcome = engines.osr.reaction(int(rec.total))
            elif kind == "morale":
                rec = self.roller.roll("2d6")
                dice_faces = list(rec.dice)
                score = int(dc if dc is not None else value or 7)
                outcome = engines.osr.morale(int(rec.total), score)
            elif kind in ("attack", "hit", "to-hit", "to_hit"):
                natural = int(self.roller.roll("1d20").dice[0])
                dice_faces = [natural]
                target = int(dc if dc is not None else 10)
                atk_bonus = value + int(bonus) - int(penalty)
                outcome = engines.osr.attack(natural, atk_bonus, target)
            elif kind == "wandering":
                die = int(self.roller.roll("1d6").dice[0])
                dice_faces = [die]
                turn = int(dc if dc is not None else 0)
                outcome = engines.osr.wandering(die, turn)
            else:
                natural = int(self.roller.roll("1d20").dice[0])
                dice_faces = [natural]
                target = int(dc if dc is not None else value or 15)
                outcome = engines.osr.save(natural, target)
        elif family == "d20":
            kind = str(difficulty or "check").lower().replace(" ", "").replace("_", "-")
            target = int(dc if dc is not None else tuned.get("default_dc", 15))
            mod = value + int(bonus) - int(penalty)
            if kind in ("take10", "take-10"):
                outcome = engines.d20sys.take10(mod, target)
                dice_faces = [10]
            elif kind in ("take20", "take-20"):
                outcome = engines.d20sys.take20(mod, target)
                dice_faces = [20]
            else:
                natural = int(self.roller.roll("1d20").dice[0])
                dice_faces = [natural]
                if kind == "save":
                    outcome = engines.d20sys.save(natural, mod, target)
                elif kind == "attack":
                    outcome = engines.d20sys.attack(natural, mod, target)
                elif kind in ("init", "initiative"):
                    outcome = engines.d20sys.initiative(natural, mod)
                else:
                    outcome = engines.d20sys.check(natural, mod, target)
        elif family == "fourth":
            natural = int(self.roller.roll("1d20").dice[0])
            dice_faces = [natural]
            target = int(dc if dc is not None else tuned.get("default_dc", 15))
            use_degrees = bool(tuned.get("degrees")) or str(difficulty or "").lower() in (
                "degrees", "degree", "pf2e",
            )
            kind = str(difficulty or "skill").lower()
            bonus_total = value + int(bonus) - int(penalty)
            if kind in ("attack", "power", "ac", "fortitude", "reflex", "will"):
                outcome = engines.fourth.attack(
                    natural, bonus_total, target, degrees=use_degrees)
            else:
                outcome = engines.fourth.skill(
                    natural, bonus_total, target, degrees=use_degrees)
        elif family == "fifth":
            natural = int(self.roller.roll("1d20").dice[0])
            other = None
            adv = bonus > 0 and penalty <= 0
            dis = penalty > 0 and bonus <= 0
            if adv or dis:
                other = int(self.roller.roll("1d20").dice[0])
                dice_faces = [natural, other]
            else:
                dice_faces = [natural]
            named = {"easy": "dc_easy", "medium": "dc_medium", "hard": "dc_hard"}
            diff = str(difficulty or "").lower()
            if diff in named and dc is None:
                dc = int(tuned.get(named[diff], 15))
            target = int(dc if dc is not None else tuned.get("dc_medium", 15))
            kind = diff if diff in ("attack", "save", "death", "concentration") else "check"
            if kind == "attack":
                outcome = engines.fifth.attack(
                    natural, value, target, advantage=adv, disadvantage=dis, other=other)
            elif kind == "death":
                outcome = engines.fifth.death_save(natural)
            elif kind == "concentration":
                dmg = int(dc if dc is not None else target)
                # concentration uses damage_taken for DC; bonus is Con mod in ``value``.
                outcome = engines.fifth.concentration(
                    natural, value, dmg, advantage=adv, disadvantage=dis, other=other)
            else:
                outcome = engines.fifth.check(
                    natural, value, target, advantage=adv, disadvantage=dis, other=other)
        elif family == "fate":
            # Fate dice: map 1d3 → −1/0/+1
            for _ in range(4):
                face = int(self.roller.roll("1d3").dice[0]) - 2
                dice_faces.append(face)
            if dc is not None:
                opposition = int(dc)
            elif difficulty is not None and str(difficulty).strip() != "":
                opposition = int(difficulty)
            else:
                opposition = 0
            mode = str(purpose or "").lower()
            if mode.startswith("reroll") or mode == "invoke-reroll":
                # Caller already spent the fate point; replace the four dice.
                dice_faces = [
                    int(self.roller.roll("1d3").dice[0]) - 2 for _ in range(4)
                ]
                outcome = engines.fate.invoke(
                    dice_faces, value, opposition, mode="reroll", new_dice=dice_faces)
            elif invokes > 0:
                outcome = engines.fate.resolve(
                    dice_faces, value, opposition, invokes=invokes)
            elif mode in ("invoke", "invoke-plus2", "plus2"):
                outcome = engines.fate.invoke(
                    dice_faces, value, opposition, mode="plus2")
            else:
                outcome = engines.fate.resolve(
                    dice_faces, value, opposition, invokes=0)
        elif family == "storyteller":
            asked = str(ability or purpose or "").strip().lower()
            if asked == "initiative":
                names = tuned.get("initiative") or ["Dexterity", "Wits"]
                if not isinstance(names, list) or not names:
                    names = ["Dexterity", "Wits"]
                bonus = sum(int(_rating(ent, n) or 0) for n in names)
                face = int(self.roller.roll("1d10").dice[0])
                dice_faces = [face]
                outcome = engines.storyteller.initiative_result(face, bonus, names)
            else:
                spec = _storyteller_spec(tuned)
                # Pool: explicit ``pool``, or ``Attribute+Ability``, or a single rating.
                if pool is not None:
                    pool_n = max(0, int(pool))
                elif "+" in str(ability or ""):
                    left, _, right = str(ability).partition("+")
                    a = _rating(ent, left.strip()) or 0
                    b = _rating(ent, right.strip()) or 0
                    pool_n = engines.storyteller.pool_size(a, b)
                else:
                    pool_n = max(0, int(value))
                marked = ent.data.get("health_marked")
                if marked is not None and str(marked).strip() != "":
                    pen = engines.storyteller.health_penalty(int(marked), spec["health"])
                    if pen is None:
                        raise EngineError(f"{ent.name} is incapacitated and cannot act")
                    pool_n = max(0, pool_n + int(pen))
                if pool_n <= 0 and int(spend or 0) <= 0:
                    raise EngineError(f"{ent.name} has an empty dice pool for {ability}")
                diff = int(dc if dc is not None else spec["difficulty"])
                dice_faces = _storyteller_faces(self, pool_n, spec["again"])
                gained = int(spend or 0) * spec["willpower_gain"]
                # The check is the ruleset's procedure. These faces were already
                # rolled, including explosions, so the procedure does not roll again.
                from . import procedures
                outcome = procedures.storyteller_outcome(
                    spec, dice_faces, difficulty=diff, willpower=gained)
        elif family == "pool":
            # Authored success pool: explicit size, Attribute+Skill, or one rating.
            if pool is not None:
                pool_n = max(0, int(pool))
            elif "+" in str(ability or ""):
                left, _, right = str(ability).partition("+")
                a = _rating(ent, left.strip()) or 0
                b = _rating(ent, right.strip()) or 0
                pool_n = engines.pool.pool_size(a, b)
            else:
                pool_n = max(0, int(value))
            pool_n = max(0, pool_n + int(bonus) - int(penalty))
            if pool_n <= 0:
                raise EngineError(f"{ent.name} has an empty dice pool for {ability}")
            sides = int(tuned.get("die_sides", 6) or 6)
            success_on = int(tuned.get("success_on", 6) or 6)
            need = int(dc if dc is not None else tuned.get("need", 1) or 1)
            read = str(tuned.get("read") or "count")
            dice_faces = [
                int(self.roller.roll(f"1d{sides}").dice[0]) for _ in range(pool_n)
            ]
            outcome = engines.pool.roll(
                dice_faces,
                sides=sides,
                success_on=success_on,
                need=need,
                read=read,
            )
        elif family == "amber":
            other = int(target_rank if target_rank is not None else (dc or 0) or 0)
            kind = str(difficulty or "compare").lower()
            attr = ability or "Warfare"
            if kind in ("endurance", "duration", "long"):
                outcome = engines.amber.endurance_duration(value, other)
            elif kind == "stuff":
                outcome = engines.amber.stuff_note(value)
            elif footing_changed or kind == "footing":
                outcome = engines.amber.footing(
                    value, other, attribute=attr,
                    tactic=str(purpose or "attribute"))
            else:
                outcome = engines.amber.compare(
                    value, other, attribute=attr,
                    footing_changed=False)
        elif family == "quorum":
            # Quorum only rolls dice on Retrieve (d6 vs opacity). Other moves are
            # typed protocol actions via ``quorum_move``.
            state = self._quorum_state()
            opacity = int(dc if dc is not None else state.get("opacity") or engines.quorum.DEFAULT_OPACITY)
            face = int(self.roller.roll("1d6").dice[0])
            dice_faces = [face]
            role = engines.quorum.normalize_role(ent.data.get("role"))
            bonus = engines.quorum.retrieve_bonus(role) + int(spend or 0)
            outcome = engines.quorum.retrieve(face, opacity, bonus=bonus)
        else:
            raise EngineError(f"no resolution engine for ruleset {ruleset!r}")

        return self._record_check(ent, ability, family, purpose, dice_faces, outcome)

    def _record_percentile(self, ent, ability, actor, purpose, report):
        from .coc import PercentileOutcome
        detail = report["detail"]
        outcome = PercentileOutcome(
            roll=report["total"], value=detail["value"], difficulty=report["difficulty"],
            level=report["level"], tens=tuple(detail["tens"]), units=detail["units"],
            hard_div=detail["hard_div"], extreme_div=detail["extreme_div"],
            resolved_success=report["success"], resolved_dc=detail["dc"])
        self.campaign.roll_log.append(self._percentile_record(
            ent.id, outcome.roll, outcome.tens, outcome.units,
            purpose or f"{ability} {outcome.difficulty}",
            detail.get("degree") or outcome.level))
        recorded = dict(outcome.to_dict(), ability=ability)
        detail = report.get("detail") or {}
        if detail.get("opposed"):
            recorded.update({
                "opposed": True,
                "winner": detail.get("winner"),
                "degree": detail.get("degree"),
                "opposition": detail.get("opposition"),
                "opposition_roll": detail.get("opposition_roll"),
                "opposition_value": detail.get("opposition_value"),
            })
        self._results.append({"kind": "check", "ability": ability, "result": recorded})
        self._save()
        return outcome

    def _record_ability(self, ability, actor, purpose, report):
        from .dice import Roll
        from .state import RollRecord
        mod = report["modifier"]
        dc = report["difficulty"]
        formula = "1d20" + (f"{mod:+}" if mod else "")
        faces = tuple(report["dice"])
        roll = Roll(formula, faces, mod, faces)
        rec = RollRecord(new_id("r"), self.campaign.id, now(), actor, formula, report["total"],
                         list(faces), mod, purpose or f"{ability} check vs DC {dc}", report["level"])
        self.campaign.roll_log.append(rec)
        outcome = rules.CheckOutcome(report["success"], report["natural"], mod, dc)
        self._results.extend([{"kind": "roll", "formula": formula, "result": roll.to_dict(),
                               "actor": actor, "purpose": rec.purpose},
                              {"kind": "check", "ability": ability, "dc": dc, "result": outcome.to_dict()}])
        self._save()
        return outcome

    def _record_check(self, ent, ability, family, purpose, dice_faces, outcome):
        from .state import RollRecord

        self.campaign.roll_log.append(RollRecord(
            id=new_id("roll"),
            campaign_id=self.campaign.id,
            ts=now(),
            actor=ent.id,
            formula=family,
            total=int(outcome.total) if isinstance(outcome.total, (int, float)) else 0,
            dice=list(dice_faces),
            modifier=int(outcome.modifier) if isinstance(outcome.modifier, (int, float)) else 0,
            purpose=purpose or f"{ability} ({family})",
            outcome=outcome.level or ("success" if outcome.success else "fail"),
        ))
        payload = outcome.to_dict()
        payload["ability"] = ability
        payload["family"] = family
        self._results.append({"kind": "check", "ability": ability, "result": payload})
        self._save()
        return outcome

    def _percentile_record(self, actor: str, roll: int, tens, units, purpose: str, level: str):
        from .state import RollRecord, now
        return RollRecord(
            id=new_id("roll"),
            campaign_id=self.campaign.id,
            ts=now(),
            actor=actor,
            formula="d100",
            total=roll,
            dice=[*tens, units],
            modifier=0,
            purpose=purpose,
            outcome=level,
        )

    # -- combat --
    def _storyteller_family(self) -> bool:
        from .engines import family_for
        return family_for(getattr(self.campaign, "ruleset", "") or "") == "storyteller"

    def _storyteller_pool_size(self, ent, spec: dict) -> int:
        """Dice in a blow: an authored pool, else the attack attribute + ability, else NdM's count."""
        from . import engines
        raw = ent.data.get("pool")
        if isinstance(raw, bool):
            raw = None
        if isinstance(raw, int):
            return max(0, raw)
        if isinstance(raw, str) and raw.strip().isdigit():
            return max(0, int(raw.strip()))
        attr = _rating(ent, spec["attack_attribute"]) or 0
        ability = _rating(ent, spec["attack_ability"]) or 0
        if attr or ability:
            return engines.storyteller.pool_size(attr, ability)
        damage = str(ent.data.get("damage") or "")
        count, _, rest = damage.partition("d")
        if count.strip().isdigit() and rest.strip():
            return int(count.strip())
        return 0

    def _storyteller_soak_size(self, ent, spec: dict) -> int:
        raw = ent.data.get("soak")
        if isinstance(raw, int) and not isinstance(raw, bool):
            return max(0, raw)
        return max(0, int(_rating(ent, spec["soak"]) or 0))

    def _storyteller_pool(self, ent, size: int, spec: dict, *, soak: bool = False) -> list[int]:
        """Draw a wounded pool with its rerolls. Soak ignores the wound penalty."""
        if self._runs_on_rust():
            return list(self._shared_program(
                "storyteller_pool", ent, {"pool": size, "soak": soak})["dice"])
        from . import engines
        from .core_bridge import require_python_gameplay
        require_python_gameplay("attack")
        marked = None if soak else ent.data.get("health_marked")
        if marked is not None and str(marked).strip() != "":
            pen = engines.storyteller.health_penalty(int(marked), spec["health"])
            if pen is None:
                raise EngineError(f"{ent.name} is incapacitated and cannot act")
            size = max(0, size + int(pen))
        if size <= 0 and not soak:
            raise EngineError(f"{ent.name} has an empty dice pool")
        return _storyteller_faces(self, size, spec["again"])

    def _storyteller_blow(self, atk, tgt, purpose: str | None, spec: dict):
        """One Storyteller blow: attack pool, soak pool, remaining successes as damage."""
        faces = self._storyteller_pool(atk, self._storyteller_pool_size(atk, spec), spec)
        soak_n = self._storyteller_soak_size(tgt, spec)
        soak_faces = self._storyteller_pool(tgt, soak_n, spec, soak=True) if soak_n else []
        from . import procedures
        numbers = procedures.storyteller_attack_numbers(
            spec, faces, soak_faces, difficulty=spec["difficulty"])
        soak_successes = 0 if numbers["soak_level"] == "botch" else int(numbers["soak_total"])
        net = 0 if numbers["attack_level"] == "botch" else int(numbers["damage"])
        if net:
            tgt.data["health_marked"] = int(tgt.data.get("health_marked") or 0) + net
            self.apply_damage(tgt.id, net, source=f"{atk.name}'s attack")
        outcome = rules.AttackOutcome(
            natural=int(numbers["attack_total"]), to_hit=0, ac=soak_successes, hit=net > 0,
            critical=numbers["attack_level"] == "exceptional",
            fumble=numbers["attack_level"] == "botch",
            damage=net, damage_formula="d10 pool")
        self._results.append({
            "kind": "attack", "attacker": atk.id, "target": tgt.id,
            "result": outcome.to_dict(),
            "storyteller": {
                "dice": list(numbers["dice"]),
                "successes": int(numbers["attack_total"]),
                "soak": soak_successes,
                "soak_dice": list(numbers["soak_dice"]),
                "level": numbers["attack_level"],
            },
        })
        return outcome

    def _storyteller_attack(self, atk, tgt, purpose: str | None):
        if self.hold_roll_pause:
            self._park_roll({
                "kind": "waiting_roll", "route": "attack", "actor": atk.id,
                "name": "attack",
                "session": {"pause": {"kind": "waiting_roll",
                                      "prompt": "Waiting for the roll",
                                      "participant": atk.id}},
                "resume": {"actor": atk.id, "target": tgt.id, "purpose": purpose},
            })
            raise RollParked()
        spec = _storyteller_spec(self._rules())
        outcome = self._storyteller_blow(atk, tgt, purpose, spec)
        if atk.kind == "pc" and tgt.kind == "enemy" and tgt.alive() and outcome.hit:
            self._ensure_fight(atk)
            self._storyteller_blow(tgt, atk, f"{tgt.name} answers", spec)
        elif atk.kind == "pc" and tgt.kind == "enemy" and tgt.alive():
            self._ensure_fight(atk)
        clock = self._advance_round(atk)
        if clock and self._results:
            self._results[-1]["clock"] = clock
        return outcome

    def attack(self, attacker: str, target: str, damage_formula: str | None = None,
               purpose: str | None = None, command_id: str | None = None):
        """Resolve one attack: to-hit vs AC, then (on a hit) apply damage.

        Uses the attacker's ``damage`` field by default. Returns an
        :class:`rules.AttackOutcome`. A natural 1 always misses; a natural 20
        always hits and doubles damage.
        """
        if not getattr(self, "_in_seated_command", False):
            spec = {
                "type": "attack", "actor": attacker, "target": target,
                "damage": damage_formula, "purpose": purpose,
            }
            if command_id:
                spec["command_id"] = command_id
            return self._direct_seated(spec, self._attack_from_result)
        atk = self._resolve(attacker)
        self._require_alive(atk)
        if atk.data.get("pending_attack"):
            raise PendingAttackError(attacker)
        tgt = self._resolve(target)
        if tgt.kind == "enemy" and atk.kind == "pc":
            tgt = self._require_hostile_here(atk, target)
        elif not tgt.alive():
            raise TargetDownError(f"{tgt.name!r} is already down")
        if self._storyteller_family():
            return self._storyteller_attack(atk, tgt, purpose)
        # A seat's own procedure reaches another seat. An enemy keeps its card, so
        # the blow reads the attacker's bonus and damage and the enemy's armour.
        if (tgt.kind == "pc" and self.procedure_doc is not None
                and "attack" in self._procedure_action_ids()):
            played = self.kernel_action(atk.id, "attack", target=tgt.id)
            return self._procedure_attack_outcome(played, tgt)
        # A table with its own rules and no blow of its own still swings on Rust.
        # Only a save from before pins keeps the Python blow.
        if self._runs_on_rust():
            return self._seated_attack(atk, tgt, damage_formula, purpose)
        from .core_bridge import require_python_gameplay
        require_python_gameplay("attack")
        if self.hold_roll_pause:
            self._park_roll({
                "kind": "waiting_roll", "route": "attack", "actor": atk.id,
                "name": "attack",
                "session": {"pause": {"kind": "waiting_roll",
                                      "prompt": "Waiting for the roll",
                                      "participant": atk.id}},
                "resume": {"actor": atk.id, "target": tgt.id,
                           "damage": damage_formula, "purpose": purpose},
            })
            raise RollParked()
        to_hit = atk.data.get("to_hit", (atk.data.get("modifiers") or {}).get("attack", 0))
        roll_formula = "1d20" + (f"+{to_hit}" if to_hit > 0 else (f"{to_hit}" if to_hit < 0 else ""))
        rec = self.roll(roll_formula, actor=attacker, purpose=purpose or f"attack {tgt.name}")
        natural = sum(rec.dice)
        dmg_formula = damage_formula or atk.data.get("damage")
        # Decide the hit *first* (a fumble/critical doesn't depend on damage), so we
        # only roll damage when it actually lands — no wasted rolls on a miss.
        crit, fumble, mult = self._hit_bounds()
        pre = rules.resolve_attack(natural, to_hit, tgt.ac or 0, 0, dmg_formula,
                                   crit_on=crit, fumble_on=fumble, crit_multiplier=mult)
        rec.outcome = "hit" if pre.hit else "miss"
        dmg_total = 0
        if pre.hit and dmg_formula:
            dmg_roll = self.roll(dmg_formula, actor=attacker,
                                purpose=f"damage for {attacker}->{tgt.name}")
            dmg_total = dmg_roll.total
        outcome = rules.resolve_attack(natural, to_hit, tgt.ac or 0, dmg_total, dmg_formula,
                                       crit_on=crit, fumble_on=fumble, crit_multiplier=mult)
        if outcome.hit and outcome.damage:
            self.apply_damage(target, outcome.damage, source=f"{attacker}'s attack")
        # A swing at a foe who is still standing is the fight, hit or miss.
        # A killing blow has already settled threat — do not raise it over a corpse.
        # Dicebound enemies open on the next roll_round (D-015). Other rulesets
        # may still stage an immediate answer on a hit.
        if atk.kind == "pc" and tgt.kind == "enemy" and tgt.alive():
            self._ensure_fight(atk)
            if outcome.hit and self.campaign.ruleset != "dicebound":
                self.begin_pending_attack(atk, tgt.id)
        attacked = {"kind": "attack", "attacker": attacker, "target": target,
                    "result": outcome.to_dict()}
        self._results.append(attacked)
        # A combat strike is a round: the place charges its Sanity once, and a card
        # readied this round is still not active until the next one (D-018/D-019).
        clock = self._advance_round(atk)
        if clock:
            attacked["clock"] = clock
        return outcome

    # -- Dicebound enemy open: pending attack + dice-powered reaction window --
    def begin_pending_attack(self, actor_ent: Entity, target_ref: str) -> "dict | None":
        """Stage one attack from a living enemy against the actor.

        The d20 is rolled *now* so the table can see it; damage is not rolled until
        :meth:`resolve_pending`. The pending attack lives on the target entity's data,
        so it is part of the persisted source of truth and survives a refresh.
        """
        if actor_ent.data.get("pending_attack"):
            return None
        from .dicebound_play import begin_pending, pinned
        if pinned(self) is not None:
            return begin_pending(self, actor_ent, target_ref)
        foe = self.campaign.entity(target_ref)
        if foe is None or foe.kind != "enemy" or not foe.alive():
            return None
        if not actor_ent.alive():
            return None
        # Never stage a blow from a foe that is not sharing this place.
        if not self._shares_place(actor_ent, foe):
            return None
        to_hit = int(foe.data.get("to_hit", 0) or 0)
        tier = str(foe.data.get("tier") or "").strip().lower()
        boss = tier == "boss"
        look = die_kind(self._rules(), "boss" if boss else "enemy")
        sides = max(2, int(look.get("sides") or 20))
        # Boss attacks are always 2× d20 keep-highest. Chrome comes from die_kinds;
        # the pair itself is not optional.
        if boss:
            count, keep = 2, "highest"
        else:
            count = max(1, int(look.get("count") or 1))
            keep = str(look.get("keep") or "all").lower()
        formula = f"{count}d{sides}"
        rec = self.roll(formula, actor=foe.id,
                        purpose=f"{foe.name} attacks {actor_ent.name}")
        faces = [int(d) for d in rec.dice]
        if boss and len(faces) < 2:
            # Guarantee two faces on the wire even if a roller misbehaves.
            while len(faces) < 2:
                faces.append(int(self.roller.roll(f"1d{sides}").dice[0]))
        if keep == "lowest":
            natural = min(faces) if faces else 0
        elif keep == "highest" or count > 1:
            natural = max(faces) if faces else 0
        else:
            natural = faces[0] if faces else 0
        ac = int(actor_ent.data.get("ac", 10) or 10)
        damage = foe.data.get("damage")
        attack_name = ""
        attack_line = ""
        table_total = sum(faces) if faces else natural
        attack_extra: dict = {}
        if boss:
            row = self._boss_attack_row(foe, table_total)
            if row is not None:
                if row.get("damage") is not None:
                    damage = row.get("damage")
                attack_name = str(row.get("name") or "").strip()
                attack_line = str(row.get("line") or "").strip()
                if row.get("sanity") is not None:
                    attack_extra["sanity"] = int(row.get("sanity") or 0)
        attack_id = None
        attack_pick: dict | None = None
        chosen = self._choose_enemy_attack(foe)
        if chosen is not None:
            attack, attack_pick = chosen
            attack_id = str(attack.get("id") or "") or None
            if attack.get("damage"):
                damage = attack.get("damage")
            attack_name = str(attack.get("name") or attack_id or "").strip()
            attack_line = str(attack.get("line") or "").strip()
            attack_extra = {}
            if attack.get("sanity") is not None:
                attack_extra["sanity"] = int(attack.get("sanity") or 0)
        pending = {
            "id": new_id("atk"),
            "attacker": foe.id,
            "attacker_name": foe.name,
            "target": actor_ent.id,
            "d20": natural,
            "dice": faces,
            "tier": tier or None,
            "die": "boss" if boss else "enemy",
            "die_label": str(look.get("label") or ("Boss Die" if boss else "Enemy Die")),
            "to_hit": to_hit,
            "total": natural + to_hit,
            "table_total": table_total if boss else None,
            "ac": ac,
            "defence": 0,
            "effective_ac": ac,
            "would_hit": self._blow_lands(foe, natural, to_hit, ac),
            "used": [],
            "damage": damage,
            "attack_id": attack_id,
            "attack_name": attack_name or None,
            "attack_line": attack_line or None,
            "attack_extra": attack_extra or None,
            "attack_choice": attack_pick,
            "reactions": [dict(r) for r in (actor_ent.data.get("reactions") or [])],
        }
        # Being attacked is the fight, even if threat was not raised yet.
        self._ensure_fight(actor_ent)
        rec.outcome = "pending"
        actor_ent.data["pending_attack"] = pending
        if actor_ent.kind == "pc":
            self._note_enemy_attack(actor_ent, foe)
        self.record_event("attack_pending", {"actor": actor_ent.id, **pending})
        self._save()
        return pending

    def _counter_gate(self, ent: Entity, reaction: dict, pending: dict, cost: dict):
        """Player gate for a counter. The enemy d20 already on the blow is not rolled again.

        An authored ``check`` (ability, dc) wins. Otherwise the ability is the
        reaction's attribute — block is Brawn, dodge is Finesse, cover is Vision,
        or the single cost attribute — and the DC is the enemy total already
        rolled. With no attribute to add, the reaction's defence is the d20
        bonus. ``_resolve_gate`` rolls the player's die (omen included): a
        natural 20, or a total of 20 or more, holds.
        """
        authored = reaction.get("check") if isinstance(reaction.get("check"), dict) else {}
        ability = str(authored.get("ability") or "").strip()
        if not ability:
            named = [
                canonical_attribute(str(key), self._rules())
                for key in cost if str(key).strip()
            ]
            if len(named) == 1:
                ability = named[0]
            else:
                ability = {
                    "block": "Brawn",
                    "dodge": "Finesse",
                    "cover": "Vision",
                }.get(str(reaction.get("id") or "").strip().lower(), "")
        if authored.get("dc") is not None:
            dc = int(authored.get("dc") or 0)
        else:
            dc = int(pending.get("total") or (
                int(pending["d20"]) + int(pending.get("to_hit") or 0)))
        check = dict(authored)
        check["ability"] = ability
        check["dc"] = dc
        # Defence raises AC when the counter holds. It bonuses the die only
        # when the reaction names no attribute.
        excess = 0 if ability else int(reaction.get("defence") or 0)
        who = pending.get("attacker_name") or "the blow"
        label = reaction.get("name") or reaction.get("id") or "counter"
        gate = self._build_gate(ent, pending.get("attacker"), check, cost, excess=excess)
        return self._resolve_gate(ent, gate, f"{label} against {who}")

    # -- one counter action per round (D-038) -----------------------------------
    def reaction_limit(self) -> "int | None":
        """Reactions the player may try each round; ``None`` when the ruleset sets no cap.

        Dicebound authors it as the ``reactions_per_round`` engine value (default 1).
        Rulesets that do not carry the value keep their old, uncapped behaviour.
        """
        raw = self._rules().get("reactions_per_round")
        if raw is None or isinstance(raw, bool):
            return None
        try:
            return max(1, int(raw))
        except (TypeError, ValueError):
            return None

    def _reaction_text(self, key: str, default: str, **fill: str) -> str:
        """A reaction line from the ruleset's wording (``labels``), with ``{x}`` filled."""
        labels = self._rules().get("labels")
        text = ""
        if isinstance(labels, dict):
            text = str(labels.get(key) or "").strip()
        text = text or default
        for name, value in fill.items():
            text = text.replace("{" + name + "}", value)
        return text

    def _reaction_failed_line(self, name: str) -> str:
        return self._reaction_text(
            "reaction_failed", "You failed to {action} — the blow lands.",
            action=str(name or "react").strip().lower())

    def _reaction_spent_line(self) -> str:
        return self._reaction_text("reaction_spent", "You have already reacted this round.")

    def _reset_reactions(self, ent: Entity) -> None:
        """A new round (or a finished fight) gives the allowance back."""
        ent.data["reactions_used"] = 0
        ent.data.pop("reaction_last", None)

    def reaction_state(self, actor: str = "pc") -> dict:
        """Whether a reaction may be tried now, and why not (read-only).

        ``allowed`` is true only with a blow staged, the round's allowance not spent
        and no failed reaction already on this blow. ``used`` counts this round's
        tries, ``limit`` is the ruleset's cap (``None`` = uncapped), ``remaining`` what
        is left. ``code`` is ``none_incoming``, ``spent``, ``failed`` or ``None``.
        ``options`` lists the reactions that could still be tried against this blow.
        """
        ent = actor if isinstance(actor, Entity) else self._resolve(actor)
        limit = self.reaction_limit()
        used = int(ent.data.get("reactions_used") or 0)
        pending = ent.data.get("pending_attack")
        pending = pending if isinstance(pending, dict) and pending else None
        last = ent.data.get("reaction_last")
        last = dict(last) if isinstance(last, dict) else None
        code = None
        reason = None
        if pending is None:
            code = "none_incoming"
            reason = NoPendingAttackError(ent.id if not _you(ent.id) else "pc").player_message
        elif pending.get("hit_lands"):
            code = "failed"
            reason = str(pending.get("hit_text") or "") or self._reaction_failed_line(
                str((last or {}).get("name") or "react"))
        elif limit is not None and used >= limit:
            code = "spent"
            reason = self._reaction_spent_line()
        options: list = []
        if code is None and pending is not None:
            taken = {str(x) for x in (pending.get("used") or [])}
            pool = dict(ent.data.get("pool") or {})
            for r in pending.get("reactions") or []:
                rid = str(r.get("id") or "")
                if not rid or rid in taken:
                    continue
                cost = {str(k): int(v) for k, v in (r.get("cost") or {}).items()}
                options.append({
                    "id": rid, "name": str(r.get("name") or rid),
                    "affordable": not affordability_gaps(pool, cost),
                })
        return {
            "allowed": code is None,
            "reason": reason,
            "code": code,
            "used": used,
            "limit": limit,
            "remaining": None if limit is None else max(0, limit - used),
            "spent": bool(limit is not None and used >= limit),
            "last": last,
            "options": options,
        }

    def _require_reaction(self, ent: Entity, actor: str, pending: dict) -> None:
        """Refuse a reaction once the round's allowance is spent or the blow is landing."""
        state = self.reaction_state(ent)
        if state["code"] in ("spent", "failed"):
            raise ReactionSpentError(actor, state["limit"], str(state["reason"]),
                                     kind=str(state["code"]))

    @_phased("react")
    def react(self, actor: str, reaction_id: str, command_id: str | None = None) -> dict:
        """Spend one reaction, then roll the player's action die against the blow.

        The enemy d20 is already on the table and does not roll again. The cost
        is spent either way. A success applies that reaction's defence. A failure is
        final: the blow lands (``hit_lands``), with no retry and no second reaction
        against it. Only ``reactions_per_round`` tries are allowed each round, across
        every blow that round; after that :class:`ReactionSpentError` (D-038).
        """
        if not getattr(self, "_in_seated_command", False):
            spec = {"type": "react", "actor": actor, "reaction": reaction_id}
            if command_id:
                spec["command_id"] = command_id
            return self._direct_seated(spec, self._react_from_result)
        from .dicebound_play import route_engine
        routed = route_engine(self, "react", {"actor": actor, "reaction": reaction_id})
        if routed is not None:
            pending = routed.get("pending_attack")
            if routed.get("resolved"):
                landed = dict(routed.get("resolution") or {})
                landed["resolved"] = True
                if routed.get("auto_resolved"):
                    landed["auto_resolved"] = True
                return landed
            return pending if isinstance(pending, dict) else routed
        ent = self._resolve(actor)
        pending = ent.data.get("pending_attack")
        if not pending:
            raise NoPendingAttackError(actor)
        self._require_reaction(ent, actor, pending)
        reaction = next((r for r in pending.get("reactions") or []
                         if str(r.get("id")) == str(reaction_id)), None)
        if reaction is None:
            raise ReactionError(f"no reaction {reaction_id!r}")
        used = list(pending.get("used") or [])
        if reaction_id in used:
            raise ReactionError(f"reaction {reaction_id!r} already used this attack")
        cost = {str(k): int(v) for k, v in (reaction.get("cost") or {}).items()}
        pool = dict(ent.data.get("pool") or {})
        missing = affordability_gaps(pool, cost)
        if missing:
            raise UnaffordableError(actor, "reaction", reaction_id, missing)
        if self.hold_roll_pause:
            self._park_roll({
                "kind": "waiting_roll", "route": "react", "actor": ent.id,
                "name": reaction_id,
                "session": {"pause": {"kind": "waiting_roll",
                                      "prompt": "Waiting for the roll",
                                      "participant": ent.id}},
                "resume": {"actor": ent.id, "reaction": reaction_id},
            })
            raise RollParked()
        for attr, n in cost.items():
            pool[attr] = pool.get(attr, 0) - n
            if pool[attr] <= 0:
                del pool[attr]
        ent.data["pool"] = pool
        used.append(reaction_id)
        pending["used"] = used
        # One more try is spent this round, whatever the die says (D-038).
        ent.data["reactions_used"] = int(ent.data.get("reactions_used") or 0) + 1
        name = str(reaction.get("name") or reaction_id)
        enemy_face = int(pending["d20"])
        enemy_dice = list(pending.get("dice") or [enemy_face])
        enemy_die = pending.get("die")
        enemy_total = pending.get("total")
        look = die_kind(self._rules(), "player")
        natural, _gate, res, rec = self._counter_gate(ent, reaction, pending, cost)
        # Crit (natural 20, or a total of 20+) holds. Anything short of the DC does not.
        success = res.outcome in ("success", "crit")
        prof = int(res.proficiency)
        total = int(res.total)
        dc = int(res.dc)
        crit, fumble, _mult = self._hit_bounds()
        applied = 0
        if success:
            applied = int(reaction.get("defence", 0) or 0)
            pending["defence"] = int(pending.get("defence", 0)) + applied
            pending["effective_ac"] = int(pending.get("ac", 10)) + pending["defence"]
            pending["would_hit"] = self._blow_lands(
                ent, enemy_face, pending["to_hit"], pending["effective_ac"])
        # The staged enemy strike is unchanged: same face, same dice, same chrome.
        pending["d20"] = enemy_face
        pending["dice"] = enemy_dice
        pending["die"] = enemy_die
        pending["total"] = enemy_total
        slipped = success and not pending.get("would_hit")
        if success and slipped:
            band = f"{name} holds. You slip the blow."
        elif success:
            band = f"{name} holds. Armour {pending.get('effective_ac')}, and the blow still lands."
        else:
            # A failed reaction is final: the hit lands, whatever the enemy die said.
            band = self._reaction_failed_line(name)
            pending["hit_lands"] = True
            pending["would_hit"] = True
            pending["hit_text"] = band
        ent.data["reaction_last"] = {
            "reaction": reaction_id, "name": name, "success": bool(success),
            "attack": pending.get("id"), "text": band,
        }
        counter = {
            "reaction": reaction_id,
            "name": name,
            "d20": int(natural),
            "dice": [int(natural)],
            "proficiency": prof,
            "excess": int(res.excess),
            "omen": int(res.omen),
            "ability": res.ability or None,
            "total": total,
            "dc": dc,
            "success": success,
            "applied": bool(success),
            "defence": applied,
            "slipped": slipped,
            "die": "player",
            "die_label": str(look.get("label") or "Action Die"),
            "cost": cost,
            "note": band,
            "text": band,
            "blow_lands": not success,
        }
        pending["last_counter"] = counter
        ent.data["pending_attack"] = pending
        rec.outcome = "success" if success else "fail"
        self.record_event("reaction", {
            "actor": ent.id, "reaction": reaction_id, "cost": cost,
            "success": success, "d20": int(natural), "total": total, "dc": dc,
            "defence": pending["defence"], "effective_ac": pending["effective_ac"],
            "would_hit": pending["would_hit"],
        })
        self._results.append({
            "kind": "react", "reaction": reaction_id, "counter": counter,
            "pending_attack": pending,
        })
        self._save()
        if not success and self.failed_counter_resolves():
            # D-038: the player takes the hit automatically. The blow resolves here, by
            # the same path "take the blow" uses; the result carries last_counter too.
            landed = self.resolve_pending(actor)
            landed["auto_resolved"] = True
            return landed
        return pending

    def failed_counter_resolves(self) -> bool:
        """Whether a failed counter lands its blow at once (no manual "take the blow")."""
        return bool(self._rules().get("failed_counter_resolves", False))

    @_phased("resolve_pending")
    def resolve_pending(self, actor: str) -> dict:
        from .dicebound_play import route_engine
        routed = route_engine(self, "resolve", {"actor": actor})
        if routed is not None:
            return routed
        """Commit the staged attack: hit/miss against the final AC, then damage.

        The damage die is rolled only now, so a successful dodge produces no damage
        roll at all. A natural 20 still hits and doubles damage.
        """
        ent = self._resolve(actor)
        pending = ent.data.get("pending_attack")
        if not pending:
            raise NoPendingAttackError(actor)
        natural = int(pending["d20"])
        to_hit = int(pending["to_hit"])
        ac = int(pending.get("effective_ac", pending.get("ac", 10)))
        crit, fumble, mult = self._hit_bounds()
        hit = bool(pending.get("hit_lands")) or self._blow_lands(ent, natural, to_hit, ac)
        damage = 0
        damage_dice: list = []
        if hit:
            formula = pending.get("damage")
            if formula:
                rec = self.roll(formula, actor=pending["attacker"],
                                purpose=f"damage: {pending['attacker_name']} -> {ent.name}")
                damage = int(rec.total)
                damage_dice = list(rec.dice)
                if natural == crit:
                    damage *= mult
            if damage:
                source = pending.get("attack_name") or f"{pending['attacker_name']}'s attack"
                self.apply_damage(ent.id, damage, source=str(source))
            extra = pending.get("attack_extra") or {}
            if isinstance(extra, dict) and extra.get("sanity"):
                self._apply_sanity(ent, int(extra["sanity"]),
                                   str(pending.get("attack_name") or "boss attack"))
        result = {**pending, "hit": hit, "damage": damage,
                  "damage_dice": damage_dice, "resolved": True}
        ent.data.pop("pending_attack", None)
        self.record_event("enemy_attack", {"actor": ent.id, **result})
        self._results.append({"kind": "enemy_attack", **result})
        # Multi-foe wave: promote the next queued attacker into the reaction window.
        nxt = self._promote_pending_attack(ent)
        if nxt:
            result["next_pending"] = nxt
        self._save()
        return result

    # -- HP --
    def apply_damage(self, target: str, amount: int, source: str | None = None,
                     command_id: str | None = None) -> int:
        """Reduce HP by ``amount`` (floored at 0). Records a damage event. Returns new HP."""
        if not getattr(self, "_in_seated_command", False):
            pending = self._open_pause()
            if pending is not None:
                raise EngineError("Resolve the open choice before another action")
            spec = {"type": "damage", "target": target, "amount": amount, "source": source}
            if command_id:
                spec["command_id"] = command_id
            return self._direct_seated(spec, lambda result: int(result.get("new_hp") or 0))
        if amount <= 0:
            return self._resolve(target).hp or 0
        tgt = self._resolve(target)
        old = tgt.hp or 0
        new = max(0, old - amount)
        tgt.data["hp"] = new
        if old > 0 and new <= 0:
            conds = tgt.data.setdefault("conditions", [])
            if "down" not in conds:
                conds.append("down")
            self._settle_threat()
            if tgt.kind == "enemy":
                pc = next((e for e in self.campaign.entities.values()
                           if e.kind == "pc"), None)
                if pc is not None:
                    enc = str(tgt.data.get("encounter") or "")
                    self._note_enemy_defeated(pc, tgt)
                    self._unlock_journal(
                        pc, on="defeat",
                        enemy=enc or self._enemy_codex_key(tgt) or tgt.id,
                        encounter=enc or tgt.id)
                    if enc == "bell-horror":
                        self._maybe_finish_case(pc, self.campaign.current_location)
        self.record_event("damage", {"target": tgt.id, "amount": amount,
                                     "from": old, "to": new, "source": source})
        self._results.append({"kind": "damage", "target": target, "amount": amount,
                              "new_hp": new, "source": source})
        if new < old:
            # Edge-trigger stat_below / attack_count listeners.
            self.emit_clock_event(
                "stat_below", actor=tgt if tgt.kind == "pc" else None,
                stat="hp", value=new, who="self", entity=tgt.id,
            )
            if tgt.kind == "enemy":
                counts = tgt.data.setdefault("clock_counters", {})
                taken = int(counts.get("attacks_taken") or 0) + 1
                counts["attacks_taken"] = taken
                self.emit_clock_event(
                    "attack", actor=None, role="taken", entity=tgt.id, n=taken,
                )
                self.emit_clock_event(
                    "attack_count", actor=None, role="taken", entity=tgt.id, n=taken,
                )
        if new < old and tgt.kind == "pc" and self.campaign.ruleset == "dicebound":
            self._roll_omen(tgt, "omen-physical")
            if new <= 0:
                self._mark_player_dead(tgt, "hp")
        self._save()
        return new

    def heal(self, target: str, amount: int, source: str | None = None) -> int:
        if amount <= 0:
            return self._resolve(target).hp or 0
        tgt = self._resolve(target)
        if "dead" in (tgt.conditions or []):
            return tgt.hp or 0
        cap = tgt.data.get("max_hp", tgt.hp or amount)
        new = min(cap, (tgt.hp or 0) + amount)
        tgt.data["hp"] = new
        self.record_event("heal", {"target": tgt.id, "amount": amount, "to": new, "source": source})
        self._results.append({"kind": "heal", "target": target, "amount": amount, "new_hp": new})
        self._save()
        return new

    # -- dicebound economy (decision D-013) --------------------------------
    @_phased("roll_round")
    def roll_round(self, actor: str = "pc", purpose: str | None = None,
                   tick_clock: bool = True, command_id: str | None = None) -> dict:
        """Dicebound: roll the actor's dice into a fresh attribute-point pool.

        Each die lands on one face; the face's attribute-points are summed into the
        actor's **pool** for the round, stored on the entity so it is part of the
        source of truth. The pool is *re-rolled each round* — but the die *faces* are
        not (they are a stable character property). The raw die value is consumed
        through the seeded roller (so the round is reproducible) but recorded as one
        ``roll_round`` event rather than as raw ``dN`` rolls, which read more naturally
        in the GM's context.

        ``tick_clock`` is True for a real player roll (the Roll button) or an explicit
        round. A session preamble that only opens a pool for look/spend passes False
        so looking around does not start the slipway's dock clock.
        """
        if not getattr(self, "_in_seated_command", False):
            spec = {
                "type": "roll_round", "actor": actor, "purpose": purpose,
                "tick_clock": tick_clock,
            }
            if command_id:
                spec["command_id"] = command_id
            return self._direct_seated(spec, self._pool_from_result)
        from .dicebound_play import route_engine
        routed = route_engine(self, "roll_round", {
            "actor": actor, "purpose": purpose, "tick_clock": tick_clock,
        })
        if routed is not None:
            return routed["pool"]
        ent = self._resolve(actor)
        self._require_alive(ent)
        if ent.data.get("pending_attack"):
            raise PendingAttackError(actor)
        if self.hold_roll_pause:
            self._park_roll({
                "kind": "waiting_roll", "route": "roll_round", "actor": ent.id,
                "name": "roll_round",
                "session": {"pause": {"kind": "waiting_roll",
                                      "prompt": "Waiting for the roll",
                                      "participant": ent.id}},
                "resume": {"actor": ent.id, "purpose": purpose, "tick_clock": tick_clock},
            })
            raise RollParked()
        dice = self._aligned_dice(ent)
        pool: dict = {}
        shown: list[dict] = []
        for die in dice:
            if isinstance(die, dict):
                faces = [normalise_face(f) for f in die.get("faces", [])]
                die_id = die.get("id", "die")
            else:  # a Die object, for direct API use
                faces = list(die.faces)
                die_id = die.id
            n = len(faces)
            if n == 0:
                continue
            value = self.roller.roll(f"d{n}").dice[0]
            face = faces[(value - 1) % n]
            shown.append({"die": die_id, "value": value, "face": face})
            for attr, pts in face.items():
                pool[attr] = pool.get(attr, 0) + pts
        ent.data["pool"] = dict(pool)
        # A fresh pool is a fresh round: the reaction allowance comes back (D-038).
        self._reset_reactions(ent)
        # Snapshot so the phone can show what this round opened vs what remains.
        ent.data["pool_at_roll"] = dict(pool)
        hurt = {(str(h.get("die")), int(h.get("index", -1)))
                for h in (ent.data.get("hurt_faces") or [])}
        for face_info in shown:
            if (str(face_info.get("die")), int(face_info.get("value", 0)) - 1) in hurt:
                self.apply_damage(ent.id, 1, source=f"the {face_info.get('die')} die")
        self.record_event("roll_round", {"actor": ent.id, "shown": shown, "pool": dict(pool)})
        rolled = {"kind": "roll_round", "actor": actor, "shown": shown, "pool": dict(pool)}
        self._results.append(rolled)
        # A new pool is a new round: the place charges its Sanity once here (D-018),
        # and a card readied last round becomes active. A place's clock can also
        # move the scene (the skiff leaves on the third counted round). The clock
        # line stays on this result even if the place's toll appends a later one.
        # A session preamble roll that only opens a pool for look/spend does not
        # advance the place clock — only a real player roll (or combat) does.
        was_fighting = bool(self._scene(ent).get("threat"))
        prior_round = int(self._scene(ent).get("combat_round") or 0)
        clock = self._advance_round(ent, tick_clock=tick_clock)
        if clock:
            rolled["clock"] = clock
        # A fresh pool while blows are already in play opens the next fight round.
        scene = self._scene(ent, create=True)
        if was_fighting and scene.get("threat"):
            scene["combat_round"] = max(1, prior_round) + 1
            rolled["combat_round"] = scene["combat_round"]
            self.emit_clock_event("combat_round", actor=ent, place=self.campaign.current_location)
        # Dicebound (D-015): enemies open at the start of a new player round.
        if scene.get("threat"):
            opened = self._open_round_enemy_attacks(ent)
            if opened:
                if opened.get("pending_attack"):
                    rolled["pending_attack"] = opened["pending_attack"]
                if opened.get("queue"):
                    rolled["pending_attack_queue"] = opened["queue"]
                if opened.get("skips"):
                    rolled["enemy_skips"] = opened["skips"]
        self._save()
        return dict(pool)

    # -- hands: what the actor can reach in a fight (decision D-019) ------------
    def _hands(self, ent: Entity) -> list:
        """The item ids currently in the actor's hands (at most :data:`HAND_SLOTS`)."""
        hands = ent.data.get("hands")
        if not isinstance(hands, list):
            return []
        return [str(h) for h in hands if h]

    @staticmethod
    def _wieldable_card(card) -> bool:
        """Whether a pack item may occupy a combat hand (D-019).

        Clues, documents, keys, and other pack gear stay in the pack unless they
        are weapons, tools, or carry authored abilities to play from the grip.
        """
        if not isinstance(card, dict):
            return False
        abilities = card.get("abilities") or []
        if isinstance(abilities, list) and any(isinstance(a, dict) for a in abilities):
            return True
        kind = str(card.get("kind") or "").strip().lower()
        return kind in ("weapon", "tool")

    def _hand_ready(self, ent: Entity, item_id: str) -> bool:
        """Whether a readied item has become active (one round after it was equipped)."""
        ready = ent.data.get("hand_ready") or {}
        at = int(ready.get(item_id, 0) or 0)
        return int(ent.data.get("round_token", 0) or 0) >= at

    def in_combat(self, actor: str = "pc") -> bool:
        """Whether blows are in play for this actor.

        A staged counterattack is combat; so is a scene whose threat has woken. In
        combat only a card in an *active* hand can be played — the pack is out of
        reach. Outside combat the pack can be used freely.
        """
        ent = self._resolve(actor)
        if ent.data.get("pending_attack"):
            return True
        return bool(self._scene(ent).get("threat"))

    # -- combat lock (D-033) -----------------------------------------------------
    def verb_phase_table(self, actor: str = "pc") -> dict:
        """Every verb's phase for ``actor``: system table, then the scenario's retags."""
        ent = actor if isinstance(actor, Entity) else self._resolve(actor)
        table = normalize_verb_phase(self._rules().get("verb_phase"))
        table.update(normalize_verb_phase(ent.data.get("verb_phase")))
        return table

    def verb_phase(self, verb: str, actor: str = "pc") -> str:
        """``combat``, ``noncombat`` or ``either`` for one verb (unlisted: ``either``)."""
        name = VERB_ALIASES.get(str(verb), str(verb))
        return self.verb_phase_table(actor).get(name, "either")

    def combat_foes(self, actor: str = "pc") -> list:
        """The foes that put ``actor`` in combat, as ``[{"id", "name"}]``; empty when free.

        In combat means a blow is staged against the actor (``pending_attack``), or the
        scene's threat has woken (a foe has noticed the party) and a living enemy still
        stands in this place. A woken flag with nobody left standing is a spent fight:
        it does not hold the lock. Read-only; it never settles or awards.
        """
        ent = actor if isinstance(actor, Entity) else self._resolve(actor)
        pending = ent.data.get("pending_attack")
        if isinstance(pending, dict) and pending:
            return [{"id": str(pending.get("attacker") or ""),
                     "name": str(pending.get("attacker_name") or "a foe")}]
        if not self._scene(ent).get("threat"):
            return []
        return [{"id": e.id, "name": e.name} for e in self._living_enemies_here()]

    def _require_phase(self, actor, verb: str) -> None:
        """Refuse a ``noncombat`` verb while the actor is in combat."""
        ent = actor if isinstance(actor, Entity) else self.campaign.entity(actor)
        if ent is None or ent.kind != "pc":
            return
        if self.verb_phase(verb, ent) != "noncombat":
            return
        foes = self.combat_foes(ent)
        if foes:
            raise CombatLockError(ent.id if not _you(ent.id) else "pc", verb,
                                  [f["name"] for f in foes])

    def phase(self, actor: str = "pc") -> dict:
        """What the table may do right now (read-only, safe for the site and the phone).

        ``phase`` is ``combat`` or ``exploration``. ``verbs`` maps every tagged verb to
        ``{"phase": tag, "allowed": bool}``; ``allowed``/``blocked`` list the names.
        ``reason`` is the refusal line a blocked verb gets, or ``None`` out of combat.
        """
        ent = self._resolve(actor)
        foes = self.combat_foes(ent)
        table = self.verb_phase_table(ent)
        verbs = {}
        for name, tag in sorted(table.items()):
            verbs[name] = {"phase": tag, "allowed": not (foes and tag == "noncombat")}
        reason = None
        if foes:
            reason = CombatLockError(ent.id, "", [f["name"] for f in foes]).player_message
        reaction = self.reaction_state(ent)
        knife = self.knife_state(ent.id)
        knife_view = {
            "present": knife["present"],
            "mentioned": knife["mentioned"],
            "ask": {"allowed": bool(knife["ask"]),
                    "reason": None if knife["ask"] else knife["reason"]},
            "force": {"allowed": bool(knife["force"]),
                      "reason": None if knife["force"] else knife["force_reason"]},
        }
        return {
            "knife": knife_view,
            # D-038: may a reaction be tried now, and how many are left this round.
            "reaction": reaction,
            "phase": "combat" if foes else "exploration",
            "in_combat": bool(foes),
            "round": self.combat_round(ent.id),
            "pending_attack": bool(ent.data.get("pending_attack")),
            "foes": foes,
            "verbs": verbs,
            "allowed": [n for n, row in verbs.items() if row["allowed"]],
            "blocked": [n for n, row in verbs.items() if not row["allowed"]],
            "reason": reason,
        }

    def _living_enemies_here(self, loc: str | None = None) -> list:
        """Living enemies standing in ``loc`` (default: the party's current place)."""
        here = loc if loc is not None else self.campaign.current_location
        if not here:
            return []
        return [
            e for e in self.campaign.entities.values()
            if e.kind == "enemy" and e.alive() and e.data.get("location") == here
        ]

    def _foes_block_exit(self, actor: str | Entity = "pc") -> bool:
        """True once this actor has been noticed and a foe still stands here.

        Threat, or a blow already in the air, means they have seen you — you
        cannot walk, force a door, or cast off while they still stand. A living
        enemy who has not noticed you does not bar the way; that is the sneak
        window. A cleared fight is settled before this check so a dead foe
        cannot keep the doors shut.
        """
        ent = actor if isinstance(actor, Entity) else self._resolve(actor)
        if ent.data.get("pending_attack"):
            return True
        self._settle_threat()
        if not self._scene(ent).get("threat"):
            return False
        return bool(self._living_enemies_here())

    def combat_round(self, actor: str = "pc") -> int:
        """1-based fight round while a threat is live; 0 when there is no fight."""
        ent = self._resolve(actor)
        scene = self._scene(ent)
        if not scene.get("threat") and not ent.data.get("pending_attack"):
            return 0
        return max(1, int(scene.get("combat_round") or 1))

    def _raise_threat(self, scene: dict) -> None:
        """Mark the scene as a fight and start (or keep) the combat round clock.

        The first notice holds the enemy swing until the next counted round, so
        appearing and striking are not the same beat.
        """
        if not scene.get("threat"):
            scene["threat"] = True
            scene["combat_round"] = 1
            pc = next((e for e in self.campaign.entities.values() if e.kind == "pc"), None)
            token = int((pc.data.get("round_token", 0) if pc is not None else 0) or 0)
            scene["attack_from_round"] = token + 1
        else:
            scene["threat"] = True
            if not int(scene.get("combat_round") or 0):
                scene["combat_round"] = 1
        # Every foe the table can now see goes into each player's Enemies codex.
        for pc in [e for e in self.campaign.entities.values() if e.kind == "pc"]:
            self._journal_see_enemies_here(pc)

    @_phased("equip")
    def equip(self, actor: str, item: str, replace: str | None = None) -> dict:
        from .dicebound_play import route_engine
        routed = route_engine(self, "equip", {
            "actor": actor, "item": item, "replace": replace,
        })
        if routed is not None:
            return routed
        """Ready an item into one of the two hands. It becomes active next round.

        Equipping — or swapping one hand item out for another — costs a round: the
        card is held at once, but :meth:`use_ability` refuses it until the round token
        has advanced. ``replace`` names the hand item to stow when both hands are full.
        """
        ent = self._resolve(actor)
        self._require_alive(ent)
        if ent.data.get("pending_attack"):
            raise PendingAttackError(actor)
        card = self._find_item(ent, item)
        if card is None:
            raise ItemNotFoundError(actor, item)
        item_id = str(card.get("id") if isinstance(card, dict) else card)
        wield = card if isinstance(card, dict) else {"id": item_id}
        if not self._wieldable_card(wield):
            raise EngineError(f"{item!r} is not something you can ready into a hand")
        hands = self._hands(ent)
        if item_id in hands:
            raise EngineError(f"{item!r} is already in hand")
        ready = dict(ent.data.get("hand_ready") or {})
        replaced = None
        locked_slots = sum(int(a.get("slots") or 0) for a in self._ailments(ent))
        slots = int(self._rules().get("hand_slots", HAND_SLOTS)) - locked_slots
        if len(hands) >= slots:
            if not replace:
                raise EngineError("both hands are full; name the item to swap out")
            old = self._find_item(ent, replace)
            old_id = str(old.get("id") if isinstance(old, dict) else old) if old else ""
            if old_id not in hands:
                raise EngineError(f"{replace!r} is not in hand")
            hands.remove(old_id)
            ready.pop(old_id, None)
            replaced = old_id
        hands.append(item_id)
        round_token = int(ent.data.get("round_token", 0) or 0)
        ready[item_id] = round_token + int(self._rules().get("ready_after_rounds", 1))
        ent.data["hands"] = hands
        ent.data["hand_ready"] = ready
        payload = {"actor": ent.id, "item": item_id, "replaced": replaced,
                   "round": round_token, "ready_at": ready[item_id]}
        self.record_event("equip", payload)
        out = {"kind": "equip", **payload}
        self._results.append(out)
        self._save()
        return out

    @_phased("unequip")
    def unequip(self, actor: str, item: str) -> dict:
        """Stow a hand item back into the pack. Free — but the next equip costs a round."""
        ent = self._resolve(actor)
        self._require_alive(ent)
        if ent.data.get("pending_attack"):
            raise PendingAttackError(actor)
        hands = self._hands(ent)
        card = self._find_item(ent, item)
        item_id = str(card.get("id") if isinstance(card, dict) else card) if card else str(item)
        if item_id not in hands:
            raise EngineError(f"{item!r} is not in hand")
        hands.remove(item_id)
        ready = dict(ent.data.get("hand_ready") or {})
        ready.pop(item_id, None)
        ent.data["hands"] = hands
        ent.data["hand_ready"] = ready
        payload = {"actor": ent.id, "item": item_id}
        self.record_event("unequip", payload)
        out = {"kind": "unequip", **payload}
        self._results.append(out)
        self._save()
        return out

    def _auto_equip_empty_hands(self, ent: Entity, item_id: str) -> dict | None:
        """Ready a just-taken item when at least one hand slot is free.

        A pickup into an empty grip is already held — it is active at once, unlike
        a pack-to-hand ``equip`` which waits a round. Only when every hand is full
        does the take stay in the pack until the player swaps.
        """
        if self.campaign.ruleset != "dicebound":
            return None
        hands = list(self._hands(ent))
        locked_slots = sum(int(a.get("slots") or 0) for a in self._ailments(ent))
        slots = int(self._rules().get("hand_slots", HAND_SLOTS)) - locked_slots
        if slots <= 0 or len(hands) >= slots or item_id in hands:
            return None
        card = self._find_item(ent, item_id)
        if card is None:
            world = self._world_item(item_id)
            if world is not None:
                card = {
                    "id": world.id,
                    "name": world.name,
                    "kind": world.data.get("kind"),
                    "abilities": list(world.data.get("abilities") or []),
                }
        if not self._wieldable_card(card):
            return None
        round_token = int(ent.data.get("round_token", 0) or 0)
        ready = dict(ent.data.get("hand_ready") or {})
        ready[item_id] = round_token  # gripped now — usable this round
        hands.append(item_id)
        ent.data["hands"] = hands
        ent.data["hand_ready"] = ready
        payload = {"actor": ent.id, "item": item_id, "replaced": None,
                   "round": round_token, "ready_at": ready[item_id],
                   "from_take": True}
        self.record_event("equip", payload)
        self._results.append({"kind": "equip", **payload})
        return payload

    @_phased("use_ability")
    def use_ability(self, actor: str, item: str, ability: str, target: str | None = None,
                    purpose: str | None = None, spend: dict | None = None,
                    command_id: str | None = None):
        """Play a card: spend its ability's dice-cost from the actor's pool and apply
        the effect. **Validates before mutating**, so a rejected play (not in hand, no
        such ability, or unaffordable) leaves the world unchanged — the same boundary as
        an impossible transfer.

        The cost is *committed* first (the dice are spent regardless of outcome — the
        tension of the economy). If the ability declares a ``check``, the effect is
        applied only on a success (else the optional ``fail_effect``). Returns the result.

        In combat the card must be in an *active* hand: the pack is out of reach, and a
        card readied this round is not active until the next one (D-019).
        """
        if not getattr(self, "_in_seated_command", False):
            spec = {
                "type": "use_ability", "actor": actor, "item": item,
                "ability": ability, "target": target, "purpose": purpose,
                "spend": spend,
            }
            if command_id:
                spec["command_id"] = command_id
            return self._direct_seated(spec, self._card_from_result)
        from .dicebound_play import route_engine
        routed = route_engine(self, "use_ability", {
            "actor": actor, "item": item, "ability": ability, "target": target,
            "purpose": purpose, "spend": spend,
        })
        if routed is not None:
            return routed
        ent = self._resolve(actor)
        self._require_alive(ent)
        if ent.data.get("pending_attack"):
            raise PendingAttackError(actor)
        card = self._find_item(ent, item)
        if card is None:
            self._results.append({"kind": "use_ability", "actor": actor, "item": item,
                                  "rejected": True, "reason": "not in hand"})
            raise ItemNotFoundError(actor, item)
        item_id = str(card.get("id") if isinstance(card, dict) else card)
        # The two-hand model belongs to the dicebound economy (D-019). Other rulesets
        # keep their own reach rules: a CoC investigator reads a diary from the pack.
        if self.campaign.ruleset == "dicebound" and self.in_combat(actor):
            if item_id not in self._hands(ent):
                self._results.append({"kind": "use_ability", "actor": actor, "item": item,
                                      "rejected": True, "reason": "not in hand"})
                raise NotInHandError(actor, item)
            if not self._hand_ready(ent, item_id):
                self._results.append({"kind": "use_ability", "actor": actor, "item": item,
                                      "rejected": True, "reason": "not yet active"})
                raise HandNotReadyError(actor, item)
        locked = {a.get("item") for a in self._ailments(ent) if a.get("item")}
        if item_id in locked:
            self._results.append({"kind": "use_ability", "actor": actor, "item": item,
                                  "rejected": True, "reason": "that hand will not answer"})
            raise EngineError("that hand will not answer")
        world_card = self.campaign.entities.get(item_id) or self._world_item(item_id)
        if world_card is not None and world_card.data.get("broken"):
            raise EngineError(f"{world_card.name} is broken")
        return self._play_card(ent, actor, card, item, ability, target, purpose, spend,
                               kind="use_ability")

    def _play_card(self, ent, actor: str, card, item_label: str, ability,
                   target: str | None, purpose: str | None, spend: dict | None,
                   *, kind: str = "use_ability") -> dict:
        """Shared card play: validate the ability, commit the cost, resolve the gate,
        apply the effect, and stage the enemy's answer.

        A card in hand and an improvised object grabbed from the room go through the
        same economy, so a play costs and lands the same however it was reached.
        """
        ab = find_ability(card, ability)
        if ab is None:
            self._results.append({"kind": kind, "actor": actor, "item": item_label,
                                  "rejected": True, "reason": "no such ability"})
            raise AbilityNotFoundError(actor, item_label, ability)
        cost = {str(k): int(v) for k, v in (ab.get("cost") or {}).items()}
        # ``spend`` is the total to commit per attribute, not an extra on top.
        # Omitted keys keep the ability's requirement. Declaring less than the
        # requirement, or an attribute the ability does not use, is rejected
        # before anything moves.
        commit = dict(cost)
        if spend:
            declared = {str(k): int(v) for k, v in spend.items()}
            short = [k for k, need in cost.items() if int(declared.get(k, need)) < int(need)]
            extra_keys = [k for k in declared if k not in cost]
            if short or extra_keys:
                self._results.append({"kind": kind, "actor": actor, "item": item_label,
                                      "rejected": True, "reason": "below requirement",
                                      "missing": short or extra_keys})
                raise UnaffordableError(actor, item_label, ability, short or extra_keys)
            commit = {k: int(declared.get(k, need)) for k, need in cost.items()}
        pool = dict(ent.data.get("pool") or {})
        missing = affordability_gaps(pool, commit)
        if missing:
            self._results.append({"kind": kind, "actor": actor, "item": item_label,
                                  "rejected": True, "reason": "unaffordable", "missing": missing})
            raise UnaffordableError(actor, item_label, ability, missing)
        # A damage card aimed at "the foe" with only one enemy here picks them.
        wants_target = any("damage" in (ab.get(k) or {}) for k in
                           ("effect", "partial_effect", "fail_effect"))
        if wants_target and not target:
            target = self._sole_foe_ref(ent)
        aim_point: dict | None = None
        # Hostile targets must share the actor's place — no dock→square telefrag.
        # A weak-point name resolves to the foe and marks the aimed seal/eye/…
        if target and wants_target:
            foe, aim_point = self._resolve_combat_aim(ent, target)
            target = foe.id
        if self.hold_roll_pause and isinstance(ab, dict) and ab.get("check"):
            self._park_roll({
                "kind": "waiting_roll", "route": kind, "actor": ent.id,
                "name": str(ability),
                "session": {"pause": {"kind": "waiting_roll",
                                      "prompt": "Waiting for the roll",
                                      "participant": ent.id}},
                "resume": {
                    "actor": ent.id, "item": item_label, "ability": ability,
                    "target": target, "purpose": purpose, "spend": spend,
                },
            })
            raise RollParked()
        # Commit the cost: the dice are spent whether the attempt succeeds or not.
        for attr, n in commit.items():
            pool[attr] = pool.get(attr, 0) - n
            if pool[attr] <= 0:
                del pool[attr]
        ent.data["pool"] = pool
        # Resolve the outcome. A card that declares a `check` is resolved through the
        # *situational* gate (decision D-013 / open question O-019): its difficulty is
        # derived, not flat — the environment (the current location's modifiers), the
        # target (its resistances), and the action itself all shift which d20 counts as
        # success vs failure, with an optional near-miss 'partial' band. The dice were
        # already committed above, so the gate only decides *which* effect lands; the
        # cost is paid whichever way it comes down.
        check = ab.get("check")
        force = 0
        if check:
            check_attr = str(check.get("ability") or "")
            force = int(commit.get(check_attr, 0)) if check_attr else 0
            excess_pts = max(0, force - int(cost.get(check_attr, 0)))
            bonus = min(EXCESS_CAP, excess_pts)
            gate = self._build_gate(ent, target, check, cost, excess=bonus,
                                   weak_point=aim_point)
            natural, gate, res, rec = self._resolve_gate(
                ent, gate, purpose or f"{item_label}: {ability} gate")
            result = res.outcome  # "crit" | "success" | "partial" | "fail"
            effect = self._effect_for(ab, result)
            if result == "crit" and "damage" in effect and force:
                raw = effect["damage"]
                if isinstance(raw, (int, float)):
                    effect["damage"] = int(raw) + force
                else:
                    text = str(raw).strip()
                    if text.lstrip("-").isdigit():
                        effect["damage"] = int(text) + force
                    else:
                        try:
                            spec = parse_formula(text)
                        except DiceError:
                            pass  # Keep the existing invalid-effect handling.
                        else:
                            keep = (f"kh{spec['kh']}" if spec["kh"] else
                                    f"kl{spec['kl']}" if spec["kl"] else "")
                            effect["damage"] = (
                                f"{spec['count']}d{spec['sides']}{spec['mod'] + force:+d}{keep}"
                            )
            breakdown = gate.breakdown(natural)
            breakdown["force"] = force
            if aim_point is not None:
                breakdown["weak_point"] = str(aim_point.get("id") or aim_point.get("name") or "")
            rec.outcome = result
        else:
            result = "done"
            effect = dict(ab.get("effect") or {})
            breakdown = None
        applied = self._apply_effect(ent, target, effect, weak_point=aim_point)
        # A swing at a foe who is still standing wakes the fight, hit or miss.
        # A killing blow has already settled it — do not raise threat over a corpse.
        # Dicebound enemies open on the next roll_round (D-015).
        if target and ent.kind == "pc":
            try:
                tgt_ent = self._resolve(target)
            except EngineError:
                tgt_ent = None
            if tgt_ent is not None and tgt_ent.kind == "enemy" and tgt_ent.alive():
                self._ensure_fight(ent)
        target_name = ""
        if target:
            try:
                target_name = self._resolve(target).name
            except Exception:
                target_name = str(target)
        if aim_point is not None:
            mark = str(aim_point.get("name") or aim_point.get("id") or "").strip()
            if mark:
                target_name = f"{target_name}'s {mark}" if target_name else mark
        payload = {"actor": ent.id, "item": item_label, "ability": ability, "cost": commit,
                   "result": result, "effect": effect, "target": target,
                   "target_name": target_name}
        if aim_point is not None:
            payload["weak_point"] = str(aim_point.get("id") or aim_point.get("name") or "")
        if breakdown is not None:
            payload["gate"] = breakdown
        self.record_event("ability_used", payload)
        out = {"kind": kind, "actor": actor, "item": item_label, "ability": ability,
               "cost": commit, "result": result, "target": target,
               "target_name": target_name, "effect": effect,
               **({"gate": breakdown} if breakdown else {}),
               **({"weak_point": payload.get("weak_point")} if aim_point else {}),
               **applied}
        self._results.append(out)
        # Item-use clocks (durability / unlock) on the source item entity.
        item_ent = self.campaign.entities.get(str(card.get("id") if isinstance(card, dict) else card))
        if item_ent is None:
            item_ent = self._world_item(str(card.get("id") if isinstance(card, dict) else "") or item_label)
        if item_ent is not None:
            self.emit_clock_event(
                "item_use", actor=ent, item=item_ent.id,
                ability=str(ability or ""), owner=item_ent.id,
            )
        self._save()
        return out

    @_phased("strike")
    def strike(self, actor: str, target: str, attribute: str | None = None,
               purpose: str | None = None, command_id: str | None = None) -> dict:
        """A bare-fisted attack: 1 Brawn or 1 Finesse, no bonus, no critical.

        The fallback when no weapon is in hand. It costs one attribute-point from the
        round's pool (the player names Brawn or Finesse; omitted, the engine takes the
        first the pool can pay). The d20 carries no to-hit bonus, a hit deals a flat
        1 damage, and a natural 20 is only a hit — never a doubled critical. A hit wakes
        the threat; Dicebound enemies open on the next ``roll_round`` (D-015).
        """
        if not getattr(self, "_in_seated_command", False):
            spec = {
                "type": "strike", "actor": actor, "target": target,
                "attribute": attribute, "purpose": purpose,
            }
            if command_id:
                spec["command_id"] = command_id
            return self._direct_seated(spec, self._strike_from_result)
        from .dicebound_play import route_engine
        routed = route_engine(self, "strike", {
            "actor": actor, "target": target, "attribute": attribute, "purpose": purpose,
        })
        if routed is not None:
            return routed
        ent = self._resolve(actor)
        self._require_alive(ent)
        if ent.data.get("pending_attack"):
            raise PendingAttackError(actor)
        tgt, aim_point = self._resolve_combat_aim(ent, target)
        tuned = self._rules()
        cost = int(tuned.get("fist_cost", 1))
        names = tuned.get("fist_attributes") or ["Brawn", "Finesse"]
        names = [str(a) for a in names]
        pool = dict(ent.data.get("pool") or {})
        attr = str(attribute or "").strip()
        if attr:
            attr = attr[:1].upper() + attr[1:].lower()
        canonical = {a.lower(): a for a in names}
        if attr.lower() in canonical:
            attr = canonical[attr.lower()]
        if attr not in names:
            attr = next((a for a in names if int(pool.get(a, 0) or 0) >= cost), "")
        if not attr or int(pool.get(attr, 0) or 0) < cost:
            raise UnaffordableError(actor, "fists", "strike",
                                    [" or ".join(f"{a} x{cost}" for a in names)])
        if self.hold_roll_pause:
            self._park_roll({
                "kind": "waiting_roll", "route": "strike", "actor": ent.id,
                "name": "strike",
                "session": {"pause": {"kind": "waiting_roll",
                                      "prompt": "Waiting for the roll",
                                      "participant": ent.id}},
                "resume": {
                    "actor": ent.id, "target": tgt.id, "attribute": attr,
                    "purpose": purpose,
                },
            })
            raise RollParked()
        pool[attr] = int(pool[attr]) - cost
        if pool[attr] <= 0:
            del pool[attr]
        ent.data["pool"] = pool
        to_hit = int(tuned.get("fist_to_hit", 0) or 0) - self._omen_penalty(ent)
        ac = int(tgt.ac or 0)
        if aim_point is not None:
            ac = max(1, ac + int(aim_point.get("ac_mod") or 0))
        natural, rec = self._player_natural(ent, purpose or f"bare fist at {tgt.name}")
        crit_on, fumble_on, mult = self._hit_bounds()
        hit = self._blow_lands(ent, natural, to_hit, ac)
        rec.outcome = "hit" if hit else "miss"
        damage = 0
        critical = False
        glancing = False
        if hit:
            damage = int(tuned.get("fist_damage", 1))
            if tuned.get("fist_crit") and natural == crit_on:
                critical = True
                damage *= mult
            scaled = self._scale_body_shot(tgt, damage, aim_point)
            glancing = bool(aim_point is None and scaled != damage)
            damage = scaled
            self.apply_damage(tgt.id, damage, source=f"{ent.name}'s fist")
        mark_hit = self._apply_mark_on_hit(ent, tgt, aim_point) if hit else {}
        # A fist at a foe who is still standing is the fight, hit or miss.
        # A killing blow has already settled threat. Round-start opens the
        # enemy blow (D-015).
        if tgt.alive():
            self._ensure_fight(ent)
        clock = self._advance_round(ent)
        payload = {"actor": ent.id, "target": tgt.id, "attribute": attr,
                   "cost": {attr: cost}, "d20": natural, "ac": ac, "hit": hit,
                   "critical": critical, "damage": damage}
        if aim_point is not None:
            payload["weak_point"] = str(aim_point.get("id") or aim_point.get("name") or "")
        if glancing:
            payload["glancing"] = True
        if mark_hit:
            payload["mark_effect"] = mark_hit
        if clock:
            payload["clock"] = clock
        self.record_event("strike", payload)
        out = {"kind": "strike", **payload}
        self._results.append(out)
        self._save()
        return out

    @_phased("improvise")
    def improvise(self, actor: str, item: str, ability: str | None = None,
                  target: str | None = None, purpose: str | None = None,
                  spend: dict | None = None, command_id: str | None = None) -> dict:
        """Grab an object in the room and use it this round — a quick action (D-019).

        A bottle, a glass, a chair: improvised things are *not* pack items. They are
        snatched and used in the same round, with no equip delay — the contrast with a
        readied card. They are spent by the act: an improvised object has ``uses``
        (default 1) and, when the last use is gone, it breaks and leaves the room.
        """
        if not getattr(self, "_in_seated_command", False):
            spec = {
                "type": "improvise", "actor": actor, "item": item,
                "ability": ability, "target": target, "purpose": purpose,
                "spend": spend,
            }
            if command_id:
                spec["command_id"] = command_id
            return self._direct_seated(spec, self._card_from_result)
        from .dicebound_play import route_engine
        routed = route_engine(self, "improvise", {
            "actor": actor, "item": item, "ability": ability, "target": target,
            "purpose": purpose, "spend": spend,
        })
        if routed is not None:
            return routed
        ent = self._resolve(actor)
        self._require_alive(ent)
        if ent.data.get("pending_attack"):
            raise PendingAttackError(actor)
        world = self._world_item(item)
        here = self.campaign.current_location
        if world is None or world.data.get("at") != here:
            raise NotHereError(item)
        if not world.data.get("improvised"):
            raise EngineError(f"{world.name!r} is not something you can snatch up and use")
        revealed = {str(i) for i in (self._scene(ent).get("revealed") or [])}
        if world.id not in revealed:
            raise NotHereError(item)
        abilities = [a for a in (world.data.get("abilities") or []) if isinstance(a, dict)]
        if not abilities:
            raise EngineError(f"{world.name!r} has no use here")
        card = {"id": world.id, "name": world.name, "abilities": abilities}
        use = ability or abilities[0].get("name") or abilities[0].get("id")
        out = self._play_card(ent, actor, card, world.id, use, target, purpose, spend,
                              kind="improvise")
        uses = int(world.data.get("uses", 1) or 1) - 1
        world.data["uses"] = max(0, uses)
        broken = uses <= 0
        if broken:
            world.data["at"] = None
            world.data["broken"] = True
        self.record_event("improvised", {"actor": ent.id, "item": world.id,
                                         "ability": use, "uses_left": max(0, uses)})
        out["improvised"] = True
        out["broken"] = broken
        self._results[-1] = out
        self._save()
        return out

    # -- the situational gate (decision D-013 / open question O-019) --
    def _build_gate(self, actor_ent, target_ref, check, cost, excess: int = 0,
                    weak_point: dict | None = None) -> "Gate":
        """Assemble the situational gate for a checked ability.

        The DC is *derived*: ``base + environment + target - choice`` (a per-point
        pour-in lowers it), and the actor's proficiency is added to the d20 total.
        Everything is optional, so a check with no modifiers reduces to a flat
        1d20-vs-DC — which is why this layer stays fork-robust to O-017/O-018.
        """
        ability = str(check.get("ability", ""))
        tag = str(check.get("tag", ""))
        base = int(check.get("dc", 10))
        per_point = int(check.get("per_point", 0) or 0)
        choice = int(check.get("choice", 0) or 0)
        partial = check.get("partial", 0)
        partial = 3 if partial is True else (0 if partial is None else int(partial))
        # Environment: the current location's modifiers (fog, smoke, low light, ...)
        # plus its light status, downgraded by the actor's own lightsource (D-018).
        env: dict = {}
        loc_id = self.campaign.current_location
        if loc_id:
            loc = self.campaign.entity(loc_id)
            if loc is not None:
                env = dict(loc.data.get("modifies", {}) or {})
                vmod = self._environment_vision_mod(actor_ent)
                if vmod:
                    env["Vision"] = int(env.get("Vision", 0)) + vmod
                    env["perception"] = int(env.get("perception", 0)) + vmod
        # Target: the acted-on entity's resistances (folded to {tag: net_dc_shift}).
        target_tbl: dict = {}
        if target_ref:
            tgt = self.campaign.entity(target_ref)
            if tgt is not None:
                target_tbl = dict(tgt.data.get("resist", {}) or {})
        # Aimed weak points stack extra vulnerability and ease the mark (ac_mod).
        if weak_point is not None:
            for tag_name, shift in (weak_point.get("vuln") or {}).items():
                key = str(tag_name)
                target_tbl[key] = int(target_tbl.get(key, 0) or 0) - abs(int(shift or 0))
            choice = int(choice) + max(0, -int(weak_point.get("ac_mod") or 0))
        # Proficiency: unlocked faces that show this attribute (Resolve → Insight).
        prof_tbl = self._sync_proficiency(actor_ent)
        prof_key = canonical_attribute(ability, self._rules()) if ability else ""
        prof = int(prof_tbl.get(prof_key, 0) or prof_tbl.get(ability, 0) or 0) if ability else 0
        spent = int(cost.get(ability, 0) or cost.get(prof_key, 0) or 0) if ability else 0
        return Gate(base=base, ability=prof_key or ability, tag=tag, environment=env,
                    target=target_tbl, choice=choice, per_point=per_point,
                    proficiency=prof, partial=partial, spent=spent, excess=int(excess))

    def _sync_proficiency(self, ent: Entity) -> dict:
        """Recompute proficiency from unlocked faces and store it for the sheet."""
        if ent is None:
            return {}
        table = proficiency_from_dice(
            ent.data.get("dice") or [],
            unlocked=ent.data.get("dice_unlocked"),
        )
        ent.data["proficiency"] = table
        return table

    @staticmethod
    def _effect_for(ab: dict, result: str) -> dict:
        """Which effect a gate outcome fires: success -> effect, partial ->
        partial_effect (or nothing), fail -> fail_effect (or nothing). The dice are
        committed either way, so even a miss *costs* the spend."""
        if result in ("success", "crit"):
            return dict(ab.get("effect") or {})
        if result == "partial":
            return dict(ab.get("partial_effect") or {})
        return dict(ab.get("fail_effect") or {})

    def _living_foes_here(self, ent: Entity) -> list:
        """Living enemies that share the actor's place, stable campaign order."""
        here = ent.data.get("location") or self.campaign.current_location
        return [
            e for e in self.campaign.entities.values()
            if e.kind == "enemy" and e.alive() and e.data.get("location") == here
        ]

    def _sole_foe_ref(self, ent: Entity) -> str | None:
        """When exactly one living enemy shares the actor's place, return its id."""
        foes = self._living_foes_here(ent)
        return foes[0].id if len(foes) == 1 else None

    # -- Dicebound enemy combat statuses (D-015) --------------------------------
    def _enemy_statuses(self, foe: Entity) -> list:
        found = foe.data.get("statuses")
        return list(found) if isinstance(found, list) else []

    def _confused_recovery_threshold(self, foe: Entity) -> int:
        """d6 face needed to shake Confused: higher Mind → easier (lower bar)."""
        mind = max(1, int(foe.data.get("mind", 3) or 3))
        return max(2, 7 - mind)

    def _add_enemy_status(self, foe: Entity, status, *, rounds=None) -> dict:
        """Attach a combat status card to an enemy (Knocked Down, Confused, …)."""
        if isinstance(status, dict):
            raw_name = str(status.get("name") or status.get("id") or status.get("kind") or "")
            if rounds is None and status.get("rounds") is not None:
                rounds = status.get("rounds")
        else:
            raw_name = str(status or "")
        key = raw_name.strip().lower().replace(" ", "_").replace("-", "_")
        if key in ("knocked_down", "knockeddown"):
            card = {
                "id": new_id("st"),
                "name": "Knocked Down",
                "kind": "knocked_down",
                "blocks_attack": True,
                "rounds": int(rounds if rounds is not None else 1),
            }
        elif key == "confused":
            card = {
                "id": new_id("st"),
                "name": "Confused",
                "kind": "confused",
            }
        else:
            card = {
                "id": new_id("st"),
                "name": raw_name.strip() or "Status",
                "kind": key or "status",
                "blocks_attack": True,
            }
            if rounds is not None:
                card["rounds"] = int(rounds)
        statuses = self._enemy_statuses(foe)
        statuses.append(card)
        foe.data["statuses"] = statuses
        self.record_event("status", {"entity": foe.id, "add": card})
        return card

    def _tick_enemy_statuses(self, foe: Entity) -> None:
        """After an attack-open check, decrement lasting statuses and drop expired."""
        kept: list = []
        for st in self._enemy_statuses(foe):
            if "rounds" not in st:
                kept.append(st)
                continue
            left = int(st.get("rounds") or 0) - 1
            if left <= 0:
                self.record_event("status", {
                    "entity": foe.id, "remove": st.get("name") or st.get("kind"),
                    "reason": "expired",
                })
                continue
            card = dict(st)
            card["rounds"] = left
            kept.append(card)
        foe.data["statuses"] = kept

    def _enemy_attack_skip_reason(self, foe: Entity) -> str | None:
        """Why this foe cannot open this round, or None if it attacks.

        Knocked Down (and any ``blocks_attack`` card with remaining rounds) skips.
        Confused rolls 1d6: on threshold+ it clears and may attack; otherwise skips.
        """
        for st in list(self._enemy_statuses(foe)):
            kind = str(st.get("kind") or "").lower()
            if kind == "confused":
                threshold = self._confused_recovery_threshold(foe)
                rec = self.roll("1d6", actor=foe.id,
                                purpose=f"{foe.name} shakes confusion")
                face = int(rec.dice[0]) if rec.dice else int(rec.total)
                if face >= threshold:
                    foe.data["statuses"] = [
                        s for s in self._enemy_statuses(foe)
                        if s.get("id") != st.get("id")
                    ]
                    self.record_event("status", {
                        "entity": foe.id, "remove": "Confused",
                        "reason": "recovered", "roll": face, "need": threshold,
                    })
                    continue
                return "Confused"
            if st.get("blocks_attack") or kind == "knocked_down":
                if "rounds" in st and int(st.get("rounds") or 0) <= 0:
                    continue
                return str(st.get("name") or kind or "status")
        return None

    def _promote_pending_attack(self, actor_ent: Entity) -> "dict | None":
        """Stage the next queued foe after a pending blow resolves."""
        queue = [str(x) for x in (actor_ent.data.get("pending_attack_queue") or []) if x]
        while queue:
            foe_id = queue.pop(0)
            actor_ent.data["pending_attack_queue"] = list(queue)
            foe = self.campaign.entity(foe_id)
            if foe is None or foe.kind != "enemy" or not foe.alive():
                continue
            if not self._shares_place(actor_ent, foe):
                continue
            pending = self.begin_pending_attack(actor_ent, foe_id)
            if pending:
                return pending
        actor_ent.data.pop("pending_attack_queue", None)
        return None

    def _open_round_enemy_attacks(self, actor_ent: Entity) -> "dict | None":
        """Dicebound: stage living foes' attacks at the start of a player round."""
        if self.campaign.ruleset != "dicebound":
            return None
        scene = self._scene(actor_ent)
        if not scene.get("threat"):
            return None
        # A foe just noticed does not swing on that beat. The next counted
        # round opens the attack.
        hold = int(scene.get("attack_from_round") or 0)
        token = int(actor_ent.data.get("round_token", 0) or 0)
        if hold and token < hold:
            return None
        if actor_ent.data.get("pending_attack"):
            return None
        if actor_ent.kind == "pc":
            # Clock/omen draws can raise threat before journal saw them.
            self._journal_see_enemies_here(actor_ent)
        foes = self._living_foes_here(actor_ent)
        skips: list = []
        attackers: list = []
        for foe in foes:
            reason = self._enemy_attack_skip_reason(foe)
            if reason:
                skip = {"attacker": foe.id, "attacker_name": foe.name, "reason": reason}
                skips.append(skip)
                self.record_event("enemy_skip", {"actor": actor_ent.id, **skip})
            else:
                attackers.append(foe)
        # Lasting statuses tick after the open check so "1 round" skips this open.
        for foe in foes:
            self._tick_enemy_statuses(foe)
        if not attackers:
            actor_ent.data.pop("pending_attack_queue", None)
            return {"pending_attack": None, "queue": [], "skips": skips}
        first, rest = attackers[0], attackers[1:]
        actor_ent.data["pending_attack_queue"] = [f.id for f in rest]
        pending = self.begin_pending_attack(actor_ent, first.id)
        return {
            "pending_attack": pending,
            "queue": list(actor_ent.data.get("pending_attack_queue") or []),
            "skips": skips,
        }

    def _damage_amount(self, raw, *, actor: str, purpose: str) -> tuple[int, list]:
        """Resolve a flat damage number or a dice formula into (total, dice faces)."""
        if raw is None:
            return 0, []
        if isinstance(raw, (int, float)):
            return int(raw), []
        text = str(raw).strip()
        if not text:
            return 0, []
        if text.isdigit() or (text.startswith("-") and text[1:].isdigit()):
            return int(text), []
        try:
            rec = self.roll(text, actor=actor, purpose=purpose)
            return int(rec.total), list(rec.dice)
        except Exception:
            try:
                return int(float(text)), []
            except (TypeError, ValueError):
                return 0, []

    def _apply_effect(self, actor_ent, target, effect: dict,
                      weak_point: dict | None = None) -> dict:
        """Apply an ability's effect dict. Recognises damage / heal / sanity / grant /
        journal / condition / status; unknown keys pass through. Returns a small summary."""
        out: dict = {}
        effect = effect or {}
        for key, val in effect.items():
            if key == "status_rounds":
                continue  # consumed with ``status``
            if key == "damage":
                if target:
                    amount, dice = self._damage_amount(
                        val, actor=actor_ent.id,
                        purpose=f"{actor_ent.name}'s damage")
                    tgt = self._resolve(target)
                    if tgt.kind == "enemy":
                        before_scale = amount
                        amount = self._scale_body_shot(tgt, amount, weak_point)
                        if weak_point is None and amount != before_scale:
                            out["glancing"] = True
                    old = (tgt.hp or 0)
                    new = self.apply_damage(target, amount, source=f"{actor_ent.name}'s {key}")
                    out["damage"] = old - new      # the amount actually dealt
                    out["new_hp"] = new
                    if dice:
                        out["damage_dice"] = dice
                    if tgt.kind == "enemy" and weak_point is not None and out.get("damage", 0) > 0:
                        mark_hit = self._apply_mark_on_hit(actor_ent, tgt, weak_point)
                        if mark_hit:
                            out["mark_effect"] = mark_hit
            elif key == "heal":
                out["heal"] = self.heal(actor_ent.name, int(val), source="ability")
            elif key == "sanity":
                out["sanity"] = self._apply_sanity(actor_ent, int(val), "ability")
            elif key == "grant":
                items = val if isinstance(val, list) else [val]
                for it in items:
                    self.add_item(actor_ent.name, it)
                out["granted"] = items
            elif key == "journal":
                text = val if isinstance(val, str) else (val or {}).get("text", str(val))
                self.record_fact("character", text, [actor_ent.id])
                out["journal"] = text
            elif key == "learn":
                # A scenario fact id the player now knows. Flipping known_by is what
                # lets an NPC's reacts_to edge fire in the GM's context.
                ids = val if isinstance(val, list) else [val]
                learned = []
                for fid in ids:
                    if self._impart_fact_id(actor_ent, str(fid)):
                        learned.append(str(fid))
                if learned:
                    out["learned"] = learned
                    self._on_facts_learned(actor_ent, learned)
            elif key == "condition":
                self.add_condition(actor_ent.name, val)
                out["condition"] = val
            elif key == "status":
                # Combat status on the effect target (Knocked Down / Confused / …).
                who = self._resolve(target) if target else actor_ent
                rounds = effect.get("status_rounds")
                card = self._add_enemy_status(who, val, rounds=rounds)
                out["status"] = card
            else:
                out[f"effect:{key}"] = val
        return out

    # -- inventory --
    def add_item(self, who: str, item) -> None:
        ent = self._resolve(who)
        card = item
        if isinstance(item, str):
            world = self._world_item(item)
            if world is not None:
                card = {
                    "id": world.id,
                    "name": world.name,
                    "kind": world.data.get("kind"),
                    "effect": world.data.get("effect"),
                    "abilities": list(world.data.get("abilities") or []),
                }
        ent.data.setdefault("inventory", []).append(card)
        self.record_event("item_granted", {"entity": ent.id, "item": item})

    def _world_item(self, item: str):
        """An object entity matching ``item`` by id or name, or None."""
        key = str(item or "").strip().lower()
        if not key:
            return None
        for ent in self.campaign.entities.values():
            if ent.kind != "object":
                continue
            if ent.id.lower() == key or ent.name.lower() == key:
                return ent
        return None

    def _scene(self, ent: Entity, *, create: bool = False) -> dict:
        """The actor's knowledge of the place they are standing in.

        Scenes are keyed by location, so walking through a door does not carry the
        last room's features or revealed objects with it. Coming back to a place
        remembers what was already found there.

        ``create`` is false for reads: the GM and the phone must be able to look at
        the scene without changing the campaign. Only an action that actually
        records something (a look, an examine, a conversation) passes true.
        """
        loc = self.campaign.current_location or ""
        scenes = ent.data.get("scenes")
        if not isinstance(scenes, dict):
            scenes = {}
            if create:
                ent.data["scenes"] = scenes
        scene = scenes.get(loc)
        if not isinstance(scene, dict):
            scene = {}
            if create:
                scenes[loc] = scene
        scene.setdefault("revealed", [])
        scene.setdefault("threat", False)
        return scene

    def scene(self, actor: str = "pc") -> dict:
        """The actor's current scene, without creating one. Safe on a read path."""
        return self._scene(self._resolve(actor))

    def _captain_at_current(self) -> bool:
        """Whether the captain is in the place the player is standing.

        Scenarios that predate NPC placement have no ``location`` on him, so he is
        treated as present — the old Dock behaviour.
        """
        captain = self.campaign.entity("the-captain")
        if captain is None:
            return False
        at = captain.data.get("location")
        return not at or at == self.campaign.current_location

    def captain_state(self, actor: str = "pc") -> "str | None":
        """'here', 'left', 'overboard', 'escaped', or None when he is elsewhere.

        'here' is derived from where he stands, not stored, so a read cannot change
        the campaign. Departures are recorded in the location's scene.
        ``overboard`` means he went into the red water and the skiff is still tied.
        ``left`` means he cast off with the boat.
        """
        state = self._scene(self._resolve(actor)).get("captain")
        if state:
            return state
        return "here" if self._captain_at_current() else None

    def _skiff_abandoned(self, actor: str = "pc") -> bool:
        """True when the skiffman died overboard and left the boat at the slipway."""
        return self.captain_state(actor) == "overboard"

    def _skiff_at_dock(self, actor: str = "pc") -> bool:
        """True while the slipway skiff is still tied (here, or abandoned overboard)."""
        status = self.captain_state(actor)
        # ``left`` / ``escaped`` take the boat. ``overboard`` leaves it knocking.
        return status in (None, "here", "overboard")

    def _captain_leaves(self, scene: dict, status: str) -> None:
        """Mark him gone from this place and take him off the present roster.

        ``left`` / ``overboard`` / ``escaped`` live on the scene; his ``location``
        moves to ``gone`` so place briefs, evidence walks, and the GM roster no
        longer treat him as standing next to the player. Resolve knife-gift does
        not call this — he stays at the tiller. ``overboard`` is death in the red
        water: the skiff stays. ``left`` takes the skiff with him.
        """
        scene["captain"] = status
        captain = self.campaign.entity("the-captain")
        if captain is not None:
            captain.data["location"] = "gone"
            if scene.get("npcs"):
                # The last glance listed him. A reload glances again and does not.
                scene["npcs"] = [name for name in scene["npcs"] if name != captain.name]
            if status == "overboard":
                captain.data["hp"] = 0
                conds = captain.data.setdefault("conditions", [])
                for mark in ("down", "dead"):
                    if mark not in conds:
                        conds.append(mark)
        # He took the boat — stop listing The Skiff as an open dock feature.
        if status in ("left", "escaped"):
            seen = [str(i) for i in (scene.get("features") or []) if str(i) != "boat"]
            scene["features"] = seen

    def _here_objects(self) -> list:
        here = self.campaign.current_location
        return [e for e in self.campaign.entities.values()
                if e.kind == "object" and e.data.get("at") == here]

    def objects_here(self) -> list:
        """World objects lying in the current location, revealed or not."""
        return self._here_objects()

    def _features_at(self, loc_id: str, *, actor: str = "pc") -> list:
        """Authored features still present at ``loc_id`` for this actor's scene."""
        loc = self.campaign.entities.get(loc_id)
        if loc is None:
            return []
        rows = [f for f in (loc.data.get("features") or []) if isinstance(f, dict)]
        # After cast-off / escape, the skiff left with him — do not re-list it.
        if loc.id == "the-dock" and not self._skiff_at_dock(actor):
            rows = [f for f in rows if str(f.get("id") or "") != "boat"]
        return rows

    def _here_features(self) -> list:
        return self._features_at(str(self.campaign.current_location or ""))

    # -- Environment (decision D-018): light status, lightsource, Sanity --------
    def _environment_status(self) -> str:
        """The light status of the place the party stands in (``''`` if unset)."""
        here = self.campaign.entities.get(self.campaign.current_location)
        if here is None:
            return ""
        return str(here.data.get("environment") or "").strip().lower()

    def _environment_weather(self, place: Entity | None = None) -> list:
        """Weather layered on a place's base light (fog rolling in, ...)."""
        here = place or self.campaign.entities.get(self.campaign.current_location)
        if here is None:
            return []
        return [str(w).strip().lower() for w in (here.data.get("weather") or []) if str(w).strip()]

    def _light_tables(self) -> tuple:
        """``(severity, vision, sanity)`` from ruleset tuning, else its world climates."""
        tuned = self._rules()
        sev, vis, san, _heal = environment.tables_from_world(self._world_catalog())
        pick = lambda key, fallback: tuned.get(key) if tuned.get(key) is not None else fallback
        return pick("env_severity", sev), pick("env_vision", vis), pick("env_sanity", san)

    def _actor_light_tier(self, ent: Entity) -> int:
        """Light the actor's sources add (D-018): every lit source in a hand
        stacks; of the lit sources burning in the room, only the strongest counts.

        Pack inventory does not count. An **open** room light (not ``tucked``)
        counts whether or not the player has looked — the flame is already
        there. A tucked light waits until it is revealed. Features only
        contribute when authored with ``light``.
        """
        return environment.source_light(self._active_light_sources(ent))

    def _active_light_sources(self, ent: Entity) -> list:
        """Every light source in reach as ``{"id", "name", "light", "held", "lit"}``,
        burning or not (see :meth:`_actor_light_tier`)."""
        out = []

        def add(ident, name, data, held: bool) -> None:
            try:
                value = max(0, int(data.get("light") or 0))
            except (TypeError, ValueError):
                value = 0
            if value > 0:
                out.append({"id": str(ident or ""), "name": str(name or ident or "light"),
                            "light": value, "held": held, "lit": data.get("lit") is not False})

        for item_id in self._hands(ent):
            world = self.campaign.entities.get(item_id) or self._world_item(item_id)
            if world is not None:
                add(world.id, world.name, world.data, True)
        scene = self._scene(ent)
        revealed = {str(i) for i in (scene.get("revealed") or [])}
        for obj in self._here_objects():
            if obj.data.get("tucked") and obj.id not in revealed:
                continue  # hidden flame — not found yet
            add(obj.id, obj.name, obj.data, False)
        seen = {str(i) for i in (scene.get("features") or [])}
        for feat in self._here_features():
            fid = str(feat.get("id") or "")
            if fid and fid not in seen:
                continue
            add(fid, feat.get("name"), feat, False)
        return out

    def light_reading(self, actor: str = "pc") -> dict:
        """The current place's additive Light for ``actor`` (D-018), with its parts."""
        ent = self.campaign.entity(actor)
        sources = self._active_light_sources(ent) if ent is not None else []
        severity, _vision, _sanity = self._light_tables()
        return environment.light_reading(self._environment_status(), sources, severity,
                                         weather=self._environment_weather())

    def _environment_vision_mod(self, actor_ent: Entity) -> int:
        """The place's Vision DC shift after the actor's light is folded in."""
        severity, vision, _sanity = self._light_tables()
        return environment.vision_modifier(
            self._environment_status(), self._actor_light_tier(actor_ent),
            severity=severity, vision=vision, weather=self._environment_weather(),
        )

    def _world_catalog(self) -> dict:
        """Merged ruleset world catalog (climates, clock types, triggers, ops)."""
        try:
            from . import systems
            profile = systems.profile_for(self.campaign.ruleset)
            return worlds.normalize_world(profile.get("world"))
        except Exception:
            return worlds.empty_world()

    def _apply_sanity(self, ent: Entity, delta: int, reason: str) -> int:
        """Change an actor's Sanity (floored at 0, capped at max) and record it."""
        old = int(ent.data.get("sanity", 0) or 0)
        if "dead" in (ent.conditions or []) and delta > 0:
            return old
        new = max(0, old + delta)
        cap = int(ent.data.get("max_sanity", 0) or 0)
        if cap:
            new = min(cap, new)
        if new == old:
            return old
        ent.data["sanity"] = new
        self.record_event("sanity", {"entity": ent.id, "from": old, "to": new, "reason": reason})
        if new < old:
            self.emit_clock_event(
                "stat_below", actor=ent if ent.kind == "pc" else None,
                stat="sanity", value=new, who="self", entity=ent.id,
            )
        self._results.append({"kind": "sanity", "actor": ent.id, "from": old, "to": new,
                              "reason": reason})
        if new < old and ent.kind == "pc" and self.campaign.ruleset == "dicebound":
            self._roll_omen(ent, "omen-sanity")
            if new <= 0:
                self._mark_player_dead(ent, "sanity")
        return new

    def _mark_player_dead(self, ent: Entity, cause: str) -> None:
        """Body or Sanity at 0 ends the player. Healing will not bring them back."""
        if ent.kind != "pc" or self.campaign.ruleset != "dicebound":
            return
        conds = ent.data.setdefault("conditions", [])
        if "dead" in conds:
            return
        if "down" not in conds:
            conds.append("down")
        conds.append("dead")
        if self.campaign.status == "active":
            self.campaign.status = "lost"
        line = ("The last of your strength goes. You die."
                if cause == "hp"
                else "Your mind gives out. You die.")
        payload = {"kind": "death", "actor": ent.id, "cause": cause, "line": line}
        self.record_event("death", payload)
        self._results.append(payload)

    def _require_alive(self, ent: Entity) -> None:
        if not ent.alive():
            raise ActorDownError(ent.id, dead="dead" in (ent.conditions or []))

    # -- Omens: a d20 read when hit points or Sanity are lost ----------------
    def _ailments(self, ent: Entity) -> list:
        found = ent.data.get("ailments")
        return found if isinstance(found, list) else []

    def _omen_penalty(self, ent: Entity) -> int:
        total = 0
        for ailment in self._ailments(ent):
            does = str(ailment.get("does") or "")
            if does.startswith("d20-") and does[4:].isdigit():
                total += int(does[4:])
        return total

    def _omen_lowest(self, ent: Entity) -> bool:
        return any(str(a.get("does") or "") == "d20-lowest" for a in self._ailments(ent))

    def _player_natural(self, ent: Entity, purpose: str):
        """The actor's d20, and the roll record that was kept.

        An omen that keeps the lowest rolls the die twice.
        """
        rec = self.roll("1d20", actor=ent.id, purpose=purpose)
        natural = int(rec.dice[0])
        if self._omen_lowest(ent):
            second = self.roll("1d20", actor=ent.id, purpose=purpose)
            if int(second.dice[0]) < natural:
                natural = int(second.dice[0])
                rec = second
        return natural, rec

    def _resolve_gate(self, ent: Entity, gate: Gate, purpose: str):
        """Roll the actor's d20 and read the gate, with any omen folded in."""
        natural, rec = self._player_natural(ent, purpose)
        gate = replace(gate, omen=self._omen_penalty(ent))
        return natural, gate, gate.resolve(natural), rec

    def _omen_rows(self, table_id: str) -> list:
        from .systems import profile_for
        profile = profile_for(self.campaign.ruleset, book=True)
        for entries in (profile.get("book") or {}).values():
            for entry in entries or []:
                if entry.get("id") == table_id:
                    return list(entry.get("rows") or [])
        return []

    @staticmethod
    def _band_holds(band: str, roll: int) -> bool:
        """Match a face to a row band: ``16–20``, ``16-20``, or a single ``10``."""
        text = str(band or "").strip()
        match = re.match(r"(\d+)\s*[–-]\s*(\d+)$", text)
        if match:
            return int(match.group(1)) <= int(roll) <= int(match.group(2))
        if re.match(r"^\d+$", text):
            return int(text) == int(roll)
        return False

    def _roll_omen(self, ent: Entity, table_id: str) -> dict | None:
        """Read the omen table for a loss of hit points or Sanity."""
        if getattr(self, "_in_omen", False):
            return None
        rows = self._omen_rows(table_id)
        if not rows:
            return None
        self._in_omen = True
        try:
            natural, _rec = self._player_natural(ent, table_id)
            row = next((r for r in rows if self._band_holds(r.get("band"), natural)), None)
            if row is None:
                return None
            does = str(row.get("does") or "")
            # A jinx that is already on you does not pile up a second card.
            if does in ("d20-lowest", "disable-hand") and any(
                str(a.get("does") or "") == does for a in self._ailments(ent)
            ):
                return None
            detail = self._apply_omen(ent, row)
            line = str(row.get("line") or row.get("effect") or "").strip()
            if detail:
                line = f"{line} {detail}".strip()
            omen_look = die_kind(self._rules(), "omen")
            payload = {
                "kind": "omen", "actor": ent.id, "table": table_id, "d20": natural,
                # Phone chrome: omen faces are the Red Die, not the action d20.
                "die": "red",
                "die_label": str(omen_look.get("label") or "Red Die"),
                "dice": [natural],
                "name": row.get("name") or "", "does": row.get("does") or "",
                "effect": row.get("effect") or "", "line": line,
                "tier": row.get("tier") or "",
            }
            self.record_event("omen", payload)
            self._results.append(payload)
            return payload
        finally:
            self._in_omen = False

    def _apply_omen(self, ent: Entity, row: dict) -> str:
        does = str(row.get("does") or "")
        if not does or does == "none":
            return ""
        ailments = self._ailments(ent)
        card = {
            "id": new_id("omen"),
            "name": row.get("name") or "Omen",
            "does": does,
            "effect": row.get("effect") or "",
            "cure": row.get("cure") or "",
            "cost": dict(row.get("cost") or {}),
            "to": row.get("to") or "",
        }
        tier = str(row.get("tier") or "")
        if tier:
            card["tier"] = tier
        undo: dict = {}
        if does == "disable-hand":
            hands = self._hands(ent)
            if hands:
                card["item"] = hands[0]
                detail = "That hand cannot be used."
            else:
                card["slots"] = 1
                detail = "One arm will not hold anything."
        elif does.startswith("damage-face:"):
            attrs = [a.strip() for a in does.split(":", 1)[1].split(",") if a.strip()]
            detail, undo = self._damage_face(ent, attrs)
            if not undo:
                return detail
        elif does == "curse-blank":
            detail, undo = self._curse_blank(ent)
            if not undo:
                return detail
        elif does == "spawn-enemy":
            # The enemy is the omen. Nothing spent sends it back, so no card stays.
            return self._spawn_omen_enemy(ent)
        elif does.startswith("d20-") or does == "d20-lowest":
            detail = ""
        else:
            detail = ""
        if undo:
            card["undo"] = undo
        ailments.append(card)
        ent.data["ailments"] = ailments
        return detail

    def _damage_face(self, ent: Entity, attrs: list) -> tuple[str, dict]:
        wanted = set(attrs)
        dice = ent.data.get("dice") or []
        for die in dice:
            if not isinstance(die, dict):
                continue
            faces = die.get("faces") or []
            for index, face in enumerate(faces):
                hit = wanted.intersection(normalise_face(face))
                if hit:
                    saved = dict(face) if isinstance(face, dict) else {"raw": face}
                    faces[index] = {}
                    self._sync_proficiency(ent)
                    # Theater line already names the wound; do not narrate the dice.
                    return ("", {"die": die.get("id"), "index": index, "face": saved})
        return "Nothing more in him will give.", {}

    def _curse_blank(self, ent: Entity) -> tuple[str, dict]:
        dice = ent.data.get("dice") or []
        hurt = [dict(h) for h in (ent.data.get("hurt_faces") or [])]
        taken = {(str(h.get("die")), int(h.get("index", -1))) for h in hurt}
        for die in dice:
            if not isinstance(die, dict):
                continue
            for index, face in enumerate(die.get("faces") or []):
                key = (str(die.get("id")), index)
                if key in taken or normalise_face(face):
                    continue
                hurt.append({"die": key[0], "index": index})
                ent.data["hurt_faces"] = hurt
                # Authored omen line carries the prose; keep mechanics silent here.
                return ("", {"die": key[0], "index": index})
        return "The mark finds no purchase.", {}

    def _undo_omen(self, ent: Entity, card: dict) -> None:
        """Put back a face the omen cracked, or clear a blank it darkened."""
        undo = card.get("undo") if isinstance(card.get("undo"), dict) else {}
        if not undo:
            return
        does = str(card.get("does") or "")
        if does.startswith("damage-face:"):
            die_id = undo.get("die")
            index = int(undo.get("index", -1))
            for die in ent.data.get("dice") or []:
                if not isinstance(die, dict) or die.get("id") != die_id:
                    continue
                faces = die.get("faces") or []
                if 0 <= index < len(faces):
                    faces[index] = undo.get("face") or {}
            self._sync_proficiency(ent)
        elif does == "curse-blank":
            key = (str(undo.get("die")), int(undo.get("index", -1)))
            ent.data["hurt_faces"] = [
                h for h in (ent.data.get("hurt_faces") or [])
                if (str(h.get("die")), int(h.get("index", -1))) != key
            ]

    def _spawn_omen_enemy(self, ent: Entity) -> str:
        here = self.campaign.current_location
        living = [e for e in self.campaign.entities.values()
                  if e.kind == "enemy" and e.alive() and e.data.get("location") == here]
        templates = [e for e in self.campaign.entities.values() if e.kind == "enemy"]
        if not templates:
            return "The fog stirs, and nothing steps out."
        src = templates[0]
        if not living:
            src.data["location"] = here
            src.data["hp"] = int(src.data.get("max_hp") or src.hp or 1)
            conds = [c for c in (src.data.get("conditions") or []) if c != "down"]
            src.data["conditions"] = conds
            self._raise_threat(self._scene(ent, create=True))
            if ent.kind == "pc":
                self._journal_see_enemies_here(ent)
            return f"{src.name} is here, in the fog."
        clone_id = new_id(src.id)
        self.campaign.entities[clone_id] = Entity(
            id=clone_id, kind="enemy", name=src.name,
            data={
                "hp": int(src.data.get("max_hp") or src.hp or 1),
                "max_hp": int(src.data.get("max_hp") or src.hp or 1),
                "ac": src.data.get("ac", 10),
                "to_hit": src.data.get("to_hit", 0),
                "damage": src.data.get("damage"),
                "resist": dict(src.data.get("resist") or {}),
                "location": here,
                "encounter": src.data.get("encounter"),
                **({"template": src.data.get("template")}
                   if src.data.get("template") else {}),
                **({"journal": src.data.get("journal")}
                   if src.data.get("journal") else {}),
                **({field: src.data.get(field) for field in ("tier", "art") if src.data.get(field)}),
            },
        )
        self._raise_threat(self._scene(ent, create=True))
        if ent.kind == "pc":
            self._journal_see_enemies_here(ent)
        return f"Another {src.name} steps out of the fog."

    def cure_ailment(self, actor: str, ailment_id: str) -> dict:
        """Pay an omen card's spend and take it out of play."""
        ent = self._resolve(actor)
        ailments = self._ailments(ent)
        card = next((a for a in ailments if a.get("id") == ailment_id), None)
        if card is None:
            raise EngineError("that omen is not in play")
        cost = {}
        for raw, amount in (card.get("cost") or {}).items():
            attr = canonical_attribute(str(raw), self._rules())
            if not attr:
                continue
            cost[attr] = cost.get(attr, 0) + int(amount or 0)
        cost = {attr: n for attr, n in cost.items() if n > 0}
        if not cost:
            raise EngineError("nothing you can spend will clear that")
        pool = dict(ent.data.get("pool") or {})
        missing = [k for k, n in cost.items() if int(pool.get(k, 0) or 0) < n]
        if missing:
            raise UnaffordableError(actor, card.get("name") or "omen", "cure", missing)
        for attr, n in cost.items():
            pool[attr] = int(pool[attr]) - n
            if pool[attr] <= 0:
                del pool[attr]
        ent.data["pool"] = pool
        self._undo_omen(ent, card)
        ent.data["ailments"] = [a for a in ailments if a.get("id") != ailment_id]
        payload = {"kind": "cure", "actor": ent.id, "id": ailment_id,
                   "name": card.get("name") or "", "cost": cost}
        self.record_event("cure", payload)
        self._results.append(payload)
        self._save()
        return payload

    def _tick_environment(self, ent: Entity) -> None:
        """Charge the place the actor is standing in — once per round.

        A round is a ``round_token``: the first ``roll_round`` or combat ``attack``
        of the round pays the place's Sanity delta (downgraded by the actor's
        lightsource). Later actions the same round pay nothing — the place charges
        per round, not per action. A ``lit`` room charges nothing per round (it
        healed on entry instead).
        """
        token = int(ent.data.get("round_token", 0) or 0)
        if ent.data.get("env_round") == token:
            return  # already paid this round
        status = self._environment_status()
        tier = self._actor_light_tier(ent)
        severity, _vision, sanity = self._light_tables()
        delta = environment.sanity_per_round(
            status, tier, severity=severity, sanity=sanity, weather=self._environment_weather(),
        )
        ent.data["env_round"] = token  # mark paid even when the delta is 0
        if delta == 0:
            return
        self._apply_sanity(ent, delta, f"{status} (light {tier})" if status else "environment")

    def _advance_round(self, ent: Entity, *, tick_clock: bool = True) -> str:
        """A new round begins (roll, strike, attack, or a walked door); pay the place.

        Returns the place's clock line for this round, or "" when the clock is quiet.
        ``tick_clock`` False still advances ``round_token`` (pool / environment) but
        does not count toward the place's authored ``after_round`` beats — used when
        walking so linger clocks stay paused until you stay and roll.
        """
        ent.data["round_token"] = int(ent.data.get("round_token", 0) or 0) + 1
        ent.data.pop("chase_left", None)
        ent.data.pop("chase_round", None)
        self._tick_environment(ent)
        if not tick_clock:
            return ""
        return self._tick_clock(ent)

    def _ensure_world_entity(self) -> Entity:
        """Synthetic ``world`` entity for global narrative clocks."""
        existing = self.campaign.entities.get("world")
        if existing is not None:
            return existing
        world = Entity(id="world", kind="world", name="World", data={"clocks": []})
        self.campaign.entities["world"] = world
        return world

    def emit_clock_event(self, kind: str, *, actor: Entity | None = None, **ctx) -> list[dict]:
        """Advance matching entity clocks for this event; return result rows.

        Scoped events (``item``, ``entity``, ``place`` in ctx) only tick that
        owner plus ``world``. Broad cadence events (``place_round``, ``move``,
        ``event``, …) scan every entity with clocks.
        """
        payload = {"kind": str(kind or "").strip().lower(), **ctx}
        if actor is not None:
            payload.setdefault("actor", actor.id)
            scene = self._scene(actor)
            payload.setdefault("threat", bool(scene.get("threat")))
        catalog = self._world_catalog()
        types = catalog.get("clock_types") or {}
        results: list[dict] = []
        focus = {
            str(ctx[k]) for k in ("entity", "item", "place", "owner")
            if ctx.get(k)
        }
        # Cadence that must not wake every room's schedule: place_round only
        # the current place (+ world). combat_round stays scoped to focus when
        # the caller passes place/entity; move/event/manual may listen globally.
        broad = payload["kind"] in {
            "move", "event", "manual", "status_tick", "world_round", "combat_round",
        }
        if payload["kind"] == "place_round":
            # Always pin to the linger place; never tick every location.
            here = str(ctx.get("place") or self.campaign.current_location or "")
            ent_ids = sorted({here, "world"} - {""})
        else:
            ent_ids = sorted(self.campaign.entities.keys()) if broad or not focus else sorted(
                focus | {"world"}
            )
        for ent_id in ent_ids:
            owner = self.campaign.entities.get(ent_id)
            if owner is None:
                continue
            if not broad and focus and ent_id not in focus and ent_id != "world":
                continue
            for clock in clocklib.entity_clocks(owner.data):
                clock_id = str(clock.get("id") or "")
                if not clock_id:
                    continue
                when = clocklib.clock_when(clock, types)
                if not clocklib.match_trigger(when, payload):
                    continue
                if clocklib.gated_out(clock, payload):
                    continue
                clear = clock.get("clear_when") or clock.get("until")
                if clear is not None and clocklib.match_trigger(clear, payload):
                    runtime = clocklib.runtime_bucket(owner.data, clock_id)
                    runtime["cleared"] = True
                    continue
                runtime = clocklib.runtime_bucket(owner.data, clock_id)
                if runtime.get("cleared"):
                    continue
                # Edge latch for threshold kinds.
                if payload["kind"] in ("stat_below", "stat_above", "stat_equals"):
                    latch_key = f"latch:{payload['kind']}:{payload.get('stat')}"
                    if runtime.get(latch_key) and not clock.get("rearm"):
                        continue
                    runtime[latch_key] = True
                rows = self._advance_entity_clock(actor or owner, owner, clock, runtime, payload)
                results.extend(rows)
        return results

    def _advance_entity_clock(self, actor: Entity, owner: Entity, clock: dict,
                              runtime: dict, ctx: dict) -> list[dict]:
        """Bump one clock and run due beats / fill ops."""
        shape = str(clock.get("shape") or "schedule").strip().lower()
        clock_id = str(clock.get("id") or "clock")
        out: list[dict] = []
        scene = self._scene(actor, create=True) if actor is not None else {}
        if shape == "progress":
            amount = int(ctx.get("amount") or 1)
            progress = clocklib.advance_progress(clock, runtime, amount=amount)
            for key, beat in progress.get("milestones") or []:
                row = self._fire_clock_beat(actor, owner, clock, beat, scene, ctx)
                if row:
                    out.append(row)
                clocklib.mark_fired(runtime, [key])
            if progress.get("on_fill"):
                row = self._fire_clock_beat(
                    actor, owner, clock, progress["on_fill"], scene, ctx, fill=True
                )
                if row:
                    out.append(row)
                fill_beat = progress["on_fill"]
                if row and row.get("chance_miss") and isinstance(fill_beat, dict) and fill_beat.get("chance_refund"):
                    runtime["current"] = max(0, int(runtime.get("current") or 0) - amount)
            return out
        # Schedule — captain_delay still shifts dock cast_off for legacy feel.
        delay = int(scene.get("captain_delay") or 0) if isinstance(scene, dict) else 0
        due_raw = clocklib.advance_schedule(clock, runtime, delay=delay)
        keys = []
        for key, beat in due_raw:
            row = self._fire_clock_beat(actor, owner, clock, beat, scene, ctx)
            if row:
                out.append(row)
            if not (row and row.get("chance_miss") and beat.get("chance_refund")):
                keys.append(key)
        clocklib.mark_fired(runtime, keys)
        # Legacy scene mirror for place schedules.
        if owner.kind == "location" and isinstance(scene, dict):
            scene["clock_round"] = int(runtime.get("token") or 0)
            scene["clock_fired"] = list(runtime.get("fired") or [])
            actor.data["clock_round"] = int(runtime.get("token") or 0)
        return out

    def _fire_clock_beat(self, actor: Entity, owner: Entity, clock: dict, beat: dict,
                         scene: dict, ctx: dict, *, fill: bool = False) -> dict | None:
        """Chance-gate then run one beat op; append a clock result."""
        if not isinstance(beat, dict) or not beat:
            return None
        chance = clocklib.resolve_chance(beat, self.roller)
        stinger = str(beat.get("stinger") or beat.get("sfx") or "").strip() or None
        if not chance.get("ok"):
            miss = str(beat.get("miss_text") or "").strip()
            row = {
                "kind": "clock",
                "clock": miss,
                "line": miss,
                "note": miss,
                "owner": owner.id,
                "clock_id": clock.get("id"),
                "chance_miss": True,
                "chance_roll": chance.get("roll"),
                "chance_detail": chance.get("detail"),
                "sfx": stinger,
                "fill": fill,
            }
            if miss:
                self.record_fact("character", miss, [actor.id] if actor else [])
            self._results.append(row)
            return row
        op = str(beat.get("op") or beat.get("do") or "note").strip() or "note"
        # Normalize for legacy runner.
        legacy = dict(beat)
        legacy["do"] = op
        if ctx.get("kind") in ("place_round", "world_round") and actor is not None:
            from . import dicebound_play
            dicebound_play.mark_beat(self, actor.id, op)
        line = self._run_clock_beat(actor, scene if isinstance(scene, dict) else {}, legacy, owner=owner)
        row = {
            "kind": "clock",
            "clock": line or str(beat.get("text") or ""),
            "line": line or str(beat.get("text") or ""),
            "note": line or str(beat.get("text") or ""),
            "owner": owner.id,
            "clock_id": clock.get("id"),
            "op": op,
            "chance_roll": chance.get("roll"),
            "chance_detail": chance.get("detail"),
            "sfx": stinger,
            "fill": fill,
            "event_id": f"clock:{owner.id}:{clock.get('id')}:{op}",
        }
        self._results.append(row)
        return row

    def _tick_clock(self, ent: Entity) -> str:
        """Fire place (and world) clocks for this counted linger round.

        Migrates legacy place ``clock`` lists through :mod:`dmcore.clocks`.
        Captain delay still applies to schedule docks via runtime token mapping.
        """
        here = self.campaign.entities.get(self.campaign.current_location or "")
        if here is None:
            return ""
        # Ensure legacy lists are visible as entity clocks.
        if here.data.get("clock") and not here.data.get("clocks"):
            here.data["clocks"] = clocklib.legacy_place_clocks(here.data.get("clock"))
        self._ensure_world_entity()
        before = len(self._results)
        self.emit_clock_event("place_round", actor=ent, place=here.id)
        self.emit_clock_event("world_round", actor=ent, place=here.id)
        said = ""
        for row in self._results[before:]:
            if row.get("kind") == "clock" and row.get("line"):
                said = str(row.get("line") or "")
        return said

    def _run_clock_beat(self, ent: Entity, scene: dict, beat: dict,
                        owner: Entity | None = None) -> str:
        """Apply one authored clock verb; return the line the player should hear."""
        verb = str(beat.get("do") or beat.get("op") or "")
        authored = str(beat.get("text") or "").strip()
        target_owner = owner
        if verb == "cast_off" and self.captain_state(ent.id) == "here":
            self._captain_leaves(scene, "left")
            said = authored or (
                "The skiffman casts off without you. The fog closes over "
                "the gap he left.")
            self.record_event("remain", {"actor": ent.id, "captain": "left",
                                         "clock": True})
            return said
        if verb == "close_in" and self.captain_state(ent.id) != "escaped":
            self._raise_threat(scene)
            self._draw_threat()
            said = self._appearance_line() or authored or (
                "Something in the fog comes up the slipway.")
            self.record_event("remain", {"actor": ent.id, "threat": True, "clock": True})
            return said
        if verb == "draw":
            self._raise_threat(scene)
            self._draw_threat(encounter=str(beat.get("encounter") or "") or None)
            said = self._appearance_line() or authored or (
                "Something steps into the place with you.")
            self.record_event("remain", {"actor": ent.id, "threat": True, "clock": True,
                                         "draw": True})
            return said
        if verb == "wake":
            woke = self.wake_encounter_here(ent.id)
            said = woke or authored
            if said:
                self.record_event("remain", {"actor": ent.id, "threat": bool(scene.get("threat")),
                                             "clock": True, "wake": True})
            return said
        if verb == "climate":
            climate = str(beat.get("climate") or "").strip().lower()
            place = target_owner if target_owner is not None and target_owner.kind == "location" else None
            if place is None:
                place = self.campaign.entities.get(self.campaign.current_location or "")
            if place is not None and climate:
                # Weather layers on the place's light; a light level replaces it
                # and clears the weather (the fog lifts when the lamp finds the planks).
                if climate in worlds.weather_climates(self._world_catalog()):
                    weather = self._environment_weather(place)
                    if climate not in weather:
                        place.data["weather"] = weather + [climate]
                else:
                    place.data["environment"] = climate
                    place.data.pop("weather", None)
                said = authored or f"The air shifts — {climate}."
                self.record_event("climate", {"place": place.id, "climate": climate, "clock": True})
                return said
            return authored
        if verb == "status":
            status = beat.get("status")
            rounds = beat.get("rounds")
            who = ent
            if status:
                self._add_enemy_status(who, status, rounds=rounds) if who.kind == "enemy" else None
                if who.kind != "enemy":
                    ailments = list(self._ailments(who))
                    card = {"name": str(status), "does": ""}
                    if rounds is not None:
                        try:
                            card["rounds"] = int(rounds)
                        except (TypeError, ValueError):
                            pass
                    ailments.append(card)
                    who.data["ailments"] = ailments
            said = authored or (f"{status} takes hold." if status else "")
            return said
        if verb == "break_item":
            item = target_owner if target_owner is not None and target_owner.kind == "item" else None
            if item is None:
                item_id = str(beat.get("item") or "").strip()
                item = self.campaign.entities.get(item_id) if item_id else None
            if item is not None:
                item.data["broken"] = True
                # Strip from hands if held.
                for pc in self.campaign.entities.values():
                    if pc.kind != "pc":
                        continue
                    hands = [h for h in self._hands(pc) if h != item.id]
                    if len(hands) != len(self._hands(pc)):
                        pc.data["hands"] = hands
                said = authored or f"{item.name} breaks."
                self.record_event("break_item", {"item": item.id, "clock": True})
                return said
            return authored
        if verb == "unlock_ability":
            item = target_owner if target_owner is not None and target_owner.kind == "item" else None
            ability = beat.get("ability")
            if item is not None and isinstance(ability, dict):
                abs_list = list(item.data.get("abilities") or [])
                abs_list.append(dict(ability))
                item.data["abilities"] = abs_list
                said = authored or f"{item.name} reveals a new play."
                return said
            if item is not None and ability:
                name = str(ability).strip()
                unlocked = list(item.data.get("unlocked_abilities") or [])
                if name and name not in unlocked:
                    unlocked.append(name)
                    item.data["unlocked_abilities"] = unlocked
                # Enable abilities marked locked matching the name.
                for ab in item.data.get("abilities") or []:
                    if isinstance(ab, dict) and str(ab.get("name") or "") == name:
                        ab.pop("locked", None)
                        ab["unlocked"] = True
                said = authored or f"{item.name} unlocks {name}."
                return said
            return authored
        if verb == "emit_event":
            event = str(beat.get("event") or "").strip()
            if event:
                self.emit_clock_event("event", actor=ent, event=event)
            return authored
        if verb == "effect":
            effect = beat.get("effect") if isinstance(beat.get("effect"), dict) else {}
            if effect:
                self._apply_effect(ent, ent.id, dict(effect))
            return authored or str(effect.get("line") or "")
        if verb == "note":
            if not authored:
                return ""
            self.record_fact("character", authored, [ent.id])
            self.record_event("remain", {"actor": ent.id, "clock": True, "note": True})
            return authored
        return authored

    def _draw_threat(self, encounter: str | None = None) -> None:
        """Move a waiting encounter onto the spot the player stands.

        Uses the beat's ``encounter`` id when given, otherwise the place's
        authored ``draws`` field (the slipway's red procession).
        """
        here = self.campaign.entities.get(self.campaign.current_location or "")
        enc_id = str(encounter or "").strip()
        if not enc_id:
            enc_id = str((here.data.get("draws") if here is not None else "") or "")
        if not enc_id:
            return
        for e in self.campaign.entities.values():
            if e.kind == "enemy" and e.data.get("encounter") == enc_id:
                e.data["location"] = self.campaign.current_location
        pc = next((x for x in self.campaign.entities.values() if x.kind == "pc"), None)
        if pc is not None:
            # Scenario journal unlock + Enemies tab (seen_enemies / intel).
            self._journal_see_enemies_here(pc)

    def _enemy_codex_key(self, foe: Entity) -> str:
        """Stable Enemies-tab id: kit template, else the entity id."""
        if foe is None:
            return ""
        return str(foe.data.get("template") or foe.id or "").strip()

    def _enemy_intel_map(self, ent: Entity) -> dict:
        raw = ent.data.get("enemy_intel") if ent is not None else None
        return dict(raw) if isinstance(raw, dict) else {}

    def _note_seen_enemy(self, ent: Entity, enemy_id: str) -> None:
        """Record an enemy type for the Enemies codex section."""
        eid = str(enemy_id or "").strip()
        if not eid or ent is None:
            return
        seen = [str(i) for i in (ent.data.get("seen_enemies") or [])]
        if eid in seen:
            return
        seen.append(eid)
        ent.data["seen_enemies"] = seen
        self._codex_touch(ent, f"enemy:{eid}")

    def _note_enemy_attack(self, pc: Entity, foe: Entity) -> None:
        """Learn the foe's attack once they use it; bump the Enemies card."""
        if pc is None or foe is None or foe.kind != "enemy":
            return
        key = self._enemy_codex_key(foe)
        if not key:
            return
        self._note_seen_enemy(pc, key)
        damage = foe.data.get("damage")
        if damage is None or str(damage).strip() == "":
            return
        label = str(damage).strip()
        intel = self._enemy_intel_map(pc)
        row = dict(intel.get(key) or {})
        attacks = [str(a) for a in (row.get("attacks") or [])]
        if label in attacks:
            return
        attacks.append(label)
        row["attacks"] = attacks
        intel[key] = row
        pc.data["enemy_intel"] = intel
        self._codex_touch(pc, f"enemy:{key}", bump=True)

    def _note_enemy_defeated(self, pc: Entity, foe: Entity) -> None:
        """Learn total health once the foe is put down."""
        if pc is None or foe is None or foe.kind != "enemy":
            return
        key = self._enemy_codex_key(foe)
        if not key:
            return
        self._note_seen_enemy(pc, key)
        max_hp = int(foe.data.get("max_hp") or foe.data.get("hp") or 0)
        if max_hp <= 0:
            return
        intel = self._enemy_intel_map(pc)
        row = dict(intel.get(key) or {})
        if int(row.get("max_hp") or 0) == max_hp:
            return
        row["max_hp"] = max_hp
        intel[key] = row
        pc.data["enemy_intel"] = intel
        self._codex_touch(pc, f"enemy:{key}", bump=True)

    def _note_discovered_item(self, ent: Entity, item_id: str) -> None:
        """Record gear for the Gear codex (weapons, tools, keys, and the like)."""
        iid = str(item_id or "").strip()
        if not iid or ent is None:
            return
        have = [str(i) for i in (ent.data.get("discovered_items") or [])]
        if iid in have:
            return
        have.append(iid)
        ent.data["discovered_items"] = have
        world = self._world_item(iid)
        kind = str((world.data.get("kind") if world is not None else "") or "")
        if kind in ("document", "clue"):
            # Evidence unlocks on read; still track discovery for inventory sync.
            return
        self._codex_touch(ent, f"gear:{iid}")

    def _journal_see_enemies_here(self, ent: Entity) -> None:
        """Unlock see_enemy passages for living foes in the current location."""
        here = self.campaign.current_location
        unlocked = set()
        for foe in self.campaign.entities.values():
            if not (foe.kind == "enemy" and foe.alive()
                    and foe.data.get("location") == here):
                continue
            enc = str(foe.data.get("encounter") or "")
            key = self._enemy_codex_key(foe)
            if key:
                self._note_seen_enemy(ent, key)
            unlock_key = enc or key
            if unlock_key and unlock_key not in unlocked:
                unlocked.add(unlock_key)
                self._unlock_journal(
                    ent, on="see_enemy", enemy=unlock_key, encounter=enc or unlock_key)

    def learn_places(self, actor: str, places: list) -> list:
        """Remember place names the player has earned (a chart, a visit, a line).

        Persist + sync perception edges when anything new is learned — otherwise
        ``known_places`` dies on reload and the graph never grows from narration.
        """
        ent = self._resolve(actor)
        known = [str(i) for i in (ent.data.get("known_places") or [])]
        added = []
        for place in places or []:
            pid = str(place or "")
            if pid and pid not in known:
                known.append(pid)
                added.append(pid)
                self._codex_touch(ent, f"location:{pid}")
        ent.data["known_places"] = known
        if added:
            self._save()
        return added

    def learn_places_mentioned(self, actor: str, text: str) -> list:
        """A way out whose name is spoken becomes a name the player knows."""
        if not (text or "").strip():
            return []
        here = self.campaign.entities.get(self.campaign.current_location or "")
        if here is None:
            return []
        found = []
        for dest_id in (here.data.get("exits") or []):
            dest = self.campaign.entities.get(dest_id)
            if dest is None:
                continue
            if self._named_in(text, dest.id, dest.name, None):
                found.append(dest.id)
        return self.learn_places(actor, found)

    def remember(self, actor: str, ids: list) -> list:
        """Keep ids the prose has already put in front of the player."""
        ent = self._resolve(actor)
        scene = self._scene(ent, create=True)
        noted = [str(i) for i in (scene.get("noted") or [])]
        added = []
        for raw in ids or []:
            pid = str(raw or "")
            if pid and pid not in noted:
                noted.append(pid)
                added.append(pid)
        scene["noted"] = noted
        if added:
            self._save()
        return added

    def note_mentions(self, actor: str, text: str) -> list:
        """A place or object named in a reply can be labeled from then on.

        Hidden places and objects the player has not found stay off the list,
        even if a sentence happens to use the word.
        """
        ent = self._resolve(actor)
        scene = self._scene(ent)
        seen = {str(i) for i in (scene.get("features") or [])}
        revealed = {str(i) for i in (scene.get("revealed") or [])}
        ids = []
        for feature in self._here_features():
            fid = str(feature.get("id") or "")
            if fid not in seen:
                continue
            if self._named_in(text, fid, feature.get("name"), feature.get("words")):
                ids.append(fid)
        for obj in self._here_objects():
            if obj.id not in revealed:
                continue
            if self._named_in(text, obj.id, obj.name, None):
                ids.append(obj.id)
        return self.remember(actor, ids)

    @staticmethod
    def _named_in(text: str, ident: str, name: str | None, words) -> bool:
        low = (text or "").lower()
        if not low:
            return False
        spaced = (ident or "").replace("-", " ").strip().lower()
        if spaced and re.search(rf"\b{re.escape(spaced)}\b", low):
            return True
        tokens = list(re.split(r"[^a-z0-9]+", (name or "").lower()))
        tokens.extend(str(word).lower() for word in (words or []))
        for word in tokens:
            if len(word) >= 4 and re.search(rf"\b{re.escape(word)}\b", low):
                return True
        return False

    def _seen_place_prose(self, scene: dict) -> str:
        """The open places, as the scene describes them. No check, no prompt."""
        seen = {str(i) for i in (scene.get("features") or [])}
        bits = []
        for feature in self._here_features():
            if str(feature.get("id") or "") not in seen:
                continue
            text = self.feature_text(feature)
            if text and text[-1] not in ".!?":
                text += "."
            if text:
                bits.append(text)
        return " ".join(bits)

    def _blocker_still_on(self, ent: Entity | None, feature: dict) -> bool:
        """Whether the feature's ``blocked_by`` item still sits on it.

        Carried anywhere (hand or pack, by anyone) means it left the feature,
        even though the item keeps its authored ``feature`` key.
        """
        blocked_by = str(feature.get("blocked_by") or "").strip()
        if not blocked_by:
            return False
        blocker = self.campaign.entities.get(blocked_by) or self._world_item(blocked_by)
        if blocker is None:
            return False
        feat_id = str(feature.get("id") or "")
        if blocker.data.get("held_by") or (ent is not None and self._find_item(ent, blocker.id) is not None):
            return False
        if ent is not None and blocker.id in self._hands(ent):
            return False
        on_it = str(blocker.data.get("feature") or "") in ("", feat_id)
        where = str(blocker.data.get("at") or blocker.data.get("location") or "")
        if str(blocker.data.get("feature") or "") == feat_id and where in ("", self.campaign.current_location, feat_id):
            return True
        return on_it and any(obj.id == blocker.id for obj in self._here_objects())

    def feature_text(self, feature: dict, actor: str = "pc") -> str:
        """A feature's description; ``text_unblocked`` once its blocker is gone."""
        text = str(feature.get("text") or feature.get("name") or "").strip()
        unblocked = str(feature.get("text_unblocked") or "").strip()
        if unblocked and feature.get("blocked_by"):
            if not self._blocker_still_on(self.campaign.entity(actor), feature):
                return unblocked
        return text

    @staticmethod
    def _feature_line(feature: dict, key: str, fallback: str) -> str:
        prose = feature.get("prose") if isinstance(feature.get("prose"), dict) else {}
        line = str(prose.get(key) or "").strip()
        return line or fallback

    @staticmethod
    def _feature_sound(feature: dict, key: str):
        """Authored one-shot for a feature prose/gate band key."""
        return sound_from_map(feature.get("sounds") if isinstance(feature, dict) else None, key)

    @staticmethod
    def _item_sound(world: Entity | None, key: str):
        if world is None:
            return None
        return sound_from_map(world.data.get("sounds"), key)

    @staticmethod
    def _line_sound(sounds: dict | None, key: str):
        """NPC one-shot keyed like a captain line id (knife_fail, plea_success, …)."""
        return sound_from_map(sounds if isinstance(sounds, dict) else None, key)

    @staticmethod
    def _decorate_gate(gate: dict | None, *, action: str = "",
                       success: str = "", fail: str = "",
                       partial: str = "",
                       success_sfx=None, fail_sfx=None, partial_sfx=None) -> dict | None:
        """Attach player-facing action + band prose for the inline d20 panel.

        ``partial`` band text is included only when the gate has a partial width.
        Authored lines stay as written; nothing here invents hidden secrets.
        """
        if not gate:
            return None
        out = dict(gate)
        if action:
            out["action"] = str(action).strip()
        bands: dict[str, str] = {}
        if success:
            bands["success"] = str(success).strip()
        width = int(out.get("partial") or 0)
        if width > 0:
            bands["partial"] = (
                str(partial).strip()
                or "A near miss — not quite enough this time."
            )
        if fail:
            bands["fail"] = str(fail).strip()
        if bands:
            out["bands"] = bands
        band_sfx = {}
        if success_sfx:
            band_sfx["success"] = success_sfx
        if width > 0 and partial_sfx:
            band_sfx["partial"] = partial_sfx
        if fail_sfx:
            band_sfx["fail"] = fail_sfx
        if band_sfx:
            out["band_sfx"] = band_sfx
        return out

    @staticmethod
    def _outcome_sfx(gate: dict | None, *, open_sfx=None, partial_sfx=None, fail_sfx=None):
        """Pick the one-shot for the rolled gate outcome."""
        if not gate:
            return open_sfx
        outcome = str(gate.get("outcome") or "")
        if outcome in ("success", "crit"):
            return open_sfx
        if outcome == "partial":
            return partial_sfx
        return fail_sfx

    def _reveal_adjacent(self, ent: Entity, loc_id: str) -> dict:
        """What is directly beside the actor becomes visible — free, no dice.

        Stepping into a place reveals its *open* features and the NPCs standing in
        it. A feature marked ``hidden`` is not obvious: it takes a ``look`` (the
        Vision check) to find. Objects, even ones lying in the open, stay unseen
        until the player looks around (``glance``) or looks harder. Tucked items
        stay hidden until that place is examined.
        """
        scene = self._scene(ent, create=True)
        loc = self.campaign.entities.get(loc_id)
        if loc is None:
            return {"features": [], "objects": [], "npcs": []}
        present = self._features_at(loc_id, actor=ent.id)
        present_ids = {str(f.get("id") or "") for f in present if f.get("id")}
        # Drop features that left with the skiff (or otherwise no longer present).
        seen = [str(i) for i in (scene.get("features") or []) if str(i) in present_ids]
        for f in present:
            fid = str(f.get("id") or "")
            if fid and not f.get("hidden") and fid not in seen:
                seen.append(fid)
        scene["features"] = seen
        unseen = [f for f in present if str(f.get("id") or "") not in seen]
        scene["sight"] = "all" if not unseen else ("partial" if seen else "none")
        npcs = [e.name for e in self.campaign.entities.values()
                if e.kind == "npc" and e.data.get("location") == loc_id]
        scene["npcs"] = npcs
        return {"features": seen, "objects": [], "npcs": npcs}

    def _reveal_open_objects(self, scene: dict) -> list:
        """Objects lying in the open at places the actor can already see."""
        revealed = [str(i) for i in (scene.get("revealed") or [])]
        seen = {str(i) for i in (scene.get("features") or [])}
        found = []
        for e in self._here_objects():
            if e.data.get("tucked") or e.id in revealed:
                continue
            feature = e.data.get("feature")
            if feature and str(feature) not in seen:
                continue
            revealed.append(e.id)
            found.append(e)
        scene["revealed"] = revealed
        scene["glanced"] = True
        return found

    def needs_glance(self, actor: str = "pc") -> bool:
        """Whether open objects are still waiting for the player to look around."""
        ent = self.campaign.entity(actor)
        if ent is None:
            return False
        scene = self._scene(ent)
        if scene.get("glanced"):
            return False
        revealed = {str(i) for i in (scene.get("revealed") or [])}
        seen = {str(i) for i in (scene.get("features") or [])}
        for e in self._here_objects():
            if e.data.get("tucked") or e.data.get("improvised") or e.id in revealed:
                continue
            feature = e.data.get("feature")
            if feature and str(feature) not in seen:
                continue
            return True
        return False

    @_phased("glance")
    def glance(self, actor: str = "pc") -> dict:
        """Look around. No roll, no pool: just what is already lying in the open."""
        ent = self._resolve(actor)
        self._require_alive(ent)
        scene = self._scene(ent, create=True)
        found = self._reveal_open_objects(scene)
        if not found:
            revealed = {str(i) for i in (scene.get("revealed") or [])}
            found = [e for e in self._here_objects()
                     if e.id in revealed and not e.data.get("tucked")
                     and not e.data.get("improvised")]
        place = self._seen_place_prose(scene)
        if found:
            named = ", ".join(e.name for e in found)
            reach = f"Within reach: {named}."
        else:
            reach = "Nothing here is lying in the open."
        note = "You look around."
        if place:
            note += " " + place
        note += " " + reach
        self.record_fact("character", note, [ent.id])
        payload = {"actor": ent.id, "note": note, "found": [e.id for e in found],
                   "revealed": list(scene.get("revealed") or [])}
        self.record_event("glance", payload)
        out = {"kind": "glance", **payload}
        self._results.append(out)
        self._save()
        return out

    def _lit_entry_heal(self, ent: Entity, loc_id: str) -> int:
        """A lit room heals a flat amount of Sanity the moment the actor steps in."""
        loc = self.campaign.entities.get(loc_id)
        if loc is None:
            return 0
        heal = environment.lit_entry_heal(
            loc.data.get("environment") or "",
            amount=self._rules().get("lit_entry_heal"),
            weather=self._environment_weather(loc),
            severity=self._light_tables()[0],
        )
        if heal <= 0:
            return 0
        self._apply_sanity(ent, heal, "lit room")
        return heal

    @_phased("look")
    def look(self, actor: str = "pc", command_id: str | None = None) -> dict:
        """Spend one Vision to look harder: find what the place (or foe) is hiding.

        Standing somewhere already shows what is openly beside you (D-018). This
        optional action searches past that: a failure finds nothing new (but does
        not blind you to what you already see), a partial finds the nearest hidden
        thing, and a success finds all of it. It does not empty tucked items into
        the player's hands — that still takes an ``examine``.

        When a living foe with authored ``weak_points`` shares this place, the
        same look can unlock those marks (partial: one; success: all remaining).
        Any foe can carry marks; their hit effects are authored per enemy.
        """
        if not getattr(self, "_in_seated_command", False):
            spec = {"type": "look", "actor": actor}
            if command_id:
                spec["command_id"] = command_id
            return self._direct_seated(spec, self._card_from_result)
        ent = self._resolve(actor)
        self._require_alive(ent)
        scene = self._scene(ent, create=True)
        if self.captain_state(actor) == "escaped":
            raise EngineError("the boat has already left the dock")
        here = self.campaign.entities.get(self.campaign.current_location)
        where = here.name if here is not None else "here"
        pool = dict(ent.data.get("pool") or {})
        if int(pool.get("Vision", 0) or 0) < 1:
            raise UnaffordableError(actor, where, "look", ["Vision"])
        if self.hold_roll_pause:
            self._park_roll({
                "kind": "waiting_roll", "route": "look", "actor": ent.id,
                "name": "look",
                "session": {"pause": {"kind": "waiting_roll",
                                      "prompt": "Waiting for the roll",
                                      "participant": ent.id}},
                "resume": {"actor": ent.id},
            })
            raise RollParked()
        pool["Vision"] = int(pool["Vision"]) - 1
        if pool["Vision"] <= 0:
            del pool["Vision"]
        ent.data["pool"] = pool
        check = {"ability": "Vision", "dc": 12, "tag": "perception", "partial": 3}
        gate = self._build_gate(ent, None, check, {"Vision": 1})
        natural, gate, res, rec = self._resolve_gate(ent, gate, f"look around {where}")
        rec.outcome = res.outcome
        # Looking harder is also looking around: what was lying in the open is
        # now seen, whether or not the fog gives up a hidden place.
        self._reveal_open_objects(scene)
        revealed = [str(i) for i in (scene.get("revealed") or [])]
        seen = [str(i) for i in (scene.get("features") or [])]
        unseen = [f for f in self._here_features() if f.get("id") not in seen]
        if res.outcome in ("success", "crit"):
            found_places = unseen
        elif res.outcome == "partial":
            found_places = unseen[:1]
        else:
            found_places = []
        for f in found_places:
            seen.append(str(f.get("id")))
        scene["features"] = seen
        found = []
        for e in self._here_objects():
            if e.data.get("tucked") or e.id in revealed:
                continue
            if e.data.get("feature") in seen:
                revealed.append(e.id)
                found.append(e)
        scene["revealed"] = revealed
        still = [f for f in self._here_features() if f.get("id") not in seen]
        scene["look"] = res.outcome
        scene["sight"] = "all" if not still else ("partial" if seen else "none")
        found_marks: list[dict] = []
        if res.outcome != "fail":
            limit = None if res.outcome in ("success", "crit") else 1
            for foe in self._living_foes_here(ent):
                if not self._weak_points(foe):
                    continue
                remaining = max(0, (limit or 99) - len(found_marks)) if limit is not None else None
                if limit is not None and remaining <= 0:
                    break
                found_marks.extend(
                    self._reveal_weak_points(ent, foe, limit=remaining)
                )
        if res.outcome == "fail":
            note = ("You search the fog and it stays shut. What it hides stays "
                    "hidden, but what is plainly here is still here.")
        elif not found_places and not found_marks:
            note = "You look harder, but see nothing you had not already made out."
        elif res.outcome == "partial":
            if found_marks and not found_places:
                named = found_marks[0].get("name") or "a weak point"
                note = (f"You catch one soft mark on the thing before you: the {named}. "
                        "The rest of its armour stays sealed.")
            else:
                named = found_places[0].get("name") or "something"
                note = (f"The fog thins in one place. You can just make out {named}. "
                        "The rest stays hidden.")
        else:
            bits = []
            names = [f.get("name") for f in self._here_features() if f.get("id") in seen]
            if names:
                bits.append("You can see " + ", ".join(names)
                            + ". Only what is out in the open is within reach.")
            if found_marks:
                marks = ", ".join(
                    str(p.get("name") or p.get("id") or "").strip()
                    for p in found_marks
                    if str(p.get("name") or p.get("id") or "").strip()
                )
                bits.append(f"On the beast you mark: {marks}.")
            note = " ".join(bits) if bits else (
                "You look harder, but see nothing you had not already made out.")
        self.record_fact("character", note, [ent.id])
        self._award_check_points(ent, res.outcome, reason="look")
        breakdown = self._decorate_gate(
            gate.breakdown(natural),
            action="Looking harder",
            success="You pierce the fog and make out what was hidden.",
            partial="The fog thins in one place; the rest stays hidden.",
            fail=("You search the fog and it stays shut. What it hides stays "
                  "hidden."),
        )
        payload = {"actor": ent.id, "result": res.outcome, "note": note,
                   "found": [e.id for e in found], "revealed": list(revealed),
                   "places": list(seen),
                   "found_places": [str(f.get("id")) for f in found_places],
                   "weak_points": [
                       str(p.get("id") or p.get("name") or "").strip()
                       for p in found_marks
                       if str(p.get("id") or p.get("name") or "").strip()
                   ],
                   "gate": breakdown,
                   "face_points": int(ent.data.get("face_points", 0) or 0)}
        self.record_event("look", payload)
        out = {"kind": "look", **payload}
        self._results.append(out)
        self._save()
        return out

    def _match_feature(self, feature: str) -> dict | None:
        key = str(feature or "").strip().lower()
        if not key:
            return None
        for row in self._here_features():
            fid = str(row.get("id") or "").lower()
            name = str(row.get("name") or "").lower()
            words = [str(w).lower() for w in (row.get("words") or [])]
            if key in (fid, name, *words):
                return row
        return None

    @_phased("study_mark")
    def study_mark(self, actor: str = "pc", feature: str = "barrel",
                   command_id: str | None = None) -> dict:
        """Spend 1 Vision to read a mark the glance does not show.

        Success writes the mark into the scene. Failure still spends the Vision
        and leaves the mark hidden. A second look at a mark already seen does
        not spend again. Opening the place is a separate examine.
        """
        if not getattr(self, "_in_seated_command", False):
            spec = {"type": "study", "actor": actor, "feature": feature}
            if command_id:
                spec["command_id"] = command_id
            return self._direct_seated(spec, self._card_from_result)
        from .dicebound_play import route_engine
        routed = route_engine(self, "study", {"actor": actor, "feature": feature})
        if routed is not None:
            return routed
        ent = self._resolve(actor)
        self._require_alive(ent)
        scene = self._scene(ent, create=True)
        match = self._match_feature(feature)
        if match is None:
            raise EngineError("there is no such place")
        fid = str(match.get("id") or "")
        seen = {str(i) for i in (scene.get("features") or [])}
        if fid not in seen:
            raise EngineError("you have not made that out")
        mark = match.get("mark") if isinstance(match.get("mark"), dict) else None
        if not mark:
            raise EngineError("there is no mark to study")
        known = [str(i) for i in (scene.get("marks_seen") or [])]
        seen_line = str((mark.get("prose") or {}).get("seen") or "").strip() or (
            "The mark is cut into the wax. The lid stays sealed.")
        if fid in known:
            note = seen_line
            payload = {"actor": ent.id, "feature": fid, "note": note,
                       "revealed": True, "already": True}
            self.record_fact("character", note, [ent.id])
            self.record_event("study", payload)
            out = {"kind": "study", **payload}
            self._results.append(out)
            self._save()
            return out
        cost = {str(k): int(v) for k, v in (mark.get("cost") or {"Vision": 1}).items()}
        pool = dict(ent.data.get("pool") or {})
        missing = affordability_gaps(pool, cost)
        if missing:
            raise UnaffordableError(ent.id, fid or "the mark", "study", missing)
        if self.hold_roll_pause:
            self._park_roll({
                "kind": "waiting_roll", "route": "study", "actor": ent.id,
                "name": fid or "study",
                "session": {"pause": {"kind": "waiting_roll",
                                      "prompt": "Waiting for the roll",
                                      "participant": ent.id}},
                "resume": {"actor": ent.id, "feature": fid or feature},
            })
            raise RollParked()
        for attr, n in cost.items():
            pool[attr] = int(pool.get(attr, 0) or 0) - n
            if pool[attr] <= 0:
                del pool[attr]
        ent.data["pool"] = pool
        check = mark.get("check") if isinstance(mark.get("check"), dict) else {
            "ability": "Vision", "dc": 12, "tag": "perception", "partial": 3,
        }
        built = self._build_gate(ent, None, check, cost)
        natural, built, res, rec = self._resolve_gate(
            ent, built, f"study the mark on {match.get('name') or fid}")
        rec.outcome = res.outcome
        miss_line = str((mark.get("prose") or {}).get("miss") or "").strip() or (
            "Whatever is scored there will not resolve.")
        gate = self._decorate_gate(
            built.breakdown(natural),
            action="Examining the mark",
            success=seen_line,
            partial=miss_line,
            fail=miss_line,
        )
        revealed = res.outcome in ("success", "crit")
        if revealed:
            known.append(fid)
            scene["marks_seen"] = known
            note = seen_line
            self._award_check_points(ent, res.outcome, reason="study")
        else:
            note = miss_line
        self.record_fact("character", note, [ent.id])
        payload = {"actor": ent.id, "feature": fid, "note": note,
                   "revealed": revealed, "cost": cost, "gate": gate,
                   "result": res.outcome}
        self.record_event("study", payload)
        out = {"kind": "study", **payload}
        self._results.append(out)
        self._save()
        return out

    @_phased("recall_mark")
    def recall_mark(self, actor: str = "pc", feature: str = "barrel",
                    command_id: str | None = None) -> dict:
        """Spend 1 Insight, once the mark has been seen, and write the journal clue.

        No second roll. The authored journal passage is the memory. A second
        recall does not spend again. The mark must already be in the scene.
        """
        if not getattr(self, "_in_seated_command", False):
            spec = {"type": "recall", "actor": actor, "feature": feature}
            if command_id:
                spec["command_id"] = command_id
            return self._direct_seated(spec, self._card_from_result)
        from .dicebound_play import route_engine
        routed = route_engine(self, "recall", {"actor": actor, "feature": feature})
        if routed is not None:
            return routed
        ent = self._resolve(actor)
        self._require_alive(ent)
        scene = self._scene(ent, create=True)
        match = self._match_feature(feature)
        if match is None:
            raise EngineError("there is no such place")
        fid = str(match.get("id") or "")
        known = [str(i) for i in (scene.get("marks_seen") or [])]
        if fid not in known:
            raise EngineError("you have not made the mark out")
        recalled = [str(i) for i in (scene.get("marks_recalled") or [])]
        if fid in recalled:
            note = "You already wrote down where you had seen that mark."
            payload = {"actor": ent.id, "feature": fid, "note": note, "already": True}
            self.record_fact("character", note, [ent.id])
            self.record_event("recall", payload)
            out = {"kind": "recall", **payload}
            self._results.append(out)
            self._save()
            return out
        pool = dict(ent.data.get("pool") or {})
        if int(pool.get("Insight", 0) or 0) < 1:
            raise UnaffordableError(ent.id, fid or "the mark", "recall", ["Insight"])
        pool["Insight"] = int(pool["Insight"]) - 1
        if pool["Insight"] <= 0:
            del pool["Insight"]
        ent.data["pool"] = pool
        unlocked = self._unlock_journal(ent, on="recall", feature=fid)
        book = self._journal_by_id(ent)
        note = ""
        for eid in unlocked:
            text = str((book.get(eid) or {}).get("text") or "").strip()
            if text:
                note = text
                break
        if not note:
            note = ("I have seen that mark before — in the margins of cases "
                    "that never made the papers.")
        recalled.append(fid)
        scene["marks_recalled"] = recalled
        self.record_fact("character", note, [ent.id])
        payload = {"actor": ent.id, "feature": fid, "note": note,
                   "unlocked": unlocked, "cost": {"Insight": 1}}
        self.record_event("recall", payload)
        out = {"kind": "recall", **payload}
        self._results.append(out)
        self._save()
        return out

    def _page_note(self, world) -> str:
        """The words on the page itself — body text, else found. Not the journal aside."""
        if world is None:
            return ""
        data = world.data or {}
        body = str(data.get("text") or "").strip()
        if body:
            return body
        found = str(data.get("found") or "").strip()
        return found

    def _pack_item_unread(self, ent: Entity, world) -> bool:
        """True when a pack page/clue/evidence has not been looked at yet.

        Documents and clues stay unread until a successful read imparts their
        page. Other pack gear (weapons, keys, tools) is not flagged here even
        if a short found blurb doubles as page text.
        """
        if ent is None or world is None or not self._page_note(world):
            return False
        kind = str((world.data or {}).get("kind") or "").strip().lower()
        if kind not in ("document", "clue", "evidence", "note", "letter", ""):
            return False
        fid = f"clue-{world.id}"
        fact = next((f for f in self.campaign.facts if f.id == fid), None)
        return fact is None or ent.id not in (fact.known_by or [])

    def _can_read(self, ent: Entity, world) -> bool:
        """A page in the pack, in hand, or revealed where the actor is standing.

        This does not write. The GM prompt calls it while building context.
        """
        if world is None:
            return False
        if self._find_item(ent, world.id) is not None:
            return True
        if world.id in self._hands(ent):
            return True
        holder = str(world.data.get("held_by") or "")
        if holder in (ent.id, "pc"):
            return True
        if str(world.data.get("at") or "") != str(self.campaign.current_location or ""):
            return False
        scenes = ent.data.get("scenes") if isinstance(ent.data.get("scenes"), dict) else {}
        scene = scenes.get(self.campaign.current_location or "") or {}
        revealed = {str(i) for i in (scene.get("revealed") or [])}
        return world.id in revealed

    def _impart_page(self, actor: str, world) -> dict:
        """Record what a page says. A second reading does not add a second fact.

        A place on ``discovers`` becomes known only when the words are shown.
        An item with nothing written teaches nothing.
        """
        note = self._page_note(world)
        if not note or world is None:
            return {"note": "", "learned": [], "places": []}
        ent = self._resolve(actor)
        fid = f"clue-{world.id}"
        fact = next((f for f in self.campaign.facts if f.id == fid), None)
        learned = []
        if fact is None:
            from .state import Fact
            self.campaign.facts.append(
                Fact(id=fid, kind="character", text=note, known_by=[ent.id]))
            learned.append(fid)
        elif ent.id not in (fact.known_by or []):
            fact.known_by.append(ent.id)
            learned.append(fid)
        places = self.learn_places(actor, list(world.data.get("discovers") or []))
        if learned:
            self.record_event("fact_learned", {"entity": ent.id, "facts": learned})
            self._codex_touch(ent, f"evidence:{world.id}")
        return {"note": note, "learned": learned, "places": places}

    @_phased("read")
    def read(self, actor: str = "pc", item: str = "") -> dict:
        """Read a page the actor is holding or can already see.

        The item stays where it is. There is no roll unless the item itself
        carries a check. The note is the page. A journal line and any place
        the page discovers are learned once; reading it again repeats the words.
        """
        ent = self._resolve(actor)
        self._require_alive(ent)
        world = self._world_item(item)
        if world is None or not self._page_note(world):
            raise EngineError("you have nothing like that to read")
        if not self._can_read(ent, world):
            raise EngineError("you cannot read that yet")
        gate = None
        check = world.data.get("check") if isinstance(world.data.get("check"), dict) else None
        if check:
            built = self._build_gate(ent, None, check, {})
            natural, built, res, rec = self._resolve_gate(
                ent, built, f"read {world.name}")
            rec.outcome = res.outcome
            gate = built.breakdown(natural)
            if res.outcome not in ("success", "crit"):
                if res.outcome == "partial":
                    note = "The writing will not settle. You can try again."
                else:
                    note = "You cannot make the writing out."
                self.record_fact("character", note, [ent.id])
                payload = {"actor": ent.id, "item": world.id, "name": world.name,
                           "note": note, "learned": [], "places": [], "gate": gate}
                self.record_event("read", payload)
                out = {"kind": "read", **payload}
                self._results.append(out)
                self._save()
                return out
            self._award_check_points(ent, res.outcome, reason="read")
        page = self._impart_page(actor, world)
        effect = world.data.get("effect") if isinstance(world.data.get("effect"), dict) else {}
        applied = self._apply_effect(ent, None, effect) if effect else {}
        learned = page["learned"] + list(applied.get("learned") or [])
        if learned:
            self._on_facts_learned(ent, learned)
        self._unlock_journal(ent, on="read", item=world.id)
        payload = {"actor": ent.id, "item": world.id, "name": world.name,
                   "note": page["note"], "text": page["note"],
                   "journal": str(world.data.get("journal") or "").strip(),
                   "learned": learned,
                   "places": page["places"]}
        if gate is not None:
            payload["gate"] = gate
        read_sfx = self._item_sound(world, "read")
        if read_sfx:
            payload["sfx"] = read_sfx
        self.record_event("read", payload)
        out = {"kind": "read", **payload}
        self._results.append(out)
        self._save()
        return out

    def _examine_weak_point(self, ent: Entity, key: str) -> dict | None:
        """Examine a foe or one of its marks. Returns an examine result, or None."""
        if not key:
            return None
        foes = [f for f in self._living_foes_here(ent) if self._weak_points(f)]
        if not foes:
            return None
        want_marks = key in ("weak point", "weak points", "weak-point", "weak-points",
                             "mark", "marks", "seal", "eye")
        target_foe: Entity | None = None
        named_point: dict | None = None
        for foe in foes:
            fname = foe.name.lower()
            if key in (foe.id.lower(), fname) or key in fname or fname in key:
                target_foe = foe
                break
            point = self._match_weak_point(foe, key)
            if point is not None:
                target_foe = foe
                named_point = point
                break
        if target_foe is None and want_marks and len(foes) == 1:
            target_foe = foes[0]
        if target_foe is None:
            return None
        if named_point is not None:
            pid = str(named_point.get("id") or named_point.get("name") or "").strip()
            known = self._known_weak_ids(ent, target_foe)
            hint = str(named_point.get("hint") or named_point.get("name") or "").strip()
            mark = str(named_point.get("name") or pid)
            if pid not in known:
                bag = ent.data.setdefault("known_weak_points", {})
                if not isinstance(bag, dict):
                    bag = {}
                    ent.data["known_weak_points"] = bag
                have = [str(x).strip() for x in (bag.get(target_foe.id) or []) if str(x).strip()]
                have.append(pid)
                bag[target_foe.id] = have
                note = f"{target_foe.name} — you mark the {mark}."
                if hint:
                    note = f"{note} {hint}"
                self.record_fact("character", note, [ent.id])
                self._results.append({
                    "kind": "intel", "actor": ent.id, "foe": target_foe.id,
                    "line": note, "weak_points": [pid],
                })
            else:
                note = f"You study the {mark}."
                if hint:
                    note = f"{note} {hint}"
            payload = {
                "actor": ent.id, "feature": pid, "foe": target_foe.id,
                "note": note, "found": [], "weak_points": [pid],
                "opened": True,
            }
            self.record_event("examine", payload)
            out = {"kind": "examine", **payload}
            self._results.append(out)
            self._save()
            return out
        # Examine the foe / "weak points": unlock every remaining mark.
        fresh = self._reveal_weak_points(ent, target_foe)
        if fresh:
            names = [
                str(p.get("name") or p.get("id") or "").strip()
                for p in fresh
                if str(p.get("name") or p.get("id") or "").strip()
            ]
            note = (f"You study {target_foe.name}. Soft marks show through the armour: "
                    + ", ".join(names) + ".")
            for p in fresh:
                hint = str(p.get("hint") or "").strip()
                if hint:
                    note = f"{note} {hint}"
        else:
            known = self._known_weak_ids(ent, target_foe)
            if known:
                labels = []
                for p in self._weak_points(target_foe):
                    pid = str(p.get("id") or p.get("name") or "").strip()
                    if pid in known:
                        labels.append(str(p.get("name") or pid))
                note = (f"You already marked {target_foe.name}: "
                        + ", ".join(labels) + ".")
            else:
                note = f"You study {target_foe.name}, but no soft mark shows yet."
        payload = {
            "actor": ent.id, "feature": target_foe.id, "foe": target_foe.id,
            "note": note, "found": [],
            "weak_points": [
                str(p.get("id") or p.get("name") or "").strip()
                for p in fresh
                if str(p.get("id") or p.get("name") or "").strip()
            ],
            "opened": True,
        }
        self.record_fact("character", note, [ent.id])
        self.record_event("examine", payload)
        out = {"kind": "examine", **payload}
        self._results.append(out)
        self._save()
        return out

    @_phased("examine")
    def examine(self, actor: str = "pc", feature: str = "") -> dict:
        """Look at one place the player can already see.

        This does not spend Vision and does not reveal the rest of the dock.
        A tucked item comes out only for the place being searched.

        Against a living foe with weak points, examine unlocks those marks (or
        restates a mark already found). That is the Examine half of the weak-point
        mechanic; Look can find them too when you spend Vision.
        """
        ent = self._resolve(actor)
        self._require_alive(ent)
        scene = self._scene(ent, create=True)
        key = str(feature or "").strip().lower()
        weak = self._examine_weak_point(ent, key)
        if weak is not None:
            return weak
        places = self._here_features()
        match = None
        for f in places:
            fid = str(f.get("id") or "").lower()
            name = str(f.get("name") or "").lower()
            words = [str(w).lower() for w in (f.get("words") or [])]
            if key and key in (fid, name, *words):
                match = f
                break
        if match is None:
            raise EngineError("there is no such place")
        seen = {str(i) for i in (scene.get("features") or [])}
        if match.get("id") not in seen:
            raise EngineError("you have not made that out")
        examined = [str(i) for i in (scene.get("examined") or [])]
        revealed = [str(i) for i in (scene.get("revealed") or [])]
        found = []
        gate = None
        opened = match.get("id") in examined
        check = match.get("check") if isinstance(match.get("check"), dict) else None
        need_item = str(match.get("requires_item") or "").strip()
        blocked_by = str(match.get("blocked_by") or "").strip()
        cost = {str(k): int(v) for k, v in (match.get("cost") or {}).items()} \
            if isinstance(match.get("cost"), dict) else {}
        name = match.get("name") or "it"
        if not opened and blocked_by:
            # Item still sitting on this feature blocks the open (e.g. lantern on barrel).
            blocker = self.campaign.entities.get(blocked_by) or self._world_item(blocked_by)
            if self._blocker_still_on(ent, match):
                block_name = blocker.name if blocker is not None else blocked_by
                reason = f"you need to take the {block_name} first"
                self.record_event("blocked", {
                    "kind": "examine_blocked_by",
                    "place": self.campaign.current_location,
                    "feature": match.get("id"),
                    "reason": reason,
                    "actor": ent.id,
                })
                raise EngineError(reason)
        if not opened and need_item and not self.has_item(ent.id, need_item):
            tool = self.campaign.entities.get(need_item)
            tool_name = tool.name if tool is not None else need_item
            reason = f"you need {tool_name} to open the {name}"
            self.record_event("blocked", {
                "kind": "examine_requires_item",
                "place": self.campaign.current_location,
                "feature": match.get("id"),
                "reason": reason,
                "actor": ent.id,
            })
            raise EngineError(reason)
        commit: dict = {}
        if not opened and (check or cost):
            commit = dict(cost)
            if commit:
                pool = dict(ent.data.get("pool") or {})
                missing = affordability_gaps(pool, commit)
                if missing:
                    raise UnaffordableError(ent.id, str(match.get("id") or name),
                                            "examine", missing)
                for attr, n in commit.items():
                    pool[attr] = pool.get(attr, 0) - n
                    if pool[attr] <= 0:
                        del pool[attr]
                ent.data["pool"] = pool
            if not check:
                # Tool + spend alone can open a sealed place with no roll.
                pass
            else:
                built = self._build_gate(ent, None, check, commit)
                natural, built, res, rec = self._resolve_gate(
                    ent, built, f"open {match.get('name') or match.get('id')}")
                rec.outcome = res.outcome
                word = ((match.get("words") or [None])[0]
                        or match.get("id") or name)
                open_sfx = self._feature_sound(match, "open")
                partial_sfx = self._feature_sound(match, "partial")
                fail_sfx = self._feature_sound(match, "fail")
                gate = self._decorate_gate(
                    built.breakdown(natural),
                    action=f"Opening the {word}",
                    success=self._feature_line(
                        match, "open", f"You get the {name} open."),
                    partial=self._feature_line(
                        match, "partial",
                        f"The {name} shifts, but it does not open."),
                    fail=self._feature_line(
                        match, "fail", f"You cannot get the {name} open."),
                    success_sfx=open_sfx,
                    partial_sfx=partial_sfx,
                    fail_sfx=fail_sfx,
                )
                if res.outcome not in ("success", "crit"):
                    if res.outcome == "partial":
                        note = self._feature_line(
                            match, "partial",
                            f"The {name} shifts, but it does not open. You can try again.")
                    else:
                        note = self._feature_line(
                            match, "fail", f"You cannot get the {name} open.")
                    self.record_fact("character", note, [ent.id])
                    payload = {"actor": ent.id, "feature": match.get("id"), "note": note,
                               "found": [], "revealed": list(revealed), "gate": gate,
                               "opened": False, "cost": commit,
                               "sfx": self._outcome_sfx(
                                   gate, open_sfx=open_sfx, partial_sfx=partial_sfx,
                                   fail_sfx=fail_sfx)}
                    if not payload.get("sfx"):
                        payload.pop("sfx", None)
                    if not commit:
                        payload.pop("cost", None)
                    self.record_event("examine", payload)
                    out = {"kind": "examine", **payload}
                    self._results.append(out)
                    self._save()
                    return out
                self._award_check_points(ent, res.outcome, reason="examine")
        if not opened:
            examined.append(str(match.get("id")))
            for e in self._here_objects():
                if e.data.get("feature") != match.get("id") or not e.data.get("tucked"):
                    continue
                if e.id in revealed:
                    continue
                revealed.append(e.id)
                found.append(e)
        scene["examined"] = examined
        scene["revealed"] = revealed
        # Opening a place only reveals what was tucked there. A page's words,
        # journal clue, and discovers wait for read/examine of that item.
        if found:
            named = ", ".join(e.name for e in found)
            # One bare name ("Harbour Chart") reads with "a". A name that
            # already has an article or a possessive, or a list of names,
            # stays as written.
            bare = (
                len(found) == 1
                and "'" not in named
                and not named.lower().startswith(("a ", "an ", "the "))
            )
            if bare:
                named = f"a {named}"
            opened_line = self._feature_line(
                match, "open", f"You look closer at {match.get('name')}.")
            note = f"{opened_line.rstrip()} Inside is {named}."
        elif opened:
            note = f"Nothing else is at {match.get('name')}."
        else:
            note = self._feature_line(
                match, "open", f"Nothing else is at {match.get('name')}.")
        feat_id = str(match.get("id") or "")
        if feat_id == "dock-grate":
            if self._impart_fact_id(ent, "jamerson-found"):
                note = (note.rstrip() + " Inspector Jamerson leans on the grate — "
                        "the case that brought you ends here unless the bell is stopped.")
                self._on_facts_learned(ent, ["jamerson-found"])
        elif feat_id in ("desk", "hideout-corner"):
            if self._impart_fact_id(ent, "lodging-found"):
                self._on_facts_learned(ent, ["lodging-found"])
        # Authored examine beats: sanity hits, wake encounters, extra lines.
        fx = match.get("on_examine") if isinstance(match.get("on_examine"), dict) else {}
        sanity_delta = 0
        woke = ""
        if fx:
            # Fire once per feature when first opened (not on every re-examine).
            first_open = not opened
            if first_open:
                authored = str(fx.get("note") or "").strip()
                if authored:
                    note = authored if not found else (authored.rstrip() + " " + note)
                if fx.get("sanity") is not None:
                    sanity_delta = int(fx.get("sanity") or 0)
                    if sanity_delta:
                        self._apply_sanity(ent, sanity_delta, f"examine {feat_id}")
                enc_id = str(fx.get("wake_encounter") or "").strip()
                if enc_id:
                    here = self.campaign.current_location
                    for foe in self.campaign.entities.values():
                        if (foe.kind == "enemy" and foe.alive()
                                and foe.data.get("encounter") == enc_id):
                            foe.data["location"] = here
                    self._raise_threat(scene)
                    woke = self.wake_encounter_here(ent.id) or (
                        f"Something from the {match.get('name') or 'place'} is here.")
                    if woke and woke not in note:
                        note = (note.rstrip() + " " + woke).strip()
        self.record_fact("character", note, [ent.id])
        payload = {"actor": ent.id, "feature": match.get("id"), "note": note,
                   "found": [e.id for e in found], "revealed": list(revealed),
                   "opened": True}
        if commit:
            payload["cost"] = commit
        if gate is not None:
            payload["gate"] = gate
            open_sfx = self._feature_sound(match, "open")
            sfx = self._outcome_sfx(
                gate,
                open_sfx=open_sfx,
                partial_sfx=self._feature_sound(match, "partial"),
                fail_sfx=self._feature_sound(match, "fail"),
            )
            if sfx:
                payload["sfx"] = sfx
        else:
            open_sfx = self._feature_sound(match, "open")
            if open_sfx and not opened:
                payload["sfx"] = open_sfx
        if sanity_delta:
            payload["sanity"] = sanity_delta
        if woke:
            payload["wake"] = woke
            self._journal_see_enemies_here(ent)
        self._unlock_journal(ent, on="examine", feature=feat_id)
        self.record_event("examine", payload)
        out = {"kind": "examine", **payload}
        self._results.append(out)
        self._save()
        return out

    @_phased("talk")
    def talk(self, actor: str = "pc", topic: str = "ask", ability: str | None = None) -> dict:
        """Speak with the captain on the slipway, Quilp, or any present town NPC.

        Captain topics: ``ask``, ``plea``, ``stay``, ``wait``, ``knife``. Quilp topics:
        ``ask`` / ``bargain`` (hear the bargain or hand him the red-seal scrap).
        Other NPCs: ``ask`` (and journal talk stages).
        """
        ent = self._resolve(actor)
        self._require_alive(ent)
        scene = self._scene(ent, create=True)
        topic = str(topic or "").strip().lower()
        if not self._captain_at_current():
            quilp = self._present_npc("the-curio-shop-keeper")
            if quilp is not None:
                return self._talk_quilp(ent, quilp, topic)
            other = self._first_present_npc()
            if other is not None:
                return self._talk_town_npc(ent, other, topic)
            raise EngineError("no one here will speak with you")
        status = self.captain_state(actor)
        if status == "escaped":
            raise EngineError("the captain has already taken you off the dock")
        if status == "left":
            raise EngineError("the captain has already cast off")
        captain = self.campaign.entity("the-captain")
        lines = (captain.data.get("lines") if captain is not None else None) or {}
        gate = None
        granted = None
        sfx = None
        knife_info = None
        captain_sounds = (captain.data.get("sounds") if captain is not None else None) or {}
        perform = False
        if topic == "ask":
            # Speech comes from the Mnestic HARD CEILING via the GM — not a canned dump.
            text = ""
            perform = True
            sfx = self._line_sound(captain_sounds, "ask")
        elif topic == "stay":
            text = lines.get("stay") or (
                "You tell him to go. He does not argue. The boat pulls away, "
                "and the dock is quiet until it is not.")
            self._captain_leaves(scene, "left")
            self._raise_threat(scene)
            self._draw_threat()
            sfx = self._line_sound(captain_sounds, "stay")
        elif topic == "wait":
            text, gate = self._ask_him_to_wait(ent, scene, lines)
            if gate and gate.get("outcome") in ("success", "crit"):
                self._award_check_points(ent, gate["outcome"], reason="talk")
        elif topic == "knife":
            text, gate, granted, sfx, knife_info = self._ask_for_the_knife(
                ent, lines, ability)
            if gate and gate.get("outcome") in ("success", "crit"):
                self._award_check_points(ent, gate["outcome"], reason="talk")
        elif topic == "plea":
            dc = int(lines.get("plea_dc", 12) or 12)
            check = {"ability": "Resolve", "dc": dc, "tag": "persuade"}
            built = self._build_gate(ent, None, check, {})
            natural, built, res, rec = self._resolve_gate(
                ent, built, "ask the captain to take you back")
            rec.outcome = res.outcome
            gate = built.breakdown(natural)
            if res.outcome in ("success", "crit"):
                text = lines.get("plea_success") or (
                    "He nods once and casts off. The dock shrinks into the mist. "
                    "You do not see what was waiting in it.")
                self._captain_leaves(scene, "escaped")
                self._award_check_points(ent, res.outcome, reason="talk")
                sfx = self._line_sound(captain_sounds, "plea_success")
                # The line says the slipway falls behind. Leaving him marked
                # escaped while you stay on the dock is the broken event.
                self._left_with_the_skiff(ent, text)
            else:
                text = lines.get("plea_fail") or (
                    "He shakes his head and pushes off without you. The fog closes "
                    "over the gap, and something in it moves.")
                self._captain_leaves(scene, "left")
                self._raise_threat(scene)
                self._draw_threat()
                sfx = self._line_sound(captain_sounds, "plea_fail")
            gate = self._decorate_gate(
                gate,
                action="Pleading to leave",
                success=lines.get("plea_success") or (
                    "He nods once and casts off. The dock shrinks into the mist."),
                fail=lines.get("plea_fail") or (
                    "He shakes his head and pushes off without you."),
                success_sfx=self._line_sound(captain_sounds, "plea_success"),
                fail_sfx=self._line_sound(captain_sounds, "plea_fail"),
            )
        else:
            raise EngineError(f"no such conversation: {topic!r}")
        # The authored mention (``knife.revealed_by``): the reply to this topic
        # is where he brings the knife up. Only that topic sets the flag.
        mention = self.knife_routes(captain)["mention"]
        knife_revealed = False
        if mention["required"] and topic == mention["topic"]:
            was = bool(scene.get("knife_mentioned"))
            scene["knife_mentioned"] = True
            knife_revealed = not was
        if text:
            self.record_fact("character", text, [ent.id])
        stage = self._bump_journal_talk(ent, "the-captain")
        if self._impart_fact_id(ent, "skiffman-uneasy"):
            self._on_facts_learned(ent, ["skiffman-uneasy"])
        self._unlock_journal(ent, on="talk", npc="the-captain", stage=stage)
        payload = {"actor": ent.id, "topic": topic, "text": text,
                   "who": captain.name if captain is not None else "the captain",
                   "captain": scene.get("captain"), "threat": bool(scene.get("threat")),
                   "perform": perform}
        if gate is not None:
            payload["gate"] = gate
        if granted:
            payload["granted"] = granted["id"]
            payload["item"] = granted["name"]
        if knife_info:
            # Website / UI read these: which route ran, whether he has refused,
            # and whether the Brawn route is now on the table.
            payload.update(knife_info)
        elif mention["required"]:
            # Any other captain topic reports where the mention stands.
            payload["knife_mentioned"] = bool(scene.get("knife_mentioned"))
        if knife_revealed:
            payload["knife_revealed"] = True
            # The authored line that brings the knife up (the site shows this).
            payload["knife_mention"] = str(lines.get(topic) or "")
        if sfx:
            payload["sfx"] = sfx
        self.record_event("talk", payload)
        out = {"kind": "talk", **payload}
        self._results.append(out)
        self._save()
        return out
    def _bump_journal_talk(self, ent: Entity, npc_id: str) -> int:
        talks = ent.data.get("journal_talk")
        if not isinstance(talks, dict):
            talks = {}
        stage = int(talks.get(npc_id, 0) or 0) + 1
        talks[npc_id] = stage
        ent.data["journal_talk"] = talks
        return stage

    def _first_present_npc(self):
        here = self.campaign.current_location
        for e in self.campaign.entities.values():
            if e.kind == "npc" and e.data.get("location") == here:
                if e.id == "the-captain":
                    continue
                return e
        return None

    def _talk_town_npc(self, ent: Entity, npc: Entity, topic: str) -> dict:
        """Generic talk with Hale, Craddock, Ainsley — advances journal stages."""
        topic = str(topic or "ask").strip().lower() or "ask"
        if topic not in ("ask", "talk", "speak", "press"):
            raise EngineError(f"no such conversation: {topic!r}")
        stage = self._bump_journal_talk(ent, npc.id)
        stage_facts = {
            "the-inn-keeper": {
                1: "craddock-warning",
                2: "craddock-decline",
                3: "craddock-hostile",
            },
            "the-warehouse-night-watchman": {
                1: "hale-seal",
                2: "hale-decline",
                3: "hale-hostile",
            },
            "the-abbey-minister": {
                1: "ainsley-pact",
                2: "ainsley-decline",
                3: "ainsley-hostile",
            },
        }
        learned = []
        fid = (stage_facts.get(npc.id) or {}).get(stage)
        if fid and self._impart_fact_id(ent, fid):
            learned.append(fid)
            self._on_facts_learned(ent, [fid])
        # Journal/facts advance here; spoken reply is performed from Mnestic ceiling.
        self._unlock_journal(ent, on="talk", npc=npc.id, stage=stage)
        payload = {
            "actor": ent.id, "topic": topic, "text": "",
            "who": npc.name, "npc": npc.id, "stage": stage,
            "learned": learned, "perform": True,
        }
        self.record_event("talk", payload)
        out = {"kind": "talk", **payload}
        self._results.append(out)
        self._save()
        return out

    def _talk_quilp(self, ent: Entity, quilp: Entity, topic: str) -> dict:
        """Quilp's bargain: hear what he wants, or trade the red-seal scrap."""
        topic = str(topic or "ask").strip().lower() or "ask"
        if topic not in ("ask", "bargain", "quilp"):
            raise EngineError(f"no such conversation: {topic!r}")
        # Handing over the scrap completes the bargain.
        count, _sides, _cap, _budget = dice_shape(self._rules())
        ceiling = max(MAX_DICE, count + 1)
        if self._find_item(ent, "red-seal-scrap") is not None and topic in (
                "ask", "bargain", "quilp"):
            if int(ent.data.get("dice_unlocked", count) or count) < ceiling:
                return self.complete_quilp_bargain(ent.id)
        if self._impart_fact_id(ent, "quilp-bargain"):
            self._on_facts_learned(ent, ["quilp-bargain"])
        stage = self._bump_journal_talk(ent, quilp.id)
        self._unlock_journal(ent, on="talk", npc=quilp.id, stage=stage)
        # Bargain terms live on his knowledge ceiling; GM performs the reply.
        payload = {
            "actor": ent.id, "topic": topic, "text": "",
            "who": quilp.name, "quilp": True, "perform": True,
            "face_points": int(ent.data.get("face_points", 0) or 0),
            "dice_unlocked": int(ent.data.get("dice_unlocked", count) or count),
        }
        self.record_event("talk", payload)
        out = {"kind": "talk", **payload}
        self._results.append(out)
        self._save()
        return out

    def _ask_for_the_knife(self, ent: Entity, lines: dict, ability: str | None):
        """Two different acts, not two names for one plea.

        Asking (Insight) convinces him. He stays at the tiller and puts the
        knife in your hand. A miss on the ask is his refusal. Forcing (Brawn
        in the Bell's Red Requiem) takes it: he goes overboard, and the snatch
        costs 1 Sanity. Where the scenario sets ``knife.force.needs_refusal``
        the force route is closed until he has refused the ask. A miss on the
        force leaves the knife on his belt and him where he stands. Each try
        spends the route's authored pool cost, hit or miss.
        """
        world = self._world_item("knife")
        if world is None:
            raise EngineError("there is no knife to ask for")
        sounds = {}
        captain = self.campaign.entity("the-captain")
        if captain is not None and isinstance(captain.data.get("sounds"), dict):
            sounds = captain.data.get("sounds") or {}
        if self._find_item(ent, "knife") is not None:
            return ("The knife is already yours.", None, None, None, None)
        holder = str(world.data.get("held_by") or "")
        if not holder or holder in (ent.id, "pc"):
            if world.data.get("at") != self.campaign.current_location:
                raise EngineError("the knife is not his to give")
        scene = self._scene(ent, create=True)
        routes = self.knife_routes(captain)
        if routes["mention"]["required"] and not scene.get("knife_mentioned"):
            # He has not brought it up: there is nothing to ask for yet, and
            # nothing rolls or is spent.
            raise KnifeNotMentionedError(captain.name if captain is not None else "The Skiffman")
        route = self._knife_route_for(ability, routes)
        refused = bool(scene.get("knife_refused"))
        if route == "force" and routes["force"]["needs_refusal"] and not refused:
            # Not yet: he has not said no. Nothing rolls and nothing is spent.
            route = ""
        if not route:
            text = lines.get("knife_hold") or (
                "His hand stays on the blade. He has not offered it.")
            info = self._knife_info("", refused, routes)
            return text, None, None, self._line_sound(sounds, "knife_hold"), info
        spec = routes[route]
        persuade = route == "ask"
        check_ability = spec["ability"]
        cost = dict(spec["cost"])
        # Pool points are committed before the dice, hit or miss (like the wait).
        if cost:
            pool = dict(ent.data.get("pool") or {})
            missing = affordability_gaps(pool, cost)
            if missing:
                raise UnaffordableError(ent.id, "the skiffman", "knife", missing)
            for attr, n in cost.items():
                pool[attr] = pool.get(attr, 0) - n
                if pool[attr] <= 0:
                    del pool[attr]
            ent.data["pool"] = pool
        check = {"ability": check_ability, "dc": spec["dc"],
                 "tag": "persuade" if persuade else str(spec.get("tag") or "force"),
                 "partial": 3}
        built = self._build_gate(ent, None, check, cost)
        natural, built, res, rec = self._resolve_gate(
            ent, built,
            "convince him to give you the knife" if persuade
            else "take the knife off his belt")
        rec.outcome = res.outcome
        if persuade:
            win = lines.get("knife_resolve") or (
                "He puts the knife in your hand and stays at the tiller.")
            action = "Asking for the knife"
            near = "He hesitates. The knife stays on his belt."
            win_key = "knife_resolve"
            lose = lines.get("knife_fail") or (
                "His hand stays on the blade. This is the only thing he trusts in the fog.")
            lose_key = "knife_fail"
        else:
            win = lines.get("knife_force") or lines.get("knife_finesse") or (
                "You take the knife. He goes over the side, and it costs you.")
            action = "Forcing the knife from him" if spec.get("authored") else "Taking the knife"
            near = "Your hand misses. The knife stays on his belt."
            win_key = "knife_force" if (
                self._line_sound(sounds, "knife_force")
                or not self._line_sound(sounds, "knife_finesse")) else "knife_finesse"
            lose_key = "knife_force_fail" if lines.get("knife_force_fail") else "knife_fail"
            lose = lines.get(lose_key) or (
                "His hand stays on the blade. This is the only thing he trusts in the fog.")
        gate = self._decorate_gate(
            built.breakdown(natural),
            action=action,
            success=win,
            partial=near,
            fail=lose,
            success_sfx=self._line_sound(sounds, win_key),
            partial_sfx=self._line_sound(sounds, "knife_hold"),
            fail_sfx=self._line_sound(sounds, lose_key)
            or self._line_sound(sounds, "knife_fail"),
        )
        if res.outcome not in ("success", "crit"):
            if persuade:
                # A miss on the ask is his refusal. Only now may the other
                # route open (when the scenario gates it that way).
                scene["knife_refused"] = True
                refused = True
            info = self._knife_info(route, refused, routes, spent=cost)
            return (lose, gate, None,
                    self._line_sound(sounds, lose_key) or self._line_sound(sounds, "knife_fail"),
                    info)
        card = self._hand_over(ent, world)
        if not persuade:
            # He goes into the red water. The skiff stays knocking the pilings.
            self._captain_leaves(scene, "overboard")
            self._apply_sanity(ent, -1, "the skiffman goes overboard")
        info = self._knife_info(route, refused, routes, spent=cost)
        return win, gate, card, self._line_sound(sounds, win_key), info

    # -- the knife: ask (Insight), then force (Brawn) --------------------------
    #
    # Authored on the skiffman as ``knife: {ask: {ability, cost}, force:
    # {ability, dc, cost, needs_refusal}}`` (``cost`` is a number of points of
    # that route's own ability, or ``{Ability: n}``). The ask DC stays on
    # ``lines.knife_dc``. An NPC with no ``knife`` block keeps the old pair:
    # Insight/Resolve asks for free, Finesse takes it, no refusal gate.

    def knife_routes(self, captain: Entity | None = None) -> dict:
        """The two ways to get the skiffman's knife, as the engine will run them."""
        if captain is None:
            captain = self.campaign.entity("the-captain")
        data = captain.data if captain is not None else {}
        lines = data.get("lines") if isinstance(data.get("lines"), dict) else {}
        block = data.get("knife") if isinstance(data.get("knife"), dict) else {}
        rules = self._rules()
        ask_raw = block.get("ask") if isinstance(block.get("ask"), dict) else {}
        force_raw = block.get("force") if isinstance(block.get("force"), dict) else {}
        ask_dc = int(lines.get("knife_dc", 12) or 12)

        def _cost(raw, ability: str) -> dict:
            value = raw.get("cost")
            if isinstance(value, dict):
                return {canonical_attribute(k, rules): int(v)
                        for k, v in value.items() if int(v or 0) > 0}
            n = int(value or 0)
            return {ability: n} if n > 0 else {}

        ask_ability = canonical_attribute(str(ask_raw.get("ability") or "Insight"), rules)
        authored_force = bool(force_raw)
        force_ability = canonical_attribute(
            str(force_raw.get("ability") or "Finesse"), rules)
        revealed_by = str(block.get("revealed_by") or "").strip().lower()
        return {
            # ``revealed_by`` names the talk topic whose reply brings the knife
            # up (``ask`` is the question). Authored => the routes stay shut
            # until it has been delivered; absent => offered from the start.
            "mention": {"topic": revealed_by, "required": bool(revealed_by)},
            "ask": {
                "ability": ask_ability,
                "dc": int(ask_raw.get("dc") or ask_dc),
                "cost": _cost(ask_raw, ask_ability),
                "tag": "persuade",
                "authored": bool(ask_raw),
            },
            "force": {
                "ability": force_ability,
                "dc": int(force_raw.get("dc") or ask_dc),
                "cost": _cost(force_raw, force_ability),
                "tag": str(force_raw.get("tag") or ("force" if authored_force else "steal")),
                "needs_refusal": bool(force_raw.get("needs_refusal")),
                "authored": authored_force,
            },
        }

    def _knife_route_for(self, ability: str | None, routes: dict) -> str:
        """``ask`` / ``force`` / ``""`` for the stat or route word the player named."""
        word = str(ability or "").strip()
        if not word:
            return ""
        low = word.lower()
        if low in ("ask", "insight", "resolve", "persuade", "convince"):
            return "ask"
        if low in ("force", "take", "snatch"):
            return "force"
        stat = canonical_attribute(word, self._rules())
        if stat == routes["ask"]["ability"]:
            return "ask"
        if stat == routes["force"]["ability"]:
            return "force"
        return ""

    def _knife_info(self, route: str, refused: bool, routes: dict, spent=None) -> dict:
        force = routes["force"]
        return {
            "knife_route": route,
            "knife_mentioned": True,
            "knife_refused": bool(refused),
            "knife_force_open": bool(refused or not force["needs_refusal"]),
            "knife_spent": dict(spent or {}),
        }

    def knife_state(self, actor: str = "pc") -> dict:
        """What the player may try for the knife right now (UI / website read this)."""
        ent = self._resolve(actor)
        # A knife in a game without him is an item like any other.
        world = self._world_item("knife") if self.campaign.entity("the-captain") is not None else None
        on_belt = bool(
            world is not None and world.data.get("held_by") == "the-captain"
            and self.captain_state(actor) == "here"
            and self._find_item(ent, "knife") is None)
        routes = self.knife_routes()
        scene = self._scene(ent)
        refused = bool(scene.get("knife_refused"))
        needs_mention = bool(routes["mention"]["required"])
        mentioned = bool(scene.get("knife_mentioned")) or not needs_mention
        force_open = bool(refused or not routes["force"]["needs_refusal"])
        has_knife = self._find_item(ent, "knife") is not None
        status = self.captain_state(actor) if world is not None else ""
        reason = None
        if world is not None and not has_knife:
            if status != "here":
                reason = "The Skiffman is gone."
            elif not mentioned:
                who = self.campaign.entity("the-captain")
                reason = f"{who.name if who is not None else 'The Skiffman'} hasn't mentioned a knife."
        force_reason = reason
        if force_reason is None and on_belt and not (mentioned and force_open):
            force_reason = "He has not refused you yet."
        if force_reason is None and not on_belt and world is not None:
            force_reason = "The knife is already yours." if has_knife else reason
        return {
            "present": world is not None,
            "on_belt": on_belt,
            "force_reason": force_reason,
            "mentioned": mentioned,
            "needs_mention": needs_mention,
            "mention_topic": routes["mention"]["topic"],
            "closed": bool(world is not None and not has_knife and status != "here"),
            "reason": reason,
            "ask": on_belt and mentioned,
            "force": on_belt and mentioned and force_open,
            "refused": refused,
            "ask_route": {k: routes["ask"][k] for k in ("ability", "dc", "cost")},
            "force_route": {k: routes["force"][k]
                            for k in ("ability", "dc", "cost", "needs_refusal")},
        }

    def _ask_him_to_wait(self, ent: Entity, scene: dict, lines: dict):
        """Spend 1 Insight to ask the skiffman to stay. One success delays cast-off.

        Failure still spends the Insight and leaves the current deadline. A
        second success does not push him again. He must still be at the dock.
        """
        if scene.get("captain_waited"):
            text = lines.get("wait_again") or (
                'He has already agreed to wait a while. "Not longer than that."')
            return text, None
        pool = dict(ent.data.get("pool") or {})
        if int(pool.get("Insight", 0) or 0) < 1:
            raise UnaffordableError(ent.id, "the skiffman", "wait", ["Insight"])
        pool["Insight"] = int(pool["Insight"]) - 1
        if pool["Insight"] <= 0:
            del pool["Insight"]
        ent.data["pool"] = pool
        dc = int(lines.get("wait_dc", 12) or 12)
        check = {"ability": "Insight", "dc": dc, "tag": "persuade", "partial": 3}
        built = self._build_gate(ent, None, check, {"Insight": 1})
        natural, built, res, rec = self._resolve_gate(
            ent, built, "ask the skiffman to wait")
        rec.outcome = res.outcome
        win = lines.get("wait_success") or (
            'He keeps a hand on the tiller. "A while longer. Not the night."')
        lose = lines.get("wait_fail") or (
            'He will not meet your eye. "I will not stay past what I said."')
        gate = self._decorate_gate(
            built.breakdown(natural),
            action="Asking him to wait",
            success=win,
            partial=lose,
            fail=lose,
        )
        if res.outcome in ("success", "crit"):
            scene["captain_waited"] = True
            scene["captain_delay"] = 3
            return win, gate
        return lose, gate

    def _hand_over(self, ent: Entity, world: Entity) -> dict:
        """Move an object from whoever holds it into the actor's pack."""
        from .graph import refresh_object_edges
        card = {
            "id": world.id,
            "name": world.name,
            "kind": world.data.get("kind"),
            "effect": world.data.get("effect"),
            "abilities": list(world.data.get("abilities") or []),
        }
        ent.data.setdefault("inventory", []).append(card)
        world.data["at"] = None
        world.data["held_by"] = ent.id
        refresh_object_edges(self.campaign, world.id)
        self._note_discovered_item(ent, world.id)
        self.record_event("take", {"actor": ent.id, "item": world.id, "from": "the-captain"})
        return card

    def depart(self, actor: str = "pc") -> dict:
        """Leave on the skiff — with the captain, or alone if he went overboard."""
        ent = self._resolve(actor)
        scene = self._scene(ent, create=True)
        if not self._escape_phase(ent) and self._foes_block_exit(ent):
            raise EngineError(
                "a foe has seen you; you cannot leave while they still stand here"
            )
        status = self.captain_state(actor)
        # After the Abomata falls, the only boat escape is the abandoned skiff —
        # the one left when the skiffman was put overboard by accident.
        if self._escape_phase(ent):
            if not self._skiff_abandoned(actor):
                if status == "left":
                    raise EngineError("the skiff is gone — he cast off with it")
                if status == "here":
                    raise EngineError(
                        "he will not wait for the town to finish dying; "
                        "the forest door is the way out"
                    )
                raise EngineError("there is no skiff left at the slipway")
            scene["captain"] = "escaped"
            self.record_event("depart", {"actor": ent.id, "skiff": "abandoned"})
            out = {"kind": "depart", "actor": ent.id, "captain": "overboard",
                   "escaped": "boat"}
            self._results.append(out)
            self._finish_escape(ent, "boat")
            self._save()
            return out
        if status != "here":
            raise EngineError("the captain is no longer at the tiller")
        self._captain_leaves(scene, "escaped")
        self.record_event("depart", {"actor": ent.id})
        out = {"kind": "depart", "actor": ent.id, "captain": "escaped"}
        self._results.append(out)
        self._save()
        return out

    def remain(self, actor: str = "pc") -> dict:
        """The player is left on the dock. Only then does the fog produce a threat."""
        ent = self._resolve(actor)
        scene = self._scene(ent, create=True)
        if self.captain_state(actor) == "escaped":
            raise EngineError("the boat has already left")
        self._captain_leaves(scene, "left")
        self._raise_threat(scene)
        self._draw_threat()
        self.record_event("remain", {"actor": ent.id})
        out = {"kind": "remain", "actor": ent.id, "captain": "left", "threat": True}
        self._results.append(out)
        self._save()
        return out

    @_phased("take")
    def take(self, actor: str, item: str) -> dict:
        """Pick up an object that is lying in the actor's current location.

        Rejected, with the world unchanged, when it is not here or already held.
        The card that lands in hand carries the object's abilities.
        """
        ent = self._resolve(actor)
        if self._find_item(ent, item) is not None:
            self._results.append({"kind": "take", "actor": actor, "item": item,
                                  "rejected": True, "reason": "already held"})
            raise NotHereError(item)
        world = self._world_item(item)
        here = self.campaign.current_location
        holder = str((world.data.get("held_by") if world is not None else "") or "")
        if world is not None and holder and holder not in (ent.id, "pc"):
            owner = self.campaign.entity(holder)
            who = owner.name if owner is not None else "someone"
            self._results.append({"kind": "take", "actor": actor, "item": item,
                                  "rejected": True, "reason": "held"})
            raise EngineError(f"{world.name} is on {who}'s belt")
        if world is None or world.data.get("at") != here:
            self._results.append({"kind": "take", "actor": actor, "item": item,
                                  "rejected": True, "reason": "not here"})
            raise NotHereError(item)
        if world.data.get("improvised"):
            self._results.append({"kind": "take", "actor": actor, "item": item,
                                  "rejected": True, "reason": "improvised, not loot"})
            raise EngineError(f"{world.name!r} is not something you can pocket; use it now")
        noticed = {str(i) for i in (self._scene(ent).get("revealed") or [])}
        # Dicebound: even an object lying in the open waits until the player
        # looks around. A tucked object waits in every ruleset.
        needs_notice = bool(world.data.get("tucked")) or self.campaign.ruleset == "dicebound"
        if needs_notice and world.id not in noticed:
            self._results.append({"kind": "take", "actor": actor, "item": item,
                                  "rejected": True, "reason": "not seen"})
            raise NotHereError(item)
        card = {
            "id": world.id,
            "name": world.name,
            "kind": world.data.get("kind"),
            "effect": world.data.get("effect"),
            "abilities": list(world.data.get("abilities") or []),
        }
        from .graph import refresh_object_edges
        ent.data.setdefault("inventory", []).append(card)
        world.data["at"] = None
        world.data["held_by"] = ent.id
        refresh_object_edges(self.campaign, world.id)
        self._note_discovered_item(ent, world.id)
        # A free hand → the take is a grab into grip, not a pack stow (D-019).
        equipped = self._auto_equip_empty_hands(ent, world.id)
        take_row = {"kind": "take", "actor": actor, "item": world.id,
                    "name": world.name, "rejected": False,
                    "equipped": bool(equipped)}
        take_sfx = self._item_sound(world, "take")
        if take_sfx:
            take_row["sfx"] = take_sfx
        self.record_event("take", {"actor": ent.id, "item": world.id,
                                   "equipped": bool(equipped)})
        self._results.append(take_row)
        self._save()
        return card

    def _light_source_in_reach(self, ent: Entity, item: str) -> Entity:
        """A light source the actor carries or that lies (found) where they stand."""
        world = self._world_item(item) or self.campaign.entities.get(item)
        if world is None or world.kind != "object":
            raise NotHereError(item)
        carried = self._find_item(ent, world.id) is not None or world.id in self._hands(ent)
        revealed = {str(i) for i in (self._scene(ent).get("revealed") or [])}
        here = world.data.get("at") == self.campaign.current_location and (
            not world.data.get("tucked") or world.id in revealed)
        if not (carried or here):
            raise NotHereError(item)
        if environment.light_tier_of_item({"light": world.data.get("light")}) <= 0:
            raise EngineError(f"{world.name} gives no light")
        return world

    def extinguish(self, actor: str, item: str) -> dict:
        """Put a light source out. It adds no Light until it is lit again."""
        ent = self._resolve(actor)
        self._require_alive(ent)
        world = self._light_source_in_reach(ent, item)
        if world.data.get("lit") is False:
            raise EngineError(f"{world.name} is already out")
        world.data["lit"] = False
        return self._light_changed(ent, world, "extinguish", f"You put out the {world.name}.")

    def relight(self, actor: str, item: str) -> dict:
        """Light a source again. It needs a means: a carried item that ``kindles``
        (matches, tinder) or another flame burning in hand or in the room."""
        ent = self._resolve(actor)
        self._require_alive(ent)
        world = self._light_source_in_reach(ent, item)
        if world.data.get("lit") is not False:
            raise EngineError(f"{world.name} is already burning")
        means = self._kindling_for(ent, world.id)
        if means is None:
            raise EngineError("You have nothing to light it with")
        world.data["lit"] = True
        out = self._light_changed(ent, world, "relight",
                                  f"You light the {world.name} from the {means['name']}.")
        out["with"] = means["id"]
        return out

    def _kindling_for(self, ent: Entity, target: str) -> dict | None:
        """What can light ``target``: a carried ``kindles`` item first, then any
        other lit flame in hand or in the room. ``None`` when there is nothing."""
        carried = list(self._hands(ent))
        carried += [str(c.get("id") if isinstance(c, dict) else c) for c in ent.inventory]
        for item_id in dict.fromkeys(carried):
            world = self._world_item(item_id) or self.campaign.entities.get(item_id)
            if world is not None and item_id != target and world.data.get("kindles"):
                return {"id": world.id, "name": world.name}
        for src in self._active_light_sources(ent):
            if src["id"] != target and src.get("lit"):
                return {"id": src["id"], "name": src["name"]}
        return None

    def can_relight(self, actor: str, item: str) -> bool:
        """Whether ``actor`` has a means to light ``item`` (for the desk's Light button)."""
        ent = self.campaign.entity(actor)
        return ent is not None and self._kindling_for(ent, item) is not None

    def _light_changed(self, ent: Entity, world: Entity, kind: str, note: str) -> dict:
        reading = self.light_reading(ent.id)
        out = {"kind": kind, "actor": ent.id, "item": world.id, "name": world.name,
               "lit": world.data.get("lit") is not False, "note": note,
               "light": reading.get("light"), "level": reading.get("level")}
        self.record_event(kind, {k: out[k] for k in ("actor", "item", "lit", "light", "level")})
        self._results.append(out)
        self._save()
        return out

    def set_vitals(self, actor: str, hp, sanity) -> dict:
        """Choose the level-1 HP/Sanity split (D-020). Invalid splits change nothing.

        ``hp`` and ``sanity`` are both the current and maximum values: the player
        is whole when the session starts. A level-1 dicebound character splits 25
        points; a level-up adds 5 more (see :meth:`level_up`).
        """
        ent = self._resolve(actor)
        level = int(ent.data.get("level", 1) or 1)
        tuned = self._rules()
        issues = validate_vitals(
            level, hp, sanity,
            starting=tuned.get("starting_vitals"),
            per_level=tuned.get("vitals_per_level"),
            min_hp=int(tuned.get("min_hp", 1)),
            min_sanity=int(tuned.get("min_sanity", 1)),
        )
        if issues:
            raise EngineError("; ".join(issues))
        hp_i, san_i = int(hp), int(sanity)
        ent.data["hp"] = hp_i
        ent.data["max_hp"] = hp_i
        ent.data["sanity"] = san_i
        ent.data["max_sanity"] = san_i
        ent.data["vitals_chosen"] = True
        self.record_event("vitals_chosen", {"actor": ent.id, "hp": hp_i,
                                            "sanity": san_i, "level": level})
        self._results.append({"kind": "vitals_chosen", "actor": actor,
                              "hp": hp_i, "sanity": san_i, "level": level})
        self._save()
        return {"hp": hp_i, "sanity": san_i, "level": level}

    def level_up(self, actor: str, hp_points: int, sanity_points: int) -> dict:
        """Spend the 5 points a new level grants, split between HP and Sanity."""
        ent = self._resolve(actor)
        hp_points, sanity_points = int(hp_points), int(sanity_points)
        step = int(self._rules().get("vitals_per_level", VITALS_PER_LEVEL))
        if hp_points < 0 or sanity_points < 0 or hp_points + sanity_points != step:
            raise EngineError(
                f"a level grants {step} points to split between HP and Sanity")
        level = int(ent.data.get("level", 1) or 1) + 1
        ent.data["level"] = level
        ent.data["max_hp"] = int(ent.data.get("max_hp", ent.hp or 0) or 0) + hp_points
        ent.data["hp"] = min(ent.data["max_hp"],
                             int(ent.data.get("hp", 0) or 0) + hp_points)
        ent.data["max_sanity"] = int(ent.data.get("max_sanity",
                                                  ent.data.get("sanity", 0)) or 0) + sanity_points
        ent.data["sanity"] = min(ent.data["max_sanity"],
                                 int(ent.data.get("sanity", 0) or 0) + sanity_points)
        self.record_event("level_up", {"actor": ent.id, "level": level,
                                       "hp_points": hp_points,
                                       "sanity_points": sanity_points})
        self._results.append({"kind": "level_up", "actor": actor, "level": level,
                              "hp_points": hp_points, "sanity_points": sanity_points})
        self._save()
        return {"level": level, "max_hp": ent.data["max_hp"],
                "max_sanity": ent.data["max_sanity"]}

    def _aligned_dice(self, ent: Entity) -> list:
        """Character dice resized to the live ruleset's die count and sides.

        Authored example dice and older campaigns keep their face values on the
        faces that still fit; truncated or padded shapes are written back so the
        next roll matches the book the player just saved. Dice unlocked past the
        book count (Quilp) are kept — the align target is max(book, unlocked).
        """
        tuned = self._rules()
        count, sides, _cap, _budget = dice_shape(tuned)
        unlocked = int(ent.data.get("dice_unlocked", count) or count)
        target = max(count, unlocked)
        current = list(ent.data.get("dice") or [])
        needs = (
            len(current) != target
            or any(
                not isinstance(die, dict) or len(die.get("faces") or []) != sides
                for die in current
            )
        )
        if not needs:
            return current
        shaped = dict(tuned)
        shaped["die_count"] = target
        built = conform_dice(current, shaped)
        ent.data["dice"] = built
        ent.data["dice_unlocked"] = max(unlocked, count)
        self._sync_proficiency(ent)
        # A saved die_count / die_sides change invalidates the prior forge —
        # reopen Bind so the player allocates the new shape instead of silently
        # carrying truncated or blank-padded faces into play.
        ent.data["dice_chosen"] = False
        self._save()
        return built

    def set_dice(self, actor: str, dice: list) -> dict:
        """Forge the actor's dice. Invalid builds change nothing.

        The stored proficiency table is recomputed from the new faces. The
        round pool is cleared because it was rolled from the previous faces.
        """
        tuned = self._rules()
        issues = validate_character_dice(dice, tuned)
        if issues:
            raise EngineError("; ".join(issues))
        ent = self._resolve(actor)
        built = []
        for spec in dice:
            die = Die(id=str(spec.get("id") or "die"), faces=spec.get("faces") or [])
            built.append(die.to_dict())
        ent.data["dice"] = built
        count, _sides, _cap, _budget = dice_shape(tuned)
        ent.data["dice_chosen"] = True
        ent.data["pool"] = {}
        ent.data.setdefault("face_points", 0)
        ent.data["dice_unlocked"] = max(
            int(ent.data.get("dice_unlocked", count) or count), count)
        self._sync_proficiency(ent)
        self.record_event("dice_forged", {"actor": ent.id, "dice": built,
                                          "proficiency": ent.data["proficiency"]})
        self._results.append({"kind": "dice_forged", "actor": actor})
        self._save()
        return {"dice": built, "proficiency": dict(ent.data["proficiency"])}

    def choose_character(self, actor: str, mode: str, premade: str = "",
                         sheet: dict | None = None) -> dict:
        """Settle who the player is: the scenario's character as written, a
        premade for the ruleset, or one they built. Built sheets must pass the
        ruleset's creation rules; nothing changes when they do not."""
        from . import creation
        ent = self._resolve(actor)
        if ent.data.get("sheet_chosen", True):
            raise EngineError("This character is already chosen")
        mode = str(mode or "").strip()
        ruleset = self.campaign.ruleset
        template = creation.template_id(ruleset)
        if mode == "written":
            ent.data["sheet_chosen"] = True
            ent.data["sheet_source"] = "written"
            chosen = {"actor": ent.id, "name": ent.name, "source": "written"}
        elif mode in ("premade", "build"):
            if mode == "premade":
                row = next((p for p in creation.premades(ruleset)
                            if p["id"] == str(premade or "")), None)
                if row is None:
                    raise EngineError(f"No premade character {premade!r} for this ruleset")
                checked = {"ok": not row["issues"], "sheet": row["sheet"],
                           "issues": row["issues"]}
                source = f"premade:{row['id']}"
            else:
                checked = creation.check(ruleset, sheet if isinstance(sheet, dict) else {})
                source = "built"
            if not checked["ok"]:
                raise EngineError("; ".join(checked["issues"][:4]))
            member = checked["sheet"]
            if template == "dicebound":
                issues = validate_character_dice(member.get("dice") or [], self._rules())
                if issues:
                    raise EngineError("; ".join(issues))
            chosen = creation.apply(self, ent.id, member, source=source)
            if template == "dicebound":
                ent.data["dice"] = [Die(id=str(d.get("id") or "die"),
                                        faces=d.get("faces") or []).to_dict()
                                    for d in member["dice"]]
                ent.data["dice_chosen"] = True
                ent.data["vitals_chosen"] = True
                ent.data["pool"] = {}
                self._sync_proficiency(ent)
        elif mode == "forge" and template == "dicebound":
            ent.data["sheet_chosen"] = True
            ent.data["sheet_source"] = "built"
            chosen = {"actor": ent.id, "name": ent.name, "source": "forge"}
        else:
            raise EngineError(f"Unknown character choice {mode!r}")
        self.record_event("character_chosen", dict(chosen))
        self._results.append({"kind": "character_chosen", **chosen})
        self._save()
        return chosen

    def accept_dice(self, actor: str) -> dict:
        """Keep the scenario's example dice and mark character creation done."""
        ent = self._resolve(actor)
        if not ent.data.get("dice"):
            raise EngineError("You have no dice to keep" if _you(actor)
                              else f"{actor!r} has no dice to keep")
        tuned = self._rules()
        built = self._aligned_dice(ent)
        count, _sides, _cap, _budget = dice_shape(tuned)
        ent.data["dice_chosen"] = True
        ent.data.setdefault("face_points", 0)
        ent.data["dice_unlocked"] = max(
            int(ent.data.get("dice_unlocked", count) or count), count)
        self._sync_proficiency(ent)
        self.record_event("dice_kept", {"actor": ent.id})
        self._results.append({"kind": "dice_kept", "actor": actor})
        self._save()
        return {"proficiency": dict(ent.data["proficiency"])}

    # -- dicebound progression (face-points / third die) --------------------
    def _award_face_points(self, ent: Entity, amount: int, reason: str = "") -> int:
        """Add unspent face-points. Returns the new unspent total."""
        n = max(0, int(amount or 0))
        if n <= 0 or self.campaign.ruleset != "dicebound":
            return int(ent.data.get("face_points", 0) or 0)
        total = int(ent.data.get("face_points", 0) or 0) + n
        ent.data["face_points"] = total
        payload = {"actor": ent.id, "amount": n, "total": total, "reason": reason}
        self.record_event("face_points_earned", payload)
        self._results.append({"kind": "face_points", **payload})
        return total

    def _award_check_points(self, ent: Entity, outcome: str, reason: str = "check") -> int:
        """1 face-point on success/crit explore gates; partial earns nothing."""
        if outcome in ("success", "crit"):
            return self._award_face_points(ent, FACE_POINT_CHECK, reason=reason)
        return int(ent.data.get("face_points", 0) or 0)

    def _combat_clear_award(self, here: str | None) -> int:
        """1 for a cleared fight; 2 when a boss-tier foe was in the scrap."""
        foes = [
            e for e in self.campaign.entities.values()
            if e.kind == "enemy"
            and e.data.get("location") == here
        ]
        if any(str(e.data.get("tier") or "").lower() == "boss" for e in foes):
            return FACE_POINT_BOSS
        return FACE_POINT_COMBAT

    def spend_face_point(self, actor: str, die: "int | str", face: int,
                         attribute: str, command_id: str | None = None) -> dict:
        """Spend one unspent face-point to raise a pip or fill a blank face.

        Respects the per-face cap. Cracked (emptied) faces may be rebuilt.
        Does not create a third die — that only comes from Quilp's bargain.
        """
        if not getattr(self, "_in_seated_command", False):
            spec = {
                "type": "spend_face", "actor": actor, "die": die,
                "face": face, "attribute": attribute,
            }
            if command_id:
                spec["command_id"] = command_id
            return self._direct_seated(spec, self._face_from_result)
        from .dicebound_play import route_engine
        routed = route_engine(self, "spend_face", {
            "actor": actor, "die": die, "face": face, "attribute": attribute,
        })
        if routed is not None:
            return routed
        ent = self._resolve(actor)
        if self.campaign.ruleset != "dicebound":
            raise EngineError("face-points belong to the dicebound ruleset")
        points = int(ent.data.get("face_points", 0) or 0)
        if points < 1:
            raise EngineError("you have no face-points to spend")
        tuned = self._rules()
        attrs = allowed_attributes(tuned)
        attr = canonical_attribute(attribute, tuned)
        if attr not in attrs:
            raise EngineError(f"unknown attribute {attribute!r}")
        dice = self._aligned_dice(ent)
        count, _sides, cap, _budget = dice_shape(tuned)
        unlocked = int(ent.data.get("dice_unlocked", count) or count)
        if len(dice) > unlocked:
            raise EngineError("that die is still locked")
        # Resolve die by index or id.
        die_index = None
        if isinstance(die, int) or (isinstance(die, str) and str(die).isdigit()):
            die_index = int(die)
        else:
            want = str(die or "").strip().lower()
            for i, d in enumerate(dice):
                if str((d or {}).get("id") or "").lower() == want:
                    die_index = i
                    break
        if die_index is None or not (0 <= die_index < len(dice)):
            raise EngineError("no such die")
        if die_index >= unlocked:
            raise EngineError("that die is still locked")
        face_index = int(face)
        faces = list((dice[die_index] or {}).get("faces") or [])
        if not (0 <= face_index < len(faces)):
            raise EngineError("no such face")
        current = normalise_face(faces[face_index])
        nxt = dict(current)
        nxt[attr] = int(nxt.get(attr, 0) or 0) + 1
        if sum(int(v) for v in nxt.values()) > cap:
            raise EngineError(f"a face may hold at most {cap} points")
        faces[face_index] = nxt
        built = dict(dice[die_index])
        built["faces"] = faces
        dice[die_index] = built
        ent.data["dice"] = dice
        ent.data["face_points"] = points - 1
        self._sync_proficiency(ent)
        # Clear a darkened-blank omen mark if this face was cursed empty.
        hurt = [
            h for h in (ent.data.get("hurt_faces") or [])
            if not (str(h.get("die")) == str(built.get("id"))
                    and int(h.get("index", -1)) == face_index)
        ]
        ent.data["hurt_faces"] = hurt
        out = {
            "kind": "spend_face",
            "actor": ent.id,
            "die": built.get("id"),
            "die_index": die_index,
            "face": face_index,
            "attribute": attr,
            "face_now": dict(nxt),
            "face_points": ent.data["face_points"],
            "proficiency": dict(ent.data["proficiency"]),
        }
        self.record_event("face_point_spent", out)
        self._results.append(out)
        self._save()
        return out

    def unlock_third_die(self, actor: str, *, seed: int | None = None,
                         die_id: str = "bone") -> dict:
        """Unlock die slot 3 and seed face-points. Idempotent if already unlocked."""
        ent = self._resolve(actor)
        tuned = self._rules()
        count, sides, _cap, _budget = dice_shape(tuned)
        ceiling = max(MAX_DICE, count + 1)
        unlocked = int(ent.data.get("dice_unlocked", count) or count)
        if unlocked >= ceiling and len(ent.data.get("dice") or []) >= ceiling:
            return {
                "kind": "third_die",
                "actor": ent.id,
                "dice_unlocked": unlocked,
                "already": True,
                "face_points": int(ent.data.get("face_points", 0) or 0),
            }
        grant = QUILP_SEED_POINTS if seed is None else max(0, int(seed))
        dice = list(ent.data.get("dice") or [])
        new_id = str(die_id or "ember")
        if len(dice) < ceiling:
            # Prefer an unused kit name when the book already filled iron..ash.
            if any(str((d or {}).get("id") or "").lower() == new_id.lower() for d in dice):
                new_id = "ember"
            blank = Die(id=new_id, faces=["blank"] * sides)
            dice.append(blank.to_dict())
            ent.data["dice"] = dice
        ent.data["dice_unlocked"] = ceiling
        if grant:
            self._award_face_points(ent, grant, reason="quilp")
        self._sync_proficiency(ent)
        out = {
            "kind": "third_die",
            "actor": ent.id,
            "dice_unlocked": ceiling,
            "die": new_id,
            "seed": grant,
            "face_points": int(ent.data.get("face_points", 0) or 0),
            "already": False,
        }
        self.record_event("third_die_unlocked", out)
        self._results.append(out)
        self._save()
        return out

    def complete_quilp_bargain(self, actor: str = "pc") -> dict:
        from .dicebound_play import route_engine
        routed = route_engine(self, "quilp_bargain", {"actor": actor})
        if routed is not None:
            return routed
        """Hand Quilp the red-seal scrap; unlock the third die.

        Quilp must be present. The scrap leaves the pack. No Coins of Fate.
        """
        ent = self._resolve(actor)
        quilp = self._present_npc("the-curio-shop-keeper")
        if quilp is None:
            raise EngineError("Mortimer Quilp is not here")
        count, _sides, _cap, _budget = dice_shape(self._rules())
        ceiling = max(MAX_DICE, count + 1)
        if int(ent.data.get("dice_unlocked", count) or count) >= ceiling:
            raise EngineError("Quilp has already kept his bargain")
        scrap = self._find_item(ent, "red-seal-scrap")
        if scrap is None:
            raise EngineError("you have no red-seal scrap to offer him")
        ent.data["inventory"].remove(scrap)
        world = self._world_item("red-seal-scrap")
        if world is not None:
            world.data["at"] = None
            world.data["held_by"] = quilp.id
        # Mark the bargain known and the aim complete.
        learned = []
        if self._impart_fact_id(ent, "quilp-bargain"):
            learned.append("quilp-bargain")
        if self._impart_fact_id(ent, "quilp-third-die"):
            learned.append("quilp-third-die")
        if learned:
            self._on_facts_learned(ent, learned)
        if "Quilp's Bargain" in self.campaign.objectives:
            self.set_objective("Quilp's Bargain", "complete")
        unlocked = self.unlock_third_die(actor, seed=QUILP_SEED_POINTS, die_id="ember")
        text = (
            "Quilp takes the wax scrap with both hands and laughs too long. "
            "Another die settles into your palm — blank faces waiting. "
            "He presses a few points of fate into the grain. Spend them wisely."
        )
        self.record_fact("character", text, [ent.id])
        out = {
            "kind": "quilp_bargain",
            "actor": ent.id,
            "text": text,
            "who": quilp.name,
            "granted_die": unlocked.get("die"),
            "face_points": unlocked.get("face_points"),
            "dice_unlocked": unlocked.get("dice_unlocked"),
        }
        self.record_event("quilp_bargain", out)
        self._results.append(out)
        self._save()
        return out

    def _present_npc(self, npc_id: str):
        """An NPC standing in the current location, or None."""
        ent = self.campaign.entity(npc_id)
        if ent is None or ent.kind != "npc":
            return None
        if ent.data.get("location") != self.campaign.current_location:
            return None
        return ent

    def _impart_fact_id(self, ent: Entity, fact_id: str) -> bool:
        """Make the actor know a scenario fact. Returns True if newly learned."""
        fact = next((f for f in self.campaign.facts if f.id == fact_id), None)
        if fact is None:
            return False
        if ent.id in (fact.known_by or []):
            return False
        fact.known_by.append(ent.id)
        self.record_event("fact_learned", {"entity": ent.id, "facts": [fact_id]})
        return True

    def _knows_fact(self, ent: Entity, fact_id: str) -> bool:
        fact = next((f for f in self.campaign.facts if f.id == fact_id), None)
        return bool(fact is not None and ent.id in (fact.known_by or []))

    def _journal_book(self, ent: Entity) -> list:
        book = ent.data.get("journal_book")
        return list(book) if isinstance(book, list) else []

    def _journal_unlocked_ids(self, ent: Entity) -> list:
        raw = ent.data.get("journal_unlocked")
        return [str(i) for i in raw] if isinstance(raw, list) else []

    def _journal_by_id(self, ent: Entity) -> dict:
        return {
            str(e.get("id")): e
            for e in self._journal_book(ent)
            if isinstance(e, dict) and e.get("id")
        }

    def _unlock_journal_ids(self, ent: Entity, ids: list) -> list:
        """Append journal ids once. Expansions auto-unlock their parent first."""
        if not ids:
            return []
        book = self._journal_by_id(ent)
        have = self._journal_unlocked_ids(ent)
        have_set = set(have)
        added = []
        for raw in ids:
            eid = str(raw or "")
            if not eid or eid not in book or eid in have_set:
                continue
            entry = book[eid]
            parent = str(entry.get("expands") or "").strip()
            if parent and parent in book and parent not in have_set:
                have.append(parent)
                have_set.add(parent)
                added.append(parent)
            have.append(eid)
            have_set.add(eid)
            added.append(eid)
        if added:
            ent.data["journal_unlocked"] = have
            self.record_event("journal", {"entity": ent.id, "unlocked": added})
            book = self._journal_by_id(ent)
            for eid in added:
                entry = book.get(eid) or {}
                parent = str(entry.get("expands") or "").strip()
                # Expansions bump the parent card; roots open as their own entry.
                target = parent or eid
                self._codex_touch(ent, f"scenario:{target}", bump=bool(parent))
        return added

    def _journal_trigger_matches(self, entry: dict, **ctx) -> bool:
        unlock = entry.get("unlock") if isinstance(entry.get("unlock"), dict) else {}
        if not unlock:
            return False
        # YAML 1.1 treats bare `on` as boolean True — accept both spellings.
        raw_on = unlock.get("on", unlock.get(True))
        on = str(raw_on or "").strip()
        if on != str(ctx.get("on") or "").strip():
            return False
        if on == "start":
            return True
        if on == "enter":
            return str(unlock.get("location") or "") == str(ctx.get("location") or "")
        if on == "talk":
            if str(unlock.get("npc") or "") != str(ctx.get("npc") or ""):
                return False
            need = int(unlock.get("stage") or 1)
            return int(ctx.get("stage") or 1) == need
        if on == "read":
            return str(unlock.get("item") or "") == str(ctx.get("item") or "")
        if on == "examine":
            return str(unlock.get("feature") or "") == str(ctx.get("feature") or "")
        if on == "recall":
            return str(unlock.get("feature") or "") == str(ctx.get("feature") or "")
        if on == "see_enemy":
            want = str(unlock.get("enemy") or "")
            return want and want in {
                str(ctx.get("enemy") or ""),
                str(ctx.get("encounter") or ""),
            }
        if on == "learn":
            return str(unlock.get("fact") or "") == str(ctx.get("fact") or "")
        if on == "defeat":
            want = str(unlock.get("enemy") or "")
            return want and want in {
                str(ctx.get("enemy") or ""),
                str(ctx.get("encounter") or ""),
            }
        return False

    def _unlock_journal(self, ent: Entity, **ctx) -> list:
        """Unlock every authored passage matching this play context."""
        if ent is None or ent.kind != "pc":
            return []
        matches = [
            str(e.get("id"))
            for e in self._journal_book(ent)
            if isinstance(e, dict) and self._journal_trigger_matches(e, **ctx)
        ]
        return self._unlock_journal_ids(ent, matches)

    def _journal_page_for(self, entry: dict) -> tuple[str, str]:
        """If a journal card unlocks by reading an item, return that page body + name."""
        unlock = entry.get("unlock") if isinstance(entry.get("unlock"), dict) else {}
        raw_on = unlock.get("on", unlock.get(True))
        if str(raw_on or "").strip() != "read":
            return "", ""
        item_id = str(unlock.get("item") or "").strip()
        if not item_id:
            return "", ""
        world = self._world_item(item_id)
        if world is None:
            return "", ""
        page = str(world.data.get("text") or "").strip()
        if not page:
            return "", ""
        return page, (world.name or item_id)

    def journal_for(self, actor: str = "pc") -> list:
        """Merged root journal cards (with expansions) for the phone UI."""
        ent = self._resolve(actor)
        book = self._journal_by_id(ent)
        unlocked = self._journal_unlocked_ids(ent)
        roots: list[dict] = []
        root_map: dict[str, dict] = {}
        pending_exp: dict[str, list] = {}
        for eid in unlocked:
            entry = book.get(eid)
            if not isinstance(entry, dict):
                continue
            parent = str(entry.get("expands") or "").strip()
            text = str(entry.get("text") or "").strip()
            if parent:
                pending_exp.setdefault(parent, []).append({"id": eid, "text": text})
                continue
            card = {
                "id": eid,
                "title": str(entry.get("title") or "").strip() or eid,
                "text": text,
                "expansions": [],
            }
            page, page_name = self._journal_page_for(entry)
            if page:
                card["page"] = page
                card["page_name"] = page_name
            roots.append(card)
            root_map[eid] = card
        for parent, chunks in pending_exp.items():
            if parent in root_map:
                root_map[parent]["expansions"].extend(chunks)
            else:
                head = book.get(parent) if isinstance(book.get(parent), dict) else {}
                card = {
                    "id": parent,
                    "title": str((head or {}).get("title") or parent).strip(),
                    "text": str((head or {}).get("text") or "").strip(),
                    "expansions": list(chunks),
                }
                page, page_name = self._journal_page_for(head if isinstance(head, dict) else {})
                if page:
                    card["page"] = page
                    card["page_name"] = page_name
                roots.append(card)
                root_map[parent] = card
        return roots

    # -- Journal codex (Scenario / Locations / Evidence / Enemies / Gear) ------
    def _codex_state(self, ent: Entity) -> dict:
        raw = ent.data.get("journal_entry_state")
        return raw if isinstance(raw, dict) else {}

    def _codex_touch(self, ent: Entity, entry_id: str, *, bump: bool = False) -> None:
        """Mark a codex row new (first sight) or updated (new detail after review)."""
        eid = str(entry_id or "").strip()
        if not eid or ent is None:
            return
        state = dict(self._codex_state(ent))
        row = dict(state.get(eid) or {})
        prev = str(row.get("status") or "")
        if not prev:
            row["status"] = "new"
        elif bump and prev == "reviewed":
            row["status"] = "updated"
        elif bump and prev == "new":
            row["status"] = "new"
        row["updated_at"] = int(row.get("updated_at") or 0) + 1
        state[eid] = row
        ent.data["journal_entry_state"] = state

    def review_journal_entry(self, actor: str, entry_id: str) -> dict:
        """Player opened a codex row — clear new/updated."""
        ent = self._resolve(actor)
        eid = str(entry_id or "").strip()
        if not eid:
            raise EngineError("an entry is required")
        state = dict(self._codex_state(ent))
        row = dict(state.get(eid) or {})
        row["status"] = "reviewed"
        row["updated_at"] = int(row.get("updated_at") or 0) + 1
        state[eid] = row
        ent.data["journal_entry_state"] = state
        self.record_event("journal_review", {"entity": ent.id, "entry": eid})
        self._save()
        return {"id": eid, "status": "reviewed"}

    def _codex_status_for(self, ent: Entity, entry_id: str) -> str:
        row = self._codex_state(ent).get(entry_id) or {}
        status = str(row.get("status") or "").strip()
        if status in ("new", "updated", "reviewed"):
            return status
        # Unseen rows read as new without writing — state polls must not mutate.
        return "new"

    def _codex_card(self, ent: Entity, *, section: str, local_id: str,
                    title: str, text: str, kind: str = "",
                    links: list | None = None, expansions: list | None = None,
                    page: str = "", page_name: str = "") -> dict:
        eid = f"{section}:{local_id}"
        card = {
            "id": eid,
            "section": section,
            "title": title or local_id,
            "text": text or "",
            "status": self._codex_status_for(ent, eid),
            "links": list(links or []),
        }
        if kind:
            card["kind"] = kind
        if expansions is not None:
            card["expansions"] = expansions
        if page:
            card["page"] = page
            card["page_name"] = page_name or title or local_id
        return card

    def _enemy_codex_source(self, key: str):
        """Resolve an encounter id or enemy template/entity for codex copy."""
        key = str(key or "").strip()
        if not key:
            return None
        direct = self.campaign.entities.get(key)
        if direct is not None and direct.kind == "enemy":
            return direct
        for e in self.campaign.entities.values():
            if e.kind != "enemy":
                continue
            if str(e.data.get("encounter") or "") == key:
                return e
            if str(e.data.get("template") or "") == key:
                return e
        return None

    def _enemy_card_fields(self, src, key: str, intel: dict) -> dict:
        """Kit-card binds for an Enemies row — only what the player has learned."""
        out: dict = {"template": key}
        if src is None:
            return out
        data = src.data or {}
        out["name"] = src.name or key
        for field in ("tier", "art"):
            value = str(data.get(field) or "").strip()
            if value:
                out[field] = value
        attacks = [str(a) for a in (intel.get("attacks") or []) if str(a).strip()]
        if attacks:
            out["damage"] = attacks[0]
        max_hp = int(intel.get("max_hp") or 0)
        if max_hp > 0:
            out["hp"] = max_hp
        known = {}
        for ent in self.campaign.entities.values():
            if ent.kind == "pc":
                raw = ent.data.get("known_weak_points")
                if isinstance(raw, dict):
                    known.update({str(k): v for k, v in raw.items()})
        found = {str(x) for x in (known.get(src.id) or [])}
        marks = [
            {"id": p.get("id"), "name": p.get("name"), "hint": p.get("hint")}
            for p in (data.get("weak_points") or [])
            if isinstance(p, dict) and str(p.get("id") or p.get("name") or "") in found
        ]
        if marks:
            out["weak_points"] = marks
        return out

    def journal_codex(self, actor: str = "pc") -> dict:
        """Full Journal codex payload for the phone UI.

        Read-only with respect to campaign mutation: discovery and badge writes
        happen on play (take / unlock / review), not on a state poll.
        """
        ent = self._resolve(actor)

        scenario = []
        for row in self.journal_for(actor):
            local = str(row.get("id") or "")
            scenario.append(self._codex_card(
                ent, section="scenario", local_id=local,
                title=str(row.get("title") or local),
                text=str(row.get("text") or ""),
                expansions=list(row.get("expansions") or []),
                page=str(row.get("page") or ""),
                page_name=str(row.get("page_name") or ""),
            ))

        locations = []
        for pid in (ent.data.get("known_places") or []):
            place = self.campaign.entities.get(str(pid))
            if place is None:
                continue
            data = place.data or {}
            text = (str(data.get("journal") or "").strip()
                    or str(data.get("description") or "").strip())
            locations.append(self._codex_card(
                ent, section="location", local_id=place.id,
                title=place.name or place.id, text=text, kind="location",
            ))

        evidence = []
        for fact in self.campaign.facts:
            fid = str(fact.id or "")
            if not fid.startswith("clue-") or ent.id not in (fact.known_by or []):
                continue
            item_id = fid[len("clue-"):]
            world = self._world_item(item_id)
            title = (world.name if world is not None else "") or item_id
            # Prefer the imparted page body; fall back to the short journal aside.
            text = str(fact.text or "").strip()
            if not text and world is not None:
                text = str(world.data.get("journal") or "").strip()
            links = []
            at = str((world.data.get("at") if world is not None else "") or "")
            if not at and world is not None:
                # Prefer a place the page discovers once known.
                for dest in (world.data.get("discovers") or []):
                    if str(dest) in set(ent.data.get("known_places") or []):
                        links.append({"section": "location", "id": f"location:{dest}"})
                        break
            evidence.append(self._codex_card(
                ent, section="evidence", local_id=item_id,
                title=title, text=text,
                kind=str((world.data.get("kind") if world is not None else "") or "clue"),
                links=links,
            ))

        enemies = []
        seen = [str(i) for i in (ent.data.get("seen_enemies") or [])]
        if self._scene(ent).get("threat"):
            here = self.campaign.current_location
            for foe in self.campaign.entities.values():
                if foe.kind == "enemy" and foe.alive() and foe.data.get("location") == here:
                    key = self._enemy_codex_key(foe)
                    if key and key not in seen:
                        seen.append(key)
        intel_map = self._enemy_intel_map(ent)
        for key in seen:
            src = self._enemy_codex_source(key)
            title = (src.name if src is not None else "") or key
            text = ""
            if src is not None:
                text = (str(src.data.get("journal") or "").strip()
                        or str(src.data.get("description") or "").strip()
                        or f"Encountered in the fog: {title}.")
            else:
                text = f"Encountered in the fog: {title}."
            expansions = []
            intel = intel_map.get(key) or {}
            for atk in intel.get("attacks") or []:
                label = str(atk or "").strip()
                if label:
                    expansions.append({"text": f"Attack: {label}"})
            max_hp = int(intel.get("max_hp") or 0)
            if max_hp > 0:
                expansions.append({"text": f"Total health: {max_hp}"})
            card = self._codex_card(
                ent, section="enemy", local_id=key,
                title=title, text=text, kind="enemy",
                expansions=expansions or None,
            )
            card.update(self._enemy_card_fields(src, key, intel))
            enemies.append(card)

        gear = []
        discovered = [str(i) for i in (ent.data.get("discovered_items") or [])]
        for iid in discovered:
            world = self._world_item(iid)
            if world is None:
                continue
            kind = str(world.data.get("kind") or "")
            if kind in ("document", "clue"):
                continue
            text = (str(world.data.get("journal") or "").strip()
                    or str(world.data.get("found") or "").strip()
                    or world.name)
            card = self._codex_card(
                ent, section="gear", local_id=iid,
                title=world.name or iid, text=text, kind=kind or "item",
            )
            card["name"] = world.name or iid
            for field, source in (("art", "art"), ("template", "template_id"), ("notes", "notes")):
                value = str(world.data.get(source) or "").strip()
                if value:
                    card[field] = value
            abilities = world.data.get("abilities")
            if isinstance(abilities, list) and abilities:
                card["abilities"] = [dict(a) for a in abilities if isinstance(a, dict)]
            gear.append(card)

        return {
            "scenario": scenario,
            "locations": locations,
            "evidence": evidence,
            "enemies": enemies,
            "gear": gear,
        }

    def transfer_item(self, frm: str, to: str, item: str) -> bool:
        """Move an item between entities. **Checks possession first** — the
        'give the guard the ring' case. Fails (and changes nothing) if the source
        does not have the item.
        """
        src = self._resolve(frm)
        dst = self._resolve(to)
        found = self._find_item(src, item)
        if found is None:
            # Reject: state is left unchanged.
            self._results.append({"kind": "transfer", "from": frm, "to": to, "item": item,
                                  "rejected": True, "reason": "not in possession"})
            raise InsufficientPossessionError(frm, item)
        src.data["inventory"].remove(found)
        dst.data.setdefault("inventory", []).append(found)
        self.record_event("item_transfer", {"from": src.id, "to": dst.id, "item": item})
        self._results.append({"kind": "transfer", "from": frm, "to": to, "item": item, "rejected": False})
        self._save()
        return True

    def has_item(self, who: str, item: str) -> bool:
        return self._find_item(self._resolve(who), item) is not None

    # -- world / narrative --
    @staticmethod
    def _norm_place(s: str) -> str:
        """Normalize a place reference: case/punctuation/article-insensitive.

        ``town-square``, ``the-town-square``, and ``The Town Square`` all become
        ``town-square``. Lets a model (or a player) name a place loosely without
        the move being refused on formatting alone.
        """
        words = re.split(r"[^a-z0-9]+", str(s or "").lower())
        words = [w for w in words if w and w not in ("the", "a", "an")]
        return "-".join(words)

    def _location_entity(self, key: str) -> "Entity | None":
        key = str(key or "").strip()
        if not key:
            return None
        ent = self.campaign.entities.get(key)
        if ent is not None and ent.kind == "location":
            return ent
        low = key.lower()
        locations = [e for e in self.campaign.entities.values() if e.kind == "location"]
        for e in locations:
            if e.id.lower() == low or e.name.lower() == low:
                return e
        # Loose reference: normalize case / punctuation / leading article.
        nk = self._norm_place(key)
        if nk:
            for e in locations:
                if nk in (self._norm_place(e.id), self._norm_place(e.name)):
                    return e
        # Word subset: every significant word of the reference sits inside one
        # place (or the place's words sit inside the reference). Only accept it
        # when exactly one place qualifies, so an ambiguous "hall" never guesses.
        kw = [w for w in re.split(r"[^a-z0-9]+", key.lower())
              if w and w not in ("the", "a", "an")]
        if kw:
            kset = set(kw)
            cands = []
            for e in locations:
                hay = {w for w in re.split(r"[^a-z0-9]+", (e.id + " " + e.name).lower())
                       if w and w not in ("the", "a", "an")}
                if hay and (kset <= hay or hay <= kset):
                    cands.append(e)
            if len(cands) == 1:
                return cands[0]
        return None

    def set_location(self, location: str) -> str:
        """Move the party, but only through a door the graph actually has.

        Returns the canonical location id. A rejected move leaves the world
        unchanged — the engine is the source of truth for movement, not the model.

        Dicebound: walking is one move per round. A successful step advances the
        round (environment toll, ready timers) at the place you arrive in. Place
        linger clocks still count only while you stay and roll — leaving pauses
        them. A second door the same round is refused until ``roll_round`` (or
        another round-advancing action) opens the next round.
        """
        dest = self._location_entity(location)
        if dest is None:
            raise EngineError(f"there is no place called {location!r}")
        current = self.campaign.current_location
        if dest.id == current:
            return dest.id
        pc = next((e for e in self.campaign.entities.values() if e.kind == "pc"), None)
        if pc is not None and pc.data.get("pending_attack"):
            raise EngineError("a blow is still coming; resolve it before you move")
        if pc is not None and self._foes_block_exit(pc):
            reason = "a foe has seen you; you cannot leave while they still stand here"
            self.record_event("blocked", {
                "kind": "foes_block_exit",
                "place": current,
                "dest": dest.id,
                "reason": reason,
                "actor": pc.id if pc is not None else "pc",
            })
            raise EngineError(reason)
        if (pc is not None and self.campaign.ruleset == "dicebound"
                and pc.data.get("moved_round") == int(pc.data.get("round_token", 0) or 0)):
            raise EngineError("you already moved this round")
        if current:
            here = self.campaign.entities.get(current)
            exits = list((here.data.get("exits") if here is not None else None) or [])
            if dest.id not in exits:
                if not exits:
                    raise EngineError("there is no way out of here")
                names = ", ".join(
                    self.campaign.entities[e].name for e in exits
                    if e in self.campaign.entities
                )
                raise EngineError(
                    f"you cannot reach {dest.name} from here; the ways out are {names}"
                )
            blocked = self._exit_lock_blocks(here, dest.id, pc)
            if blocked:
                self.record_event("blocked", {
                    "kind": "locked_exit",
                    "place": current,
                    "dest": dest.id,
                    "reason": blocked,
                    "actor": pc.id if pc is not None else "pc",
                })
                raise EngineError(blocked)
        self.campaign.current_location = dest.id
        self.record_event("move", {"from": current, "to": dest.id})
        if pc is not None:
            self.emit_clock_event(
                "move", actor=pc, **{"from": current, "to": dest.id},
            )
        # Walking there is how you learn the name. An unknown way stays unknown
        # on the way out; the place you arrive in is no longer unknown.
        if pc is not None:
            self.learn_places(pc.id, [dest.id])
        # Standing in a place reveals what is openly beside you — free, no dice
        # (D-018). A lit room also heals its flat Sanity on entry, once per entry.
        if pc is not None:
            seen = self._reveal_adjacent(pc, dest.id)
            healed = self._lit_entry_heal(pc, dest.id)
            if healed:
                self.record_event("lit_heal", {"actor": pc.id, "location": dest.id,
                                               "amount": healed})
            self.record_event("arrive", {"actor": pc.id, "location": dest.id, **seen})
            if dest.id == "the-old-ones-chamber":
                if self._impart_fact_id(pc, "summoning-begun"):
                    self._on_facts_learned(pc, ["summoning-begun"])
                    self.learn_places(pc.id, ["the-town-square"])
                    for foe in self.campaign.entities.values():
                        if (foe.kind == "enemy"
                                and foe.data.get("encounter") == "bell-horror"):
                            foe.data["location"] = "the-town-square"
                    line = ("The rite finishes under the stone. Above, the square will "
                            "wake the thing that hung in the bell.")
                    self.record_fact("character", line, [pc.id])
                    self._results.append({"kind": "summoning", "actor": pc.id, "line": line})
            self._unlock_journal(pc, on="enter", location=dest.id)
            self._journal_see_enemies_here(pc)
            if dest.id == "the-forest" and self._escape_phase(pc):
                self._finish_escape(pc, "forest")
            if self.campaign.ruleset == "dicebound":
                # Time passes on the walk: fog/darkness toll and ready clocks tick.
                # Linger beats stay paused until a counted roll while standing here.
                self._advance_round(pc, tick_clock=False)
                pc.data["moved_round"] = int(pc.data.get("round_token", 0) or 0)
                self._save()
        return dest.id

    def wake_encounter_here(self, actor: str = "pc") -> str:
        """A living encounter already standing here becomes the fight.

        The dock's clock can still pull that encounter onto the slipway if you
        linger. Arriving where it was staged starts it there instead.
        """
        ent = self.campaign.entity(actor)
        if ent is None:
            return ""
        here = self.campaign.current_location
        waiting = [
            e for e in self.campaign.entities.values()
            if e.kind == "enemy" and e.alive()
            and e.data.get("location") == here and e.data.get("encounter")
        ]
        if not waiting:
            return ""
        scene = self._scene(ent, create=True)
        if scene.get("threat"):
            return ""
        self._raise_threat(scene)
        if ent.kind == "pc":
            self._journal_see_enemies_here(ent)
        self._save()
        return self._appearance_line() or (
            f"{waiting[0].name} is here, in the fog." if len(waiting) == 1
            else f"{', '.join(e.name for e in waiting)} are here, in the fog."
        )

    def _appearance_line(self) -> str:
        """Authored intro for the living encounter standing here. No swing."""
        here = self.campaign.current_location
        waiting = [
            e for e in self.campaign.entities.values()
            if e.kind == "enemy" and e.alive()
            and e.data.get("location") == here and e.data.get("encounter")
        ]
        if not waiting:
            return ""
        bits = []
        seen_triggers = set()
        for foe in waiting:
            trigger = str(foe.data.get("trigger") or "").strip().rstrip(".")
            key = trigger.lower()
            if trigger and key not in seen_triggers:
                seen_triggers.add(key)
                bits.append(trigger[:1].upper() + trigger[1:] + ".")
            bits.append(f"{foe.name} is here, in the fog.")
            note = str(foe.data.get("journal") or "").strip()
            if note:
                bits.append(note if note.endswith((".", "!", "?")) else note + ".")
        return " ".join(bits)

    def _settle_threat(self) -> None:
        """When nothing living is left in the fight, the pack is in reach again."""
        pc = next((e for e in self.campaign.entities.values() if e.kind == "pc"), None)
        if pc is None:
            return
        scene = self._scene(pc)
        if not scene.get("threat"):
            return
        here = self.campaign.current_location
        living = [
            e for e in self.campaign.entities.values()
            if e.kind == "enemy" and e.alive()
            and e.data.get("location") == here
        ]
        if not living:
            scene["threat"] = False
            scene.pop("combat_round", None)
            self._reset_reactions(pc)
            if self.campaign.ruleset == "dicebound":
                award = self._combat_clear_award(here)
                self._award_face_points(pc, award, reason="combat")
                self._maybe_finish_case(pc, here)

    def _objective_status(self, name: str) -> str:
        meta = self.campaign.objectives.get(name) or {}
        return str(meta.get("status") or "open")

    def _complete_objective(self, name: str) -> bool:
        """Mark an aim complete once. Returns True when the status changed."""
        if name not in self.campaign.objectives:
            return False
        if self._objective_status(name) == "complete":
            return False
        self.set_objective(name, "complete")
        return True

    def _reword_objectives(self, fact_ids: list) -> list:
        """Reword open aims whose authored ``updates`` wait on a fact just learned (D-036).

        An aim reads its first wording until the fact is known, then the update's
        text. A finished aim keeps what it said. The new wording lives in the
        campaign's objectives, so it saves, loads and replays with the rest.
        """
        learned = {str(f) for f in fact_ids or []}
        changed = []
        for name, meta in list(self.campaign.objectives.items()):
            if not isinstance(meta, dict) or self._objective_status(name) == "complete":
                continue
            for step in meta.get("updates") or []:
                text = str((step or {}).get("description") or "").strip()
                if str((step or {}).get("requires_fact") or "") not in learned or not text:
                    continue
                if meta.get("description") != text:
                    previous = str(meta.get("description") or "")
                    meta["description"] = text
                    payload = {"name": name, "description": text, "previous": previous}
                    self.record_event("objective_update", payload)
                    self._results.append({"kind": "objective_update", **payload})
                    changed.append(name)
        return changed

    def _on_facts_learned(self, ent: Entity, fact_ids: list) -> None:
        """Flip aims that are gated on newly learned scenario facts."""
        self._reword_objectives(fact_ids)
        mapping = {
            "lodging-found": "Find Jamerson's Lodgings",
            "notes-deciphered": "Decipher Jamerson's Messages",
            "sigil-true": "Read the sigil",
            "abomata-fallen": "Silence the Bell",
        }
        for fid in fact_ids or []:
            aim = mapping.get(str(fid))
            if aim:
                self._complete_objective(aim)
            if fid == "jamerson-found":
                for name in ("Find Jamerson's Fate", "Find Jamerson's Body", "Find Jamerson"):
                    self._complete_objective(name)
            if fid in ("evidence-chapel", "evidence-warehouse", "evidence-crypt"):
                if all(self._knows_fact(ent, x) for x in (
                        "evidence-chapel", "evidence-warehouse", "evidence-crypt")):
                    self._complete_objective("Uncover Evidence")
            self._unlock_journal(ent, on="learn", fact=str(fid))

    def _exit_lock(self, here: Entity | None, dest_id: str) -> dict:
        """Authored lock dict for ``here → dest_id``, or ``{}``."""
        if here is None or not isinstance(here.data, dict):
            return {}
        locks = here.data.get("exit_locks")
        if not isinstance(locks, dict):
            return {}
        lock = locks.get(dest_id)
        return dict(lock) if isinstance(lock, dict) and lock else {}

    def _forced_exits(self, pc: Entity | None) -> set[str]:
        if pc is None:
            return set()
        scene = self._scene(pc)
        return {str(i) for i in (scene.get("forced_exits") or [])}

    def _mark_exit_forced(self, pc: Entity, dest_id: str) -> None:
        scene = self._scene(pc, create=True)
        forced = [str(i) for i in (scene.get("forced_exits") or [])]
        if dest_id not in forced:
            forced.append(dest_id)
        scene["forced_exits"] = forced

    def _exit_branch_ok(self, branch: dict, *, dest_id: str,
                        pc: Entity | None) -> bool:
        """True when one unlock branch is already satisfied (no new attempt)."""
        if not isinstance(branch, dict) or not branch:
            return True
        need_item = str(branch.get("requires_item") or "").strip()
        if need_item and (pc is None or not self.has_item(pc.id, need_item)):
            return False
        need_fact = str(branch.get("requires_fact") or "").strip()
        if need_fact and (pc is None or not self._knows_fact(pc, need_fact)):
            return False
        need_open = str(branch.get("requires_feature_open") or "").strip()
        if need_open:
            scene = self._scene(pc) if pc is not None else {}
            examined = {str(i) for i in (scene.get("examined") or [])}
            if need_open not in examined:
                return False
        if branch.get("requires_forced"):
            if dest_id not in self._forced_exits(pc):
                return False
        return True

    def _exit_lock_branches(self, lock: dict) -> list[dict]:
        """OR unlock paths. Legacy AND fields become a single branch."""
        if not lock:
            return []
        any_of = lock.get("any")
        if isinstance(any_of, list) and any_of:
            return [dict(b) for b in any_of if isinstance(b, dict)]
        branch = {}
        for key in ("requires_item", "requires_fact", "requires_feature_open"):
            val = str(lock.get(key) or "").strip()
            if val:
                branch[key] = val
        if lock.get("requires_forced"):
            branch["requires_forced"] = True
        return [branch] if branch else []

    def _exit_lock_open(self, lock: dict, *, dest_id: str,
                        pc: Entity | None) -> bool:
        """True when the lock is cleared (any OR branch, or no requirements)."""
        branches = self._exit_lock_branches(lock)
        if not branches:
            return True
        return any(self._exit_branch_ok(b, dest_id=dest_id, pc=pc) for b in branches)

    def _exit_lock_blocks(self, here: Entity | None, dest_id: str,
                          pc: Entity | None) -> str:
        """Return a refusal line when an authored exit lock bars this door.

        Locks may require an item, a known fact, an opened feature (puzzle), or a
        prior forced breach. With ``any:``, one satisfied branch is enough; without
        it, top-level ``requires_*`` fields still AND together (legacy).
        """
        lock = self._exit_lock(here, dest_id)
        if not lock:
            return ""
        if self._exit_lock_open(lock, dest_id=dest_id, pc=pc):
            return ""
        return str(lock.get("hint") or "that way is barred").strip()

    def exit_lock_info(self, dest_id: str, pc: Entity | None = None) -> dict:
        """UI/API summary for the lock on the current place → ``dest_id``."""
        here = self.campaign.entities.get(self.campaign.current_location or "")
        lock = self._exit_lock(here, dest_id)
        if not lock:
            return {}
        who = pc or next(
            (e for e in self.campaign.entities.values() if e.kind == "pc"), None)
        open_ = self._exit_lock_open(lock, dest_id=dest_id, pc=who)
        force = lock.get("force") if isinstance(lock.get("force"), dict) else None
        info = {
            "locked": not open_,
            "hint": str(lock.get("hint") or "").strip(),
            "open": open_,
        }
        if force:
            cost = {str(k): int(v) for k, v in (force.get("cost") or {}).items()}
            check = force.get("check") if isinstance(force.get("check"), dict) else {}
            ability = str(check.get("ability") or next(iter(cost), "") or "").strip()
            info["force"] = {
                "cost": cost,
                "ability": ability,
                "label": str(force.get("label") or "").strip()
                or (f"Force ({ability} {cost.get(ability, '')})".strip()
                    if ability else "Force the door"),
            }
            if who is not None and cost:
                pool = dict(who.data.get("pool") or {})
                info["force"]["affordable"] = not affordability_gaps(pool, cost)
            elif cost:
                info["force"]["affordable"] = False
            else:
                info["force"]["affordable"] = True
        return info

    def force_exit(self, actor: str, location: str,
                   spend: dict | None = None) -> dict:
        """Spend pool dice to force a locked door (smash / pry / etc.).

        Authored on the lock as ``force: { cost, check, prose, partial_effect,
        fail_effect, effect }``. Success or partial marks the exit forced and
        walks through; failure keeps the lock and still applies ``fail_effect``
        (typically self-damage). An item/fact/puzzle branch that already opens
        the door does not need this call — ``set_location`` just works.
        """
        ent = self._resolve(actor)
        self._require_alive(ent)
        if ent.data.get("pending_attack"):
            raise PendingAttackError(actor)
        if self._foes_block_exit(ent):
            raise EngineError(
                "a foe has seen you; you cannot force a way out while they still stand here"
            )
        dest = self._location_entity(location)
        if dest is None:
            raise EngineError(f"there is no place called {location!r}")
        current = self.campaign.current_location
        here = self.campaign.entities.get(current) if current else None
        if here is None:
            raise EngineError("there is nowhere to force a door from")
        exits = list(here.data.get("exits") or [])
        if dest.id not in exits:
            raise EngineError(f"there is no door from here to {dest.name}")
        lock = self._exit_lock(here, dest.id)
        force = lock.get("force") if isinstance(lock.get("force"), dict) else None
        if not force:
            raise EngineError("that door cannot be forced")
        if self._exit_lock_open(lock, dest_id=dest.id, pc=ent):
            # Already clear — just walk through so the caller is not stuck.
            self.set_location(dest.id)
            out = {"kind": "force_exit", "actor": ent.id, "location": dest.id,
                   "name": dest.name, "result": "open", "already_open": True}
            self._results.append(out)
            self._save()
            return out
        cost = {str(k): int(v) for k, v in (force.get("cost") or {}).items()}
        commit = dict(cost)
        if spend:
            declared = {str(k): int(v) for k, v in spend.items()}
            short = [k for k, need in cost.items()
                     if int(declared.get(k, need)) < int(need)]
            extra = [k for k in declared if k not in cost]
            if short or extra:
                raise UnaffordableError(actor, dest.id, "force", short or extra)
            commit = {k: int(declared.get(k, need)) for k, need in cost.items()}
        pool = dict(ent.data.get("pool") or {})
        missing = affordability_gaps(pool, commit)
        if missing:
            raise UnaffordableError(actor, dest.id, "force", missing)
        for attr, n in commit.items():
            pool[attr] = pool.get(attr, 0) - n
            if pool[attr] <= 0:
                del pool[attr]
        ent.data["pool"] = pool
        check = force.get("check") if isinstance(force.get("check"), dict) else {}
        prose = force.get("prose") if isinstance(force.get("prose"), dict) else {}
        result = "done"
        breakdown = None
        if check:
            check_attr = str(check.get("ability") or "")
            force_pts = int(commit.get(check_attr, 0)) if check_attr else 0
            excess_pts = max(0, force_pts - int(cost.get(check_attr, 0)))
            bonus = min(EXCESS_CAP, excess_pts)
            gate = self._build_gate(ent, None, check, cost, excess=bonus)
            natural, gate, res, rec = self._resolve_gate(
                ent, gate, purpose=f"force {dest.name}")
            result = res.outcome
            rec.outcome = result
            breakdown = gate.breakdown(natural)
            breakdown["force"] = force_pts
            word = dest.name
            open_line = str(prose.get("success") or prose.get("open")
                            or f"You force the way into {word}.").strip()
            partial_line = str(prose.get("partial")
                               or f"You crash through into {word} — it costs you.").strip()
            fail_line = str(prose.get("fail")
                            or f"You bounce off the way into {word}.").strip()
            breakdown = self._decorate_gate(
                breakdown,
                action=f"Forcing the way to {word}",
                success=open_line,
                partial=partial_line,
                fail=fail_line,
            )
        effect = self._effect_for(force, result) if check else dict(force.get("effect") or {})
        applied = self._apply_effect(ent, ent.id, effect) if effect else {}
        opened = result in ("success", "crit", "partial", "done")
        note = ""
        if check and breakdown:
            if result in ("success", "crit"):
                note = str(prose.get("success") or prose.get("open") or "").strip()
            elif result == "partial":
                note = str(prose.get("partial") or "").strip()
            else:
                note = str(prose.get("fail") or "").strip()
        if opened:
            self._mark_exit_forced(ent, dest.id)
            # Partial still gets you through — you crash into the frame.
            before = self.campaign.current_location
            dest_id = self.set_location(dest.id)
            place = self.campaign.entities.get(dest_id)
            desc = str((place.data.get("description") if place else "") or "").strip()
            woke = self.wake_encounter_here(actor)
            out = {
                "kind": "force_exit", "actor": ent.id, "location": dest_id,
                "name": place.name if place is not None else dest_id,
                "description": "" if dest_id == before else desc,
                "woke": "" if dest_id == before else woke,
                "result": result, "cost": commit, "opened": True,
                "effect": effect, **applied,
            }
            if note:
                out["note"] = note
                self.record_fact("character", note, [ent.id])
            if breakdown is not None:
                out["gate"] = breakdown
            self.record_event("force_exit", out)
            self._results.append(out)
            self._save()
            return out
        out = {
            "kind": "force_exit", "actor": ent.id, "location": dest.id,
            "name": dest.name, "result": result, "cost": commit, "opened": False,
            "effect": effect, **applied,
        }
        if note:
            out["note"] = note
            self.record_fact("character", note, [ent.id])
        if breakdown is not None:
            out["gate"] = breakdown
        self.record_event("force_exit", out)
        self._results.append(out)
        self._save()
        return out

    def _escape_phase(self, ent: Entity | None = None) -> bool:
        """True once the Abomata is down and the town must be fled."""
        who = ent or next((e for e in self.campaign.entities.values() if e.kind == "pc"), None)
        if who is None:
            return False
        return self._knows_fact(who, "abomata-fallen")

    def _maybe_finish_case(self, pc: Entity, here: str | None) -> None:
        """Slaying the square Abomata after finding Jamerson starts the escape."""
        if self.campaign.status != "active":
            return
        if not self._knows_fact(pc, "jamerson-found") and not any(
            self._objective_status(name) == "complete"
            for name in ("Find Jamerson's Fate", "Find Jamerson's Body", "Find Jamerson")
        ):
            return
        if self._escape_phase(pc):
            return
        fallen = [
            e for e in self.campaign.entities.values()
            if e.kind == "enemy" and not e.alive()
            and e.data.get("encounter") == "bell-horror"
        ]
        if not fallen:
            return
        for reward_id in ("escape-key", "mayors-letter"):
            if not self.has_item(pc.id, reward_id):
                self.add_item(pc.id, reward_id)
                world = self._world_item(reward_id)
                if world is not None:
                    world.data["held_by"] = pc.id
                    world.data["at"] = None
        self._complete_objective("Silence the Bell")
        if self._impart_fact_id(pc, "abomata-fallen"):
            self._on_facts_learned(pc, ["abomata-fallen"])
        self.learn_places(pc.id, ["the-garden", "the-forest", "the-dock", "the-causeway",
                                  "the-town-square", "the-side-street", "the-fish-market",
                                  "the-back-alley"])
        line = ("The Sealed Abomata falls in the square. An escape key and the mayor's "
                "letter drop from the ruin. Hell breaks loose — take the forest door, or "
                "the abandoned skiff if you put the skiffman overboard.")
        payload = {"kind": "rout", "actor": pc.id, "line": line,
                   "encounter": "bell-horror",
                   "granted": ["escape-key", "mayors-letter"]}
        self.record_event("rout", payload)
        self._results.append(payload)
        # Hell breaks loose: the square fight ends and lesser foes scatter so the
        # escape roads open. A fresh scrap later can raise threat again.
        scene = self._scene(pc, create=True)
        scene["threat"] = False
        scene.pop("combat_round", None)
        pc.data.pop("pending_attack", None)
        self._reset_reactions(pc)
        square = here or self.campaign.current_location
        for foe in self.campaign.entities.values():
            if (foe.kind == "enemy" and foe.alive()
                    and foe.data.get("location") == square
                    and foe.data.get("encounter") != "bell-horror"):
                foe.data["location"] = None

    def _left_with_the_skiff(self, pc: Entity, line: str) -> None:
        """He takes you off the slipway. The case ends; you do not walk back."""
        if self.campaign.status != "active":
            return
        self.campaign.status = "won"
        payload = {
            "kind": "victory",
            "actor": pc.id,
            "line": line,
            "route": "plea",
        }
        self.record_event("victory", payload)
        self._results.append(payload)

    def _finish_escape(self, pc: Entity, route: str) -> None:
        """Leaving town after the Abomata falls closes the case."""
        if self.campaign.status != "active":
            return
        if not self._escape_phase(pc):
            return
        self._complete_objective("Escape Minster")
        self.campaign.status = "won"
        if route == "boat":
            line = ("You take the empty skiff — the one he left when the red water "
                    "took him — and pull clear of the slipway. Behind you Minster-on-Sea "
                    "burns its own name. Jamerson's case is closed — you got out.")
        else:
            line = ("You force the forest door and the trees take you. Behind the wall "
                    "the town howls. Jamerson's case is closed — you got out.")
        payload = {"kind": "victory", "actor": pc.id, "line": line, "route": route}
        self.record_event("victory", payload)
        self._results.append(payload)

    # -- Quorum (protocol Frame / Ledger / Seals) --------------------------------
    def _quorum_meta(self):
        return self.campaign.entities.get("__quorum__")

    def _quorum_state(self) -> dict:
        meta = self._quorum_meta()
        if meta is None or meta.kind != "meta":
            raise EngineError("Quorum state is missing — start a Quorum scenario")
        data = meta.data
        if self.runtime_host == kernels.PROTOCOL_HOST:
            data["max_drift"] = self._quorum_protocol.drift_gte
        if not isinstance(data.get("frame"), list):
            data["frame"] = []
        if not isinstance(data.get("ledger"), list):
            data["ledger"] = []
        if not isinstance(data.get("cache"), list):
            data["cache"] = []
        if not isinstance(data.get("seals"), dict):
            data["seals"] = {}
        if not isinstance(data.get("challenges"), list):
            data["challenges"] = []
        if not isinstance(data.get("acted_this_pulse"), list):
            data["acted_this_pulse"] = []
        return data

    def _quorum_party_ids(self) -> list[str]:
        return sorted(
            e.id for e in self.campaign.entities.values() if e.kind == "pc"
        )

    def order_quorum_actions(self, actions: list[dict]) -> list[dict]:
        """Sort authored protocol moves within a batch, preserving other action slots."""
        if self._frame_pinned:
            from .frame_play import project

            order = project(type="order", program=self._frame_program,
                            moves=[spec.get("type") for spec in actions])["order"]
            return [actions[i] for i in order]
        if self.runtime_host != kernels.PROTOCOL_HOST:
            return actions
        from .engines import quorum
        is_move = [spec.get("type") in quorum.MOVES for spec in actions]
        ordered = iter(quorum.sort_moves([spec for spec, move in zip(actions, is_move) if move],
                                         protocol=self._quorum_protocol))
        return [next(ordered) if move else spec for spec, move in zip(actions, is_move)]

    def quorum_snapshot(self, actor: str | None = None) -> dict:
        """Public Quorum block for serve / desk."""
        from . import engines as _eng
        if not self.supports_quorum or self._quorum_meta() is None:
            return {}
        if self._frame_pinned:
            from .frame_play import project, snapshot

            view = project(type="inspect", actor=actor, **snapshot(self))
            view["desk"] = _eng.quorum.desk_find_cues(view["frame"], view["ledger"])
            return view
        state = self._quorum_state()
        frame = list(state.get("frame") or [])
        ledger = list(state.get("ledger") or [])
        digest = _eng.quorum.frame_digest(frame)
        return {
            "ticks": int(state.get("ticks") or 0),
            "max_drift": int(state.get("max_drift") or _eng.quorum.DEFAULT_MAX_DRIFT),
            "drift": int(state.get("drift") or 0),
            "opacity": int(state.get("opacity") or _eng.quorum.DEFAULT_OPACITY),
            "ticks_lte": self._quorum_protocol.ticks_lte,
            "min_seals": self._quorum_protocol.min_seals,
            "max_open_challenges": self._quorum_protocol.max_open_challenges,
            "pulse": int(state.get("pulse") or 1),
            "frame": frame,
            "ledger": ledger,
            "cache_remaining": len(state.get("cache") or []),
            "seals": dict(state.get("seals") or {}),
            "challenges": list(state.get("challenges") or []),
            "acted_this_pulse": list(state.get("acted_this_pulse") or []),
            "digest": digest,
            "locked": bool(state.get("locked")),
            "failed": bool(state.get("failed")),
            "fail_reason": str(state.get("fail_reason") or ""),
            # U3: seated desks find Frame / Ledger mid-pulse without a coach.
            "desk": _eng.quorum.desk_find_cues(frame, ledger),
        }

    def quorum_move(self, actor: str, move: str, **kwargs) -> dict:
        """Apply one Quorum protocol move for ``actor``.

        Moves: propose, challenge, cite, revise, retrieve, seal, pass.
        Advances the Pulse when every PC has acted this Pulse.
        """
        if not getattr(self, "_in_seated_command", False):
            command_id = kwargs.pop("command_id", None)
            spec = {"type": str(move or kwargs.get("type") or "").strip().lower(),
                    "actor": actor, **kwargs}
            if self.supports_quorum and spec["type"] not in self.quorum_move_ids():
                raise EngineError(f"unknown Quorum move {spec['type']!r}")
            if command_id:
                spec["command_id"] = command_id
            return self._direct_seated(spec, lambda result: {
                key: value for key, value in result.items() if key != "ok"
            })
        from . import core_bridge, engines as _eng

        if self._frame_pinned:
            from . import frame_play

            try:
                return frame_play.move(self, self._resolve(actor),
                                       str(move or kwargs.get("type") or "").strip().lower(), kwargs)
            except core_bridge.ProcedureError as exc:
                raise EngineError(str(exc)) from exc

        try:
            core_bridge.require_python_gameplay("legacy Frame move")
        except core_bridge.ProcedureError as exc:
            raise EngineError(str(exc)) from exc
        protocol = self._quorum_protocol
        if protocol is None:
            raise EngineError("Quorum moves require the Quorum ruleset")
        ent = self._resolve(actor)
        if ent.kind != "pc":
            raise EngineError("only party seats make Quorum moves")
        state = self._quorum_state()
        if state.get("locked"):
            raise EngineError("the Frame is already locked")
        if state.get("failed"):
            raise EngineError(state.get("fail_reason") or "the cell has failed")
        move = str(move or kwargs.get("type") or "").strip().lower()
        if move not in _eng.quorum.MOVES:
            raise EngineError(f"unknown Quorum move {move!r}")
        acted = [str(a) for a in (state.get("acted_this_pulse") or [])]
        if ent.id in acted:
            raise EngineError(f"{ent.name} already acted this Pulse")

        role = _eng.quorum.normalize_role(ent.data.get("role"))
        free_chal = bool(ent.data.get("quorum_free_challenge"))
        free_prop = bool(ent.data.get("quorum_free_propose_used"))
        cost = _eng.quorum.attention_cost(
            role, move,
            used_free_challenge=free_chal,
            used_free_propose=free_prop,
            protocol=protocol,
        )
        attention = int(ent.data.get("attention") or 0)
        if cost > attention:
            raise EngineError(f"{ent.name} needs {cost} Attention (has {attention})")

        act_pulse = int(state.get("pulse") or 1)
        from .creation.quorum import role_label
        payload: dict = {
            "kind": "quorum_move", "move": move, "actor": ent.id, "actor_name": ent.name,
            "role": role, "role_label": role_label(role), "op": {
                "cite": "add_cites", "challenge": "open_challenge", "revise": "amend_warrant",
                "propose": "insert_warrant", "retrieve": "reveal_fact", "seal": "seal_frame",
                "pass": "wait",
            }.get(move),
            # Act-time pulse for graph projection (``pulse`` may advance on close).
            "pulse": act_pulse,
            "in_pulse": act_pulse,
        }

        if move == "pass":
            payload["note"] = "pass"
        elif move == "propose":
            payload.update(self._quorum_propose(ent, state, **kwargs))
            if _eng.quorum.attention_discount(role, move, protocol=protocol):
                ent.data["quorum_free_propose_used"] = True
        elif move == "challenge":
            payload.update(self._quorum_challenge(ent, state, **kwargs))
            if _eng.quorum.attention_discount(role, move, protocol=protocol):
                ent.data["quorum_free_challenge"] = True
        elif move == "cite":
            payload.update(self._quorum_cite(ent, state, **kwargs))
        elif move == "revise":
            payload.update(self._quorum_revise(ent, state, **kwargs))
        elif move == "retrieve":
            payload.update(self._quorum_retrieve(ent, state))
        elif move == "seal":
            payload.update(self._quorum_seal(ent, state))

        if cost:
            ent.data["attention"] = attention - cost
            payload["attention_spent"] = cost
            payload["attention"] = ent.data["attention"]

        acted.append(ent.id)
        state["acted_this_pulse"] = acted
        payload["digest"] = _eng.quorum.frame_digest(state.get("frame"))
        payload["drift"] = int(state.get("drift") or 0)
        payload["ticks"] = int(state.get("ticks") or 0)

        party = self._quorum_party_ids()
        pulse_closed = bool(party) and all(pid in acted for pid in party)
        if pulse_closed:
            payload["pulse_closed"] = True
            payload.update(self._quorum_close_pulse(state, party))

        self.record_event("quorum_move", payload)
        self._results.append(payload)
        self._save()
        return payload

    def _quorum_propose(self, ent, state: dict, **kwargs) -> dict:
        from . import engines as _eng
        text = str(kwargs.get("text") or kwargs.get("warrant") or "").strip()
        if not text:
            raise EngineError("the warrant needs text")
        cites = kwargs.get("cites") or []
        if isinstance(cites, str):
            cites = [c.strip() for c in cites.split(",") if c.strip()]
        cites = [str(c).strip() for c in cites if str(c).strip()]
        gap = bool(kwargs.get("gap"))
        if not cites and not gap:
            raise EngineError("the warrant needs a Ledger cite or an honest Gap")
        ledger_ids = {str(f.get("id")) for f in (state.get("ledger") or []) if isinstance(f, dict)}
        for cid in cites:
            if cid not in ledger_ids:
                raise EngineError(f"cite {cid!r} is not on the Ledger")
        wid = str(kwargs.get("id") or kwargs.get("warrant_id") or "").strip()
        replace = str(kwargs.get("replace") or "").strip()
        frame = list(state.get("frame") or [])
        if replace:
            frame = [w for w in frame if str(w.get("id")) != replace]
            wid = wid or replace
        if not wid:
            wid = new_id("w")
        warrant = {
            "id": wid, "text": text[:500], "cites": cites, "gap": gap,
            "author": ent.id,
        }
        frame = [w for w in frame if str(w.get("id")) != wid]
        frame.append(warrant)
        state["frame"] = frame
        # New propose clears seals (Frame digest changed).
        state["seals"] = {}
        state["drift"] = _eng.quorum.recount_drift(frame, peeked=bool(state.get("peeked")))
        return {"warrant": warrant, "frame_size": len(frame)}

    def _quorum_challenge(self, ent, state: dict, **kwargs) -> dict:
        wid = str(kwargs.get("warrant") or kwargs.get("warrant_id") or kwargs.get("id") or "").strip()
        if not wid:
            raise EngineError("challenge needs a warrant id")
        frame = state.get("frame") or []
        target = next((w for w in frame if str(w.get("id")) == wid), None)
        if target is None:
            raise EngineError(f"no warrant {wid!r} on the Frame")
        challenges = list(state.get("challenges") or [])
        if any(str(c.get("warrant")) == wid for c in challenges):
            raise EngineError(f"warrant {wid!r} is already challenged")
        entry = {
            "warrant": wid,
            "by": ent.id,
            "author": str(target.get("author") or ""),
            "due_pulse": int(state.get("pulse") or 1) + 1,
        }
        challenges.append(entry)
        state["challenges"] = challenges
        return {"challenge": entry}

    def _quorum_cite(self, ent, state: dict, **kwargs) -> dict:
        from . import engines as _eng
        wid = str(kwargs.get("warrant") or kwargs.get("warrant_id") or kwargs.get("id") or "").strip()
        cites = kwargs.get("cites") or []
        if isinstance(cites, str):
            cites = [c.strip() for c in cites.split(",") if c.strip()]
        cites = [str(c).strip() for c in cites if str(c).strip()]
        if not wid or not cites:
            raise EngineError("cite needs warrant id and ledger cite ids")
        ledger_ids = {str(f.get("id")) for f in (state.get("ledger") or []) if isinstance(f, dict)}
        for cid in cites:
            if cid not in ledger_ids:
                raise EngineError(f"cite {cid!r} is not on the Ledger")
        frame = list(state.get("frame") or [])
        found = False
        for w in frame:
            if str(w.get("id")) == wid:
                existing = [str(c) for c in (w.get("cites") or []) if str(c).strip()]
                for c in cites:
                    if c not in existing:
                        existing.append(c)
                w["cites"] = existing
                w["gap"] = False
                found = True
                break
        if not found:
            raise EngineError(f"no warrant {wid!r} on the Frame")
        state["frame"] = frame
        state["challenges"] = [
            c for c in (state.get("challenges") or []) if str(c.get("warrant")) != wid
        ]
        state["seals"] = {}
        state["drift"] = _eng.quorum.recount_drift(frame, peeked=bool(state.get("peeked")))
        return {"warrant_id": wid, "cites": cites}

    def _quorum_revise(self, ent, state: dict, **kwargs) -> dict:
        from . import engines as _eng
        wid = str(kwargs.get("warrant") or kwargs.get("warrant_id") or kwargs.get("id") or "").strip()
        if not wid:
            raise EngineError("revise needs a warrant id")
        strike = bool(kwargs.get("strike") or kwargs.get("drop"))
        frame = list(state.get("frame") or [])
        if strike:
            frame = [w for w in frame if str(w.get("id")) != wid]
            state["frame"] = frame
            state["challenges"] = [
                c for c in (state.get("challenges") or []) if str(c.get("warrant")) != wid
            ]
            state["seals"] = {}
            state["drift"] = _eng.quorum.recount_drift(frame, peeked=bool(state.get("peeked")))
            return {"warrant_id": wid, "struck": True}
        text = str(kwargs.get("text") or "").strip()
        cites = kwargs.get("cites")
        gap = kwargs.get("gap")
        found = False
        for i, original in enumerate(frame):
            w = dict(original)
            if str(w.get("id")) == wid:
                if text:
                    w["text"] = text[:500]
                if cites is not None:
                    if isinstance(cites, str):
                        cites = [c.strip() for c in cites.split(",") if c.strip()]
                    cites = [str(c).strip() for c in cites if str(c).strip()]
                    ledger_ids = {str(f.get("id")) for f in (state.get("ledger") or []) if isinstance(f, dict)}
                    for cid in cites:
                        if cid not in ledger_ids:
                            raise EngineError(f"cite {cid!r} is not on the Ledger")
                    w["cites"] = cites
                if gap is not None:
                    w["gap"] = bool(gap)
                if not _eng.quorum.warrant_grounded(w):
                    raise EngineError("revise must leave cites or an honest Gap")
                frame[i] = w
                found = True
                break
        if not found:
            raise EngineError(f"no warrant {wid!r} on the Frame")
        state["frame"] = frame
        state["challenges"] = [
            c for c in (state.get("challenges") or []) if str(c.get("warrant")) != wid
        ]
        state["seals"] = {}
        state["drift"] = _eng.quorum.recount_drift(frame, peeked=bool(state.get("peeked")))
        return {"warrant_id": wid, "revised": True}

    def _quorum_retrieve(self, ent, state: dict) -> dict:
        from . import engines as _eng
        cache = list(state.get("cache") or [])
        if not cache:
            raise EngineError("the retrieve cache is empty")
        if self._check_spec is not None:
            from . import core_bridge
            from .engines.common import Outcome
            try:
                inputs = {
                    "standalone": False, "opacity": state.get("opacity"), "dc": None, "spend": 0,
                }
                resume = self._resume_check if isinstance(self._resume_check, dict) else None
                if (
                    resume is not None
                    and resume.get("request") is not None
                    and not resume.get("action")
                ):
                    self._resume_check = None
                    report = core_bridge.resolve_check(
                        self._check_spec, ent, inputs, self.roller,
                        faces=list(resume.get("faces") or []),
                        request=resume.get("request"),
                    )
                else:
                    report = core_bridge.resolve_check(
                        self._check_spec, ent, inputs, self.roller,
                        hold=bool(self.hold_roll_pause),
                    )
            except ValueError as exc:
                raise EngineError(str(exc)) from exc
            if report.get("status") == "waiting_roll":
                self._park_roll({
                    "kind": "waiting_roll", "route": "quorum_retrieve", "actor": ent.id,
                    "name": "retrieve",
                    "session": {"pause": {"kind": "waiting_roll",
                                          "prompt": "Waiting for the roll",
                                          "participant": ent.id}},
                    "resume": {
                        "actor": ent.id, "inputs": inputs,
                        "request": report.get("request"),
                        "faces": list(report.get("faces") or []),
                    },
                })
                raise RollParked()
            report.pop("dice")
            outcome = Outcome(**report)
            opacity = outcome.difficulty
        else:
            opacity = int(state.get("opacity") or _eng.quorum.DEFAULT_OPACITY)
            face = int(self.roller.roll("1d6").dice[0])
            role = _eng.quorum.normalize_role(ent.data.get("role"))
            bonus = _eng.quorum.retrieve_bonus(role)
            outcome = _eng.quorum.retrieve(face, opacity, bonus=bonus)
        detail = {
            "check": outcome.to_dict(),
            "opacity": opacity,
        }
        if not outcome.success:
            detail["note"] = "retrieve failed — cache undisturbed"
            return detail
        fact = cache.pop(0)
        state["cache"] = cache
        ledger = list(state.get("ledger") or [])
        if not any(str(f.get("id")) == str(fact.get("id")) for f in ledger):
            fact = dict(fact)
            fact["source"] = fact.get("source") or "retrieve"
            ledger.append(fact)
        state["ledger"] = ledger
        detail["fact"] = fact
        detail["ledger_size"] = len(ledger)
        return detail

    def _quorum_seal(self, ent, state: dict) -> dict:
        from . import engines as _eng
        frame = state.get("frame") or []
        if not frame:
            raise EngineError("cannot Seal an empty Frame")
        if not _eng.quorum.frame_valid(frame):
            raise EngineError("cannot Seal — every warrant needs a cite or Gap")
        digest = _eng.quorum.frame_digest(frame)
        seals = dict(state.get("seals") or {})
        seals[ent.id] = digest
        state["seals"] = seals
        return {"digest": digest, "seals": dict(seals)}

    def _quorum_close_pulse(self, state: dict, party: list[str]) -> dict:
        from . import engines as _eng
        out: dict = {}
        # Strike warrants whose challenge was not answered this Pulse.
        due = int(state.get("pulse") or 1)
        pending = []
        struck = []
        frame = list(state.get("frame") or [])
        for ch in list(state.get("challenges") or []):
            if int(ch.get("due_pulse") or 0) <= due:
                wid = str(ch.get("warrant") or "")
                still = next((w for w in frame if str(w.get("id")) == wid), None)
                # Still challenged → unanswered → strike.
                if still is not None:
                    frame = [w for w in frame if str(w.get("id")) != wid]
                    struck.append(wid)
                    state["seals"] = {}
                # drop challenge either way
            else:
                pending.append(ch)
        state["frame"] = frame
        state["challenges"] = pending
        if struck:
            out["struck"] = struck

        state["drift"] = _eng.quorum.recount_drift(frame, peeked=bool(state.get("peeked")))
        state["acted_this_pulse"] = []
        # Refresh per-pulse free moves.
        for pid in party:
            pc = self.campaign.entities.get(pid)
            if pc is not None:
                pc.data["quorum_free_challenge"] = False
                pc.data["quorum_free_propose_used"] = False

        out["drift"] = state["drift"]

        # Win is checked before spending the tick so a lock on the final Pulse counts.
        if _eng.quorum.win_predicate(state, party, protocol=self._quorum_protocol):
            state["locked"] = True
            self.campaign.status = "won"
            out["locked"] = True
            out["digest"] = _eng.quorum.frame_digest(frame)
            out["ticks"] = int(state.get("ticks") or 0)
            out["pulse"] = int(state.get("pulse") or 1)
            for name, meta in list(self.campaign.objectives.items()):
                status = str((meta or {}).get("status") or "")
                if status in ("", "open", "in_progress"):
                    low = name.lower()
                    if "drift" in low:
                        if state["drift"] < int(state.get("max_drift") or self._quorum_protocol.drift_gte):
                            self.set_objective(name, "complete")
                        else:
                            self.set_objective(name, "failed")
                    else:
                        self.set_objective(name, "complete")
            return out

        state["ticks"] = max(0, int(state.get("ticks") or 0) - 1)
        state["pulse"] = int(state.get("pulse") or 1) + 1
        out["ticks"] = state["ticks"]
        out["pulse"] = state["pulse"]

        reason = _eng.quorum.lose_reason(state, protocol=self._quorum_protocol)
        if reason == "drift" or reason == "ticks":
            state["failed"] = True
            state["fail_reason"] = (
                "Drift fractured the cell" if reason == "drift"
                else "the inbound signal hit before the Frame locked"
            )
            self.campaign.status = "lost"
            out["failed"] = True
            out["fail_reason"] = state["fail_reason"]
            for name, meta in list(self.campaign.objectives.items()):
                if (meta or {}).get("status") in ("", "open", "in_progress"):
                    self.set_objective(name, "failed")
        return out

    def set_objective(self, name: str, status: str, **meta) -> None:
        cur = dict(self.campaign.objectives.get(name) or {})
        cur["status"] = status
        cur.update(meta)
        # Keep authored description / gates when only the status flips.
        self.campaign.objectives[name] = cur
        self.record_event("objective", {"name": name, "status": status, **meta})
        self._results.append({"kind": "objective", "name": name, "status": status, **meta})

    def add_condition(self, who: str, condition: str) -> None:
        ent = self._resolve(who)
        conds = ent.data.setdefault("conditions", [])
        if condition not in conds:
            conds.append(condition)
        self.record_event("condition", {"entity": ent.id, "add": condition})

    def clear_condition(self, who: str, condition: str) -> None:
        ent = self._resolve(who)
        if condition in ent.data.get("conditions", []):
            ent.data["conditions"].remove(condition)
            self.record_event("condition", {"entity": ent.id, "remove": condition})

    # -- facts / knowledge / visibility --
    def record_fact(self, kind: str, text: str, known_by: list | None = None) -> "EventRecord":
        """Record a world fact, a piece of character knowledge, a GM secret, or an
        uncertain signal. ``known_by`` marks which entities may know it (visibility).
        """
        from .state import Fact
        f = Fact(id=new_id("f"), kind=kind, text=text, known_by=known_by or [])
        self.campaign.facts.append(f)
        return self.record_event("fact", {"id": f.id, "kind": kind, "text": text,
                                          "known_by": f.known_by})

    # -- generic event log --
    def record_event(self, type: str, payload: dict | None = None) -> "EventRecord":
        ev = EventRecord(id=new_id("ev"), campaign_id=self.campaign.id, ts=now(),
                         type=type, payload=payload or {})
        self.campaign.event_log.append(ev)
        self._save()
        return ev

    # -- a human-readable view of the world, for the GM / a player's sheet --
    def view(self, who: str | None = None) -> dict:
        """Shared table view. When ``who`` is a PC id, other PCs' private fields stay hidden.

        Private per seat (inventory / kernel hand / Attention): empty or omitted for
        other PCs. GM/omniscient callers pass ``who=None``. Quorum Frame/Ledger and
        cache *counts* are table-public via ``quorum_snapshot``, not this row shape.
        """
        c = self.campaign
        chars = [e for e in c.entities.values() if e.kind in ("pc", "npc", "enemy")]
        viewer = c.entity(who) if who else None
        if viewer is not None and viewer.kind != "pc":
            viewer = None

        def _char_row(e):
            row = {
                "id": e.id,
                "name": e.name,
                "kind": e.kind,
                "hp": e.hp,
                "max_hp": e.max_hp,
                "ac": e.ac,
                "conditions": e.conditions,
            }
            show_private = viewer is None or e.id == viewer.id or e.kind != "pc"
            if show_private:
                row["inventory"] = [
                    i.get("name", i) if isinstance(i, dict) else i for i in e.inventory
                ]
                hand = e.data.get("kernel_hand")
                if isinstance(hand, list):
                    row["kernel_hand"] = list(hand)
                if e.data.get("attention") is not None:
                    row["attention"] = e.data.get("attention")
                    row["refresh_attention"] = e.data.get("refresh_attention")
            else:
                row["inventory"] = []
                row["kernel_hand"] = []
            return row

        return {
            "campaign_id": c.id,
            "scenario_id": c.scenario_id,
            "ruleset": c.ruleset,
            "status": c.status,
            "current_location": c.current_location,
            "objectives": c.objectives,
            "viewer": viewer.id if viewer is not None else None,
            "characters": [_char_row(e) for e in chars],
            "recent_rolls": [r.to_dict() for r in c.roll_log[-10:]],
            "recent_events": [ev.to_dict() for ev in c.event_log[-10:]],
        }
